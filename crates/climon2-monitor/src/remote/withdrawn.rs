//! What the store says ends a relay's link, or a dial of it that is under
//! way (#710, #762; spec #705, M5 and M6). Every monitor of a home reads
//! the relay's record every quarter second while it dials and while it is
//! linked. A record that is gone, disconnected, marked as forgotten by
//! the relay, or paired again with another keypair withdraws the
//! connection: an established link closes, and a dial is abandoned
//! without waiting for it to end, so nothing is dialled with a pairing
//! the store no longer offers. An edited address withdraws nothing: the
//! next dial uses it.
use climon2_core::pairing::{self, Relay};
use climon2_link::{HubClose, PublicKey};
use climon2_platform::key_storage::KeyStore;
use std::{
    io,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

/// How long passes between two reads of a relay's record while it is
/// dialled, linked or waiting: every monitor follows the store within one
/// second (M8), so a rest and a read together stay well inside it.
pub(super) const REST: Duration = Duration::from_millis(250);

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
}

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
        record.disconnected.then_some(Self::Disconnected)
    }

    /// How a connection that is `established`, or not yet, is left for
    /// this, if it is. An established link outlives a new pairing in the
    /// store: the relay closes it as replaced, and says so.
    pub(super) fn leave(self, established: bool) -> Option<Leave> {
        match self {
            Self::Forgotten => Some(Leave::Close(HubClose::Forgotten)),
            Self::Disconnected => Some(Leave::Close(HubClose::Disconnected)),
            Self::NotPaired => Some(Leave::Drop),
            Self::PairedAgain => (!established).then_some(Leave::Drop),
        }
    }

    /// Why, as the log says it.
    pub(super) fn why(self) -> &'static str {
        match self {
            Self::Forgotten => crate::redial::FORGOTTEN.why,
            Self::Disconnected => crate::redial::DISCONNECTED.why,
            Self::NotPaired => crate::redial::NOT_PAIRED.why,
            Self::PairedAgain => "paired again",
        }
    }
}

/// The record of the relay with key `relay` that `store` holds now:
/// none once it is forgotten, and an error while the store cannot be
/// read.
pub(super) fn record(store: &KeyStore, relay: &PublicKey) -> io::Result<Option<Relay>> {
    let relays = pairing::load_relays(store)
        .inspect_err(|error| tracing::warn!(%error, "relay store unreadable"))?;
    let key = |record: &&Relay| record.relay_public_key.as_bytes() == relay.as_bytes();
    Ok(relays.records().iter().find(key).cloned())
}

/// Why `store` ends, now, the connection dialled with the pairing of
/// `dialled`, if it does. A store that cannot be read withdraws nothing.
pub(super) fn now(store: &KeyStore, dialled: &Relay) -> Option<Withdrawn> {
    let relay = PublicKey::from_bytes(*dialled.relay_public_key.as_bytes());
    let record = record(store, &relay).ok()?;
    Withdrawn::of(record.as_ref(), dialled)
}

/// While a connection dialled with the pairing of `dialled` lasts, until
/// `over`, reads the relay's record in `store` after each [`REST`] and
/// keeps in `withdrawn` why it ends the connection, if it does. The
/// connection's end unparks it, so the redial waits for no REST.
pub(super) fn watch(
    store: &KeyStore,
    dialled: &Relay,
    over: &AtomicBool,
    withdrawn: &Mutex<Option<Withdrawn>>,
) {
    while !over.load(Ordering::Relaxed) {
        thread::park_timeout(REST);
        *withdrawn.lock().expect("no holder panics") = now(store, dialled);
    }
}

/// Runs `dial` on a thread of its own and waits for what it gives, asking
/// after each [`REST`] whether it is `abandoned`: then nothing is given,
/// and the dial is left to end by itself, with what it gives dropped. A
/// dial that ends without giving anything is an error.
pub(super) fn abandonable<T: Send + 'static>(
    dial: impl FnOnce() -> T + Send + 'static,
    mut abandoned: impl FnMut() -> bool,
) -> io::Result<Option<T>> {
    let dialled = started(dial)?;
    loop {
        match waited(&dialled) {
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

/// What the dial gives on `dialled` within one [`REST`], if it gives
/// anything by then; an error once it has ended without giving anything.
fn waited<T>(dialled: &mpsc::Receiver<T>) -> io::Result<Option<T>> {
    match dialled.recv_timeout(REST) {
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
        }
    }

    /// M5, M6 (#762): a record that is gone, disconnected or marked as
    /// forgotten by the relay withdraws the connection, and so does one
    /// paired again with another keypair, whatever else it says; a record
    /// renamed or given another address withdraws nothing.
    #[test]
    fn a_forget_a_disconnect_a_mark_and_a_new_pairing_withdraw_a_connection() {
        let dialled = paired(4);
        let of = |record: &Relay| Withdrawn::of(Some(record), &dialled);
        assert_eq!(Withdrawn::of(None, &dialled), Some(Withdrawn::Forgotten));
        assert_eq!(of(&dialled), None);
        let edited = Relay {
            name: "yak".to_owned(),
            address: "127.0.0.1:10".to_owned(),
            last_linked_at: Some(7),
            ..paired(4)
        };
        assert_eq!(of(&edited), None);
        let disconnected = Relay {
            disconnected: true,
            ..paired(4)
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

    /// A forget and a disconnect close with their own Close; a relay that
    /// forgot the home is told nothing; and a new pairing ends a dial but
    /// not an established link, which the relay closes as replaced.
    #[test]
    fn each_withdrawal_leaves_a_dial_and_a_link_its_own_way() {
        let leaves = |withdrawn: Withdrawn| [withdrawn.leave(false), withdrawn.leave(true)];
        let forgotten = Some(Leave::Close(HubClose::Forgotten));
        assert_eq!(leaves(Withdrawn::Forgotten), [forgotten, forgotten]);
        let disconnected = Some(Leave::Close(HubClose::Disconnected));
        assert_eq!(leaves(Withdrawn::Disconnected), [disconnected; 2]);
        assert_eq!(leaves(Withdrawn::NotPaired), [Some(Leave::Drop); 2]);
        assert_eq!(leaves(Withdrawn::PairedAgain), [Some(Leave::Drop), None]);
        let whys = [
            Withdrawn::Forgotten,
            Withdrawn::Disconnected,
            Withdrawn::NotPaired,
            Withdrawn::PairedAgain,
        ]
        .map(Withdrawn::why);
        assert_eq!(
            whys,
            [
                "forgotten",
                "disconnected",
                "the relay no longer remembers this monitor",
                "paired again"
            ]
        );
    }

    /// Writes `records` as what the store in `folder` remembers.
    fn stored(folder: &std::path::Path, records: &[Relay]) -> KeyStore {
        let store = KeyStore::open(&folder.join("links")).unwrap();
        let mut relays = pairing::Pairings::default();
        for record in records {
            relays.insert(record.clone()).unwrap();
        }
        pairing::save_relays(&store, &relays).unwrap();
        store
    }

    /// The store's own record of the relay that was dialled decides, and
    /// a store that cannot be read withdraws nothing.
    #[test]
    fn the_stores_record_of_the_dialled_relay_decides() {
        let folder = tempfile::tempdir().unwrap();
        let other = Relay {
            name: "other".to_owned(),
            relay_public_key: Stored::new([9; 32]),
            disconnected: true,
            ..paired(8)
        };
        let store = stored(folder.path(), &[other.clone(), paired(4)]);
        assert_eq!(now(&store, &paired(4)), None);
        assert_eq!(now(&store, &paired(5)), Some(Withdrawn::PairedAgain));
        stored(folder.path(), &[other]);
        assert_eq!(now(&store, &paired(4)), Some(Withdrawn::Forgotten));
        std::fs::write(folder.path().join("links/relays.json"), "{").unwrap();
        assert_eq!(now(&store, &paired(4)), None);
    }

    /// While a connection lasts the watch keeps what the store says now,
    /// a withdrawal taken back included, and ends once it is over.
    #[test]
    fn the_watch_keeps_what_the_store_says_until_the_connection_is_over() {
        let folder = tempfile::tempdir().unwrap();
        let store = stored(folder.path(), &[paired(4)]);
        let (over, withdrawn) = (AtomicBool::new(false), Mutex::new(None));
        let dialled = paired(4);
        let until = |wanted: Option<Withdrawn>| {
            while *withdrawn.lock().unwrap() != wanted {
                thread::sleep(Duration::from_millis(5));
            }
        };
        thread::scope(|scope| {
            let watcher = scope.spawn(|| watch(&store, &dialled, &over, &withdrawn));
            stored(folder.path(), &[]);
            until(Some(Withdrawn::Forgotten));
            stored(folder.path(), &[paired(4)]);
            until(None);
            over.store(true, Ordering::Relaxed);
            watcher.thread().unpark();
        });
    }

    /// #762: a dial under way is abandoned as soon as it is asked for,
    /// while the dial itself has not ended; one that is not abandoned
    /// gives what it dialled; and one that ends with nothing is an error.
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
        assert_eq!(abandonable(dial, || true).unwrap(), None);
        assert!(end.try_recv().is_err(), "the dial had ended");
        let_go.send(()).unwrap();
        end.recv().unwrap();

        // Asked twice, and not abandoned, it waits for the dial.
        let (let_go, held) = mpsc::channel::<()>();
        let mut asked = 0;
        let dialled = abandonable(
            move || held.recv().map(|()| 7),
            || {
                asked += 1;
                if asked == 2 {
                    let_go.send(()).unwrap();
                }
                false
            },
        );
        assert_eq!(dialled.unwrap(), Some(Ok(7)));
        assert_eq!(asked, 2);

        let nothing = abandonable(|| -> u8 { panic!("this dial gives nothing") }, || false);
        let error = nothing.unwrap_err().to_string();
        assert_eq!(error, "the dial ended without a result");
    }
}
