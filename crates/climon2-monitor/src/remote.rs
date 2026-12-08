//! The hub monitor's links to the relays it remembers (#502; spec #488,
//! ADR 0011): one thread per remembered relay dials it, holds the link and
//! hands what the relay advertises to the monitor, which applies it on its
//! own thread. A link that ends is dialled again as `redial.rs` decides
//! (#504): after the backoff, every 60 seconds against a refusing relay, or
//! never. Reconnect, and an edit of the relay's address, dial at once. Each
//! dial reads the relay's record afresh, so a changed address is dialled
//! and a relay that was forgotten is not. A relay its user disconnected is
//! not dialled until its user reconnects it, across monitor restarts (U17,
//! ST10): its thread watches the record, closes a live link as "hub monitor
//! disconnected" once it says so, and dials at once when it no longer does
//! (#506). Each relay's link also carries the session
//! streams the client supervisor opens to its sessions (#503,
//! `relayed.rs`). The bytes are the link code's (`climon2-link`); the time
//! is the links' clock, which the monitor's consumer gives.
//!
//! No monitor holds a home's links (#709; spec #705, M7): every monitor of
//! a home dials its own link to each remembered relay with the home's
//! pairing, and none knows of another. One watcher (`watch.rs`) is the
//! monitor's only reader of the store (#788): it publishes each look as a
//! whole snapshot, which the roster and every link thread read, so every
//! monitor applies a change of the store to its own links (M6). The
//! roster alone starts and ends link threads, from the snapshots (#785):
//! a thread's life is one unbroken presence of its relay in them. A link
//! thread reads its relay's record in the snapshot while it dials, is
//! linked or waits: a record that is gone, disconnected or marked as
//! forgotten by the relay ends its link and the dial under way, and a new
//! pairing is dialled at once (#710, #762; M3, M5; `withdrawn.rs`). No
//! link thread ends because of the store.
//!
//! A monitor whose home has no `links/` folder remembers no relay and
//! creates none.
use crate::{Greeting, monitor::Clock, redial::Ending, relayed::Relays};
use climon2_core::{
    config::Backoff,
    layout::HomeLayout,
    pairing::{Pairings, Relay},
};
use climon2_embed::admission::Amount;
use climon2_link::{Advertisement, PublicKey};
use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver},
    },
    time::Instant,
};

mod counted;
mod pairing;
mod roster;
mod watch;
mod withdrawn;

use watch::Snapshots;
pub(crate) use watch::Stored;

/// The clock the relays' links run on.
pub(crate) type LinkClock = Arc<dyn Clock + Send + Sync>;

/// What a relay's link tells the monitor. Only macOS and Linux hold links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    /// A link connection to the relay is established at `at`, in seconds
    /// since the Unix epoch, with the relay naming `release` in its Hello:
    /// it starts with nothing held, so whatever the previous one advertised
    /// is gone.
    Linked {
        relay: PublicKey,
        release: String,
        at: u64,
    },
    /// The relay advertised something on the link.
    Advertised(PublicKey, Advertisement),
    /// The relay's link left its wait for a reconnect or a new pairing,
    /// and dials (#733).
    Dialling(PublicKey),
    /// A link connection to the relay ended, or a dial failed, as
    /// `ending` says: it is dialled again at `next` on the links' clock, or
    /// never.
    Down {
        relay: PublicKey,
        ending: Ending,
        next: Option<Instant>,
    },
}

/// Where the hub monitor's link to one relay stands (#504).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    /// The monitor has started and dials it.
    Dialling,
    /// A link connection to it is established.
    Linked,
    /// Its link is down for `why`, and it is dialled again at `next` on
    /// the links' clock.
    Redialling { why: &'static str, next: Instant },
    /// Its link is down for `why`, and it is never dialled again.
    Over(&'static str),
}

/// Where the hub monitor's link to one relay stands, as last heard, with
/// how a link that is down ended (#511).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Standing {
    Dialling,
    Linked,
    /// Down as `ending` says, and dialled again at `next`, if ever.
    Down {
        ending: Ending,
        next: Option<Instant>,
    },
}

impl Standing {
    fn state(self) -> LinkState {
        match self {
            Self::Dialling => LinkState::Dialling,
            Self::Linked => LinkState::Linked,
            Self::Down { ending, next } => {
                next.map_or(LinkState::Over(ending.why), |next| LinkState::Redialling {
                    why: ending.why,
                    next,
                })
            }
        }
    }
}

/// How the hub monitor links: what its Hello states, and the backoff it
/// redials a relay by.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dialling {
    pub(crate) greeting: Greeting,
    pub(crate) retry: Backoff,
}

/// A remembered relay as the monitor knows it this run: what its record
/// says, and the release its relay last named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Known {
    pub(crate) key: PublicKey,
    /// The name the user knows it by.
    pub(crate) name: String,
    pub(crate) address: String,
    /// When it was paired, and last linked, in seconds since the Unix
    /// epoch.
    pub(crate) paired_at: u64,
    pub(crate) last_linked_at: Option<u64>,
    pub(crate) disconnected: bool,
    pub(crate) forgotten_by_relay: bool,
    /// The release its Hello named on its last link this run, as shown.
    pub(crate) release: Option<String>,
}

impl Known {
    fn of(relay: &Relay) -> Self {
        Self {
            key: named(relay).0,
            name: relay.name.clone(),
            address: relay.address.clone(),
            paired_at: relay.paired_at,
            last_linked_at: relay.last_linked_at,
            disconnected: relay.disconnected,
            forgotten_by_relay: relay.forgotten_by_relay,
            release: None,
        }
    }
}

/// The links to every remembered relay, held until [`Remote::stop`].
pub(crate) struct Remote {
    /// What the link threads report, each report with its thread's number.
    heard: Receiver<(u64, Heard)>,
    /// Every remembered relay, in the order the store keeps them.
    relays: Vec<Known>,
    /// The session streams of each relay that is dialled.
    streams: Relays,
    /// Where each remembered relay's link stands, as last heard.
    states: BTreeMap<PublicKey, Standing>,
    /// The links' clock.
    clock: LinkClock,
    /// Raised to dial a relay at once.
    wakes: BTreeMap<PublicKey, Arc<AtomicBool>>,
    stopping: Arc<AtomicBool>,
    /// Each relay's link thread.
    threads: BTreeMap<PublicKey, Thread>,
    /// The threads of relays no longer remembered, told to end and
    /// sending their Close.
    closing: Vec<std::thread::JoinHandle<()>>,
    /// The number the next link thread is given.
    numbered: u64,
    /// What a link thread started later shares, and the home it reads.
    shared: Shared,
    home: HomeLayout,
    /// What the links hold together, which the client supervisor counts.
    links: Links,
    /// The pairing under way, if one is.
    pairing: Option<Receiver<pairing::Outcome>>,
    /// The watcher's latest good look at the store.
    snapshots: Arc<Snapshots>,
    /// The number of the last look the roster followed.
    looked: u64,
    /// The watcher's thread.
    watcher: Option<std::thread::JoinHandle<()>>,
}

/// One relay's link thread, as the roster keeps it.
struct Thread {
    /// Its number: what it reports carries it.
    number: u64,
    handle: std::thread::JoinHandle<()>,
    /// Raised to tell it to end, which can't be taken back.
    ending: Arc<AtomicBool>,
}

/// How long a dropped [`Remote`] waits for its links to close, so their
/// Close goes out before the monitor's process ends.
const CLOSING: std::time::Duration = std::time::Duration::from_secs(2);

impl Remote {
    /// Starts the watcher of `home`'s store, and holds the link of each
    /// relay its first look finds, dialling each one not disconnected, on
    /// `clock`, each thread logging to `dispatch`, whatever other monitors
    /// of the home do. A store that cannot be read is no error: the
    /// monitor holds no relay until a look reads it. `links` counts every
    /// relay held.
    pub(crate) fn start(
        home: &HomeLayout,
        dialling: Dialling,
        clock: LinkClock,
        dispatch: &tracing::Dispatch,
        links: Links,
    ) -> io::Result<Self> {
        let (report, heard) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let snapshots = Arc::new(Snapshots::default());
        let shared = Shared {
            dialling,
            clock: Arc::clone(&clock),
            dispatch: dispatch.clone(),
            report,
            stopping: Arc::clone(&stopping),
            snapshots: Arc::clone(&snapshots),
        };
        let mut watcher =
            watch::Watcher::new(home.links(), Arc::clone(&snapshots), Arc::clone(&stopping));
        tracing::dispatcher::with_default(dispatch, || watcher.turn());
        let mut remote = Self {
            heard,
            relays: Vec::new(),
            states: BTreeMap::new(),
            clock,
            wakes: BTreeMap::new(),
            streams: Relays::default(),
            stopping,
            threads: BTreeMap::new(),
            closing: Vec::new(),
            numbered: u64::default(),
            shared,
            home: home.clone(),
            links,
            pairing: None,
            snapshots,
            looked: 0,
            watcher: None,
        };
        remote.stored();
        remote.watcher = Some(watcher.spawn(dispatch.clone())?);
        Ok(remote)
    }

    /// Every remembered relay, in the order the store keeps them.
    pub(crate) fn relays(&self) -> &[Known] {
        &self.relays
    }

    /// The session streams of every relay that is dialled, for the client
    /// supervisor to open.
    pub(crate) fn streams(&self) -> Relays {
        self.streams.clone()
    }

    /// What the links heard since the last call, which each relay's link
    /// state follows. Only a relay's current link thread is heard: what a
    /// thread told to end still reports is dropped.
    pub(crate) fn heard(&mut self) -> Vec<Heard> {
        let current = |(number, heard): &(u64, Heard)| {
            let thread = self.threads.get(heard.relay());
            thread.is_some_and(|thread| thread.number == *number)
        };
        let reported: Vec<_> = self.heard.try_iter().collect();
        let heard: Vec<_> = reported
            .into_iter()
            .filter(current)
            .map(|(_, heard)| heard)
            .collect();
        for each in &heard {
            self.follow(each);
        }
        heard
    }

    /// Where `heard` moves its relay's link, and what it tells of it.
    fn follow(&mut self, heard: &Heard) {
        if let Some((relay, state)) = state(heard) {
            self.states.insert(relay, state);
        }
        let Heard::Linked { relay, release, at } = heard else {
            return;
        };
        let known = self
            .known_mut(relay)
            .expect("only a remembered relay is heard");
        known.release = Some(crate::registry::literal(release));
        known.last_linked_at = known.last_linked_at.max(Some(*at));
    }

    /// The remembered relay with key `relay`.
    pub(crate) fn known(&self, relay: &PublicKey) -> Option<&Known> {
        self.relays.iter().find(|known| &known.key == relay)
    }

    fn known_mut(&mut self, relay: &PublicKey) -> Option<&mut Known> {
        self.relays.iter_mut().find(|known| &known.key == relay)
    }

    /// Where the link to `relay` stands, as last heard.
    pub(crate) fn standing(&self, relay: &PublicKey) -> Option<Standing> {
        self.states.get(relay).copied()
    }

    /// Where the link to `relay` stands, while the monitor dials it.
    pub(crate) fn state(&self, relay: &PublicKey) -> Option<LinkState> {
        self.states.get(relay).copied().map(Standing::state)
    }

    /// The status strip (#199, item 3): over a row of `highlighted`, a
    /// relay whose link is down, its name, why and what happens next;
    /// otherwise one state mark per remembered relay. None while the
    /// monitor remembers no relay.
    pub(crate) fn strip(&self, highlighted: Option<&PublicKey>) -> Option<String> {
        if self.relays.is_empty() {
            return None;
        }
        let explained = highlighted.and_then(|relay| self.explained(relay));
        Some(explained.unwrap_or_else(|| self.summary()))
    }

    /// The strip over a row of `relay`, while its link is down or a dial
    /// of it is under way.
    fn explained(&self, relay: &PublicKey) -> Option<String> {
        let (ending, next) = match self.states.get(relay)? {
            Standing::Down { ending, next } => (ending, next),
            Standing::Dialling => return Some(crate::down::dialling(&self.name(relay))),
            Standing::Linked => return None,
        };
        let now = self.clock.now();
        Some(crate::down::explained(
            &self.name(relay),
            *ending,
            *next,
            now,
        ))
    }

    /// The strip's state mark for every remembered relay.
    fn summary(&self) -> String {
        let marked = self
            .relays
            .iter()
            .map(|known| (self.name(&known.key), self.linked(&known.key)));
        let marked: Vec<_> = marked.collect();
        crate::down::summary(marked.iter().map(|(name, linked)| (name.as_str(), *linked)))
    }

    /// The name the user knows `relay` by, shown literally.
    pub(crate) fn name(&self, relay: &PublicKey) -> String {
        let named = self.known(relay);
        crate::registry::literal(named.map_or("", |known| known.name.as_str()))
    }

    /// Whether a link connection to `relay` is established.
    fn linked(&self, relay: &PublicKey) -> bool {
        self.states.get(relay) == Some(&Standing::Linked)
    }

    /// Dials `relay` at once, if it waits to be dialled again or was
    /// disconnected: it is dialling from now until its link thread says how
    /// that went. A relay that forgot this hub monitor is not dialled.
    pub(crate) fn reconnect(&mut self, relay: &PublicKey) {
        if let Some(wake) = self.wakes.get(relay) {
            wake.store(true, Ordering::Relaxed);
        }
        let Some(standing) = self.states.get_mut(relay) else {
            return;
        };
        if waits_to_be_dialled(*standing) {
            *standing = Standing::Dialling;
        }
    }

    /// Every link closes as "hub monitor stopped", and none is dialled
    /// again.
    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        self.snapshots.look_now();
    }
}

impl Drop for Remote {
    /// Every link closes as "hub monitor stopped": each thread is given
    /// [`CLOSING`] on the links' clock to send its Close, and one still
    /// dialling is left.
    fn drop(&mut self) {
        self.stop();
        let deadline = self.clock.now() + CLOSING;
        let left = || deadline.saturating_duration_since(self.clock.now());
        let watching = || {
            self.watcher
                .as_ref()
                .is_some_and(|watcher| !watcher.is_finished())
        };
        let held = self.threads.values().map(|thread| &thread.handle);
        let mut links: Vec<_> = held.chain(&self.closing).collect();
        let mut linking = || {
            links.retain(|link| !link.is_finished());
            !links.is_empty()
        };
        while !left().is_zero() && (watching() || linking()) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// Whether a link standing as `standing` waits to be dialled again, or
/// was disconnected: a Reconnect dials it at once.
fn waits_to_be_dialled(standing: Standing) -> bool {
    match standing {
        Standing::Down { ending, next } => next.is_some() || ending == crate::redial::DISCONNECTED,
        _ => false,
    }
}

/// Where `relay`'s link stands as the monitor starts: dialled, unless the
/// relay forgot this hub monitor or its user disconnected it.
fn first(relay: &Relay) -> Standing {
    if waits(relay) {
        return Standing::Down {
            ending: waited(relay),
            next: None,
        };
    }
    Standing::Dialling
}

impl Heard {
    /// The relay whose link heard this.
    fn relay(&self) -> &PublicKey {
        match self {
            Self::Linked { relay, .. }
            | Self::Advertised(relay, _)
            | Self::Dialling(relay)
            | Self::Down { relay, .. } => relay,
        }
    }
}

/// Where `heard` moves its relay's link, if it moves one.
fn state(heard: &Heard) -> Option<(PublicKey, Standing)> {
    match heard {
        Heard::Linked { relay, .. } => Some((*relay, Standing::Linked)),
        Heard::Advertised(..) => None,
        Heard::Dialling(relay) => Some((*relay, Standing::Dialling)),
        Heard::Down {
            relay,
            ending,
            next,
        } => Some((
            *relay,
            Standing::Down {
                ending: *ending,
                next: *next,
            },
        )),
    }
}

/// What the links to every remembered relay hold together, which the
/// client supervisor counts beside every admitted reservation (resolution
/// #412, item 2): one link's hold for each remembered relay, disconnected
/// ones included (owner decision on #506), as many as are remembered now.
#[derive(Clone, Debug)]
pub(crate) struct Links {
    each: Amount,
    count: Arc<AtomicU64>,
}

impl Links {
    /// What links hold that hold `each` apiece; none are counted yet.
    pub(crate) fn new(each: Amount) -> Self {
        Self {
            each,
            count: Arc::default(),
        }
    }

    /// What one link holds `held` together, as if one were remembered.
    #[cfg(test)]
    pub(crate) fn fixed(held: Amount) -> Self {
        let links = Self::new(held);
        links.count(1);
        links
    }

    /// `relays` relays are remembered now.
    pub(crate) fn count(&self, relays: usize) {
        self.count.store(relays as u64, Ordering::Relaxed);
    }

    /// What the links hold together now.
    pub(crate) fn held(&self) -> Amount {
        let count = self.count.load(Ordering::Relaxed);
        Amount {
            bytes: self.each.bytes.saturating_mul(count),
            descriptors: self.each.descriptors.saturating_mul(count),
        }
    }
}

/// What every relay's link thread shares.
struct Shared {
    dialling: Dialling,
    clock: LinkClock,
    /// Where each link's thread logs.
    dispatch: tracing::Dispatch,
    report: mpsc::Sender<(u64, Heard)>,
    stopping: Arc<AtomicBool>,
    /// The watcher's latest good look at the store.
    snapshots: Arc<Snapshots>,
}

/// What the monitor keeps of one relay's link thread.
struct Held {
    /// Its session streams.
    relayed: Arc<crate::relayed::Relayed>,
    /// Raised to dial at once.
    wake: Arc<AtomicBool>,
    /// Raised to tell it to end.
    ending: Arc<AtomicBool>,
}

/// Whether `relay` waits, never dialled, for its record to change: the
/// relay forgot this hub monitor and waits for a new pairing, or its user
/// disconnected it and waits for a reconnect.
fn waits(relay: &Relay) -> bool {
    relay.forgotten_by_relay || relay.disconnected
}

/// Why a relay whose record waits for it to change, as `relay`'s does, is
/// not dialled: its relay forgot this hub monitor, or its user
/// disconnected it.
fn waited(relay: &Relay) -> Ending {
    if relay.forgotten_by_relay {
        crate::redial::NOT_PAIRED
    } else {
        crate::redial::DISCONNECTED
    }
}

/// Applies `change` to the record in `relays` of the pairing `dialled` was
/// dialled with, if it still holds that pairing: a new pairing since has a
/// keypair of its own, and is left alone.
fn mark(relays: &mut Pairings<Relay>, dialled: &Relay, change: impl FnOnce(&mut Relay)) {
    let same = |record: &&Relay| record.public_key == dialled.public_key;
    let Some(record) = relays.records().iter().find(same) else {
        return;
    };
    let mut record = record.clone();
    change(&mut record);
    relays
        .insert(record)
        .expect("a record replaced where it stands always fits");
}

/// A relay's key and name, as the machine column shows it.
fn named(relay: &Relay) -> (PublicKey, String) {
    let key = PublicKey::from_bytes(*relay.relay_public_key.as_bytes());
    (key, relay.name.clone())
}

mod hold;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};

    /// A Remote holding only `threads`, each told to stop by its flag.
    pub(super) fn holding(
        threads: Vec<thread::JoinHandle<()>>,
        stopping: Arc<AtomicBool>,
    ) -> Remote {
        let (report, heard) = mpsc::channel();
        let clock: LinkClock = Arc::new(crate::monitor::System);
        let snapshots = Arc::new(Snapshots::default());
        let threads = threads.into_iter().zip(0..).map(|(handle, key)| {
            let ending = Arc::default();
            let number = u64::from(key);
            let thread = Thread {
                number,
                handle,
                ending,
            };
            (PublicKey::from_bytes([key; 32]), thread)
        });
        Remote {
            heard,
            relays: Vec::new(),
            streams: Relays::default(),
            states: BTreeMap::new(),
            clock: Arc::clone(&clock),
            wakes: BTreeMap::new(),
            stopping: Arc::clone(&stopping),
            threads: threads.collect(),
            closing: Vec::new(),
            numbered: 100,
            shared: Shared {
                dialling: Dialling {
                    greeting: Greeting::starting(1024),
                    retry: climon2_core::config::Limits::default().retry(),
                },
                clock,
                dispatch: tracing::Dispatch::none(),
                report,
                stopping,
                snapshots: Arc::clone(&snapshots),
            },
            home: HomeLayout::at(&std::env::temp_dir()).unwrap(),
            links: Links::new(Amount::default()),
            pairing: None,
            snapshots,
            looked: 0,
            watcher: None,
        }
    }

    /// The links' clock of a test: it stands still until it is moved.
    pub(super) struct Still(std::sync::Mutex<Instant>);

    impl Still {
        pub(super) fn new() -> Arc<Self> {
            Arc::new(Self(std::sync::Mutex::new(Instant::now())))
        }

        fn advance(&self, by: Duration) {
            *self.0.lock().unwrap() += by;
        }
    }

    impl Clock for Still {
        fn now(&self) -> Instant {
            *self.0.lock().unwrap()
        }

        fn wall(&self) -> std::time::SystemTime {
            std::time::SystemTime::UNIX_EPOCH
        }
    }

    /// A link thread that closes a moment after it sees `stopping`, and
    /// whether it has.
    fn closing(stopping: &Arc<AtomicBool>) -> (thread::JoinHandle<()>, Arc<AtomicBool>) {
        let (seen, closed) = (Arc::clone(stopping), Arc::new(AtomicBool::new(false)));
        let ended = Arc::clone(&closed);
        let thread = thread::spawn(move || {
            while !seen.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(300));
            ended.store(true, Ordering::Relaxed);
        });
        (thread, closed)
    }

    /// AUTH-04 ("hub monitor stopped"): a dropped Remote waits for its
    /// link threads to send their Close and end, but no longer than
    /// [`CLOSING`] on the links' clock, and not at all once they have.
    #[test]
    fn a_dropped_remote_waits_for_its_links_to_close_for_at_most_two_seconds() {
        // While the clock stands still no wait gives up, so a drop that
        // returns found every thread ended.
        let on = |clock: &Arc<Still>, mut remote: Remote| {
            remote.clock = Arc::clone(clock) as LinkClock;
            remote
        };
        let stopping = Arc::new(AtomicBool::new(false));
        let (link, closed) = closing(&stopping);
        drop(on(&Still::new(), holding(vec![link], stopping)));
        assert!(closed.load(Ordering::Relaxed), "a closing link was left");

        // A link that never closes is left once CLOSING has passed: it is
        // let go only after the drop.
        let (let_go, held) = mpsc::channel::<()>();
        let stuck = thread::spawn(move || {
            let _ = held.recv();
        });
        let (clock, dropped) = (Still::new(), Arc::new(AtomicBool::new(false)));
        let (moving, done) = (Arc::clone(&clock), Arc::clone(&dropped));
        let mover = thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                moving.advance(CLOSING);
                thread::sleep(Duration::from_millis(5));
            }
        });
        drop(on(
            &clock,
            holding(vec![stuck], Arc::new(AtomicBool::new(false))),
        ));
        dropped.store(true, Ordering::Relaxed);
        mover.join().unwrap();
        let_go.send(()).unwrap();

        // A link that has ended is not waited for: on a clock that stands
        // still, waiting out CLOSING would never end.
        let ended = thread::spawn(|| {});
        while !ended.is_finished() {
            thread::yield_now();
        }
        drop(on(
            &Still::new(),
            holding(vec![ended], Arc::new(AtomicBool::new(false))),
        ));

        // #785: a thread told to end for a forget is waited for too.
        let stopping = Arc::new(AtomicBool::new(false));
        let (forgotten, closed) = closing(&stopping);
        let mut remote = on(&Still::new(), holding(Vec::new(), stopping));
        remote.closing.push(forgotten);
        drop(remote);
        assert!(closed.load(Ordering::Relaxed), "a forgotten link was left");

        // #513: the store's watcher is waited for as a link thread is.
        let stopping = Arc::new(AtomicBool::new(false));
        let (watcher, closed) = closing(&stopping);
        let mut remote = on(&Still::new(), holding(Vec::new(), stopping));
        remote.watcher = Some(watcher);
        drop(remote);
        assert!(closed.load(Ordering::Relaxed), "a closing watcher was left");
    }

    /// A record of the relay with key byte `relay`, paired with the hub
    /// monitor key byte `own`.
    fn paired(relay: u8, own: u8) -> Relay {
        use climon2_core::pairing::{PrivateKey, PublicKey as Stored};
        Relay {
            name: format!("relay {relay}"),
            address: "127.0.0.1:7222".into(),
            relay_public_key: Stored::new([relay; 32]),
            public_key: Stored::new([own; 32]),
            private_key: PrivateKey::new([own; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected: false,
            forgotten_by_relay: false,
        }
    }

    fn relays(records: &[Relay]) -> Pairings<Relay> {
        let mut relays = Pairings::default();
        for record in records {
            relays.insert(record.clone()).unwrap();
        }
        relays
    }

    fn marks(relays: &Pairings<Relay>) -> Vec<bool> {
        let marked = |record: &Relay| record.forgotten_by_relay;
        relays.records().iter().map(marked).collect()
    }

    /// STO-03 (ST8): "not paired" marks the record of the pairing that was
    /// dialled, and only it, where it stands; nothing else of it changes.
    /// LOSS-08 (#477, item 11): a Reconnect dials a relay waiting to be
    /// dialled again, or disconnected, and nothing else.
    #[test]
    fn a_reconnect_dials_a_waiting_or_disconnected_relay_only() {
        let down = |ending, next| Standing::Down { ending, next };
        let soon = Some(Instant::now());
        assert!(waits_to_be_dialled(down(crate::redial::LOST, soon)));
        assert!(waits_to_be_dialled(down(crate::redial::DISCONNECTED, None)));
        assert!(!waits_to_be_dialled(down(crate::redial::NOT_PAIRED, None)));
        assert!(!waits_to_be_dialled(down(crate::redial::FORGOTTEN, None)));
        assert!(!waits_to_be_dialled(Standing::Linked));
        assert!(!waits_to_be_dialled(Standing::Dialling));
    }

    #[test]
    fn not_paired_marks_only_the_pairing_that_was_dialled() {
        let mut kept = relays(&[paired(1, 11), paired(2, 12)]);
        mark(&mut kept, &paired(2, 12), |record| {
            record.forgotten_by_relay = true
        });
        assert_eq!(marks(&kept), [false, true]);
        let mut expected = paired(2, 12);
        expected.forgotten_by_relay = true;
        let marked = &kept.records()[1];
        assert_eq!(
            (&marked.name, &marked.public_key, marked.paired_at),
            (&expected.name, &expected.public_key, expected.paired_at)
        );
    }

    /// ST8: a pairing made again while the old one was dialled has a
    /// keypair of its own, and its record is left alone.
    #[test]
    fn a_relay_paired_again_since_the_dial_is_left_alone() {
        let mut kept = relays(&[paired(1, 13)]);
        mark(&mut kept, &paired(1, 11), |record| {
            record.forgotten_by_relay = true
        });
        assert_eq!(marks(&kept), [false]);
        let mut forgotten = relays(&[]);
        mark(&mut forgotten, &paired(1, 11), |record| {
            record.forgotten_by_relay = true
        });
        assert!(forgotten.records().is_empty());
    }

    /// A relay waits for its record to change while it is forgotten by
    /// the relay, disconnected, or both, and is dialled otherwise; one
    /// forgotten by the relay starts as never dialled, before its user's
    /// disconnect.
    #[test]
    fn a_forgotten_or_disconnected_relay_waits_and_starts_over() {
        let mut relay = paired(1, 11);
        assert!(!waits(&relay));
        assert_eq!(first(&relay).state(), LinkState::Dialling);
        relay.disconnected = true;
        assert!(waits(&relay));
        assert_eq!(first(&relay).state(), LinkState::Over("disconnected"));
        relay.forgotten_by_relay = true;
        assert!(waits(&relay));
        let not_paired = LinkState::Over("the relay no longer remembers this monitor");
        assert_eq!(first(&relay).state(), not_paired);
        relay.disconnected = false;
        assert!(waits(&relay));
        assert_eq!(first(&relay).state(), not_paired);
    }
}
