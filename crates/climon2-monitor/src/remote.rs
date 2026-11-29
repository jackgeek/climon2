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
//! Only one monitor per home holds its links (#513, ST13-14): the keeper
//! (`keeper.rs`) takes the links lock, starts a thread for each relay the
//! store remembers, and goes on watching the store, so that a relay paired
//! while the monitor runs is dialled, a renamed one is shown by its new
//! name, and a monitor that started second takes the links over once the
//! first lets them go. The monitor holding the links writes their live
//! state for `c2 monitor list` (`holder.rs`). Each relay's link thread is
//! `hold.rs`.
//!
//! A monitor whose home has no `links/` folder remembers no relay and
//! creates none.
use crate::{monitor::Clock, redial::Ending, relayed::Relays};
use climon2_core::{
    config::Backoff,
    layout::HomeLayout,
    pairing::{LinkStatus, Pairings, PublicKey as StoredKey, Relay},
};
use climon2_link::{Advertisement, PublicKey};
use std::{
    collections::BTreeMap,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::Instant,
};

/// The clock the relays' links run on.
pub(crate) type LinkClock = Arc<dyn Clock + Send + Sync>;

/// What a relay's link tells the monitor. Only macOS and Linux hold links.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) enum Heard {
    /// The monitor now holds the link of a relay the store remembers, or
    /// a relay it holds was renamed: the user knows it by `name`. A relay
    /// newly held starts where `first` says.
    Remembered {
        relay: PublicKey,
        name: String,
        first: Option<Standing>,
    },
    /// A link connection to the relay is established: it starts with
    /// nothing held, so whatever the previous one advertised is gone.
    Linked(PublicKey),
    /// The relay advertised something on the link.
    Advertised(PublicKey, Advertisement),
    /// A link connection to the relay ended, or a dial failed, as
    /// `ending` says: it is dialled again at `next` on the links' clock, or
    /// never.
    Down {
        relay: PublicKey,
        ending: Ending,
        next: Option<Instant>,
    },
}

/// What the keeper and the relays' link threads tell the monitor's
/// [`Remote`]: what the monitor hears, and what only the links' own state
/// follows.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) enum Report {
    Heard(Heard),
    /// The release a relay stated in its Hello as its link was established.
    Stated(PublicKey, String),
    /// The relay is dialled at once, as its user asked: a reconnect, a new
    /// pairing or Reconnect. It shows as Dialling until the dial ends
    /// (owner decision, 2026-11-29).
    Dialling(PublicKey),
    /// Who holds the home's links now.
    Holder(Holder),
}

/// Who holds a home's links (ST13).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) enum Holder {
    /// Nobody: the home has no `links/` folder, so nothing is remembered.
    #[default]
    Nobody,
    /// This monitor.
    This,
    /// Another monitor of this home: this one shows local sessions only.
    Another,
}

/// What the status strip says while another monitor holds the links.
pub(crate) const HELD_ELSEWHERE: &str =
    "○ another monitor holds this home's links: local sessions only";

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

    /// The state `list` shows, as the links dialog names it, and why the
    /// link is down, while it is (CM21-22).
    fn shown(self) -> (&'static str, Option<&'static str>) {
        match self {
            Self::Dialling => ("Dialling", None),
            Self::Linked => ("Linked", None),
            Self::Down { ending, .. } if ending == crate::redial::NOT_PAIRED => {
                (crate::down::PAIR_AGAIN, Some(ending.why))
            }
            Self::Down { ending, .. } => (ending.label.text(), Some(ending.why)),
        }
    }
}

/// How the hub monitor links: the ceiling its Hello states, and the
/// backoff it redials a relay by.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) struct Dialling {
    pub(crate) largest_record: u32,
    pub(crate) retry: Backoff,
}

/// The links to every remembered relay, held until [`Remote::stop`].
pub(crate) struct Remote {
    reports: Receiver<Report>,
    /// What the monitor has yet to hear of what the first turn found.
    pending: Vec<Heard>,
    /// Every relay whose link is held: its key and the name the user knows
    /// it by.
    relays: Vec<(PublicKey, String)>,
    /// The session streams of each relay that is held.
    streams: Relays,
    /// Where each held relay's link stands, as last heard.
    states: BTreeMap<PublicKey, Standing>,
    /// The release each relay last stated as its link was established.
    releases: BTreeMap<PublicKey, String>,
    /// Who holds the home's links, as last heard.
    holder: Holder,
    /// The home's `links/` folder, where the live state is written.
    links: PathBuf,
    /// The live state as last written.
    published: Vec<LinkStatus>,
    /// The links' clock.
    clock: LinkClock,
    /// What the monitor holds of every relay's link thread.
    holding: Arc<Mutex<Holding>>,
    stopping: Arc<AtomicBool>,
    /// The keeper's thread.
    keeper: Option<std::thread::JoinHandle<()>>,
}

/// What the monitor holds of the relays' link threads, shared by the
/// monitor's thread and the keeper's.
#[derive(Default)]
pub(crate) struct Holding {
    /// The links lock, while this monitor holds it.
    #[cfg(unix)]
    pub(crate) lock: Option<climon2_platform::home_lock::Held>,
    /// Each relay's link thread and what it shares with the monitor.
    pub(crate) links: BTreeMap<PublicKey, Hold>,
}

/// One relay's link thread and what it shares with the monitor.
pub(crate) struct Hold {
    pub(crate) held: Held,
    pub(crate) thread: std::thread::JoinHandle<()>,
}

/// The holding of `holding`, whatever a panicking thread left.
pub(crate) fn held(holding: &Mutex<Holding>) -> MutexGuard<'_, Holding> {
    holding.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long a dropped [`Remote`] waits for its links to close, so their
/// Close goes out before the monitor's process ends.
const CLOSING: std::time::Duration = std::time::Duration::from_secs(2);

impl Remote {
    /// Starts holding the link of each relay remembered in `home`, dialling
    /// each one not disconnected, on `clock`, each thread logging to
    /// `dispatch`, unless another monitor holds the home's links; then
    /// keeps watching for that to change and for the store to change. A
    /// store that cannot be read at the start is an error.
    pub(crate) fn start(
        home: &HomeLayout,
        dialling: Dialling,
        clock: LinkClock,
        dispatch: &tracing::Dispatch,
    ) -> io::Result<Self> {
        let (report, reports) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let holding = Arc::new(Mutex::new(Holding::default()));
        let streams = Relays::default();
        let shared = Shared {
            dialling,
            clock: Arc::clone(&clock),
            dispatch: dispatch.clone(),
            report,
            stopping: Arc::clone(&stopping),
        };
        let keeper = keep(home, shared, &holding, &streams)?;
        let mut remote = Self {
            reports,
            pending: Vec::new(),
            relays: Vec::new(),
            streams,
            states: BTreeMap::new(),
            releases: BTreeMap::new(),
            holder: Holder::Nobody,
            links: home.links(),
            published: Vec::new(),
            clock,
            holding,
            stopping,
            keeper,
        };
        remote.pending = remote.heard();
        Ok(remote)
    }

    /// Every relay whose link is held, by key, with its name.
    pub(crate) fn relays(&self) -> &[(PublicKey, String)] {
        &self.relays
    }

    /// The session streams of every relay that is held, for the client
    /// supervisor to open: the set grows as the monitor holds more links.
    pub(crate) fn streams(&self) -> Relays {
        self.streams.clone()
    }

    /// What the links heard since the last call, which each relay's link
    /// state follows; the live state is written for `list` when it changed.
    pub(crate) fn heard(&mut self) -> Vec<Heard> {
        let reports: Vec<_> = self.reports.try_iter().collect();
        let mut heard = std::mem::take(&mut self.pending);
        heard.extend(reports.into_iter().filter_map(|report| self.apply(report)));
        self.publish();
        heard
    }

    /// Follows `report`, and gives what the monitor is to hear of it.
    fn apply(&mut self, report: Report) -> Option<Heard> {
        match report {
            Report::Heard(heard) => {
                self.follow(&heard);
                Some(heard)
            }
            Report::Stated(relay, release) => {
                self.releases.insert(relay, release);
                None
            }
            Report::Dialling(relay) => {
                self.states.insert(relay, Standing::Dialling);
                None
            }
            Report::Holder(holder) => {
                self.holder = holder;
                None
            }
        }
    }

    /// The relays and their link states follow `heard`.
    fn follow(&mut self, heard: &Heard) {
        if let Heard::Remembered { relay, name, first } = heard {
            self.remembered(*relay, name, *first);
        }
        if let Some((relay, state)) = state(heard) {
            self.states.insert(relay, state);
        }
    }

    /// `relay` is held, known as `name`, and starts at `first` if it is
    /// newly held.
    fn remembered(&mut self, relay: PublicKey, name: &str, first: Option<Standing>) {
        match self.relays.iter_mut().find(|(key, _)| *key == relay) {
            Some((_, known)) => name.clone_into(known),
            None => self.relays.push((relay, name.to_owned())),
        }
        if let Some(first) = first {
            self.states.insert(relay, first);
        }
    }

    /// Writes each held relay's live state to the status file while this
    /// monitor holds the links, when it changed since the last write.
    fn publish(&mut self) {
        if self.holder != Holder::This {
            return;
        }
        let statuses = self.statuses();
        if statuses == self.published {
            return;
        }
        match publish(&self.links, &statuses) {
            Ok(()) => self.published = statuses,
            Err(error) => tracing::warn!(%error, "links status not written"),
        }
    }

    /// Each held relay's live state, in the order the monitor came to hold
    /// them.
    fn statuses(&self) -> Vec<LinkStatus> {
        let status = |(relay, _): &(PublicKey, String)| {
            let standing = self.states.get(relay).copied()?;
            let (state, why) = standing.shown();
            Some(LinkStatus {
                relay_public_key: StoredKey::new(*relay.as_bytes()),
                state: state.to_owned(),
                release: self.releases.get(relay).cloned(),
                why: why.map(str::to_owned),
            })
        };
        self.relays.iter().filter_map(status).collect()
    }

    /// Whether another monitor of this home holds its links, so that this
    /// one holds none (ST13, D14).
    pub(crate) fn held_elsewhere(&self) -> bool {
        self.holder == Holder::Another
    }

    /// Where the link to `relay` stands, while the monitor dials it.
    pub(crate) fn state(&self, relay: &PublicKey) -> Option<LinkState> {
        self.states.get(relay).copied().map(Standing::state)
    }

    /// The status strip (#199, item 3): over a row of `highlighted`, a
    /// relay whose link is down, its name, why and what happens next;
    /// otherwise one state mark per remembered relay. While another
    /// monitor holds the links, that it does (ST13). None while the
    /// monitor holds no relay's link.
    pub(crate) fn strip(&self, highlighted: Option<&PublicKey>) -> Option<String> {
        if self.held_elsewhere() {
            return Some(HELD_ELSEWHERE.to_owned());
        }
        if self.relays.is_empty() {
            return None;
        }
        let explained = highlighted.and_then(|relay| self.explained(relay));
        Some(explained.unwrap_or_else(|| self.summary()))
    }

    /// The strip over a row of `relay`, while its link is down.
    fn explained(&self, relay: &PublicKey) -> Option<String> {
        let Standing::Down { ending, next } = self.states.get(relay)? else {
            return None;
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
            .map(|(key, _)| (self.name(key), self.linked(key)));
        let marked: Vec<_> = marked.collect();
        crate::down::summary(marked.iter().map(|(name, linked)| (name.as_str(), *linked)))
    }

    /// The name the user knows `relay` by, shown literally.
    pub(crate) fn name(&self, relay: &PublicKey) -> String {
        let named = self.relays.iter().find(|(key, _)| key == relay);
        crate::registry::literal(named.map_or("", |(_, name)| name.as_str()))
    }

    /// Whether a link connection to `relay` is established.
    fn linked(&self, relay: &PublicKey) -> bool {
        self.states.get(relay) == Some(&Standing::Linked)
    }

    /// Dials `relay` at once, if it waits to be dialled again.
    pub(crate) fn reconnect(&self, relay: &PublicKey) {
        if let Some(hold) = held(&self.holding).links.get(relay) {
            hold.held.wake.store(true, Ordering::Relaxed);
        }
    }

    /// Every link closes as "hub monitor stopped", and none is dialled
    /// again.
    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
    }

    /// Whether the keeper and every link thread have ended.
    fn closed(&self) -> bool {
        let keeper = self
            .keeper
            .as_ref()
            .is_none_or(std::thread::JoinHandle::is_finished);
        keeper
            && held(&self.holding)
                .links
                .values()
                .all(|hold| hold.thread.is_finished())
    }
}

impl Drop for Remote {
    /// Every link closes as "hub monitor stopped": each thread is given
    /// [`CLOSING`] to send its Close, and one still dialling is left.
    fn drop(&mut self) {
        self.stop();
        let deadline = Instant::now() + CLOSING;
        let left = || deadline.saturating_duration_since(Instant::now());
        while !left().is_zero() && !self.closed() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// Writes `statuses` as the live link states in the `links/` folder at
/// `links`.
#[cfg(unix)]
fn publish(links: &std::path::Path, statuses: &[LinkStatus]) -> io::Result<()> {
    crate::holder::publish(links, statuses)
}

/// No monitor holds links on Windows, so none writes their state.
#[cfg(not(unix))]
fn publish(_: &std::path::Path, _: &[LinkStatus]) -> io::Result<()> {
    Ok(())
}

/// Starts the keeper in `home`: its first turn now, so that a store that
/// cannot be read fails the start, then its thread.
#[cfg(unix)]
fn keep(
    home: &HomeLayout,
    shared: Shared,
    holding: &Arc<Mutex<Holding>>,
    streams: &Relays,
) -> io::Result<Option<std::thread::JoinHandle<()>>> {
    let mut keeper = crate::keeper::Keeper::new(home.links(), shared, holding, streams);
    keeper.turn()?;
    keeper.spawn().map(Some)
}

/// Monitor links are for macOS and Linux only (spec #488, Out of scope).
#[cfg(not(unix))]
fn keep(
    _: &HomeLayout,
    _: Shared,
    _: &Arc<Mutex<Holding>>,
    _: &Relays,
) -> io::Result<Option<std::thread::JoinHandle<()>>> {
    Ok(None)
}

/// Where `relay`'s link stands as the monitor starts to hold it: dialled,
/// unless the relay forgot this hub monitor or its user disconnected it.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) fn first(relay: &Relay) -> Standing {
    if relay.forgotten_by_relay {
        return Standing::Down {
            ending: crate::redial::NOT_PAIRED,
            next: None,
        };
    }
    if relay.disconnected {
        return Standing::Down {
            ending: crate::redial::DISCONNECTED,
            next: None,
        };
    }
    Standing::Dialling
}

/// Where `heard` moves its relay's link, if it moves one.
fn state(heard: &Heard) -> Option<(PublicKey, Standing)> {
    match heard {
        Heard::Linked(relay) => Some((*relay, Standing::Linked)),
        Heard::Remembered { .. } | Heard::Advertised(..) => None,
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

/// What the keeper and every relay's link thread share.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) struct Shared {
    pub(crate) dialling: Dialling,
    pub(crate) clock: LinkClock,
    /// Where each link's thread logs.
    pub(crate) dispatch: tracing::Dispatch,
    pub(crate) report: mpsc::Sender<Report>,
    pub(crate) stopping: Arc<AtomicBool>,
}

/// What the monitor keeps of one relay's link thread.
pub(crate) struct Held {
    /// Its session streams.
    pub(crate) relayed: Arc<crate::relayed::Relayed>,
    /// Raised to dial at once.
    pub(crate) wake: Arc<AtomicBool>,
}

/// Whether `relay` waits, never dialled, for its record to change: the
/// relay forgot this hub monitor and waits for a new pairing, or its user
/// disconnected it and waits for a reconnect.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) fn waits(relay: &Relay) -> bool {
    relay.forgotten_by_relay || relay.disconnected
}

/// Marks the record in `relays` of the pairing `dialled` was dialled with
/// as forgotten by its relay, if it still holds that pairing: a new pairing
/// since has a keypair of its own, and is left alone.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) fn mark_forgotten(relays: &mut Pairings<Relay>, dialled: &Relay) {
    change_pairing(relays, dialled, |record| record.forgotten_by_relay = true);
}

/// Records in `relays` that the pairing `dialled` was dialled with linked
/// at `now`, in seconds since the Unix epoch, if it still holds that
/// pairing (STO-07).
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) fn mark_linked(relays: &mut Pairings<Relay>, dialled: &Relay, now: u64) {
    change_pairing(relays, dialled, |record| record.last_linked_at = Some(now));
}

/// Applies `change` where it stands to the record in `relays` of the
/// pairing `dialled` was dialled with, if it still holds that pairing.
#[cfg_attr(not(unix), allow(dead_code))]
fn change_pairing(relays: &mut Pairings<Relay>, dialled: &Relay, change: impl FnOnce(&mut Relay)) {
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
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) fn named(relay: &Relay) -> (PublicKey, String) {
    let key = PublicKey::from_bytes(*relay.relay_public_key.as_bytes());
    (key, relay.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};

    /// A Remote with `keeper` as its keeper's thread and `links` as its
    /// relays' link threads, each told to stop by `stopping`.
    fn holding(
        keeper: Option<thread::JoinHandle<()>>,
        links: Vec<thread::JoinHandle<()>>,
        stopping: Arc<AtomicBool>,
    ) -> Remote {
        let (_, reports) = mpsc::channel();
        let mut holding = Holding::default();
        for (byte, thread) in (1..).zip(links) {
            let held = Held {
                relayed: Arc::new(crate::relayed::Relayed::new().unwrap()),
                wake: Arc::default(),
            };
            let key = PublicKey::from_bytes([byte; 32]);
            holding.links.insert(key, Hold { held, thread });
        }
        Remote {
            reports,
            pending: Vec::new(),
            relays: Vec::new(),
            streams: Relays::default(),
            states: BTreeMap::new(),
            releases: BTreeMap::new(),
            holder: Holder::Nobody,
            links: PathBuf::new(),
            published: Vec::new(),
            clock: Arc::new(crate::monitor::System),
            holding: Arc::new(Mutex::new(holding)),
            stopping,
            keeper,
        }
    }

    /// A thread that ends `after` once `stopping` is raised.
    fn closing(stopping: &Arc<AtomicBool>, after: Duration) -> thread::JoinHandle<()> {
        let seen = Arc::clone(stopping);
        thread::spawn(move || {
            while !seen.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(after);
        })
    }

    /// AUTH-04 ("hub monitor stopped"): a dropped Remote waits for its
    /// keeper and its link threads to send their Close and end, but no
    /// longer than [`CLOSING`], and not at all once they have.
    #[test]
    fn a_dropped_remote_waits_for_its_links_to_close_for_at_most_two_seconds() {
        let wait = |remote: Remote| {
            let dropped = Instant::now();
            drop(remote);
            dropped.elapsed()
        };
        let stopping = Arc::new(AtomicBool::new(false));
        let links = vec![closing(&stopping, Duration::from_millis(300))];
        let waited = wait(holding(None, links, stopping));
        assert!(waited >= Duration::from_millis(300), "{waited:?}");
        assert!(waited < Duration::from_secs(1), "{waited:?}");

        let stopping = Arc::new(AtomicBool::new(false));
        let keeper = Some(closing(&stopping, Duration::from_millis(300)));
        let links = vec![closing(&stopping, Duration::ZERO)];
        let waited = wait(holding(keeper, links, stopping));
        assert!(waited >= Duration::from_millis(300), "{waited:?}");
        assert!(waited < Duration::from_secs(1), "{waited:?}");

        let stuck = thread::spawn(|| thread::sleep(Duration::from_secs(5)));
        let waited = wait(holding(None, vec![stuck], Arc::default()));
        assert!(waited >= CLOSING, "{waited:?}");
        assert!(waited < CLOSING + Duration::from_secs(1), "{waited:?}");

        let done = thread::spawn(|| {});
        let keeper = Some(thread::spawn(|| {}));
        thread::sleep(Duration::from_millis(50));
        let waited = wait(holding(keeper, vec![done], Arc::default()));
        assert!(waited < Duration::from_millis(100), "{waited:?}");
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
    #[test]
    fn not_paired_marks_only_the_pairing_that_was_dialled() {
        let mut kept = relays(&[paired(1, 11), paired(2, 12)]);
        mark_forgotten(&mut kept, &paired(2, 12));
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
        mark_forgotten(&mut kept, &paired(1, 11));
        assert_eq!(marks(&kept), [false]);
        let mut forgotten = relays(&[]);
        mark_forgotten(&mut forgotten, &paired(1, 11));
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
