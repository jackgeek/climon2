//! The monitor's one reader of its home's pairing store (#788; spec #705,
//! as amended on 2026-12-08; resolutions #775, items 3 to 5, #778, items 3
//! to 5, and #785). No monitor holds the links, so every monitor of a home
//! holds every remembered relay's link itself and follows the store. The
//! watcher looks at the store every [`LOOK`], and at once after this
//! monitor writes it, and publishes each good look as a whole
//! [`Snapshot`] in a latest-value cell, [`Snapshots`]: the latest replaces
//! the one before. The roster (`roster.rs`) and every link thread read the
//! snapshot, and nothing else in a running monitor reads the store but
//! its exit, once, for relays forgotten elsewhere since the last look
//! ([`Remote::unremembered`]; #1113).
//!
//! A look that fails, the store unreadable or damaged alike, publishes
//! nothing, so the last good snapshot stays: no link ends because of the
//! store. The log has one warning when looks start failing and one line
//! when they recover. A store or `links/` folder that vanishes once the
//! watcher has seen relays is acted on only when the next look confirms
//! it; a whole, valid file that lacks a relay is acted on at once.

use super::{Known, LinkClock, Remote, named, notice::Failure};
use crate::monitor::Clock;
use climon2_core::pairing::{self, KeyFiles, Relay};
use climon2_link::PublicKey;
use climon2_platform::key_storage::KeyStore;
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// How long the watcher rests between two looks at the store, on its
/// clock: every monitor follows a change within one second (M8), so a
/// rest and a look together must stay well inside it. A link thread
/// acts on each look's news at once, with no wait of its own.
pub(super) const LOOK: Duration = Duration::from_millis(250);

/// How often a wait on a clock reads it again, and a waiting link thread
/// asks whether it is to stop: short beside [`LOOK`].
pub(super) const TICK: Duration = Duration::from_millis(10);

/// One good look at the store: its number among the looks published, and
/// the relays the store remembered then, in the order it keeps them.
#[derive(Debug, Default)]
pub(super) struct Snapshot {
    pub(super) look: u64,
    pub(super) relays: Vec<Relay>,
}

impl Snapshot {
    /// The record of the relay with key `relay`, if the look found one.
    pub(super) fn record(&self, relay: &PublicKey) -> Option<&Relay> {
        let held = |record: &&Relay| record.relay_public_key.as_bytes() == relay.as_bytes();
        self.relays.iter().find(held)
    }
}

/// The latest good look at the store, which the roster and every link
/// thread read; and the way to ask the watcher for a look at once.
#[derive(Default)]
pub(crate) struct Snapshots {
    latest: Mutex<Arc<Snapshot>>,
    /// Why the last look failed, while looks fail.
    failure: Mutex<Option<Failure>>,
    asked: Mutex<bool>,
    asking: Condvar,
    /// Told of every look published.
    publishing: Condvar,
}

impl Snapshots {
    /// The latest good look.
    pub(super) fn latest(&self) -> Arc<Snapshot> {
        Arc::clone(&self.latest.lock().expect("no holder panics"))
    }

    /// Asks the watcher to look at once: this monitor wrote the store, or
    /// it stops.
    pub(super) fn look_now(&self) {
        *self.asked.lock().expect("no holder panics") = true;
        self.asking.notify_all();
    }

    /// `relays` is what the store remembers now: it replaces the latest
    /// look.
    pub(super) fn publish(&self, relays: Vec<Relay>) {
        let mut latest = self.latest.lock().expect("no holder panics");
        let look = latest.look + 1;
        *latest = Arc::new(Snapshot { look, relays });
        self.publishing.notify_all();
    }

    /// Waits until a look later than look number `seen` is published, or
    /// `done` holds, which is asked after every [`TICK`].
    pub(super) fn after(&self, seen: u64, done: impl Fn() -> bool) {
        while self.latest().look == seen && !done() {
            let latest = self.latest.lock().expect("no holder panics");
            let _ = self.publishing.wait_timeout(latest, TICK);
        }
    }

    /// Why the last look failed, while looks fail (#789).
    pub(super) fn failure(&self) -> Option<Failure> {
        self.failure.lock().expect("no holder panics").clone()
    }

    /// The last look failed as `failure` says, or succeeded.
    fn failed(&self, failure: Option<Failure>) {
        *self.failure.lock().expect("no holder panics") = failure;
    }

    /// Waits until `clock` reads `until`, or until a look is asked for.
    fn rest(&self, clock: &dyn Clock, until: Instant) {
        let mut asked = self.asked.lock().expect("no holder panics");
        while !*asked && clock.now() < until {
            asked = self
                .asking
                .wait_timeout(asked, TICK)
                .expect("no holder panics")
                .0;
        }
        *asked = false;
    }
}

/// What one read of the store found.
#[derive(Debug)]
pub(super) enum Read {
    /// Its relays: the file is whole and valid.
    Relays(Vec<Relay>),
    /// No `links/` folder, or no relays file in it.
    Missing,
    /// The read failed: the store is unreadable or damaged.
    Failed(io::Error),
}

impl Read {
    /// Why the read failed, if it did (#789).
    fn failure(&self) -> Option<Failure> {
        let Self::Failed(error) = self else {
            return None;
        };
        Some(Failure::of(error))
    }
}

/// Reads the relays file in the `links` folder.
pub(super) fn read(links: &Path) -> Read {
    if !links.exists() {
        return Read::Missing;
    }
    match loaded(links) {
        Ok(Some(relays)) => Read::Relays(relays),
        Ok(None) => Read::Missing,
        Err(error) => Read::Failed(error),
    }
}

/// The relays the relays file in the `links` folder holds; none when the
/// file is not there.
fn loaded(links: &Path) -> io::Result<Option<Vec<Relay>>> {
    let Some(contents) = KeyStore::open(links)?.load(pairing::RELAYS_FILE)? else {
        return Ok(None);
    };
    let relays = pairing::load_relays(&Loaded(contents))?;
    Ok(Some(relays.records().to_vec()))
}

/// The relays file, as one read of it found it.
struct Loaded(Vec<u8>);

impl KeyFiles for Loaded {
    fn load(&self, _: &str) -> io::Result<Option<Vec<u8>>> {
        Ok(Some(self.0.clone()))
    }

    fn store(&self, _: &str, _: &[u8]) -> io::Result<()> {
        unreachable!("the watcher only reads")
    }
}

/// What the log says of the looks.
#[derive(Debug)]
pub(super) enum Said {
    /// Looks started failing, the first with this error.
    Failing(io::Error),
    /// A look succeeded after some failed.
    Recovered,
}

/// What one look comes to: the relays to publish, if any, and what the
/// log says.
#[derive(Debug)]
pub(super) struct Look {
    pub(super) relays: Option<Vec<Relay>>,
    pub(super) said: Option<Said>,
}

/// What the watcher remembers between its looks.
#[derive(Debug, Default)]
pub(super) struct Looks {
    /// The last snapshot published holds relays.
    holds: bool,
    /// The last look found the store missing, and published nothing.
    missing: bool,
    /// The last look failed.
    failing: bool,
}

impl Looks {
    /// What a look that found `read` comes to.
    pub(super) fn look(&mut self, read: Read) -> Look {
        let relays = match read {
            Read::Failed(error) => return self.failed(error),
            Read::Missing => self.vanished(),
            Read::Relays(relays) => Some(relays),
        };
        self.missing = relays.is_none();
        if let Some(relays) = &relays {
            self.holds = !relays.is_empty();
        }
        let said = std::mem::take(&mut self.failing).then_some(Said::Recovered);
        Look { relays, said }
    }

    /// A look failed with `error`: nothing is published, and only the
    /// first of a run of failures is said. It confirms no vanish: only
    /// two looks in a row that find the store missing do.
    fn failed(&mut self, error: io::Error) -> Look {
        self.missing = false;
        let first = !std::mem::replace(&mut self.failing, true);
        let said = first.then_some(Said::Failing(error));
        Look { relays: None, said }
    }

    /// The store is missing: no relays, unless it held some at the last
    /// look published and this look is the first to find it missing.
    fn vanished(&self) -> Option<Vec<Relay>> {
        (!self.holds || self.missing).then(Vec::new)
    }
}

/// The watcher: the folder it reads, what it remembers of its looks,
/// where it publishes them, and the clock it rests on.
pub(super) struct Watcher {
    links: PathBuf,
    looks: Looks,
    snapshots: Arc<Snapshots>,
    stopping: Arc<AtomicBool>,
    clock: LinkClock,
}

impl Watcher {
    /// A watcher of `links` that publishes to `snapshots` until
    /// `stopping`, resting on `clock`.
    pub(super) fn new(
        links: PathBuf,
        snapshots: Arc<Snapshots>,
        stopping: Arc<AtomicBool>,
        clock: LinkClock,
    ) -> Self {
        let looks = Looks::default();
        Self {
            links,
            looks,
            snapshots,
            stopping,
            clock,
        }
    }

    /// Looks after every [`LOOK`], or at once when asked, on a thread of
    /// its own until the monitor stops, logging to `dispatch`.
    pub(super) fn spawn(
        mut self,
        dispatch: tracing::Dispatch,
    ) -> io::Result<thread::JoinHandle<()>> {
        let run = move || {
            while !self.stopping.load(Ordering::Relaxed) {
                self.snapshots.rest(&*self.clock, self.clock.now() + LOOK);
                self.turn();
            }
        };
        thread::Builder::new()
            .name("links watcher".into())
            .spawn(move || tracing::dispatcher::with_default(&dispatch, run))
    }

    /// One look: a good one is published, and the log says when looks
    /// start failing and when they recover.
    pub(super) fn turn(&mut self) {
        let read = read(&self.links);
        self.snapshots.failed(read.failure());
        let look = self.looks.look(read);
        match look.said {
            Some(Said::Failing(error)) => tracing::warn!(%error, "relay store unreadable"),
            Some(Said::Recovered) => tracing::info!("relay store read again"),
            None => {}
        }
        if let Some(relays) = look.relays {
            self.snapshots.publish(relays);
        }
    }
}

/// What a change of the store means for the monitor's rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stored {
    /// A relay newly remembered: it is named, and dialled at once.
    Added(PublicKey),
    /// A remembered relay's name changed.
    Renamed(PublicKey),
    /// A relay is no longer remembered: its rows go.
    Forgotten(PublicKey),
}

impl Remote {
    /// What the store changed since the last call, as the roster now
    /// knows it from the latest snapshot, and what that means for the
    /// rows.
    pub(crate) fn stored(&mut self) -> Vec<Stored> {
        self.noticed();
        let latest = self.snapshots.latest();
        if latest.look == self.looked {
            return Vec::new();
        }
        self.looked = latest.look;
        self.reconcile(&latest.relays)
    }

    /// The roster comes to know the store's `relays` as they are: a relay
    /// newly in them gets a link thread, and one no longer in them is
    /// forgotten, its thread told to end.
    fn reconcile(&mut self, relays: &[Relay]) -> Vec<Stored> {
        let mut stored: Vec<_> = relays
            .iter()
            .flat_map(|relay| self.restore(relay))
            .collect();
        for key in self.unknown(relays) {
            self.forgotten(&key);
            stored.push(Stored::Forgotten(key));
        }
        stored
    }

    /// Every relay the roster knows that `relays` lacks.
    fn unknown(&self, relays: &[Relay]) -> Vec<PublicKey> {
        let kept = |key: &PublicKey| relays.iter().any(|relay| named(relay).0 == *key);
        let known = self.relays.iter().map(|known| known.key);
        known.filter(|key| !kept(key)).collect()
    }

    /// Every relay the roster knows that the store, read once now, no
    /// longer remembers: one forgotten elsewhere, by `c2 monitor forget`
    /// or another monitor of the home, that no look has told the roster
    /// of yet. The exit reads it so (#1113). A store that is missing or
    /// cannot be read forgets none, as at a look.
    pub(crate) fn unremembered(&self) -> Vec<PublicKey> {
        let Read::Relays(relays) = read(&self.home.links()) else {
            return Vec::new();
        };
        self.unknown(&relays)
    }

    /// The roster comes to know `record` as it is: a relay newly
    /// remembered is held, and one renamed is named anew. Its link thread
    /// reads the record itself, and dials when it no longer waits
    /// (#789).
    fn restore(&mut self, record: &Relay) -> Option<Stored> {
        let key = named(record).0;
        let Some(before) = self.known(&key).cloned() else {
            return Some(self.added(record));
        };
        self.know(record);
        let now = Known::of(record);
        (before.name != now.name).then_some(Stored::Renamed(key))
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
}

#[cfg(test)]
mod tests {
    use super::super::Standing;
    use super::*;
    use climon2_core::{layout::HomeLayout, pairing::PublicKey as StoredKey};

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
            reconnects: 0,
            transport: None,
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

    /// Each record's name and keypair byte, as a snapshot holds it.
    fn names(relays: &[Relay]) -> Vec<(String, u8)> {
        let named = |relay: &Relay| (relay.name.clone(), relay.public_key.as_bytes()[0]);
        relays.iter().map(named).collect()
    }

    /// The system's clock, for a watcher whose rests are not at issue.
    fn real() -> LinkClock {
        Arc::new(crate::monitor::System)
    }

    /// A watcher of `home` and the snapshots it publishes.
    fn watching(home: &HomeLayout) -> (Watcher, Arc<Snapshots>) {
        let snapshots = Arc::new(Snapshots::default());
        let watcher = Watcher::new(home.links(), Arc::clone(&snapshots), Arc::default(), real());
        (watcher, snapshots)
    }

    /// STO-05 (M6, M8): one look publishes the store as it stands, every
    /// change stored before it included, whoever stored it, as a whole
    /// snapshot that replaces the one before. A rest and a look are well
    /// inside the second every monitor follows the store within.
    #[test]
    fn sto_05_one_look_publishes_the_whole_store_as_it_stands() {
        assert!(LOOK * 2 <= Duration::from_secs(1), "{LOOK:?}");
        let folder = tempfile::tempdir().unwrap();
        let home = HomeLayout::at(folder.path()).unwrap();
        let (mut watcher, snapshots) = watching(&home);
        watcher.turn();
        assert_eq!(snapshots.latest().look, 1, "a home that never paired");
        assert!(snapshots.latest().relays.is_empty());
        assert!(!home.links().exists(), "the watcher made the folder");

        let mut other = record("other", 6);
        other.relay_public_key = StoredKey::new([9; 32]);
        remember(&home, &[record("denizen", 4), other]);
        watcher.turn();
        let latest = snapshots.latest();
        assert_eq!(latest.look, 2);
        let both = [("denizen".to_owned(), 4), ("other".to_owned(), 6)];
        assert_eq!(names(&latest.relays), both);
        let key = PublicKey::from_bytes([3; 32]);
        assert_eq!(snapshots.latest().record(&key).unwrap().name, "denizen");

        remember(&home, &[record("yak", 5)]);
        watcher.turn();
        assert_eq!(names(&snapshots.latest().relays), [("yak".to_owned(), 5)]);
        assert_eq!(snapshots.latest().look, 3);
        assert!(
            snapshots
                .latest()
                .record(&PublicKey::from_bytes([9; 32]))
                .is_none()
        );
    }

    /// STO-08 (#778, items 3 and 5): a failed look, damaged or unreadable,
    /// publishes nothing, so the last good snapshot stays; the log says
    /// so once however many looks fail, and once more when one succeeds.
    #[test]
    fn sto_08_a_failed_look_keeps_the_last_snapshot_and_is_said_once() {
        let mut looks = Looks::default();
        let good = looks.look(Read::Relays(vec![record("denizen", 4)]));
        assert_eq!(names(&good.relays.unwrap()), [("denizen".to_owned(), 4)]);
        assert!(good.said.is_none());
        let failed = || Read::Failed(io::Error::other("refused"));
        let first = looks.look(failed());
        assert!(first.relays.is_none());
        let Some(Said::Failing(error)) = first.said else {
            panic!("{first:?}");
        };
        assert_eq!(error.to_string(), "refused");
        for _ in 0..3 {
            let again = looks.look(failed());
            assert!(again.relays.is_none() && again.said.is_none(), "{again:?}");
        }
        let back = looks.look(Read::Relays(vec![record("yak", 4)]));
        assert_eq!(names(&back.relays.unwrap()), [("yak".to_owned(), 4)]);
        assert!(matches!(back.said, Some(Said::Recovered)));
        let after = looks.look(Read::Relays(Vec::new()));
        assert!(after.said.is_none());
        assert_eq!(after.relays.unwrap().len(), 0, "a valid file is acted on");
        assert!(looks.look(failed()).said.is_some(), "a new run of failures");
        let missing = looks.look(Read::Missing).said;
        assert!(matches!(missing, Some(Said::Recovered)), "{missing:?}");
    }

    /// STO-08 (#778, item 4): a store that vanishes once the watcher has
    /// seen relays is acted on only when the next look confirms it; back
    /// at the next look, it ends nothing. One that never held relays is
    /// no store at once.
    #[test]
    fn sto_08_a_vanished_store_is_acted_on_only_at_the_second_look() {
        let mut looks = Looks::default();
        assert_eq!(looks.look(Read::Missing).relays.unwrap().len(), 0);
        assert_eq!(looks.look(Read::Missing).relays.unwrap().len(), 0);
        let held = || Read::Relays(vec![record("denizen", 4)]);
        assert!(looks.look(held()).relays.is_some());
        assert!(looks.look(Read::Missing).relays.is_none(), "one look");
        assert!(looks.look(held()).relays.is_some());
        assert!(looks.look(Read::Missing).relays.is_none(), "one look");
        let confirmed = looks.look(Read::Missing).relays;
        assert_eq!(confirmed.unwrap().len(), 0, "two looks");
        assert_eq!(looks.look(Read::Missing).relays.unwrap().len(), 0);
    }

    /// STO-08 (#778, item 4): a look that fails between two that find
    /// the store missing confirms nothing: the vanish is acted on only
    /// when the look after the failure finds it missing again.
    #[test]
    fn sto_08_a_failed_look_does_not_confirm_a_vanished_store() {
        let mut looks = Looks::default();
        let held = Read::Relays(vec![record("denizen", 4)]);
        assert!(looks.look(held).relays.is_some());
        assert!(looks.look(Read::Missing).relays.is_none(), "one look");
        let failed = looks.look(Read::Failed(io::Error::other("refused")));
        assert!(failed.relays.is_none());
        assert!(
            looks.look(Read::Missing).relays.is_none(),
            "a failure between"
        );
        let confirmed = looks.look(Read::Missing).relays;
        assert_eq!(confirmed.unwrap().len(), 0, "two looks in a row");
    }

    /// A read tells a missing folder and a missing file from a valid
    /// file, empty or not, and from a damaged one.
    #[test]
    fn a_read_tells_a_missing_store_from_a_whole_one_and_a_damaged_one() {
        let folder = tempfile::tempdir().unwrap();
        let home = HomeLayout::at(folder.path()).unwrap();
        assert!(matches!(read(&home.links()), Read::Missing));
        KeyStore::open(&home.links()).unwrap();
        assert!(matches!(read(&home.links()), Read::Missing));
        remember(&home, &[]);
        let empty = read(&home.links());
        assert!(
            matches!(&empty, Read::Relays(relays) if relays.is_empty()),
            "{empty:?}"
        );
        remember(&home, &[record("denizen", 4)]);
        let one = read(&home.links());
        assert!(
            matches!(&one, Read::Relays(relays) if relays.len() == 1),
            "{one:?}"
        );
        std::fs::write(home.links().join(pairing::RELAYS_FILE), "{").unwrap();
        let Read::Failed(error) = read(&home.links()) else {
            panic!("a damaged file was read");
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    /// #790: the watcher's rest is measured on its clock alone. On a
    /// clock that stands still it ends only once the clock has moved on by
    /// the whole rest, not a moment before: so a test that moves the clock
    /// holds the bound of one second.
    #[test]
    fn the_watchers_rest_ends_when_its_clock_has_moved_on_by_the_rest() {
        let snapshots = Arc::new(Snapshots::default());
        let clock = super::super::tests::Still::new();
        let until = clock.now() + LOOK;
        let (resting, on) = (Arc::clone(&snapshots), Arc::clone(&clock));
        let rest = thread::spawn(move || resting.rest(&*on, until));
        clock.advance(LOOK - Duration::from_millis(1));
        assert!(!rest.is_finished(), "rested before its clock moved on");
        clock.advance(Duration::from_millis(1));
        crate::give_up::wait_for("the end of the rest", || rest.is_finished().then_some(()));
        rest.join().unwrap();
    }

    /// The watcher publishes a good look, keeps the last one through a
    /// failed look, and rests until a look is asked for.
    #[test]
    fn a_look_asked_for_ends_the_watchers_rest() {
        let folder = tempfile::tempdir().unwrap();
        let home = HomeLayout::at(folder.path()).unwrap();
        let (mut watcher, snapshots) = watching(&home);
        remember(&home, &[record("denizen", 4)]);
        watcher.turn();
        std::fs::write(home.links().join(pairing::RELAYS_FILE), "{").unwrap();
        watcher.turn();
        assert_eq!(snapshots.latest().look, 1);
        let denizen = [("denizen".to_owned(), 4)];
        assert_eq!(names(&snapshots.latest().relays), denizen);

        snapshots.look_now();
        // A rest asked to end already ends at once, however long it is.
        let clock = super::super::tests::Still::new();
        let hour = clock.now() + Duration::from_secs(3600);
        snapshots.rest(&*clock, hour);
        assert!(!*snapshots.asked.lock().unwrap(), "the ask was used up");
        let waiting = Arc::clone(&snapshots);
        let rest = thread::spawn(move || waiting.rest(&*clock, hour));
        while !rest.is_finished() {
            snapshots.look_now();
            thread::yield_now();
        }
        rest.join().unwrap();
    }

    /// The watcher's thread looks until the monitor stops, and a look
    /// asked for comes at once.
    #[test]
    fn the_watchers_thread_looks_when_asked_until_the_monitor_stops() {
        let folder = tempfile::tempdir().unwrap();
        let home = HomeLayout::at(folder.path()).unwrap();
        let snapshots = Arc::new(Snapshots::default());
        let stopping = Arc::new(AtomicBool::new(false));
        let watcher = Watcher::new(
            home.links(),
            Arc::clone(&snapshots),
            Arc::clone(&stopping),
            real(),
        );
        let thread = watcher.spawn(tracing::Dispatch::none()).unwrap();
        remember(&home, &[record("denizen", 4)]);
        while snapshots.latest().relays.is_empty() {
            snapshots.look_now();
            thread::yield_now();
        }
        stopping.store(true, Ordering::Relaxed);
        snapshots.look_now();
        thread.join().unwrap();
    }

    /// A clock that stands still until the test moves it, counting its
    /// readings.
    struct Counted {
        still: Arc<super::super::tests::Still>,
        readings: std::sync::atomic::AtomicU64,
    }

    impl Clock for Counted {
        fn now(&self) -> Instant {
            self.readings.fetch_add(1, Ordering::SeqCst);
            self.still.now()
        }

        fn wall(&self) -> std::time::SystemTime {
            self.still.wall()
        }
    }

    /// #790: the watcher's thread rests a whole [`LOOK`] on its clock
    /// after each look. While its clock stands still it reads the clock
    /// again and again and looks no more; once the clock moves on by the
    /// rest, it looks again.
    #[test]
    fn the_watchers_thread_rests_a_look_on_its_clock_between_looks() {
        let folder = tempfile::tempdir().unwrap();
        let home = HomeLayout::at(folder.path()).unwrap();
        let snapshots = Arc::new(Snapshots::default());
        let stopping = Arc::new(AtomicBool::new(false));
        let still = super::super::tests::Still::new();
        let clock = Arc::new(Counted {
            still: Arc::clone(&still),
            readings: Default::default(),
        });
        let watcher = Watcher::new(
            home.links(),
            Arc::clone(&snapshots),
            Arc::clone(&stopping),
            Arc::clone(&clock) as LinkClock,
        );
        let thread = watcher.spawn(tracing::Dispatch::none()).unwrap();
        snapshots.look_now();
        let looked = || Some(snapshots.latest().look).filter(|&look| look > 0);
        let seen = crate::give_up::wait_for("the look asked for", looked);
        // Every look comes between two readings: three more readings
        // hold one more look, unless the watcher rests.
        let read = clock.readings.load(Ordering::SeqCst);
        let rested = || (clock.readings.load(Ordering::SeqCst) >= read + 3).then_some(());
        crate::give_up::wait_for("three more readings", rested);
        assert_eq!(snapshots.latest().look, seen, "looked before its rest");
        still.advance(LOOK);
        let again = || (snapshots.latest().look > seen).then_some(());
        crate::give_up::wait_for("the look after the rest", again);
        stopping.store(true, Ordering::Relaxed);
        snapshots.look_now();
        thread.join().unwrap();
    }

    /// The roster follows only a new snapshot.
    fn published(remote: &mut Remote, relays: &[Relay]) -> Vec<Stored> {
        remote.snapshots.publish(relays.to_vec());
        remote.stored()
    }

    /// CMD-03: a relay reconnected and renamed in the store between two
    /// looks is named anew and shown as dialled, its link thread not
    /// having said otherwise yet: one change does not hide the other.
    #[test]
    fn a_relay_reconnected_and_renamed_at_one_look_is_dialled_and_renamed() {
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        let disconnected = Relay {
            disconnected: true,
            ..record("denizen", 4)
        };
        let key = named(&disconnected).0;
        remote.know(&disconnected);
        let over = super::super::LinkState::Over("disconnected");
        assert_eq!(remote.state(&key), Some(over));
        let reconnected = Relay {
            name: "yak".to_owned(),
            disconnected: false,
            ..disconnected
        };
        assert_eq!(
            published(&mut remote, &[reconnected]),
            [Stored::Renamed(key)]
        );
        assert_eq!(remote.standing(&key), Some(Standing::Dialling));
        assert_eq!(remote.name(&key), "yak");
        assert!(remote.stored().is_empty(), "the same snapshot twice");
    }

    /// STO-05 (M6; seen on 2026-12-02): this monitor's dialog disconnects
    /// a relay and another monitor's reconnects it before the watcher
    /// looks again. The roster knows only what a look found, so it never
    /// knows the relay as disconnected, and offers Disconnect throughout.
    #[test]
    fn sto_05_a_change_made_here_and_undone_elsewhere_between_looks_is_followed() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = HomeLayout::at(folder.path()).unwrap();
        let paired = record("denizen", 4);
        let key = named(&paired).0;
        remember(&remote.home, std::slice::from_ref(&paired));
        remote.know(&paired);
        let mut watcher = Watcher::new(
            remote.home.links(),
            Arc::clone(&remote.snapshots),
            Arc::default(),
            real(),
        );
        let offers = |remote: &Remote| remote.listed()[0].offers;

        remote.disconnect(&key, true).unwrap();
        assert!(offers(&remote).disconnect, "known only from a look");
        assert!(*remote.snapshots.asked.lock().unwrap(), "a look asked for");
        crate::links::disconnect(&remote.home, &key, false).unwrap();
        watcher.turn();
        assert!(remote.stored().is_empty());
        assert!(offers(&remote).disconnect && !offers(&remote).reconnect);
    }

    /// Each change this monitor writes asks for a look at once; the
    /// roster changes nothing until that look arrives (#775, item 4).
    #[test]
    fn what_this_monitor_writes_asks_for_a_look_and_waits_for_it() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = HomeLayout::at(folder.path()).unwrap();
        let paired = listening("denizen", 4);
        let key = named(&paired).0;
        remember(&remote.home, std::slice::from_ref(&paired));
        let snapshots = Arc::clone(&remote.snapshots);
        let asked = || std::mem::take(&mut *snapshots.asked.lock().unwrap());

        let links = remote.home.links();
        let mut watcher = Watcher::new(links, Arc::clone(&snapshots), Arc::default(), real());
        watcher.turn();
        assert_eq!(remote.stored(), [Stored::Added(key)]);
        assert!(!asked(), "what the watcher brought");
        remote
            .edit(&key, &crate::links::Edits::typed(Some("yak"), None))
            .unwrap();
        assert!(asked(), "an edit");
        assert_eq!(remote.name(&key), "denizen", "before the look");
        watcher.turn();
        assert_eq!(remote.stored(), [Stored::Renamed(key)]);
        remote.disconnect(&key, true).unwrap();
        assert!(asked(), "a disconnect");
        remote.look();
        assert!(asked(), "a pairing's outcome");
        remote.forget(&key).unwrap();
        assert!(asked(), "a forget");
        assert!(remote.known(&key).is_some(), "before the look");
        watcher.turn();
        assert_eq!(remote.stored(), [Stored::Forgotten(key)]);
        remote.stop();
    }

    /// STO-05, STO-06 (M6, M7; #785, item 1): a relay another process
    /// paired gets a link thread from the snapshot it appears in; one
    /// another process forgot is let go, its thread told to end and kept
    /// until it has.
    #[test]
    fn sto_05_a_relay_paired_elsewhere_is_held_and_one_forgotten_is_let_go() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = HomeLayout::at(folder.path()).unwrap();
        let paired = listening("denizen", 4);
        let key = named(&paired).0;
        remember(&remote.home, std::slice::from_ref(&paired));

        assert_eq!(published(&mut remote, &[paired]), [Stored::Added(key)]);
        assert_eq!(remote.name(&key), "denizen");
        assert_eq!(remote.standing(&key), Some(Standing::Dialling));
        assert!(remote.threads.contains_key(&key), "no link thread");

        assert_eq!(published(&mut remote, &[]), [Stored::Forgotten(key)]);
        assert!(remote.relays.is_empty());
        assert_eq!(remote.standing(&key), None);
        assert!(!remote.threads.contains_key(&key));
        assert_eq!(remote.closing.len(), 1, "the ending thread is kept");
        remote.stop();
    }

    /// #1113: the exit reads the store once for relays forgotten
    /// elsewhere that no look has told the roster of: only a whole, valid
    /// store that lacks a known relay forgets it, and a missing or
    /// unreadable one forgets none, as at a look.
    #[test]
    fn the_exit_finds_a_relay_forgotten_since_the_last_look() {
        let folder = tempfile::tempdir().unwrap();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.home = HomeLayout::at(folder.path()).unwrap();
        let (kept, mut gone) = (listening("denizen", 4), listening("yak", 5));
        gone.relay_public_key = StoredKey::new([9; 32]);
        let both = [kept.clone(), gone.clone()];
        published(&mut remote, &both);
        assert!(remote.unremembered().is_empty(), "no store yet");

        remember(&remote.home, &both);
        assert!(remote.unremembered().is_empty(), "both remembered");
        remember(&remote.home, std::slice::from_ref(&kept));
        assert_eq!(remote.unremembered(), [named(&gone).0]);
        assert_eq!(remote.known(&named(&gone).0).unwrap().name, "yak");

        std::fs::write(remote.home.links().join(pairing::RELAYS_FILE), "{").unwrap();
        assert!(remote.unremembered().is_empty(), "a damaged store");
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

        assert_eq!(published(&mut remote, &[paired]), [Stored::Renamed(key)]);
        assert_eq!(remote.name(&key), "denizen");
        assert!(!remote.threads.contains_key(&key));
    }
}
