//! What the store says ends a relay's link, or a dial of it that is under
//! way (#710, #762; spec #705, M5 and M6). A link thread reads the relay's
//! record in the watcher's latest snapshot (#788) while it dials and while
//! it is linked. A record that is gone, disconnected, marked as forgotten by
//! the relay, or paired again with another keypair withdraws the
//! connection: an established link closes, and a dial is abandoned
//! without waiting for it to end, so nothing is dialled with a pairing
//! the store no longer offers. An edited address withdraws a dial under
//! way to the old address, which the new one replaces at once, and leaves
//! an established link alone (#776, item 7). An edited transport does the
//! same (#2399): no established link ends for a plugin.
use climon2_core::pairing::Relay;
use climon2_link::HubClose;
use std::{
    io,
    sync::mpsc::{self, RecvTimeoutError},
    thread,
};

use super::watch::TICK;

/// Why the store ends a relay's link or the dial of it under way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Withdrawn {
    /// Its record is gone: its user forgot it.
    Forgotten,
    /// Its user disconnected it.
    Disconnected,
    /// Its record says the relay forgot this home: a monitor of the home
    /// was answered "not paired" (M5).
    NotPaired,
    /// Its record holds another keypair than the one dialled with: the
    /// home paired with it again (M3).
    PairedAgain,
    /// Its record holds another address than the one dialled: its user
    /// edited it (#776, item 7).
    Moved,
    /// Its record names another transport plugin than the one asked, or
    /// none: its user edited it (#2399).
    Rerouted,
}

/// Why each withdrawal ends a connection, as the log says it, in the
/// order of [`Withdrawn`]'s variants.
const WHYS: [&str; 6] = [
    crate::redial::FORGOTTEN.why,
    crate::redial::DISCONNECTED.why,
    crate::redial::NOT_PAIRED.why,
    "paired again",
    "address edited",
    "transport edited",
];

/// How a withdrawn connection is left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Leave {
    /// With a Close that gives this reason, once the link is established;
    /// before that no Close can be sent, and the connection is dropped.
    Close(HubClose),
    /// By dropping the connection: no Close says why.
    Drop,
}

impl Withdrawn {
    /// Why `record`, the relay's as the store holds it now, ends the
    /// connection dialled with the pairing of `dialled`, if it does.
    pub(super) fn of(record: Option<&Relay>, dialled: &Relay) -> Option<Self> {
        let Some(record) = record else {
            return Some(Self::Forgotten);
        };
        if record.public_key != dialled.public_key {
            return Some(Self::PairedAgain);
        }
        if record.forgotten_by_relay {
            return Some(Self::NotPaired);
        }
        if record.disconnected {
            return Some(Self::Disconnected);
        }
        if record.address != dialled.address {
            return Some(Self::Moved);
        }
        (record.transport != dialled.transport).then_some(Self::Rerouted)
    }

    /// How a connection that is `established`, or not yet, is left for
    /// this, if it is. An established link outlives a new pairing in the
    /// store: the relay closes it as replaced, and says so. It outlives
    /// the forgotten-by-relay mark too: a relay that forgot the home
    /// closes it itself (#782). And it outlives an edit of the address,
    /// which only a monitor whose link is down dials (#776, item 7), and
    /// an edit of its transport, which only the next pass asks (#2399).
    pub(super) fn leave(self, established: bool) -> Option<Leave> {
        match self {
            Self::Forgotten => Some(Leave::Close(HubClose::Forgotten)),
            Self::Disconnected => Some(Leave::Close(HubClose::Disconnected)),
            Self::NotPaired | Self::PairedAgain | Self::Moved | Self::Rerouted => {
                (!established).then_some(Leave::Drop)
            }
        }
    }

    /// Whether the record withdraws the connection to wait for a
    /// reconnect or a new pairing: the relay is not dialled until then.
    pub(super) fn waits(self) -> bool {
        matches!(self, Self::Disconnected | Self::NotPaired)
    }

    /// Why, as the log says it.
    pub(super) fn why(self) -> &'static str {
        WHYS[self as usize]
    }
}

/// Runs `dial` on a thread of its own and waits for what it gives, asking
/// after each [`TICK`] whether it is `abandoned`: then nothing is given,
/// and the dial is left to end by itself, with what it gives dropped. A
/// dial that ends without giving anything is an error.
pub(super) fn abandonable<T: Send + 'static>(
    dial: impl FnOnce() -> T + Send + 'static,
    abandoned: impl FnMut() -> bool,
) -> io::Result<Option<T>> {
    polled(dial, abandoned, |dialled| dialled.recv_timeout(TICK))
}

/// Runs `dial` on a thread of its own and waits for what it gives, asking
/// whether it is `abandoned` each time one `wait` for it times out.
fn polled<T: Send + 'static>(
    dial: impl FnOnce() -> T + Send + 'static,
    mut abandoned: impl FnMut() -> bool,
    mut wait: impl FnMut(&mpsc::Receiver<T>) -> Result<T, RecvTimeoutError>,
) -> io::Result<Option<T>> {
    let dialled = started(dial)?;
    loop {
        match waited(wait(&dialled)) {
            Ok(None) if !abandoned() => {}
            settled => return settled,
        }
    }
}

/// Starts `dial` on a thread of its own: where it gives its result.
fn started<T: Send + 'static>(
    dial: impl FnOnce() -> T + Send + 'static,
) -> io::Result<mpsc::Receiver<T>> {
    let (done, dialled) = mpsc::channel();
    let run = move || drop(done.send(dial()));
    thread::Builder::new()
        .name("relay dial".into())
        .spawn(run)?;
    Ok(dialled)
}

/// What one wait for the dial gave, if it gave anything before it timed
/// out; an error once the dial has ended without giving anything.
fn waited<T>(wait: Result<T, RecvTimeoutError>) -> io::Result<Option<T>> {
    match wait {
        Ok(dialled) => Ok(Some(dialled)),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(RecvTimeoutError::Disconnected) => {
            Err(io::Error::other("the dial ended without a result"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::pairing::{PrivateKey, PublicKey as Stored};
    use std::cell::Cell;

    /// A record of the relay with key byte 3, paired with the hub monitor
    /// key byte `own`.
    fn paired(own: u8) -> Relay {
        Relay {
            name: "buildbox".to_owned(),
            address: "127.0.0.1:9".to_owned(),
            relay_public_key: Stored::new([3; 32]),
            public_key: Stored::new([own; 32]),
            private_key: PrivateKey::new([own; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
            reconnects: 0,
            transport: None,
        }
    }

    /// M5, M6 (#762): a record that is gone, disconnected or marked as
    /// forgotten by the relay withdraws the connection, and so does one
    /// paired again with another keypair, whatever else it says; one given
    /// another address withdraws it too, when nothing else does (#776,
    /// item 7), and after that one that names another transport, or none
    /// (#2399); a record renamed, linked or reconnected withdraws nothing.
    #[test]
    fn a_forget_a_disconnect_a_mark_and_a_new_pairing_withdraw_a_connection() {
        let dialled = paired(4);
        let of = |record: &Relay| Withdrawn::of(Some(record), &dialled);
        assert_eq!(Withdrawn::of(None, &dialled), Some(Withdrawn::Forgotten));
        assert_eq!(of(&dialled), None);
        let edited = Relay {
            name: "yak".to_owned(),
            last_linked_at: Some(7),
            reconnects: 3,
            ..paired(4)
        };
        assert_eq!(of(&edited), None);
        let moved = Relay {
            address: "127.0.0.1:10".to_owned(),
            ..paired(4)
        };
        assert_eq!(of(&moved), Some(Withdrawn::Moved));
        let rerouted = Relay {
            transport: climon2_core::plugin::PluginName::parse("foo"),
            ..paired(4)
        };
        assert_eq!(of(&rerouted), Some(Withdrawn::Rerouted));
        let unnamed = |record| Withdrawn::of(Some(record), &rerouted);
        assert_eq!(unnamed(&rerouted), None);
        assert_eq!(unnamed(&dialled), Some(Withdrawn::Rerouted));
        let both = Relay {
            address: "127.0.0.1:10".to_owned(),
            ..rerouted.clone()
        };
        assert_eq!(of(&both), Some(Withdrawn::Moved));
        let disconnected = Relay {
            disconnected: true,
            ..moved
        };
        assert_eq!(of(&disconnected), Some(Withdrawn::Disconnected));
        let marked = Relay {
            forgotten_by_relay: true,
            ..disconnected.clone()
        };
        assert_eq!(of(&marked), Some(Withdrawn::NotPaired));
        assert_eq!(of(&paired(5)), Some(Withdrawn::PairedAgain));
        let again = Relay {
            disconnected: true,
            forgotten_by_relay: true,
            ..paired(5)
        };
        assert_eq!(of(&again), Some(Withdrawn::PairedAgain));
    }

    /// A forget and a disconnect close with their own Close; a mark that
    /// the relay forgot the home and a new pairing end a dial, with
    /// nothing said, but not an established link, which the relay closes
    /// itself (#782); and so does an edit of the address or of the
    /// transport, which leaves the link up (#776, item 7; #2399).
    #[test]
    fn each_withdrawal_leaves_a_dial_and_a_link_its_own_way() {
        let leaves = |withdrawn: Withdrawn| [withdrawn.leave(false), withdrawn.leave(true)];
        let forgotten = Some(Leave::Close(HubClose::Forgotten));
        assert_eq!(leaves(Withdrawn::Forgotten), [forgotten, forgotten]);
        let disconnected = Some(Leave::Close(HubClose::Disconnected));
        assert_eq!(leaves(Withdrawn::Disconnected), [disconnected; 2]);
        assert_eq!(leaves(Withdrawn::NotPaired), [Some(Leave::Drop), None]);
        assert_eq!(leaves(Withdrawn::PairedAgain), [Some(Leave::Drop), None]);
        assert_eq!(leaves(Withdrawn::Moved), [Some(Leave::Drop), None]);
        assert_eq!(leaves(Withdrawn::Rerouted), [Some(Leave::Drop), None]);
        let whys = [
            Withdrawn::Forgotten,
            Withdrawn::Disconnected,
            Withdrawn::NotPaired,
            Withdrawn::PairedAgain,
            Withdrawn::Moved,
            Withdrawn::Rerouted,
        ]
        .map(Withdrawn::why);
        assert_eq!(
            whys,
            [
                "forgotten",
                "disconnected",
                "the relay no longer remembers this monitor",
                "paired again",
                "address edited",
                "transport edited"
            ]
        );
    }

    /// A wait for the dial that times out at once, before it gives
    /// anything: the dial cannot give before the test lets it go.
    fn timed_out<T>(_: &mpsc::Receiver<T>) -> Result<T, RecvTimeoutError> {
        Err(RecvTimeoutError::Timeout)
    }

    /// A wait for the dial that lasts until it gives, or ends.
    fn until_given<T>(dialled: &mpsc::Receiver<T>) -> Result<T, RecvTimeoutError> {
        dialled.recv().map_err(|_| RecvTimeoutError::Disconnected)
    }

    /// #762: a dial under way is abandoned as soon as it is asked for,
    /// while the dial itself has not ended; one that is not abandoned
    /// gives what it dialled; and one that ends with nothing is an error.
    /// Each wait for the dial times out when the test says, so no real
    /// tick and no other thread's speed sets how often it is asked
    /// (#1566).
    #[test]
    fn a_dial_under_way_is_abandoned_without_waiting_for_it_to_end() {
        // This dial ends only once the test lets it, after the abandon.
        let (let_go, held) = mpsc::channel::<()>();
        let (ended, end) = mpsc::channel();
        let dial = move || {
            let _ = held.recv();
            ended.send(()).unwrap();
            7
        };
        assert_eq!(polled(dial, || true, timed_out).unwrap(), None);
        assert!(end.try_recv().is_err(), "the dial had ended");
        let_go.send(()).unwrap();
        end.recv().unwrap();

        // Asked twice, and not abandoned, it waits for the dial.
        let (let_go, held) = mpsc::channel::<()>();
        let asked = Cell::new(0);
        let dialled = polled(
            move || held.recv().map(|()| 7),
            || {
                asked.set(asked.get() + 1);
                if asked.get() == 2 {
                    let_go.send(()).unwrap();
                }
                false
            },
            |dialled| match asked.get() {
                2 => until_given(dialled),
                _ => timed_out(dialled),
            },
        );
        assert_eq!(dialled.unwrap(), Some(Ok(7)));
        assert_eq!(asked.get(), 2);

        let nothing = polled(
            || -> u8 { panic!("this dial gives nothing") },
            || false,
            until_given,
        );
        let error = nothing.unwrap_err().to_string();
        assert_eq!(error, "the dial ended without a result");
    }
}
