//! What other processes change of a home's links (#513, #709; spec #488,
//! ST14-15; spec #705, M6-M8): no monitor holds the links, so every
//! monitor of a home holds every remembered relay's link itself, and each
//! follows the store. A thread reads the store every quarter second, so
//! that what another monitor's links dialog and `c2 monitor pair`, `edit`,
//! `disconnect`, `reconnect` and `forget` write reaches the roster
//! (`roster.rs`) on the monitor's thread, as this monitor's own dialog's
//! changes do: a relay paired is held and dialled, one edited is known
//! anew, one reconnected is dialled at once, and one forgotten is let go.
//! Nothing tells a monitor of a change but this read (M8).

use super::{Known, Remote, named, waits};
use climon2_core::pairing::{PublicKey as StoredKey, Relay};
use climon2_link::PublicKey;
use std::{
    io,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

/// How long the watcher rests between two reads of the store: every
/// monitor follows a change within one second (M8), so a rest and a read
/// together must stay well inside it.
const REST: Duration = Duration::from_millis(250);

/// The relays the store remembers now, after a change, as the watcher
/// tells the monitor's [`Remote`].
pub(crate) type Watched = Vec<Relay>;

/// What a change of the store means for the monitor's rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stored {
    /// A relay newly remembered: it is named, and dialled at once.
    Added(PublicKey),
    /// A remembered relay's name changed.
    Renamed(PublicKey),
    /// A relay is dialled at once: reconnected or paired again.
    Dialled(PublicKey),
    /// A relay is no longer remembered: its rows go.
    Forgotten(PublicKey),
}

/// What of a relay's record the monitor follows.
type Seen = (StoredKey, StoredKey, String, String, bool, bool);

fn seen(relays: &[Relay]) -> Vec<Seen> {
    let seen = |relay: &Relay| {
        (
            relay.relay_public_key,
            relay.public_key,
            relay.name.clone(),
            relay.address.clone(),
            relay.disconnected,
            relay.forgotten_by_relay,
        )
    };
    relays.iter().map(seen).collect()
}

/// The watcher's thread: the folder it reads, and what it last told.
pub(super) struct Watcher {
    links: std::path::PathBuf,
    sent: Vec<Seen>,
    report: Sender<Watched>,
    stopping: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The monitor wrote the store itself since the last look.
    again: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Watcher {
    /// A watcher of `links`, which has seen `relays`; and where it tells
    /// what it sees.
    pub(super) fn new(
        links: std::path::PathBuf,
        relays: &[Relay],
        stopping: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> (Self, Receiver<Watched>) {
        let (report, watched) = mpsc::channel();
        let watcher = Self {
            links,
            sent: seen(relays),
            report,
            stopping,
            again: std::sync::Arc::default(),
        };
        (watcher, watched)
    }

    /// This watcher, which tells how the store stands at its next look,
    /// changed or not, whenever `again` is set. Its monitor sets it as it
    /// writes the store itself: the roster then knows the record as
    /// written, and another process may change it back before the next
    /// look, which would see the store as last told.
    pub(super) fn told_again_when(
        mut self,
        again: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        self.again = again;
        self
    }

    /// Watches every [`REST`] on a thread of its own until the monitor
    /// stops, logging to `dispatch`; a read that fails is tried again.
    pub(super) fn spawn(
        mut self,
        dispatch: tracing::Dispatch,
    ) -> io::Result<thread::JoinHandle<()>> {
        use std::sync::atomic::Ordering;
        let run = move || {
            while !self.stopping.load(Ordering::Relaxed) {
                thread::sleep(REST);
                if let Err(error) = self.turn() {
                    tracing::warn!(%error, "relay store unreadable");
                }
            }
        };
        thread::Builder::new()
            .name("links watcher".into())
            .spawn(move || tracing::dispatcher::with_default(&dispatch, run))
    }

    /// One look: once the home has a `links/` folder, tells of the
    /// store's relays when they changed. Every change stored before a
    /// look is told by it, so a monitor follows the store within one
    /// [`REST`] and one read.
    fn turn(&mut self) -> io::Result<()> {
        if !self.links.exists() {
            return Ok(());
        }
        let store = climon2_platform::key_storage::KeyStore::open(&self.links)?;
        let relays = climon2_core::pairing::load_relays(&store)?;
        self.tell(relays.records().to_vec());
        Ok(())
    }

    /// Tells of the store's `relays` when they changed since last told,
    /// or when the monitor wrote the store itself since the last look.
    fn tell(&mut self, relays: Vec<Relay>) {
        let now = seen(&relays);
        let again = self.again.swap(false, std::sync::atomic::Ordering::Relaxed);
        if again || now != self.sent {
            self.sent = now;
            let _ = self.report.send(relays);
        }
    }
}

impl Remote {
    /// What the store changed since the last call, as the roster now
    /// knows it, and what that means for the rows.
    pub(crate) fn stored(&mut self) -> Vec<Stored> {
        let watched: Vec<_> = self.watched.try_iter().collect();
        let mut stored = Vec::new();
        for relays in watched {
            stored.extend(self.reconcile(&relays));
        }
        stored
    }

    /// The roster comes to know the store's `relays` as they are, and
    /// forgets those it no longer holds.
    fn reconcile(&mut self, relays: &[Relay]) -> Vec<Stored> {
        let mut stored: Vec<_> = relays
            .iter()
            .flat_map(|relay| self.restore(relay))
            .collect();
        let kept = |key: &PublicKey| relays.iter().any(|relay| named(relay).0 == *key);
        let gone: Vec<_> = self
            .relays
            .iter()
            .map(|known| known.key)
            .filter(|key| !kept(key))
            .collect();
        for key in gone {
            self.forgotten(&key);
            stored.push(Stored::Forgotten(key));
        }
        stored
    }

    /// The roster comes to know `record` as it is: a relay newly
    /// remembered is held; one no longer waiting for a reconnect or a new pairing is dialled at once,
    /// and one renamed as well is named anew too (CMD-03).
    fn restore(&mut self, record: &Relay) -> Vec<Stored> {
        let key = named(record).0;
        let Some(before) = self.known(&key).cloned() else {
            return vec![self.added(record)];
        };
        self.changed(record);
        let now = Known::of(record);
        let renamed = (before.name != now.name).then_some(Stored::Renamed(key));
        let dialled = (waits_known(&before) && !waits(record)).then(|| self.redialled(&key));
        renamed.into_iter().chain(dialled).collect()
    }

    /// `record` is newly remembered: held and dialled, or only known
    /// when its link's thread cannot be started.
    fn added(&mut self, record: &Relay) -> Stored {
        let key = named(record).0;
        if self.remember(record).is_ok() {
            return Stored::Added(key);
        }
        self.know(record);
        Stored::Renamed(key)
    }

    /// The relay with key `relay` is dialled at once, as a Reconnect
    /// dials it: Dialling while its link still waits, not once its link
    /// thread, reading the store itself, has dialled it already.
    fn redialled(&mut self, relay: &PublicKey) -> Stored {
        self.reconnect(relay);
        Stored::Dialled(*relay)
    }
}

/// Whether `known` waits, never dialled, for its record to change.
fn waits_known(known: &Known) -> bool {
    known.forgotten_by_relay || known.disconnected
}

#[cfg(test)]
mod tests {
    use super::super::Standing;
    use super::*;
    use climon2_core::layout::HomeLayout;
    use climon2_platform::key_storage::KeyStore;
    use std::sync::Arc;

    /// CMD-03: a relay reconnected and renamed in the store between two
    /// looks is both dialled and named anew: one change does not hide the
    /// other.
    #[test]
    fn a_relay_reconnected_and_renamed_at_one_look_is_dialled_and_renamed() {
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        let disconnected = Relay {
            name: "denizen".to_owned(),
            address: "127.0.0.1:9".to_owned(),
            relay_public_key: StoredKey::new([3; 32]),
            public_key: StoredKey::new([4; 32]),
            private_key: climon2_core::pairing::PrivateKey::new([4; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected: true,
            forgotten_by_relay: false,
        };
        let key = named(&disconnected).0;
        remote.know(&disconnected);
        remote
            .states
            .insert(key, super::super::first(&disconnected));
        let reconnected = Relay {
            name: "yak".to_owned(),
            disconnected: false,
            ..disconnected
        };
        assert_eq!(
            remote.reconcile(&[reconnected]),
            [Stored::Renamed(key), Stored::Dialled(key)]
        );
        assert_eq!(remote.name(&key), "yak");
    }

    /// A record of the relay with key byte 3, paired with a hub monitor
    /// key of byte `own`.
    fn record(name: &str, own: u8) -> Relay {
        Relay {
            name: name.to_owned(),
            address: "127.0.0.1:9".to_owned(),
            relay_public_key: StoredKey::new([3; 32]),
            public_key: StoredKey::new([own; 32]),
            private_key: climon2_core::pairing::PrivateKey::new([own; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
        }
    }

    /// A relay's record at an address that takes one dial and closes it
    /// at once. A dial of an address nothing listens at is refused only
    /// after two seconds on Windows, and one nobody answers waits as long
    /// for its first bytes: a test's link would take that long to close.
    fn listening(name: &str, own: u8) -> Relay {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || drop(listener.accept()));
        Relay {
            address,
            ..record(name, own)
        }
    }

    /// Writes `records` as the relays `home` remembers.
    fn remember(home: &HomeLayout, records: &[Relay]) {
        let mut relays = climon2_core::pairing::Pairings::default();
        for record in records {
            relays.insert(record.clone()).unwrap();
        }
        let store = KeyStore::open(&home.links()).unwrap();
        climon2_core::pairing::save_relays(&store, &relays).unwrap();
    }

    /// STO-05 (M6, M8): one look of the watcher tells of every change
    /// stored before it, whoever stored it: a relay paired, renamed, moved,
    /// disconnected, reconnected, forgotten by its relay, paired again and
    /// forgotten; and of nothing while the store stands as last told. A
    /// rest and a look are well inside the second every monitor follows
    /// the store within.
    #[test]
    fn sto_05_one_look_tells_every_change_stored_before_it() {
        assert!(REST * 2 <= Duration::from_secs(1), "{REST:?}");
        let folder = tempfile::tempdir().unwrap();
        let home = HomeLayout::at(folder.path()).unwrap();
        let (mut watcher, watched) = Watcher::new(home.links(), &[], Arc::default());
        let look = |watcher: &mut Watcher| {
            watcher.turn().unwrap();
            let told = watched.try_iter().map(|relays| seen(&relays));
            told.collect::<Vec<_>>()
        };
        assert!(look(&mut watcher).is_empty(), "a home that never paired");
        assert!(!home.links().exists(), "the watcher made the folder");

        let paired = record("denizen", 4);
        let changes = [
            Relay {
                name: "yak".to_owned(),
                ..paired.clone()
            },
            Relay {
                address: "127.0.0.1:10".to_owned(),
                ..paired.clone()
            },
            Relay {
                disconnected: true,
                ..paired.clone()
            },
            paired.clone(),
            Relay {
                forgotten_by_relay: true,
                ..paired.clone()
            },
            record("denizen", 5),
        ];
        for stored in std::iter::once(&paired).chain(&changes) {
            remember(&home, std::slice::from_ref(stored));
            assert_eq!(look(&mut watcher), [seen(std::slice::from_ref(stored))]);
            assert!(look(&mut watcher).is_empty(), "told twice: {stored:?}");
        }
        // When it last linked is every monitor's to write, and moves no
        // link.
        let linked = Relay {
            last_linked_at: Some(7),
            ..record("denizen", 5)
        };
        remember(&home, &[linked]);
        assert!(look(&mut watcher).is_empty());
        remember(&home, &[]);
        assert_eq!(look(&mut watcher), [seen(&[])]);
    }

    /// STO-05 (M6; seen on 2026-12-02): this monitor's dialog disconnects
    /// a relay and another monitor's reconnects it before the watcher
    /// looks again. The store then stands as the watcher last told it,
    /// while the roster knows the relay as disconnected: its dialog
    /// offered Reconnect for a link that was up, for good. A monitor that
    /// wrote the store itself is told how the store stands at the next
    /// look, changed or not.
    #[test]
    fn sto_05_a_change_made_here_and_undone_elsewhere_between_looks_is_followed() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = HomeLayout::at(folder.path()).unwrap();
        let paired = record("denizen", 4);
        let key = named(&paired).0;
        remember(&remote.home, std::slice::from_ref(&paired));
        remote.know(&paired);
        let again = Arc::clone(&remote.rewritten);
        let (watcher, watched) = Watcher::new(remote.home.links(), &[paired], Arc::default());
        let mut watcher = watcher.told_again_when(again);
        remote.watched = watched;
        let offers = |remote: &Remote| remote.listed()[0].offers;

        remote.disconnect(&key, true).unwrap();
        assert!(offers(&remote).reconnect);
        crate::links::disconnect(&remote.home, &key, false).unwrap();
        watcher.turn().unwrap();
        assert_eq!(remote.stored(), [Stored::Dialled(key)]);
        assert!(offers(&remote).disconnect && !offers(&remote).reconnect);

        // Told once: the store as it stands is not told at every look.
        watcher.turn().unwrap();
        assert!(remote.watched.try_iter().next().is_none());
    }

    /// Each change this monitor's dialog writes has the watcher tell the
    /// store again; what the watcher itself brought does not, or it would
    /// tell at every look for good.
    #[test]
    fn only_what_this_monitor_wrote_itself_is_told_again() {
        use std::sync::atomic::Ordering;
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = HomeLayout::at(folder.path()).unwrap();
        let paired = listening("denizen", 4);
        let key = named(&paired).0;
        remember(&remote.home, std::slice::from_ref(&paired));
        let again = Arc::clone(&remote.rewritten);
        let asked = || again.swap(false, Ordering::Relaxed);

        assert_eq!(
            remote.reconcile(std::slice::from_ref(&paired)),
            [Stored::Added(key)]
        );
        assert!(remote.reconcile(std::slice::from_ref(&paired)).is_empty());
        assert!(!asked(), "what the watcher brought");
        remote.edit(&key, Some("yak"), None).unwrap();
        assert!(asked(), "an edit");
        remote.disconnect(&key, true).unwrap();
        assert!(asked(), "a disconnect");
        remote.hold_paired(&paired).unwrap();
        assert!(asked(), "a pairing's outcome");
        remote.forget(&key).unwrap();
        assert!(asked(), "a forget");
        remote.stopping.store(true, Ordering::Relaxed);
    }

    /// STO-05, STO-06 (M6, M7): a relay another process paired is held
    /// and dialled by this monitor too, whichever monitor of the home it
    /// is; one another process forgot is let go.
    #[test]
    fn sto_05_a_relay_paired_elsewhere_is_held_and_one_forgotten_is_let_go() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = HomeLayout::at(folder.path()).unwrap();
        let paired = listening("denizen", 4);
        let key = named(&paired).0;
        remember(&remote.home, std::slice::from_ref(&paired));

        assert_eq!(remote.reconcile(&[paired]), [Stored::Added(key)]);
        assert_eq!(remote.name(&key), "denizen");
        assert_eq!(remote.standing(&key), Some(Standing::Dialling));
        assert!(remote.threads.contains_key(&key), "no link thread");

        remember(&remote.home, &[]);
        assert_eq!(remote.reconcile(&[]), [Stored::Forgotten(key)]);
        assert!(remote.relays.is_empty());
        assert_eq!(remote.standing(&key), None);
        remote.stop();
    }

    /// A newly remembered relay whose link cannot be held is still known,
    /// and named in the rows.
    #[test]
    fn a_relay_whose_link_cannot_be_held_is_still_known() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        // The links folder is a file: no store opens there.
        std::fs::write(folder.path().join("links"), "not a folder").unwrap();
        remote.home = HomeLayout::at(folder.path()).unwrap();
        let paired = record("denizen", 4);
        let key = named(&paired).0;

        assert_eq!(remote.reconcile(&[paired]), [Stored::Renamed(key)]);
        assert_eq!(remote.name(&key), "denizen");
        assert!(!remote.threads.contains_key(&key));
    }
}
