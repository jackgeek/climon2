//! One relay's link, held on a thread of its own.
use super::{
    Heard, Held, Shared,
    counted::Counters,
    withdrawn::{self, Leave, REST, Withdrawn, record},
};
use crate::{
    Greeting,
    redial::{self, Ending, Redial},
    relayed::Relayed,
    supervisor::backoff,
};
use climon2_core::{layout::HomeLayout, pairing::Relay};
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
        Arc, Mutex,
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

/// What dials a relay's address, as typed, within a wait.
type Connect = Arc<dyn Fn(&str, Duration) -> io::Result<LinkStream> + Send + Sync>;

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
        connect: Arc::new(link_socket::dial_named),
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
    /// What dials its address.
    connect: Connect,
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
        // A dial or a link the store withdrew is told by the next turn,
        // which reads the record that withdrew it.
        let Some((ending, up)) = self.dial(relay) else {
            return true;
        };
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
    /// `at`, unless a monitor of the home linked with it later still:
    /// when the home last linked never moves backwards (M4).
    fn linked_at(&self, dialled: &Relay, at: u64) {
        let marked = crate::links::change_relays(&self.store, |relays| {
            super::mark(relays, dialled, |record| {
                record.last_linked_at = record.last_linked_at.max(Some(at));
            });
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

    /// One dial of `relay`: how it ended, and how long it was linked;
    /// nothing when the store withdrew it (#762). A dial that reaches
    /// nothing is a lost link.
    fn dial(&self, relay: &Relay) -> Option<(Ending, Duration)> {
        self.dials.set(self.dials.get() + 1);
        match self.connected(relay) {
            Ok(Some(Ok(stream))) => self.link(relay, stream),
            Ok(Some(Err(error))) | Err(error) => {
                self.dial_failed(relay, &error.to_string());
                Some((redial::LOST, Duration::ZERO))
            }
            Ok(None) => None,
        }
    }

    /// A connection to `relay`'s address, or why there is none; nothing
    /// once the monitor stops or the store withdraws the dial, which is
    /// then abandoned where it stands: it may take [`CONNECT_WAIT`] to
    /// end, and nothing is sent on what it reaches.
    fn connected(&self, relay: &Relay) -> io::Result<Option<io::Result<LinkStream>>> {
        let (connect, address) = (Arc::clone(&self.connect), relay.address.clone());
        let dial = move || connect(&address, CONNECT_WAIT);
        withdrawn::abandonable(dial, || self.abandons(relay))
    }

    /// Whether the dial of `relay` under way is abandoned now: the
    /// monitor stops, or the store withdrew it, which the log says.
    fn abandons(&self, relay: &Relay) -> bool {
        let withdrawn = withdrawn::now(&self.store, relay);
        if let Some(withdrawn) = withdrawn {
            abandoned(relay, withdrawn);
        }
        self.stopping() || withdrawn.is_some()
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
    /// ends: how it ended, and how long it was linked; nothing when the
    /// store withdrew it and no Close said so.
    fn link(&self, relay: &Relay, stream: LinkStream) -> Option<(Ending, Duration)> {
        let own = StaticKey::from_private(*relay.private_key.expose());
        let name = display_name(&host_name::get().unwrap_or_default());
        let hello = self.greeting.hello(&name);
        let mut end = HubEnd::dialling(Revisions::published(), own, self.relay, hello);
        let mut linked = None;
        let (over, withdrawn) = (AtomicBool::new(false), Mutex::new(None));
        let mut wire = Wire {
            stream,
            clock: &*self.clock,
            base: self.base,
            sent: 0,
            received: 0,
        };
        let left = Cell::new(None);
        thread::scope(|scope| {
            let store = &self.store;
            let watcher = scope.spawn(|| withdrawn::watch(store, relay, &over, &withdrawn));
            let between = |end: &mut HubEnd| {
                let (next, leaving) = self.between(end, relay, &mut linked, &withdrawn);
                left.set(left.get().or(leaving));
                Ok(next)
            };
            let mut noted = Noted::new(&mut wire);
            let _ = drive(&mut end, &mut noted, &mut System, between);
            let cause = noted.cause().to_owned();
            over.store(true, Ordering::Relaxed);
            watcher.thread().unpark();
            let ending = redial::ended(end.opening(), end.link());
            // A withdrawn connection that ended with no Close was left.
            match left.get().filter(|_| ending == redial::LOST) {
                Some(withdrawn) => {
                    self.left(relay, linked, &wire, withdrawn);
                    None
                }
                None => Some(self.ended(relay, &end, linked, &wire, &cause)),
            }
        })
    }

    /// The connection to `relay` was left because the store `withdrawn`
    /// it, with no Close: an established link's end is logged with its
    /// counters, carried over `wire`, and a dial is logged as abandoned.
    fn left(&self, relay: &Relay, linked: Option<Linked>, wire: &Wire, withdrawn: Withdrawn) {
        let Some(linked) = linked else {
            return abandoned(relay, withdrawn);
        };
        self.refused.set(None);
        self.relayed.lost(linked.connection);
        let why = withdrawn.why();
        tracing::info!(relay = relay.name, why, "relay link ended");
        self.counted(relay, linked, wire, 0);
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
        let broke = u64::from(*end.link() == Link::Ended(Ended::Left(HubClose::ProtocolViolation)));
        (ending, self.counted(relay, linked, wire, broke))
    }

    /// Logs the line of counters of the link to `relay` that `linked`
    /// was, carried over `wire`, having itself broken the protocol
    /// `broke` times (R15): how long it was linked.
    fn counted(&self, relay: &Relay, linked: Linked, wire: &Wire, broke: u64) -> Duration {
        let up = self.clock.now().saturating_duration_since(linked.at);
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
        up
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
    /// both ways, and a stopping monitor, or a store that withdrew the
    /// relay, ends it: what the link does next, and why the store
    /// withdrew it when that ends it now.
    fn between(
        &self,
        end: &mut HubEnd,
        relay: &Relay,
        linked: &mut Option<Linked>,
        withdrawn: &Mutex<Option<Withdrawn>>,
    ) -> (Next, Option<Withdrawn>) {
        #[cfg(feature = "test-hooks")]
        if matches!(end.link(), Link::Established(_)) {
            crate::hooks::link_kept();
        }
        let sent = self.heard(end, relay, linked);
        let withdrawn = *withdrawn.lock().expect("no holder panics");
        let Some((leave, withdrawn)) = self.leaving(withdrawn, linked.is_some()) else {
            return ([Next::Wait, Next::Step][usize::from(sent)], None);
        };
        (left(end, leave), withdrawn)
    }

    /// How the connection, `established` or not yet, must be left now,
    /// if it must: the monitor is stopping, or the store withdrew the
    /// relay as `withdrawn` says, which is then given too.
    fn leaving(
        &self,
        withdrawn: Option<Withdrawn>,
        established: bool,
    ) -> Option<(Leave, Option<Withdrawn>)> {
        if self.stopping() {
            return Some((Leave::Close(HubClose::Stopped), None));
        }
        let leave = withdrawn?.leave(established)?;
        Some((leave, withdrawn))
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
    /// its address was edited, it is disconnected or forgotten, the
    /// relay forgot the home (M5), or the home paired with it again
    /// (M3). Each ends the wait at once.
    fn changed(&self, relay: &Relay) -> bool {
        self.current().is_none_or(|current| {
            Withdrawn::of(Some(&current), relay).is_some() || current.address != relay.address
        })
    }
}

/// Leaves the connection `end` holds as `leave` says: what it does
/// next. A Close that cannot be sent yet drops the connection.
fn left(end: &mut HubEnd, leave: Leave) -> Next {
    match leave {
        Leave::Close(reason) if end.close(reason).is_ok() => Next::Step,
        _ => Next::Stop,
    }
}

/// The dial of `relay` under way was abandoned because the store
/// `withdrawn` it (#762).
fn abandoned(relay: &Relay, withdrawn: Withdrawn) {
    let why = withdrawn.why();
    tracing::info!(relay = relay.name, why, "relay dial abandoned");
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
    use climon2_core::pairing::{self, PrivateKey, PublicKey as Stored};
    use std::sync::mpsc;

    /// How long a wait for an effect goes on before a test gives up: a
    /// slow machine never fails one.
    const GENEROUS: Duration = Duration::from_secs(300);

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
        let clock: super::super::LinkClock = super::super::tests::Still::new();
        let linking = Linking {
            store: KeyStore::open(&directory.path().join("links")).unwrap(),
            relay: PublicKey::from_bytes([3; 32]),
            greeting: Greeting::starting(1024),
            redial: Redial::new(climon2_core::config::Limits::default().retry()),
            report,
            stopping: Arc::default(),
            relayed: Arc::new(Relayed::new().unwrap()),
            wake: Arc::default(),
            connect: Arc::new(link_socket::dial_named),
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

    /// Writes `records` as what the store in `folder` remembers.
    fn remember(folder: &std::path::Path, records: &[Relay]) {
        let store = KeyStore::open(&folder.join("links")).unwrap();
        let mut relays = pairing::Pairings::default();
        for record in records {
            relays.insert(record.clone()).unwrap();
        }
        pairing::save_relays(&store, &relays).unwrap();
    }

    /// A dial that tells `under_way` and then reaches nothing until the
    /// test lets it go: no clock ends it.
    fn held_dial(under_way: mpsc::Sender<()>) -> (Connect, mpsc::Sender<()>) {
        let (let_go, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let connect = move |_: &str, _: Duration| {
            under_way.send(()).unwrap();
            let _ = held.lock().unwrap().recv();
            Err(io::Error::other("let go"))
        };
        (Arc::new(connect), let_go)
    }

    /// #762 (spec #705, M5 and M6): a monitor dialling a relay that does
    /// not answer abandons the dial once the store forgets the relay,
    /// disconnects it, or says the relay forgot the home, and tells its
    /// monitor so while the dial itself has not ended. It dials no more
    /// until the record says so. The links' clock stands still and the
    /// dial ends only when the test lets it, so nothing but the store
    /// ends it.
    #[test]
    fn a_dial_under_way_is_abandoned_on_a_forget_a_disconnect_and_a_mark() {
        let dialled = waiting(false, false);
        let withdrawn = [
            (None, redial::FORGOTTEN),
            (Some(waiting(true, false)), redial::DISCONNECTED),
            (Some(waiting(false, true)), redial::NOT_PAIRED),
        ];
        for (record, ending) in withdrawn {
            let (mut linking, heard, directory) = linking();
            remember(directory.path(), std::slice::from_ref(&dialled));
            let (under_way, dials) = mpsc::channel();
            let (connect, let_go) = held_dial(under_way);
            linking.connect = connect;
            let (relay, stopping) = (linking.relay, Arc::clone(&linking.stopping));
            let link = thread::spawn(move || linking.hold());
            dials.recv_timeout(GENEROUS).expect("a dial under way");

            remember(directory.path(), record.as_slice());
            let told = heard.recv_timeout(GENEROUS).expect("the dial was left");
            let next = None;
            assert_eq!(
                told,
                Heard::Down {
                    relay,
                    ending,
                    next
                }
            );
            stopping.store(true, Ordering::Relaxed);
            link.join().unwrap();
            assert!(dials.try_recv().is_err(), "dialled again");
            assert!(heard.try_recv().is_err(), "told more");
            let_go.send(()).unwrap();
        }
    }

    /// M3: a dial under way with a pairing the home has since replaced
    /// is abandoned, and the relay is dialled at once with the new one;
    /// and a stopping monitor abandons its dial.
    #[test]
    fn a_dial_under_way_gives_way_to_a_new_pairing_and_to_a_stop() {
        let (mut linking, heard, directory) = linking();
        remember(directory.path(), &[waiting(false, false)]);
        let (under_way, dials) = mpsc::channel();
        let (connect, let_go) = held_dial(under_way);
        linking.connect = connect;
        let stopping = Arc::clone(&linking.stopping);
        let link = thread::spawn(move || linking.hold());
        dials.recv_timeout(GENEROUS).expect("a dial under way");

        let again = Relay {
            public_key: Stored::new([5; 32]),
            private_key: PrivateKey::new([5; 32]),
            ..waiting(false, false)
        };
        remember(directory.path(), &[again]);
        dials.recv_timeout(GENEROUS).expect("a dial at once");
        assert!(heard.try_recv().is_err(), "nothing ended");

        stopping.store(true, Ordering::Relaxed);
        link.join().unwrap();
        assert!(heard.try_recv().is_err(), "nothing ended");
        drop(let_go);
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
