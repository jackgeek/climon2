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
//! monitor's only reader of the store (#788), but for one read at exit
//! (#1113): it publishes each look as a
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
use crate::{
    Greeting,
    installed::Finder,
    monitor::Clock,
    redial::Ending,
    relayed::Relays,
    transport_line,
    transports::{Asking, Standings, Transports},
};
use climon2_core::{
    config::Backoff,
    layout::HomeLayout,
    monitor_status::Through,
    pairing::{Pairings, Relay},
    plugin::PluginName,
};
use climon2_embed::admission::Amount;
use climon2_link::{Advertisement, PublicKey};
use std::{
    borrow::Cow,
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
mod derived;
mod notice;
mod pairing;
mod prompts;
mod published;
mod roster;
mod shown;
mod watch;
mod withdrawn;

pub(crate) use derived::{derived, marked};
pub(crate) use shown::Report;
use watch::Snapshots;
pub(crate) use watch::Stored;

/// The clock the relays' links run on.
pub(crate) type LinkClock = Arc<dyn Clock + Send + Sync>;

/// What a relay's link tells the monitor. Only macOS and Linux hold links.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    /// A link connection to the relay is established, with the relay
    /// naming `release` in its Hello: it starts with nothing held, so
    /// whatever the previous one advertised is gone. When the home last
    /// linked is shown only as the store holds it (#786, item 3).
    /// `reached` says how, for a relay whose record names a transport
    /// plugin.
    Linked {
        relay: PublicKey,
        release: String,
        reached: Option<Reached>,
    },
    /// The relay advertised something on the link.
    Advertised(PublicKey, Advertisement),
    /// The relay's link reports that it dials, having left its wait for
    /// a reconnect or a new pairing or been asked for a dial at once
    /// (#733); or that it does not dial, its record disconnected or
    /// marked as forgotten by the relay (#789).
    Reported(PublicKey, Report),
    /// A link connection to the relay ended, or a dial failed, as
    /// `ending` says: it is dialled again at `next` on the links' clock, or
    /// never.
    Down {
        relay: PublicKey,
        ending: Ending,
        next: Option<Instant>,
    },
}

/// How a link to a relay whose record names a transport plugin was made:
/// held in memory while the link is up, and never stored (#2404).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reached {
    /// The plugin that was asked.
    pub(crate) plugin: PluginName,
    pub(crate) through: Through,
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

/// Where the hub monitor's link to one relay stands, as shown, with how a
/// link that is down ended (#511): the display function of `shown.rs`
/// gives it.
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
    /// The transport plugin its record names.
    pub(crate) transport: Option<PluginName>,
    /// How the link its thread last reported was made, until it ends.
    pub(crate) reached: Option<Reached>,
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
            transport: relay.transport.clone(),
            reached: None,
        }
    }

    /// What the link its thread holds goes through, if the plugin its
    /// record names now is the one that was asked: a link outlives an edit
    /// of its relay's transport.
    pub(crate) fn linked_through(&self) -> Option<&Through> {
        let reached = self.reached.as_ref()?;
        (self.transport.as_ref() == Some(&reached.plugin)).then_some(&reached.through)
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
    /// What each remembered relay's link thread last reported: the only
    /// writer of its live link state (#789).
    reports: BTreeMap<PublicKey, Report>,
    /// How each remembered relay's rows last showed it.
    rows: BTreeMap<PublicKey, Standing>,
    /// The links' clock.
    clock: LinkClock,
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
    pairing: Option<pairing::Underway>,
    /// Whether its consumer shows what a transport plugin asks (#2406).
    prompts: bool,
    /// The transport plugins a user can choose from (#2405).
    pub(crate) finder: Finder,
    /// The watcher's latest good look at the store.
    snapshots: Arc<Snapshots>,
    /// The number of the last look the roster followed.
    looked: u64,
    /// The watcher's thread.
    watcher: Option<std::thread::JoinHandle<()>>,
    /// Why looks at the store fail, and since when on the links' clock,
    /// while they do.
    failing: Option<(notice::Failure, Instant)>,
    /// This monitor's status file (#792).
    published: published::Published,
    /// The thread its transport plugins belong to (#2399).
    plugins: std::thread::JoinHandle<()>,
    /// How those plugins stand.
    standings: Standings,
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

/// How long it waits for its transport plugins to have ended (#2401): the
/// time the contract gives a plugin to stop, after which their thread
/// kills it, and as long again as a link has for that thread to see it.
const PLUGINS_ENDING: std::time::Duration =
    climon2_plugin_host::STOP_WITHIN.saturating_add(CLOSING);

impl Remote {
    /// Starts the watcher of `home`'s store, its looks on the second of
    /// `clocks`, and holds the link of each relay its first look finds,
    /// dialling each one not disconnected, on the first, each thread
    /// logging to `dispatch`, whatever other monitors of the home do. A store that cannot be read is no error: the
    /// monitor holds no relay until a look reads it. `links` counts every
    /// relay held, and a relay whose record names a transport plugin is
    /// dialled where that plugin of `transports` says.
    pub(crate) fn start(
        home: &HomeLayout,
        dialling: Dialling,
        clocks: (LinkClock, LinkClock),
        dispatch: &tracing::Dispatch,
        (links, transports): (Links, Transports),
    ) -> io::Result<Self> {
        let (clock, looks) = clocks;
        let finder = Finder::new(transports.places().clone());
        let prompts = transports.prompts();
        let plugins = transports.start(Arc::clone(&clock), dispatch.clone())?;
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
            transports: plugins.asking,
        };
        let (folder, stops) = (home.links(), Arc::clone(&stopping));
        let mut watcher = watch::Watcher::new(folder, Arc::clone(&snapshots), stops, looks);
        tracing::dispatcher::with_default(dispatch, || watcher.turn());
        let mut remote = Self {
            heard,
            relays: Vec::new(),
            reports: BTreeMap::new(),
            rows: BTreeMap::new(),
            clock,
            streams: Relays::default(),
            stopping,
            threads: BTreeMap::new(),
            closing: Vec::new(),
            numbered: u64::default(),
            shared,
            home: home.clone(),
            links,
            pairing: None,
            prompts,
            finder,
            snapshots,
            looked: 0,
            watcher: None,
            failing: None,
            published: published::Published::default(),
            plugins: plugins.thread,
            standings: plugins.standings,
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
        let Some(report) = report(heard) else {
            return;
        };
        let relay = heard.relay();
        self.reports.insert(*relay, report);
        let known = self
            .known_mut(relay)
            .expect("only a remembered relay is heard");
        // Whatever is reported next ends the link, and what it went through.
        known.reached = None;
        if let Heard::Linked {
            release, reached, ..
        } = heard
        {
            known.release = Some(crate::registry::literal(release));
            known.reached.clone_from(reached);
        }
    }

    /// The remembered relay with key `relay`.
    pub(crate) fn known(&self, relay: &PublicKey) -> Option<&Known> {
        self.relays.iter().find(|known| &known.key == relay)
    }

    fn known_mut(&mut self, relay: &PublicKey) -> Option<&mut Known> {
        self.relays.iter_mut().find(|known| &known.key == relay)
    }

    /// Where the link to `relay` stands, as shown: its record as last
    /// read and its link thread's last report (#789). None for a relay
    /// not remembered.
    pub(crate) fn standing(&self, relay: &PublicKey) -> Option<Standing> {
        let known = self.known(relay)?;
        Some(shown::shown(known, self.reports.get(relay).copied()))
    }

    /// Where the link to `relay` stands, while the monitor dials it.
    pub(crate) fn state(&self, relay: &PublicKey) -> Option<LinkState> {
        self.standing(relay).map(Standing::state)
    }

    /// The status strip (#199, item 3): over a row of `highlighted`, a
    /// relay whose link is down, its name, why and what happens next;
    /// otherwise one state mark per remembered relay. None while the
    /// monitor remembers no relay.
    /// While the store cannot be read, the strip gives the notice
    /// instead (#789).
    pub(crate) fn strip(&self, highlighted: Option<&PublicKey>) -> Option<String> {
        if let Some(notice) = self.notice() {
            return Some(notice);
        }
        if self.relays.is_empty() {
            return None;
        }
        let explained = highlighted.and_then(|relay| self.explained(relay));
        Some(explained.unwrap_or_else(|| self.summary()))
    }

    /// The strip over a row of `relay`, while its link is down or a dial
    /// of it is under way.
    fn explained(&self, relay: &PublicKey) -> Option<String> {
        let (ending, next) = match self.standing(relay)? {
            Standing::Down { ending, next } => (ending, next),
            Standing::Dialling => return Some(crate::down::dialling(&self.name(relay))),
            Standing::Linked => return None,
        };
        let (why, now) = (self.why(relay, ending), self.clock.now());
        let ended = (ending, &*why);
        Some(crate::down::explained(&self.name(relay), ended, next, now))
    }

    /// Why the link to `relay` is down after `ending`, as its rows and the
    /// strip say it.
    pub(crate) fn why(&self, relay: &PublicKey, ending: Ending) -> Cow<'static, str> {
        let known = self.known(relay);
        let stands = self.standings.latest();
        known.map_or(Cow::Borrowed(ending.why), |known| {
            transport_line::known_down(known, ending, &stands)
        })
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
        self.standing(relay) == Some(Standing::Linked)
    }

    /// Every link closes as "hub monitor stopped", and none is dialled
    /// again. The transport plugins run on, as a link's Close may go by a
    /// path that a plugin holds up: they stop once the links have ended,
    /// as this is dropped.
    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        self.snapshots.look_now();
    }
}

impl Drop for Remote {
    /// Every link closes as "hub monitor stopped": each thread is given
    /// [`CLOSING`] on the links' clock to send its Close, and one still
    /// dialling is left. Only then is every transport plugin told to stop,
    /// so none takes down a path a Close still has to go by. One that does
    /// not stop is killed: their thread has [`PLUGINS_ENDING`] from then,
    /// so no plugin outlives its monitor.
    fn drop(&mut self) {
        let closed = self.clock.now() + CLOSING;
        self.stop();
        let held = self.threads.values().map(|thread| &thread.handle);
        let mut links: Vec<_> = held.chain(&self.closing).chain(&self.watcher).collect();
        self.wait(closed, || {
            links.retain(|link| !link.is_finished());
            links.is_empty()
        });
        let ended = self.clock.now() + PLUGINS_ENDING;
        self.shared.transports.stop();
        self.wait(ended, || self.plugins.is_finished());
    }
}

impl Remote {
    /// Waits until `ended`, but no longer than until `deadline` on the
    /// links' clock.
    fn wait(&self, deadline: Instant, mut ended: impl FnMut() -> bool) {
        while self.clock.now() < deadline && !ended() {
            crate::System.pause(std::time::Duration::from_millis(10));
        }
    }
}

impl Heard {
    /// The relay whose link heard this.
    fn relay(&self) -> &PublicKey {
        match self {
            Self::Linked { relay, .. }
            | Self::Advertised(relay, _)
            | Self::Reported(relay, _)
            | Self::Down { relay, .. } => relay,
        }
    }
}

/// What `heard` reports of its relay's link, if it reports anything.
fn report(heard: &Heard) -> Option<Report> {
    match heard {
        Heard::Linked { .. } => Some(Report::Linked),
        Heard::Advertised(..) => None,
        Heard::Reported(_, report) => Some(*report),
        Heard::Down { ending, next, .. } => Some(Report::Down {
            ending: *ending,
            next: *next,
        }),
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
    /// The monitor's transport plugins, as a link thread asks them.
    transports: Asking,
}

/// What the monitor keeps of one relay's link thread.
struct Held {
    /// Its session streams.
    relayed: Arc<crate::relayed::Relayed>,
    /// Raised to tell it to end.
    ending: Arc<AtomicBool>,
}

/// Whether `relay` waits, never dialled, for its record to change: the
/// relay forgot this hub monitor and waits for a new pairing, or its user
/// disconnected it and waits for a reconnect.
fn waits(relay: &Relay) -> bool {
    relay.forgotten_by_relay || relay.disconnected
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
pub(crate) use hold::{dialled, for_a_plugin};

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::plugin::PluginName;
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
            reports: BTreeMap::new(),
            rows: BTreeMap::new(),
            clock: Arc::clone(&clock),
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
                transports: Asking::nowhere(),
            },
            finder: Finder::new(climon2_plugin_host::Places::new(
                &std::env::temp_dir(),
                &HomeLayout::at(&std::env::temp_dir()).unwrap(),
            )),
            home: HomeLayout::at(&std::env::temp_dir()).unwrap(),
            links: Links::new(Amount::default()),
            pairing: None,
            prompts: false,
            snapshots,
            looked: 0,
            watcher: None,
            failing: None,
            published: published::Published::default(),
            plugins: std::thread::spawn(|| ()),
            standings: Standings::default(),
        }
    }

    /// The links' clock of a test: it stands still until it is moved, and
    /// counts how often it has been read.
    pub(super) struct Still {
        /// Where it stands, and how many readings it has given.
        at: std::sync::Mutex<(Instant, u64)>,
        read: std::sync::Condvar,
    }

    impl Still {
        pub(super) fn new() -> Arc<Self> {
            Arc::new(Self {
                at: std::sync::Mutex::new((climon2_platform::clock::epoch(), 0)),
                read: std::sync::Condvar::new(),
            })
        }

        pub(super) fn advance(&self, by: Duration) {
            self.at.lock().unwrap().0 += by;
        }

        /// Waits until the clock has given `readings` readings in all.
        fn read_times(&self, readings: u64) {
            let at = self.at.lock().unwrap();
            let _read = self.read.wait_while(at, |(_, given)| *given < readings);
        }
    }

    impl Clock for Still {
        fn now(&self) -> Instant {
            let mut at = self.at.lock().unwrap();
            at.1 += 1;
            self.read.notify_all();
            at.0
        }

        fn wall(&self) -> std::time::SystemTime {
            std::time::SystemTime::UNIX_EPOCH
        }
    }

    /// A link thread on `clock`, a fresh one, that closes only once a drop
    /// has looked at it and waited (#1773), and whether it had been told to
    /// stop by then. A drop reads the clock once for its deadline, once
    /// before it first looks at its links, and again only after it found
    /// one running: the third reading is that evidence. No real time
    /// passes in it, so a drop that does not wait for it finds it running.
    fn closing(
        stopping: &Arc<AtomicBool>,
        clock: &Arc<Still>,
    ) -> (thread::JoinHandle<()>, Arc<AtomicBool>) {
        let (seen, closed) = (Arc::clone(stopping), Arc::new(AtomicBool::new(false)));
        let (ended, looked) = (Arc::clone(&closed), Arc::clone(clock));
        let thread = thread::spawn(move || {
            looked.read_times(3);
            ended.store(seen.load(Ordering::Relaxed), Ordering::Relaxed);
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
        let (stopping, clock) = (Arc::new(AtomicBool::new(false)), Still::new());
        let (link, closed) = closing(&stopping, &clock);
        drop(on(&clock, holding(vec![link], stopping)));
        assert!(closed.load(Ordering::Relaxed), "a closing link was left");

        // A link that never closes is left once CLOSING has passed: it is
        // let go only after the drop.
        let (let_go, held) = mpsc::channel::<()>();
        let stuck = thread::spawn(move || {
            let _ = held.recv();
        });
        // The clock moves CLOSING on only once the drop has read it for its
        // deadline and again as it found the link running, so the drop
        // gives up on CLOSING passing, not on the clock as it stood.
        let clock = Still::new();
        let moving = Arc::clone(&clock);
        let mover = thread::spawn(move || {
            moving.read_times(2);
            moving.advance(CLOSING);
        });
        drop(on(
            &clock,
            holding(vec![stuck], Arc::new(AtomicBool::new(false))),
        ));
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
        let (stopping, clock) = (Arc::new(AtomicBool::new(false)), Still::new());
        let (forgotten, closed) = closing(&stopping, &clock);
        let mut remote = on(&clock, holding(Vec::new(), stopping));
        remote.closing.push(forgotten);
        drop(remote);
        assert!(closed.load(Ordering::Relaxed), "a forgotten link was left");

        // #513: the store's watcher is waited for as a link thread is.
        let (stopping, clock) = (Arc::new(AtomicBool::new(false)), Still::new());
        let (watcher, closed) = closing(&stopping, &clock);
        let mut remote = on(&clock, holding(Vec::new(), stopping));
        remote.watcher = Some(watcher);
        drop(remote);
        assert!(closed.load(Ordering::Relaxed), "a closing watcher was left");
    }

    /// #2401: a dropped Remote tells its transport plugins to stop only
    /// once its links have ended, as a link's Close may go by a path that a
    /// plugin holds up. Both requests go to one queue, which gives their
    /// order.
    #[test]
    fn a_dropped_remote_stops_its_plugins_only_once_its_links_have_ended() {
        let (asking, told) = Asking::answering(|_| None);
        let (stopping, clock) = (Arc::new(AtomicBool::new(false)), Still::new());
        let (links, looked) = (asking.clone(), Arc::clone(&clock));
        let link = thread::spawn(move || {
            looked.read_times(3);
            links.release(&PluginName::parse("foo").unwrap(), 1);
        });
        let mut remote = holding(vec![link], stopping);
        remote.clock = clock;
        remote.shared.transports = asking;
        drop(remote);
        assert_eq!(Vec::from_iter(told), ["release foo 1", "stop"]);
    }

    /// #2401: plugins have the whole of [`PLUGINS_ENDING`] on the links'
    /// clock from when they are told to stop, though a link that never
    /// closed took all of [`CLOSING`] before that. The drop reads the clock
    /// for each deadline before it tells anyone to stop.
    #[test]
    fn a_dropped_remote_gives_its_plugins_their_time_after_a_link_that_never_closes() {
        let (let_go, held) = mpsc::channel::<()>();
        let stuck = thread::spawn(move || {
            let _ = held.recv();
        });
        let (asking, told) = Asking::answering(|_| None);
        let (clock, ended) = (Still::new(), Arc::new(AtomicBool::new(false)));
        let (moving, seen) = (Arc::clone(&clock), Arc::clone(&ended));
        let plugins = thread::spawn(move || {
            moving.read_times(2);
            moving.advance(CLOSING);
            assert_eq!(told.recv(), Ok("stop".to_owned()));
            moving.advance(PLUGINS_ENDING - Duration::from_millis(1));
            // Two readings more: the drop looked, and still waits.
            let readings = moving.at.lock().unwrap().1;
            moving.read_times(readings + 2);
            seen.store(true, Ordering::Relaxed);
        });
        let mut remote = holding(vec![stuck], Arc::new(AtomicBool::new(false)));
        remote.clock = clock;
        remote.shared.transports = asking;
        remote.plugins = plugins;
        drop(remote);
        assert!(ended.load(Ordering::Relaxed), "the plugins were left");
        let_go.send(()).unwrap();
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
            reconnects: 0,
            transport: None,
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
    /// the relay, disconnected, or both, and is dialled otherwise.
    #[test]
    fn a_forgotten_or_disconnected_relay_waits() {
        let mut relay = paired(1, 11);
        assert!(!waits(&relay));
        relay.disconnected = true;
        assert!(waits(&relay));
        relay.forgotten_by_relay = true;
        assert!(waits(&relay));
        relay.disconnected = false;
        assert!(waits(&relay));
    }
}
