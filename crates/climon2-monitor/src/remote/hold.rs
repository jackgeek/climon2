//! One relay's link, held on a thread of its own.
use super::{Heard, Held, Shared, counted::Counters};
use crate::{
    Greeting,
    redial::{self, Ending, Redial},
    relayed::Relayed,
    supervisor::backoff,
};
use climon2_core::{
    layout::HomeLayout,
    pairing::{self, Relay},
};
use climon2_link::{
    Carrier, Ended, HubClose, HubEnd, Link, Next, Noted, Opening, PublicKey, Randomness,
    RelayRecord, Revisions, StaticKey, Time, display_name, drive,
};
use climon2_platform::{
    clock, host_name,
    key_storage::KeyStore,
    link_socket::{self, LinkStream},
    randomness,
};
use std::{
    cell::Cell,
    collections::BTreeMap,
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

/// What the monitor keeps of every relay's link thread, and the
/// threads, by relay.
type Holding = (
    Vec<(PublicKey, Held)>,
    BTreeMap<PublicKey, thread::JoinHandle<()>>,
);

/// Holds the link of each of `remembered`, each on a thread of its
/// own; what the monitor keeps of each, and the threads, by relay.
pub(super) fn all(home: &HomeLayout, remembered: &[Relay], shared: &Shared) -> io::Result<Holding> {
    let (mut held, mut threads) = (Vec::new(), BTreeMap::new());
    for relay in remembered {
        let (kept, thread) = one(home, relay, shared)?;
        let key = super::named(relay).0;
        threads.insert(key, thread);
        held.push((key, kept));
    }
    Ok((held, threads))
}

/// Holds `relay`'s link on a thread of its own: what the monitor keeps
/// of it, and the thread.
pub(super) fn one(
    home: &HomeLayout,
    relay: &Relay,
    shared: &Shared,
) -> io::Result<(Held, thread::JoinHandle<()>)> {
    let kept = Held {
        relayed: Arc::new(Relayed::new()?),
        wake: Arc::default(),
    };
    let thread = start(home, relay, shared, &kept)?;
    Ok((kept, thread))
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
        greeting: shared.dialling.greeting,
        redial: Redial::new(shared.dialling.retry),
        report: shared.report.clone(),
        stopping: Arc::clone(&shared.stopping),
        relayed: Arc::clone(&kept.relayed),
        wake: Arc::clone(&kept.wake),
        refused: Cell::new(None),
        dials: Cell::new(0),
        failed: Cell::new(false),
        told: Cell::new(None),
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
    greeting: Greeting,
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
    /// How the monitor last heard that the relay is never dialled
    /// again, while it is not: each wait for a record to change is
    /// told once.
    told: Cell<Option<Ending>>,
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
            self.waiting_for(relay);
            // A reconnect or a new pairing is read from the store next
            // turn.
            thread::sleep(REST);
            return true;
        }
        self.leaves_wait();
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
            self.told.set(Some(ending));
            tracing::info!(
                relay = relay.name,
                why = ending.why,
                "relay not dialled again"
            );
            return self.goes_on(ending);
        };
        self.rest(next, relay);
        true
    }

    /// The relay's record says it waits for a reconnect or a new
    /// pairing: the monitor hears that it is not dialled, once for each
    /// wait, however its record came to say so.
    fn waiting_for(&self, relay: &Relay) {
        let ending = super::waited(relay);
        if self.told.replace(Some(ending)) == Some(ending) {
            return;
        }
        let _ = self.report.send(Heard::Down {
            relay: self.relay,
            ending,
            next: None,
        });
    }

    /// The relay is dialled: when its link waited for a reconnect or a
    /// new pairing, the monitor hears that it dials now. Its link's
    /// thread is the one witness of every such dial: the store's
    /// watcher misses a disconnect and a reconnect that are both
    /// stored between two of its looks (#733).
    fn leaves_wait(&self) {
        if self.told.take().is_some() {
            let _ = self.report.send(Heard::Dialling(self.relay));
        }
    }

    /// Records that the relay forgot the pairing `dialled` was dialled
    /// with, so that no monitor dials it until a new pairing.
    fn forgotten_by_relay(&self, dialled: &Relay) {
        let marked = crate::links::change_relays(&self.store, |relays| {
            super::mark(relays, dialled, |record| record.forgotten_by_relay = true);
            io::Result::Ok(())
        });
        if let Err(error) = marked {
            tracing::error!(%error, relay = dialled.name, "relay's forgetting not recorded");
        }
    }

    /// Records that the pairing `dialled` was dialled with linked at
    /// `at`.
    fn linked_at(&self, dialled: &Relay, at: u64) {
        let marked = crate::links::change_relays(&self.store, |relays| {
            super::mark(relays, dialled, |record| record.last_linked_at = Some(at));
            io::Result::Ok(())
        });
        if let Err(error) = marked {
            tracing::warn!(%error, relay = dialled.name, "relay's link not recorded");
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

    /// Whether to go on once `ending` means no dial again: while the
    /// store says the relay waits for a reconnect or a new pairing, and
    /// while it is remembered once its user's Disconnect ended the link,
    /// since a Reconnect may be stored while the link still closes, and
    /// the next turn dials it then (CMD-03, #549).
    fn goes_on(&self, ending: Ending) -> bool {
        self.current()
            .is_some_and(|relay| super::waits(&relay) || ending == redial::DISCONNECTED)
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
        let hello = self.greeting.hello(&name);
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
            let between = |end: &mut HubEnd| Ok(self.between(end, relay, &mut linked, &withdrawn));
            let mut noted = Noted::new(&mut wire);
            let _ = drive(&mut end, &mut noted, &mut System, between);
            let cause = noted.cause().to_owned();
            over.store(true, Ordering::Relaxed);
            watcher.thread().unpark();
            self.ended(relay, &end, linked, &wire, &cause)
        })
    }

    /// The link connection to `relay` that `end` held is over, linked
    /// as `linked` says: how it ended, and how long it was linked.
    /// One that never linked and was not refused is a failed dial. One
    /// that linked leaves a line of counters, carried over `wire`, and
    /// one that was lost a line saying why, as `cause` gives it.
    fn ended(
        &self,
        relay: &Relay,
        end: &HubEnd,
        linked: Option<Linked>,
        wire: &Wire,
        cause: &str,
    ) -> (Ending, Duration) {
        let ending = redial::ended(end.opening(), end.link());
        let Some(linked) = linked else {
            self.unlinked(relay, ending, end.opening());
            return (ending, Duration::ZERO);
        };
        self.refused.set(None);
        self.relayed.lost(linked.connection);
        tracing::info!(relay = relay.name, why = ending.why, "relay link ended");
        super::counted::lost(&relay.name, end.link(), cause);
        let up = self.clock.now().saturating_duration_since(linked.at);
        let broke = u64::from(*end.link() == Link::Ended(Ended::Left(HubClose::ProtocolViolation)));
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
        relay: &Relay,
        linked: &mut Option<Linked>,
        withdrawn: &OnceLock<HubClose>,
    ) -> Next {
        #[cfg(feature = "test-hooks")]
        if matches!(end.link(), Link::Established(_)) {
            crate::hooks::link_kept();
        }
        let sent = self.heard(end, relay, linked);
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
    fn heard(&self, end: &mut HubEnd, relay: &Relay, linked: &mut Option<Linked>) -> bool {
        self.established(end, relay, linked);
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
        counters.violated(&relay.name, &end.violations());
        self.send(end, counters)
    }

    /// The link to the relay the user calls `name` is established,
    /// once: the monitor hears of it, and the log records it with the
    /// release the relay stated, as hostile text (V14, R16).
    fn established(&self, end: &HubEnd, relay: &Relay, linked: &mut Option<Linked>) {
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
        tracing::info!(relay = relay.name, release, revision, dials, "relay linked");
        let at = clock::wall().as_secs();
        self.linked_at(relay, at);
        let _ = self.report.send(Heard::Linked {
            relay: self.relay,
            release,
            at,
        });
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
        self.stopping() || self.due(next) || self.woken() || self.changed(relay)
    }

    /// Whether the moment `next` has come on the links' clock.
    fn due(&self, next: Instant) -> bool {
        let now = self.clock.now();
        let due = now >= next;
        #[cfg(feature = "test-hooks")]
        crate::hooks::redial_evaluated(now, due);
        due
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
        let now = self.clock.now();
        #[cfg(feature = "test-hooks")]
        crate::hooks::stepped(now);
        Time::since_start(now.saturating_duration_since(self.base))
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
    use super::super::LinkState;
    use super::*;
    use climon2_core::pairing::{PrivateKey, PublicKey as Stored};
    use std::sync::mpsc;

    fn waiting(disconnected: bool, forgotten_by_relay: bool) -> Relay {
        Relay {
            name: "buildbox".to_owned(),
            address: "127.0.0.1:9".to_owned(),
            relay_public_key: Stored::new([3; 32]),
            public_key: Stored::new([4; 32]),
            private_key: PrivateKey::new([4; 32]),
            paired_at: 1,
            last_linked_at: None,
            disconnected,
            forgotten_by_relay,
        }
    }

    /// A relay's link, its reports going to the receiver given.
    fn linking() -> (Linking, mpsc::Receiver<Heard>, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        let (report, heard) = mpsc::channel();
        let clock: super::super::LinkClock = Arc::new(crate::monitor::System);
        let linking = Linking {
            store: KeyStore::open(&directory.path().join("links")).unwrap(),
            relay: PublicKey::from_bytes([3; 32]),
            greeting: Greeting::starting(1024),
            redial: Redial::new(climon2_core::config::Limits::default().retry()),
            report,
            stopping: Arc::default(),
            relayed: Arc::new(Relayed::new().unwrap()),
            wake: Arc::default(),
            refused: Cell::new(None),
            told: Cell::new(None),
            base: clock.now(),
            clock,
            dials: Cell::new(0),
            failed: Cell::new(false),
        };
        (linking, heard, directory)
    }

    /// Owner decision on #512: a relay whose record waits for it to
    /// change is told to the monitor once for each wait, and again
    /// only once why it waits changes.
    #[test]
    fn a_waiting_relay_is_told_once_for_each_wait() {
        let (linking, heard, _directory) = linking();
        let down = |ending| Heard::Down {
            relay: PublicKey::from_bytes([3; 32]),
            ending,
            next: None,
        };
        let told = |relay: &Relay| {
            linking.waiting_for(relay);
            heard.try_iter().collect::<Vec<_>>()
        };
        let disconnected = waiting(true, false);
        assert_eq!(told(&disconnected), [down(redial::DISCONNECTED)]);
        assert_eq!(told(&disconnected), []);
        let forgot = waiting(true, true);
        assert_eq!(told(&forgot), [down(redial::NOT_PAIRED)]);
        assert_eq!(told(&forgot), []);
    }

    /// CMD-03 (#549): a link its user's Disconnect closed goes on when
    /// a Reconnect was stored while the link was still closing, so the
    /// relay is dialled again; one whose record still waits goes on
    /// and waits; and a relay no longer remembered, or ended for good
    /// otherwise, does not go on.
    #[test]
    fn a_reconnect_stored_while_a_disconnected_link_closes_is_dialled() {
        let (linking, _heard, _directory) = linking();
        let stored = |relay: Option<Relay>| {
            let mut relays = pairing::Pairings::default();
            if let Some(relay) = relay {
                relays.insert(relay).unwrap();
            }
            pairing::save_relays(&linking.store, &relays).unwrap();
        };
        stored(Some(waiting(false, false)));
        assert!(linking.goes_on(redial::DISCONNECTED));
        assert!(!linking.goes_on(redial::FORGOTTEN));
        stored(Some(waiting(true, false)));
        assert!(linking.goes_on(redial::DISCONNECTED));
        assert!(linking.goes_on(redial::FORGOTTEN));
        stored(None);
        assert!(!linking.goes_on(redial::DISCONNECTED));
    }

    /// Where the monitor's link to the relay stands after each thing
    /// one turn of `linking` told it, for a record that is dialled:
    /// the dial reaches nothing, and the wait after it ends at once.
    fn turned(linking: &mut Linking, remote: &mut super::super::Remote) -> Vec<LinkState> {
        linking.stopping.store(true, Ordering::Relaxed);
        let dialled = Relay {
            address: "no port".to_owned(),
            ..waiting(false, false)
        };
        assert!(linking.turn(&dialled));
        let told: Vec<_> = remote.heard.try_iter().collect();
        let stands = |heard: &Heard| {
            remote.follow(heard);
            remote.state(&linking.relay).unwrap()
        };
        told.iter().map(stands).collect()
    }

    /// #733: a link that leaves a wait for a reconnect or for a new
    /// pairing tells the monitor that it dials, so the relay shows
    /// Dialling though the store's watcher saw no change: a disconnect
    /// and a reconnect both stored between two of its looks. A link
    /// that waited for nothing tells only how its dial went.
    #[test]
    fn a_link_that_leaves_its_wait_tells_that_it_dials() {
        let over = [
            (waiting(true, false), "disconnected"),
            (
                waiting(false, true),
                "the relay no longer remembers this monitor",
            ),
        ];
        for (waits, why) in over {
            let (mut linking, heard, _directory) = linking();
            let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
            remote.heard = heard;
            remote.know(&waits);
            linking.waiting_for(&waits);
            remote.heard();
            let state = remote.state(&linking.relay);
            assert_eq!(state, Some(LinkState::Over(why)));
            assert!(remote.stored().is_empty(), "the watcher saw no change");

            let states = turned(&mut linking, &mut remote);
            assert_eq!(states.first(), Some(&LinkState::Dialling), "{why}");
            assert_eq!(states.len(), 2, "then how the dial went: {states:?}");
        }

        let (mut linking, heard, _directory) = linking();
        let mut remote = super::super::tests::holding(Vec::new(), Arc::default());
        remote.heard = heard;
        let states = turned(&mut linking, &mut remote);
        assert!(
            matches!(states[..], [LinkState::Redialling { .. }]),
            "{states:?}"
        );
    }
}
