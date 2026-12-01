//! Which monitor holds a home's links, and what other processes change of
//! them (#513; spec #488, ST13-15, CM22): the first monitor to take the
//! lock on `links/monitor.lock` holds every remembered relay's link; a
//! later one holds none and says so, until the lock is free and it takes
//! the links over. A thread reads the store every quarter second, so that
//! what `c2 monitor pair`, `edit`, `disconnect`, `reconnect` and `forget`
//! write reaches the roster (`roster.rs`) on the monitor's thread, as the
//! links dialog's own changes do: a relay paired is held and dialled, one
//! edited is known anew, one reconnected is dialled at once, and one
//! forgotten is let go.

use super::{Known, Remote, Standing, named, waits};
use climon2_core::pairing::{LinkStatus, PublicKey as StoredKey, Relay};
use climon2_link::PublicKey;
use std::{
    io,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::Duration,
};

/// The links lock, while this monitor holds it.
pub(super) type Held = climon2_platform::home_lock::Held;

/// The links lock, shared by the monitor's [`Remote`], which lets it go as
/// it stops, and the watcher, which takes it once it is free.
pub(super) type Lock = Arc<Mutex<Option<Held>>>;

/// What `lock` holds, whatever a panicking thread left.
pub(super) fn locked(lock: &Lock) -> MutexGuard<'_, Option<Held>> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long the watcher rests between two reads of the store.
const REST: Duration = Duration::from_millis(250);

/// What the status strip says while another monitor holds the links.
pub(crate) const HELD_ELSEWHERE: &str =
    "○ another monitor holds this home's links: local sessions only";

/// Who holds a home's links (ST13).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Holder {
    /// Nobody: the home has no `links/` folder, so nothing is remembered.
    #[default]
    Nobody,
    /// This monitor.
    This,
    /// Another monitor of this home: this one shows local sessions only.
    Another,
}

/// What the watcher tells the monitor's [`Remote`].
pub(crate) enum Watched {
    /// Who holds the links now.
    Holder(Holder),
    /// The relays the store remembers now, after a change.
    Store(Vec<Relay>),
}

/// What a change of the store, or of who holds the links, means for the
/// monitor's rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stored {
    /// A relay newly remembered: it is named, and dialled at once.
    Added(PublicKey),
    /// A remembered relay's name changed.
    Renamed(PublicKey),
    /// A relay is dialled at once: reconnected, paired again, or held
    /// once this monitor took the links over.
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

/// The watcher's thread and what it shares: the lock, while it holds it.
pub(super) struct Watcher {
    links: std::path::PathBuf,
    lock: Lock,
    holder: Holder,
    sent: Vec<Seen>,
    report: Sender<Watched>,
    stopping: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Who holds `links`, taking the lock if nobody does, and the lock taken.
pub(super) fn holder(links: &std::path::Path) -> io::Result<(Holder, Option<Held>)> {
    if !links.exists() {
        return Ok((Holder::Nobody, None));
    }
    let store = climon2_platform::key_storage::KeyStore::open(links)?;
    let lock = crate::holder::take(&store)?;
    let holder = [Holder::Another, Holder::This][usize::from(lock.is_some())];
    Ok((holder, lock))
}

impl Watcher {
    /// A watcher of `links`, held as `holder` with `lock`, which has seen
    /// `relays`; and where it tells what it sees.
    pub(super) fn new(
        links: std::path::PathBuf,
        (holder, lock): (Holder, &Lock),
        relays: &[Relay],
        stopping: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> (Self, Receiver<Watched>) {
        let lock = Arc::clone(lock);
        let (report, watched) = mpsc::channel();
        let watcher = Self {
            links,
            lock,
            holder,
            sent: seen(relays),
            report,
            stopping,
        };
        (watcher, watched)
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

    /// One look: once the home has a `links/` folder, takes its lock if
    /// nobody holds it, and tells of the store's relays when they changed.
    fn turn(&mut self) -> io::Result<()> {
        if !self.links.exists() {
            return Ok(());
        }
        let store = climon2_platform::key_storage::KeyStore::open(&self.links)?;
        self.hold(&store)?;
        let relays = climon2_core::pairing::load_relays(&store)?;
        self.tell(relays.records().to_vec());
        Ok(())
    }

    /// Tells of the store's `relays` when they changed since last told.
    fn tell(&mut self, relays: Vec<Relay>) {
        let now = seen(&relays);
        if now != self.sent {
            self.sent = now;
            let _ = self.report.send(Watched::Store(relays));
        }
    }

    /// Takes the lock if nobody holds it and the monitor is not stopping,
    /// and tells when that changes who holds the links.
    fn hold(&mut self, store: &climon2_platform::key_storage::KeyStore) -> io::Result<()> {
        use std::sync::atomic::Ordering;
        let mut lock = locked(&self.lock);
        if lock.is_none() && !self.stopping.load(Ordering::Relaxed) {
            *lock = crate::holder::take(store)?;
        }
        let holder = [Holder::Another, Holder::This][usize::from(lock.is_some())];
        drop(lock);
        if holder != self.holder {
            self.holder = holder;
            let _ = self.report.send(Watched::Holder(holder));
        }
        Ok(())
    }
}

impl Remote {
    /// Whether another monitor of this home holds its links (ST13).
    pub(crate) fn held_elsewhere(&self) -> bool {
        self.holder == Holder::Another
    }

    /// What the store and the links lock changed since the last call, as
    /// the roster now knows it, and what that means for the rows.
    pub(crate) fn stored(&mut self) -> Vec<Stored> {
        let watched: Vec<_> = self.watched.try_iter().collect();
        let mut stored = Vec::new();
        for each in watched {
            stored.extend(self.watch(each));
        }
        self.publish();
        stored
    }

    fn watch(&mut self, watched: Watched) -> Vec<Stored> {
        match watched {
            Watched::Holder(holder) => self.held_by(holder),
            Watched::Store(relays) => self.reconcile(&relays),
        }
    }

    /// `holder` holds the links now: once this monitor does, it holds the
    /// link of every relay the store remembers, and dials each.
    fn held_by(&mut self, holder: Holder) -> Vec<Stored> {
        let before = std::mem::replace(&mut self.holder, holder);
        if holder != Holder::This || before == Holder::This {
            return Vec::new();
        }
        let records = super::remembered(&self.home).unwrap_or_default();
        let held = records
            .iter()
            .filter(|record| self.remember(record).is_ok());
        held.map(|record| Stored::Added(named(record).0)).collect()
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
    /// remembered is held while this monitor holds the links; one no
    /// longer waiting for a reconnect or a new pairing is dialled at once,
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

    /// `record` is newly remembered: held while this monitor holds the
    /// links, and known otherwise.
    fn added(&mut self, record: &Relay) -> Stored {
        let key = named(record).0;
        if self.holder == Holder::This && self.remember(record).is_ok() {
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

    /// Writes each relay's live state to the status file while this
    /// monitor holds the links, when it changed since the last write.
    pub(super) fn publish(&mut self) {
        if self.holder != Holder::This {
            return;
        }
        let statuses = self.statuses();
        if statuses == self.published {
            return;
        }
        match write(&self.home.links(), &statuses) {
            Ok(()) => self.published = statuses,
            Err(error) => tracing::warn!(%error, "links status not written"),
        }
    }

    /// Each held relay's live state, in the store's order.
    fn statuses(&self) -> Vec<LinkStatus> {
        let status = |known: &Known| {
            let standing = self.standing(&known.key)?;
            let why = match standing {
                Standing::Down { ending, .. } => Some(ending.why.to_owned()),
                _ => None,
            };
            Some(LinkStatus {
                relay_public_key: StoredKey::new(*known.key.as_bytes()),
                state: crate::relays::state(standing).to_owned(),
                release: known.release.clone(),
                why,
            })
        };
        self.relays.iter().filter_map(status).collect()
    }
}

/// Whether `known` waits, never dialled, for its record to change.
fn waits_known(known: &Known) -> bool {
    known.forgotten_by_relay || known.disconnected
}

/// Writes `statuses` as the live link states in the `links/` folder at
/// `links`.
fn write(links: &std::path::Path, statuses: &[LinkStatus]) -> io::Result<()> {
    crate::holder::publish(links, statuses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::layout::HomeLayout;
    use climon2_platform::key_storage::KeyStore;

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

    /// Only taking the links over holds the relays the store remembers: a
    /// monitor that holds them already, or that sees another monitor of
    /// its home take them, holds none anew.
    #[test]
    fn only_taking_the_links_over_holds_the_remembered_relays() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = HomeLayout::at(folder.path()).unwrap();
        let mut relays = climon2_core::pairing::Pairings::default();
        relays
            .insert(Relay {
                name: "denizen".to_owned(),
                address: "127.0.0.1:9".to_owned(),
                relay_public_key: StoredKey::new([3; 32]),
                public_key: StoredKey::new([4; 32]),
                private_key: climon2_core::pairing::PrivateKey::new([4; 32]),
                paired_at: 1,
                last_linked_at: None,
                disconnected: true,
                forgotten_by_relay: false,
            })
            .unwrap();
        let store = KeyStore::open(&remote.home.links()).unwrap();
        climon2_core::pairing::save_relays(&store, &relays).unwrap();

        remote.holder = Holder::This;
        assert!(remote.held_by(Holder::This).is_empty(), "held already");
        remote.holder = Holder::Nobody;
        assert!(
            remote.held_by(Holder::Another).is_empty(),
            "another holds them"
        );
        assert!(remote.relays.is_empty());
    }

    /// A live state that cannot be written is not taken as written: the
    /// next publish writes it, once it can.
    #[test]
    fn a_live_state_not_written_is_written_once_it_can_be() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = HomeLayout::at(folder.path()).unwrap();
        remote.holder = Holder::This;
        let stale = LinkStatus {
            relay_public_key: StoredKey::new([1; 32]),
            state: "linked".into(),
            release: None,
            why: None,
        };
        remote.published = vec![stale.clone()];
        std::fs::write(remote.home.links(), "not a folder").unwrap();

        remote.publish();
        assert_eq!(remote.published, [stale]);

        std::fs::remove_file(remote.home.links()).unwrap();
        remote.publish();
        assert!(remote.published.is_empty());
        let store = KeyStore::open(&remote.home.links()).unwrap();
        let written = climon2_core::pairing::load_links_status(&store).unwrap();
        assert_eq!(written, Some(Vec::new()));
    }
}
