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
//! A monitor whose home has no `links/` folder remembers no relay and
//! creates none.
use crate::{monitor::Clock, redial::Ending, relayed::Relays};
use climon2_core::{
    config::Backoff,
    layout::HomeLayout,
    pairing::{Pairings, Relay},
};
use climon2_link::{Advertisement, PublicKey};
use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc,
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
enum Standing {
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
    heard: Receiver<Heard>,
    /// Every remembered relay's key and the name the user knows it by.
    relays: Vec<(PublicKey, String)>,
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
    threads: Vec<std::thread::JoinHandle<()>>,
}

/// How long a dropped [`Remote`] waits for its links to close, so their
/// Close goes out before the monitor's process ends.
const CLOSING: std::time::Duration = std::time::Duration::from_secs(2);

impl Remote {
    /// Starts holding the link of each relay remembered in `home`, dialling
    /// each one not disconnected, on `clock`, each thread logging to
    /// `dispatch`. A store that cannot be read is an error.
    pub(crate) fn start(
        home: &HomeLayout,
        dialling: Dialling,
        clock: LinkClock,
        dispatch: &tracing::Dispatch,
    ) -> io::Result<Self> {
        let remembered = remembered(home)?;
        let (report, heard) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let relays = remembered.iter().map(named).collect();
        let shared = Shared {
            dialling,
            clock: Arc::clone(&clock),
            dispatch: dispatch.clone(),
            report,
            stopping: Arc::clone(&stopping),
        };
        #[cfg(unix)]
        let (held, threads) = hold::all(home, &remembered, &shared)?;
        #[cfg(not(unix))]
        let (held, threads): (Vec<(PublicKey, Held)>, _) = {
            let _ = shared;
            (Vec::new(), Vec::new())
        };
        let states = remembered
            .iter()
            .map(|relay| (named(relay).0, first(relay)));
        let wakes = held
            .iter()
            .map(|(key, held)| (*key, Arc::clone(&held.wake)));
        let streams = held
            .iter()
            .map(|(key, held)| (*key, Arc::clone(&held.relayed)));
        Ok(Self {
            heard,
            relays,
            states: states.collect(),
            clock,
            wakes: wakes.collect(),
            streams: Relays::new(streams.collect()),
            stopping,
            threads,
        })
    }

    /// Every remembered relay, by key, with its name.
    pub(crate) fn relays(&self) -> &[(PublicKey, String)] {
        &self.relays
    }

    /// The session streams of every relay that is dialled, for the client
    /// supervisor to open.
    pub(crate) fn streams(&self) -> Relays {
        self.streams.clone()
    }

    /// What the links heard since the last call, which each relay's link
    /// state follows.
    pub(crate) fn heard(&mut self) -> Vec<Heard> {
        let heard: Vec<_> = self.heard.try_iter().collect();
        for each in &heard {
            if let Some((relay, state)) = state(each) {
                self.states.insert(relay, state);
            }
        }
        heard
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
        if let Some(wake) = self.wakes.get(relay) {
            wake.store(true, Ordering::Relaxed);
        }
    }

    /// Every link closes as "hub monitor stopped", and none is dialled
    /// again.
    pub(crate) fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
    }
}

impl Drop for Remote {
    /// Every link closes as "hub monitor stopped": each thread is given
    /// [`CLOSING`] to send its Close, and one still dialling is left.
    fn drop(&mut self) {
        self.stop();
        let deadline = Instant::now() + CLOSING;
        let left = || deadline.saturating_duration_since(Instant::now());
        while !left().is_zero() && self.threads.iter().any(|link| !link.is_finished()) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// Where `relay`'s link stands as the monitor starts: dialled, unless the
/// relay forgot this hub monitor or its user disconnected it.
fn first(relay: &Relay) -> Standing {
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
        Heard::Advertised(..) => None,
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

/// What every relay's link thread shares.
#[cfg_attr(not(unix), allow(dead_code))]
struct Shared {
    dialling: Dialling,
    clock: LinkClock,
    /// Where each link's thread logs.
    dispatch: tracing::Dispatch,
    report: mpsc::Sender<Heard>,
    stopping: Arc<AtomicBool>,
}

/// What the monitor keeps of one relay's link thread.
struct Held {
    /// Its session streams.
    relayed: Arc<crate::relayed::Relayed>,
    /// Raised to dial at once.
    wake: Arc<AtomicBool>,
}

/// The relays `home` remembers; none without a `links/` folder.
#[cfg(unix)]
fn remembered(home: &HomeLayout) -> io::Result<Vec<Relay>> {
    if !home.links().exists() {
        return Ok(Vec::new());
    }
    let store = climon2_platform::key_storage::KeyStore::open(&home.links())?;
    let relays = climon2_core::pairing::load_relays(&store)?;
    Ok(relays.records().to_vec())
}

/// Monitor links are for macOS and Linux only (spec #488, Out of scope).
#[cfg(not(unix))]
fn remembered(_: &HomeLayout) -> io::Result<Vec<Relay>> {
    Ok(Vec::new())
}

/// Whether `relay` waits, never dialled, for its record to change: the
/// relay forgot this hub monitor and waits for a new pairing, or its user
/// disconnected it and waits for a reconnect.
#[cfg_attr(not(unix), allow(dead_code))]
fn waits(relay: &Relay) -> bool {
    relay.forgotten_by_relay || relay.disconnected
}

/// Marks the record in `relays` of the pairing `dialled` was dialled with
/// as forgotten by its relay, if it still holds that pairing: a new pairing
/// since has a keypair of its own, and is left alone.
#[cfg_attr(not(unix), allow(dead_code))]
fn mark_forgotten(relays: &mut Pairings<Relay>, dialled: &Relay) {
    let same = |record: &&Relay| record.public_key == dialled.public_key;
    let Some(record) = relays.records().iter().find(same) else {
        return;
    };
    let mut record = record.clone();
    record.forgotten_by_relay = true;
    relays
        .insert(record)
        .expect("a record replaced where it stands always fits");
}

/// A relay's key and name, as the machine column shows it.
fn named(relay: &Relay) -> (PublicKey, String) {
    let key = PublicKey::from_bytes(*relay.relay_public_key.as_bytes());
    (key, relay.name.clone())
}

#[cfg(unix)]
mod hold {
    //! One relay's link, held on a thread of its own.
    use super::{Heard, Held, Shared};
    use crate::{
        redial::{self, Ending, Redial},
        relayed::Relayed,
        supervisor::backoff,
    };
    use climon2_core::{
        layout::HomeLayout,
        pairing::{self, Relay},
    };
    use climon2_link::{
        Carrier, Cause, EndReason, Ended, Hello, HubClose, HubEnd, HubRecord, HubStream, Link,
        Next, Opening, PublicKey, Randomness, RelayRecord, RelayStream, Revisions, StaticKey, Time,
        display_name, drive,
    };
    use climon2_platform::{
        host_name,
        key_storage::KeyStore,
        link_socket::{self, LinkStream},
        randomness,
    };
    use std::{
        cell::Cell,
        io,
        sync::{
            Arc, OnceLock,
            atomic::{AtomicBool, Ordering},
            mpsc::Sender,
        },
        thread,
        time::{Duration, Instant},
    };

    /// How long a dial may take to connect (spec #488, Link lifecycle).
    const CONNECT_WAIT: Duration = Duration::from_secs(10);
    /// The longest one wait lasts, so that a stopping monitor is noticed
    /// and what the client supervisor queued goes out within it.
    const TICK: Duration = Duration::from_millis(10);
    /// How long one wait lasts while a relay waits to be dialled again, is
    /// disconnected, or is linked; after each the store is read, so an
    /// edited address is dialled at once and a disconnect or a reconnect
    /// acts at once.
    const REST: Duration = Duration::from_millis(250);

    /// What the monitor keeps of every relay's link thread, by relay, and
    /// the threads.
    type Holding = (Vec<(PublicKey, Held)>, Vec<thread::JoinHandle<()>>);

    /// Holds the link of each of `remembered`, each on a thread of its
    /// own; what the monitor keeps of each, by relay, and the threads.
    pub(super) fn all(
        home: &HomeLayout,
        remembered: &[Relay],
        shared: &Shared,
    ) -> io::Result<Holding> {
        let (mut held, mut threads) = (Vec::new(), Vec::new());
        for relay in remembered {
            let kept = Held {
                relayed: Arc::new(Relayed::new()?),
                wake: Arc::default(),
            };
            threads.push(start(home, relay, shared, &kept)?);
            held.push((super::named(relay).0, kept));
        }
        Ok((held, threads))
    }

    /// Holds `relay`'s link on a thread of its own, reporting what it
    /// hears until the monitor stops.
    fn start(
        home: &HomeLayout,
        relay: &Relay,
        shared: &Shared,
        kept: &Held,
    ) -> io::Result<thread::JoinHandle<()>> {
        let clock = Arc::clone(&shared.clock);
        let held = Linking {
            store: KeyStore::open(&home.links())?,
            relay: PublicKey::from_bytes(*relay.relay_public_key.as_bytes()),
            largest_record: shared.dialling.largest_record,
            redial: Redial::new(shared.dialling.retry),
            report: shared.report.clone(),
            stopping: Arc::clone(&shared.stopping),
            relayed: Arc::clone(&kept.relayed),
            wake: Arc::clone(&kept.wake),
            refused: Cell::new(None),
            dials: Cell::new(0),
            failed: Cell::new(false),
            base: clock.now(),
            clock,
        };
        let dispatch = shared.dispatch.clone();
        thread::Builder::new()
            .name("relay link".into())
            .spawn(move || tracing::dispatcher::with_default(&dispatch, || held.hold()))
    }

    /// One relay's link and what it needs.
    struct Linking {
        store: KeyStore,
        relay: PublicKey,
        largest_record: u32,
        redial: Redial,
        report: Sender<Heard>,
        stopping: Arc<AtomicBool>,
        /// Its session streams.
        relayed: Arc<Relayed>,
        /// Raised to dial at once.
        wake: Arc<AtomicBool>,
        /// Why the relay last refused a link, as last logged: a refusal is
        /// logged only when its reason changes.
        refused: Cell<Option<&'static str>>,
        /// How many dials there have been since the relay last linked, or
        /// since the monitor started, and whether one of them failed: only
        /// the first that fails is logged at INFO (R14).
        dials: Cell<u32>,
        failed: Cell<bool>,
        /// The links' clock, and the moment its times count from.
        clock: super::LinkClock,
        base: Instant,
    }

    /// A link connection that is established: its number among the
    /// relay's, when it was established, and what it has done (R15).
    #[derive(Clone, Copy)]
    struct Linked {
        connection: u64,
        at: Instant,
        counters: Counters,
    }

    /// What one link did, seen from the hub monitor (R15).
    #[derive(Clone, Copy, Default)]
    struct Counters {
        opened: u64,
        refused_for_resources: u64,
        fell_behind: u64,
        violations: u64,
    }

    impl Counters {
        /// The relay sent `record` on a session stream.
        fn heard(&mut self, record: &RelayStream) {
            match record {
                RelayStream::Refused(refused) if refused.cause == Cause::OutOfResources => {
                    self.refused_for_resources += 1;
                }
                RelayStream::Ended(ended) if ended.reason == EndReason::FellBehind => {
                    self.fell_behind += 1;
                }
                _ => {}
            }
        }

        /// The hub monitor sent `record`.
        fn sent(&mut self, record: &HubRecord) {
            self.opened += u64::from(matches!(record.record, HubStream::Open(_)));
        }

        /// The relay the user calls `relay` broke a rule of each of
        /// `streams`: each is logged and counted (R14).
        fn violated(&mut self, relay: &str, streams: &[u32]) {
            for stream in streams {
                tracing::info!(relay, stream, "relay broke the rules of a session stream");
                self.violations += 1;
            }
        }
    }

    impl Linking {
        /// Dials and holds the link, then dials again when the redial says,
        /// while the relay is still remembered; while its user has it
        /// disconnected, waits for a reconnect, and while the relay has
        /// forgotten this hub monitor, for a new pairing. A relay whose
        /// record leaves the store was forgotten, and is never dialled.
        fn hold(mut self) {
            while !self.stopping() {
                let Some(relay) = self.remembered() else {
                    return;
                };
                if !self.turn(&relay) {
                    return;
                }
            }
        }

        /// The relay's record now, while it is remembered: a relay whose
        /// record has left the store is reported forgotten, and one whose
        /// store cannot be read is let go.
        fn remembered(&self) -> Option<Relay> {
            match record(&self.store, &self.relay) {
                Ok(Some(relay)) => Some(relay),
                Ok(None) => {
                    self.forgotten();
                    None
                }
                Err(_) => None,
            }
        }

        /// The relay's user forgot it: the monitor hears that its link is
        /// over.
        fn forgotten(&self) {
            let ending = redial::FORGOTTEN;
            tracing::info!(why = ending.why, "relay not dialled again");
            let _ = self.report.send(Heard::Down {
                relay: self.relay,
                ending,
                next: None,
            });
        }

        /// One turn of holding `relay`'s link: a relay that waits for its
        /// record to change waits a moment, or the relay is dialled, its
        /// link held, and the next dial waited for. A relay that answers
        /// "not paired" is recorded as having forgotten this hub monitor.
        /// Whether to go on: not once the relay is never to be dialled
        /// again, unless its record waits for a reconnect or a new pairing.
        fn turn(&mut self, relay: &Relay) -> bool {
            if super::waits(relay) {
                // A reconnect or a new pairing is read from the store next
                // turn.
                thread::sleep(REST);
                return true;
            }
            let (ending, up) = self.dial(relay);
            if ending == redial::NOT_PAIRED {
                self.forgotten_by_relay(relay);
            }
            // A Reconnect while a dial or a link was under way asks for
            // nothing: only one while it waits dials at once.
            self.wake.store(false, Ordering::Relaxed);
            let next = self.next(ending, up);
            let _ = self.report.send(Heard::Down {
                relay: self.relay,
                ending,
                next,
            });
            let Some(next) = next else {
                tracing::info!(
                    relay = relay.name,
                    why = ending.why,
                    "relay not dialled again"
                );
                return self.waiting();
            };
            self.rest(next, relay);
            true
        }

        /// Records that the relay forgot the pairing `dialled` was dialled
        /// with, so that no monitor dials it until a new pairing.
        fn forgotten_by_relay(&self, dialled: &Relay) {
            let marked = crate::links::change_relays(&self.store, |relays| {
                super::mark_forgotten(relays, dialled);
                io::Result::Ok(())
            });
            if let Err(error) = marked {
                tracing::error!(%error, relay = dialled.name, "relay's forgetting not recorded");
            }
        }

        /// When to dial again after `ending`, having been linked for `up`.
        fn next(&mut self, ending: Ending, up: Duration) -> Option<Instant> {
            let wait = self.redial.after(ending, up, backoff::random())?;
            Some(self.clock.now() + wait)
        }

        fn stopping(&self) -> bool {
            self.stopping.load(Ordering::Relaxed)
        }

        /// The relay's record as the store holds it now, while it is
        /// remembered and the store can be read.
        fn current(&self) -> Option<Relay> {
            record(&self.store, &self.relay).ok().flatten()
        }

        /// Whether the store says the relay waits for a reconnect or a new
        /// pairing.
        fn waiting(&self) -> bool {
            self.current().is_some_and(|relay| super::waits(&relay))
        }

        /// One dial of `relay`: how it ended, and how long it was linked.
        /// A dial that reaches nothing is a lost link.
        fn dial(&self, relay: &Relay) -> (Ending, Duration) {
            self.dials.set(self.dials.get() + 1);
            match link_socket::dial_named(&relay.address, CONNECT_WAIT) {
                Ok(stream) => self.link(relay, stream),
                Err(error) => {
                    self.dial_failed(relay, &error.to_string());
                    (redial::LOST, Duration::ZERO)
                }
            }
        }

        /// A dial of `relay` failed with `error`: the first since it last
        /// linked is logged at INFO, the rest at DEBUG only (R14).
        fn dial_failed(&self, relay: &Relay, error: &str) {
            let dials = self.dials.get();
            if self.failed.replace(true) {
                tracing::debug!(relay = relay.name, error, dials, "relay dial failed");
            } else {
                tracing::info!(relay = relay.name, error, "relay dial failed");
            }
        }

        /// One link connection to `relay` over `stream`, driven until it
        /// ends: how it ended, and how long it was linked.
        fn link(&self, relay: &Relay, stream: LinkStream) -> (Ending, Duration) {
            let own = StaticKey::from_private(*relay.private_key.expose());
            let name = display_name(&host_name::get().unwrap_or_default());
            let hello = Hello::new(env!("CARGO_PKG_VERSION"), &name, self.largest_record)
                .expect("this release's Hello is valid");
            let mut end = HubEnd::dialling(Revisions::published(), own, self.relay, hello);
            let mut linked = None;
            let (over, withdrawn) = (AtomicBool::new(false), OnceLock::new());
            let mut wire = Wire {
                stream,
                clock: &*self.clock,
                base: self.base,
                sent: 0,
                received: 0,
            };
            let watched = (&self.store, &self.relay);
            thread::scope(|scope| {
                let watcher = scope.spawn(|| watch(watched, &over, &withdrawn));
                let between =
                    |end: &mut HubEnd| Ok(self.between(end, &relay.name, &mut linked, &withdrawn));
                let _ = drive(&mut end, &mut wire, &mut System, between);
                over.store(true, Ordering::Relaxed);
                watcher.thread().unpark();
                self.ended(relay, &end, linked, &wire)
            })
        }

        /// The link connection to `relay` that `end` held is over, linked
        /// as `linked` says: how it ended, and how long it was linked.
        /// One that never linked and was not refused is a failed dial. One
        /// that linked leaves a line of counters, carried over `wire`.
        fn ended(
            &self,
            relay: &Relay,
            end: &HubEnd,
            linked: Option<Linked>,
            wire: &Wire,
        ) -> (Ending, Duration) {
            let ending = redial::ended(end.opening(), end.link());
            let Some(linked) = linked else {
                self.unlinked(relay, ending, end.opening());
                return (ending, Duration::ZERO);
            };
            self.refused.set(None);
            self.relayed.lost(linked.connection);
            tracing::info!(relay = relay.name, why = ending.why, "relay link ended");
            let up = self.clock.now().saturating_duration_since(linked.at);
            let broke =
                u64::from(*end.link() == Link::Ended(Ended::Left(HubClose::ProtocolViolation)));
            let counters = linked.counters;
            tracing::info!(
                relay = relay.name,
                up_seconds = up.as_secs(),
                streams_opened = counters.opened,
                streams_refused_for_resources = counters.refused_for_resources,
                streams_fell_behind = counters.fell_behind,
                bytes_to_relay = wire.sent,
                bytes_from_relay = wire.received,
                violations = counters.violations + broke,
                "relay link counters"
            );
            (ending, up)
        }

        /// A connection to `relay` that never linked ended as `ending`, its
        /// opening exchange as `opening`: a failed dial, unless the relay
        /// refused it.
        fn unlinked(&self, relay: &Relay, ending: Ending, opening: &Opening) {
            if ending == redial::LOST {
                return self.dial_failed(relay, "the link was not established");
            }
            self.refusal(relay, ending.why, opening);
        }

        /// A link that never linked ended for `why`, its opening exchange
        /// ending as `opening`: logged when the reason changes, so a relay
        /// refusing every minute logs once. An incompatible relay's
        /// refusal names both link revision lists and the machine to
        /// upgrade (V15).
        fn refusal(&self, relay: &Relay, why: &'static str, opening: &Opening) {
            if self.refused.replace(Some(why)) == Some(why) {
                return;
            }
            match opening {
                Opening::Incompatible { theirs } => {
                    let detail = crate::links::incompatible(&Revisions::published(), theirs);
                    tracing::warn!(relay = relay.name, why, "relay link refused: {detail}");
                }
                _ => tracing::info!(relay = relay.name, why, "relay link refused"),
            }
        }

        /// Between two steps of the link: its establishment and what the
        /// relay advertised go to the monitor, the session streams' records
        /// both ways, and a stopping monitor, or the user's disconnect or
        /// forget, closes it.
        fn between(
            &self,
            end: &mut HubEnd,
            name: &str,
            linked: &mut Option<Linked>,
            withdrawn: &OnceLock<HubClose>,
        ) -> Next {
            let sent = self.heard(end, name, linked);
            let Some(reason) = self.closing(withdrawn) else {
                return [Next::Wait, Next::Step][usize::from(sent)];
            };
            match end.close(reason) {
                Ok(()) => Next::Step,
                Err(_) => Next::Stop,
            }
        }

        /// Why the link must close now, if it must: the monitor is
        /// stopping, or the store withdrew the relay as `withdrawn` says.
        fn closing(&self, withdrawn: &OnceLock<HubClose>) -> Option<HubClose> {
            if self.stopping() {
                return Some(HubClose::Stopped);
            }
            withdrawn.get().copied()
        }

        /// The link's establishment, once, and what the relay advertised
        /// since the last step go to the monitor; what the relay sent on
        /// session streams goes to them, and what they have to send goes
        /// out. Whether anything was given to send.
        fn heard(&self, end: &mut HubEnd, name: &str, linked: &mut Option<Linked>) -> bool {
            self.established(end, name, linked);
            let Some(Linked {
                connection,
                ref mut counters,
                ..
            }) = *linked
            else {
                return false;
            };
            for record in end.records() {
                self.record(connection, record, counters);
            }
            // The link code has closed each stream the relay broke a rule of,
            // and sends nothing more on it; its Stream ended, or Stream
            // refused, still ends it here. Each is logged (R14).
            counters.violated(name, &end.violations());
            self.send(end, counters)
        }

        /// The link to the relay the user calls `name` is established,
        /// once: the monitor hears of it, and the log records it with the
        /// release the relay stated, as hostile text (V14, R16).
        fn established(&self, end: &HubEnd, name: &str, linked: &mut Option<Linked>) {
            let (None, Link::Established(peer)) = (*linked, end.link()) else {
                return;
            };
            *linked = Some(Linked {
                connection: self.relayed.linked(),
                at: self.clock.now(),
                counters: Counters::default(),
            });
            let release = display_name(peer.hello.release());
            let revision = match end.opening() {
                Opening::Opened(opened) => Some(opened.revision),
                _ => None,
            };
            let dials = self.dials.replace(0);
            self.failed.set(false);
            tracing::info!(relay = name, release, revision, dials, "relay linked");
            let _ = self.report.send(Heard::Linked(self.relay));
        }

        /// What the relay sent goes to the monitor, or to its stream.
        fn record(&self, connection: u64, record: RelayRecord, counters: &mut Counters) {
            match record {
                RelayRecord::Advertisement(advertisement) => {
                    self.relayed.advertised(&advertisement);
                    let advertised = Heard::Advertised(self.relay, advertisement);
                    let _ = self.report.send(advertised);
                }
                RelayRecord::Stream { stream, record } => {
                    counters.heard(&record);
                    self.relayed.heard(connection, stream, record);
                }
            }
        }

        /// Sends what the session streams have to send; whether there was
        /// anything.
        fn send(&self, end: &mut HubEnd, counters: &mut Counters) -> bool {
            let outgoing = self.relayed.outgoing();
            for record in &outgoing {
                counters.sent(record);
                if let Err(refused) = end.send(record) {
                    tracing::warn!(
                        ?refused,
                        stream = record.stream,
                        "session stream record not sent"
                    );
                }
            }
            !outgoing.is_empty()
        }

        /// Waits until `next` on the links' clock, or until the relay is
        /// to be dialled at once: Reconnect, an edit of its address, or its
        /// record gone from the store. A stopping monitor ends the wait.
        fn rest(&self, next: Instant, relay: &Relay) {
            while !self.rested(next, relay) {
                thread::sleep(REST);
            }
        }

        /// Whether the wait for `next` is over: the monitor stops, the
        /// moment has come, Reconnect was asked for, or the store's record
        /// changed.
        fn rested(&self, next: Instant, relay: &Relay) -> bool {
            self.stopping() || self.clock.now() >= next || self.woken() || self.changed(relay)
        }

        /// Whether Reconnect asked for a dial at once.
        fn woken(&self) -> bool {
            self.wake.swap(false, Ordering::Relaxed)
        }

        /// Whether the store no longer holds `relay` as it was dialled:
        /// its address was edited, or it is disconnected or forgotten.
        fn changed(&self, relay: &Relay) -> bool {
            self.current()
                .is_none_or(|current| current.disconnected || current.address != relay.address)
        }
    }

    /// The record of the relay with key `relay` that `store` holds now:
    /// none once it is forgotten, and an error while the store cannot be
    /// read.
    fn record(store: &KeyStore, relay: &PublicKey) -> io::Result<Option<Relay>> {
        let relays = pairing::load_relays(store)
            .inspect_err(|error| tracing::warn!(%error, "relay store unreadable"))?;
        let key = |record: &&Relay| record.relay_public_key.as_bytes() == relay.as_bytes();
        Ok(relays.records().iter().find(key).cloned())
    }

    /// While a connection lasts, until `over`, reads the relay's record in
    /// `store` after each [`REST`] and sets `withdrawn` once it says why
    /// the link must close. A store that cannot be read withdraws nothing.
    /// The connection's end unparks it, so the redial waits for no REST.
    fn watch(
        (store, relay): (&KeyStore, &PublicKey),
        over: &AtomicBool,
        withdrawn: &OnceLock<HubClose>,
    ) {
        while !over.load(Ordering::Relaxed) {
            thread::park_timeout(REST);
            let reason = record(store, relay)
                .ok()
                .and_then(|record| withdrawal(record.as_ref()));
            if let Some(reason) = reason {
                let _ = withdrawn.set(reason);
            }
        }
    }

    /// Why a linked relay's record, as the store holds it now, closes its
    /// link, if it does: it is gone, so the relay was forgotten, or it says
    /// its user disconnected it.
    fn withdrawal(record: Option<&Relay>) -> Option<HubClose> {
        let Some(record) = record else {
            return Some(HubClose::Forgotten);
        };
        record.disconnected.then_some(HubClose::Disconnected)
    }

    /// One TCP connection and the links' clock, as the link code is driven
    /// over them.
    struct Wire<'a> {
        stream: LinkStream,
        clock: &'a (dyn crate::monitor::Clock + Send + Sync),
        base: Instant,
        /// The bytes sent and received over it (R15).
        sent: u64,
        received: u64,
    }

    impl Carrier for Wire<'_> {
        fn now(&mut self) -> Time {
            Time::since_start(self.clock.now().saturating_duration_since(self.base))
        }

        fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.stream.write_all(bytes)?;
            self.sent += bytes.len() as u64;
            Ok(())
        }

        fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
            let wait = wait.map_or(TICK, |wait| wait.min(TICK));
            let received = self.stream.read(buffer, wait)?;
            self.received += received as u64;
            Ok(received)
        }
    }

    /// The operating system's generator, which is all the link code draws
    /// on.
    struct System;

    impl Randomness for System {
        fn fill(&mut self, bytes: &mut [u8]) {
            randomness::fill(bytes).expect("the operating system's generator gives bytes");
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use climon2_link::{OpenStream, StreamEnded, StreamRefused, client::Error};

        fn error() -> Error {
            Error {
                origin: 0,
                code: String::new(),
                message: String::new(),
            }
        }

        fn ended(reason: EndReason) -> RelayStream {
            RelayStream::Ended(StreamEnded {
                reason,
                workers_cleanup: 0,
                generation: 1,
                client_outcome: 0,
                retry: 0,
                leave: 0,
                attachment_detached: 0,
                connection_closed: 0,
                error: error(),
            })
        }

        fn refused(cause: Cause) -> RelayStream {
            RelayStream::Refused(StreamRefused {
                cause,
                error: error(),
            })
        }

        /// LOG-06 (R15): the hub monitor counts the streams it opens, those
        /// the relay refuses for resources or ends for falling behind, and
        /// each stream the relay broke a rule of, which it logs.
        #[test]
        fn log_06_a_links_counters_count_what_crossed_it() {
            let mut counters = Counters::default();
            let open = HubRecord {
                stream: 1,
                record: HubStream::Open(OpenStream {
                    session: [1; 16],
                    generation: 1,
                    credit: 1,
                }),
            };
            counters.sent(&open);
            counters.sent(&open);
            counters.sent(&HubRecord {
                stream: 1,
                record: HubStream::Close,
            });
            // Unequal numbers of each, so counting the wrong ones shows.
            for heard in [
                refused(Cause::OutOfResources),
                refused(Cause::OutOfResources),
                refused(Cause::NotAdvertised),
                ended(EndReason::FellBehind),
                ended(EndReason::ClientEnded),
                ended(EndReason::ClientEnded),
            ] {
                counters.heard(&heard);
            }
            let log = crate::logged::logged(|| counters.violated("buildbox", &[3, 5]));
            assert_eq!(
                (
                    counters.opened,
                    counters.refused_for_resources,
                    counters.fell_behind,
                    counters.violations
                ),
                (2, 2, 1, 2)
            );
            assert!(
                log.contains(
                    "relay broke the rules of a session stream relay=\"buildbox\" stream=5"
                ),
                "{log}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};

    /// A Remote holding only `threads`, each told to stop by its flag.
    fn holding(threads: Vec<thread::JoinHandle<()>>, stopping: Arc<AtomicBool>) -> Remote {
        let (_, heard) = mpsc::channel();
        Remote {
            heard,
            relays: Vec::new(),
            streams: Relays::default(),
            states: BTreeMap::new(),
            clock: Arc::new(crate::monitor::System),
            wakes: BTreeMap::new(),
            stopping,
            threads,
        }
    }

    /// AUTH-04 ("hub monitor stopped"): a dropped Remote waits for its
    /// link threads to send their Close and end, but no longer than
    /// [`CLOSING`], and not at all once they have.
    #[test]
    fn a_dropped_remote_waits_for_its_links_to_close_for_at_most_two_seconds() {
        let stopping = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&stopping);
        let closing = thread::spawn(move || {
            while !seen.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(5));
            }
            thread::sleep(Duration::from_millis(300));
        });
        let dropped = Instant::now();
        drop(holding(vec![closing], stopping));
        let waited = dropped.elapsed();
        assert!(waited >= Duration::from_millis(300), "{waited:?}");
        assert!(waited < Duration::from_secs(1), "{waited:?}");

        let stuck = thread::spawn(|| thread::sleep(Duration::from_secs(5)));
        let dropped = Instant::now();
        drop(holding(vec![stuck], Arc::new(AtomicBool::new(false))));
        let waited = dropped.elapsed();
        assert!(waited >= CLOSING, "{waited:?}");
        assert!(waited < CLOSING + Duration::from_secs(1), "{waited:?}");

        let done = thread::spawn(|| {});
        thread::sleep(Duration::from_millis(50));
        let dropped = Instant::now();
        drop(holding(vec![done], Arc::new(AtomicBool::new(false))));
        assert!(dropped.elapsed() < Duration::from_millis(100));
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
