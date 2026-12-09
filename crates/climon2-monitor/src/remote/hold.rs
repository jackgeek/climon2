//! One relay's link, held on a thread of its own from the snapshot its
//! relay appears in until the roster tells it to end (#785). It reads its
//! relay's record only in the watcher's snapshots (#788), and never ends
//! on its own reading of them: a record that is gone closes its link, and
//! the thread waits to be told to end.
use super::{
    Heard, Held, Report, Shared,
    counted::Counters,
    watch::Snapshots,
    withdrawn::{self, Leave, REST, Withdrawn},
};
use crate::{
    Greeting,
    redial::{self, Ending, Redial},
    relayed::Relayed,
    supervisor::backoff,
};
use climon2_core::{config::Backoff, layout::HomeLayout, pairing::Relay};
use climon2_link::{
    HubClose, HubEnd, Link, Next, Noted, Opening, PublicKey, RelayRecord, Revisions, StaticKey,
    display_name, drive,
};
use climon2_platform::{
    host_name,
    key_storage::KeyStore,
    link_socket::{self, LinkStream},
};
use std::{
    cell::Cell,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

mod ended;
mod wire;

use wire::{System, Wire};

/// How long a dial may take to connect (spec #488, Link lifecycle).
const CONNECT_WAIT: Duration = Duration::from_secs(10);
/// How old the last-linked time in the snapshot must be before a link-up
/// writes its own: the time is the home's to within this (#786, item 1).
const LINKED_WITHIN: Duration = Duration::from_secs(60);
/// The longest one wait lasts, so that a stopping monitor is noticed
/// and what the client supervisor queued goes out within it.
const TICK: Duration = Duration::from_millis(10);

/// What dials a relay's address, as typed, within a wait.
type Connect = Arc<dyn Fn(&str, Duration) -> io::Result<LinkStream> + Send + Sync>;

/// Holds `relay`'s link on a thread of its own: what the monitor keeps
/// of it, and the thread.
/// Its reports carry `number`.
pub(super) fn one(
    home: &HomeLayout,
    relay: &Relay,
    shared: &Shared,
    number: u64,
) -> io::Result<(Held, thread::JoinHandle<()>)> {
    let kept = Held {
        relayed: Arc::new(Relayed::new()?),
        ending: Arc::default(),
    };
    let thread = start(home, relay, shared, &kept, number)?;
    Ok((kept, thread))
}

/// Holds `relay`'s link on a thread of its own, reporting what it
/// hears, each report carrying `number`, until the monitor stops or the
/// thread is told to end.
fn start(
    home: &HomeLayout,
    relay: &Relay,
    shared: &Shared,
    kept: &Held,
    number: u64,
) -> io::Result<thread::JoinHandle<()>> {
    let clock = Arc::clone(&shared.clock);
    let held = Linking {
        store: KeyStore::open(&home.links())?,
        snapshots: Arc::clone(&shared.snapshots),
        relay: PublicKey::from_bytes(*relay.relay_public_key.as_bytes()),
        keypair: *relay.public_key.as_bytes(),
        greeting: shared.dialling.greeting,
        retry: shared.dialling.retry,
        redial: Redial::new(shared.dialling.retry),
        report: shared.report.clone(),
        number,
        stopping: Arc::clone(&shared.stopping),
        ending: Arc::clone(&kept.ending),
        relayed: Arc::clone(&kept.relayed),
        connect: Arc::new(link_socket::dial_named),
        refused: Cell::new(None),
        reconnects: Cell::new(relay.reconnects),
        dials: Cell::new(0),
        failed: Cell::new(false),
        told: Cell::new(None),
        woke: Cell::default(),
        contradicted: Cell::default(),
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
    /// The store, which it only writes.
    store: KeyStore,
    /// The watcher's latest good look, where it reads its record.
    snapshots: Arc<Snapshots>,
    relay: PublicKey,
    /// The hub monitor key of the pairing it last dialled with: a new one
    /// starts its backoff afresh (M3).
    keypair: [u8; 32],
    greeting: Greeting,
    retry: Backoff,
    redial: Redial,
    report: Sender<(u64, Heard)>,
    /// What its reports carry.
    number: u64,
    stopping: Arc<AtomicBool>,
    /// Raised when the roster tells it to end.
    ending: Arc<AtomicBool>,
    /// Its session streams.
    relayed: Arc<Relayed>,
    /// What dials its address.
    connect: Connect,
    /// Why the relay last refused a link, as last logged: a refusal is
    /// logged only when its reason changes.
    refused: Cell<Option<&'static str>>,
    /// The record's reconnects counter as this thread last took it: at
    /// its first read, at the end of each dial and link, which use up a
    /// reconnect stored meanwhile, and when a new value ends a wait
    /// (#776, items 3 and 4).
    reconnects: Cell<u64>,
    /// How many dials there have been since the relay last linked, or
    /// since the monitor started, and whether one of them failed: only
    /// the first that fails is logged at INFO (R14).
    dials: Cell<u32>,
    failed: Cell<bool>,
    /// How the monitor last heard that the relay is not dialled, while
    /// it is not: each wait for a record to change is told once.
    told: Cell<Option<Told>>,
    /// Whether a reconnect ended its last wait: the monitor hears that it
    /// dials.
    woke: Cell<bool>,
    /// Whether the link under way was told the record contradicts it:
    /// the relay forgot the home, by the record, while it is linked
    /// (#782). Logged once for each link.
    contradicted: Cell<bool>,
    /// The links' clock, and the moment its times count from.
    clock: super::LinkClock,
    base: Instant,
}

/// What the monitor last heard of a relay that is not dialled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Told {
    /// Its record waits for a reconnect or a new pairing.
    NotDialling,
    /// Its last dial or link ended for good.
    NeverAgain,
}

/// How long a relay that refused this monitor as not paired waits to be
/// dialled again when the forgotten-by-relay mark could not be written:
/// the slow pace of a refusing relay (#778, item 7).
const UNMARKED: Duration = Duration::from_secs(60);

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
    /// while the relay is remembered; while its user has it disconnected,
    /// waits for a reconnect, and while the relay has forgotten this hub
    /// monitor, for a new pairing. While its record is gone from the
    /// snapshot it waits too: only the roster ends it.
    fn hold(mut self) {
        while !self.over() {
            match self.current() {
                Some(relay) => self.turn(&relay),
                None => thread::sleep(REST),
            }
        }
    }

    /// Whether the monitor stops or the roster told this thread to end.
    fn over(&self) -> bool {
        self.stopping() || self.ending.load(Ordering::Relaxed)
    }

    /// Tells the monitor `heard`, as this thread's.
    fn tell(&self, heard: Heard) {
        let _ = self.report.send((self.number, heard));
    }

    /// One turn of holding `relay`'s link: a relay that waits for its
    /// record to change waits a moment, or the relay is dialled, its
    /// link held, and the next dial waited for. A relay that answers
    /// "not paired" is recorded as having forgotten this hub monitor.
    /// One never to be dialled again waits until its record changes or a
    /// Reconnect asks for a dial, unless its record waits for a reconnect
    /// or a new pairing, or its user's Disconnect ended the link: the
    /// next turn reads the record again.
    fn turn(&mut self, relay: &Relay) {
        if super::waits(relay) {
            self.waiting_for();
            // A reconnect or a new pairing is read from the snapshot next
            // turn.
            thread::sleep(REST);
            return;
        }
        self.leaves_wait();
        self.paired_again(relay);
        // A dial or a link the store withdrew is told by the next turn,
        // which reads the record that withdrew it.
        let Some((ending, up)) = self.dial(relay) else {
            return;
        };
        self.used_up();
        let next = self.after(relay, ending, up);
        self.tell(Heard::Down {
            relay: self.relay,
            ending,
            next,
        });
        if next.is_none() {
            self.told.set(Some(Told::NeverAgain));
            tracing::info!(
                relay = relay.name,
                why = ending.why,
                "relay not dialled again"
            );
            if self.goes_on() {
                return;
            }
        }
        self.rest(next, relay);
    }

    /// `relay` holds another keypair than the one last dialled with: the
    /// home paired with it again, and its backoff starts afresh (M3;
    /// #785, item 2).
    fn paired_again(&mut self, relay: &Relay) {
        let keypair = *relay.public_key.as_bytes();
        if std::mem::replace(&mut self.keypair, keypair) != keypair {
            self.redial = Redial::new(self.retry);
        }
    }

    /// The relay's record says it waits for a reconnect or a new
    /// pairing: the monitor hears that it is not dialled, once for each
    /// wait, however its record came to say so (#789).
    fn waiting_for(&self) {
        if self.told.replace(Some(Told::NotDialling)) == Some(Told::NotDialling) {
            return;
        }
        self.tell(Heard::Reported(self.relay, Report::NotDialling));
    }

    /// The relay is dialled: when its link waited for a reconnect or a
    /// new pairing, or a Reconnect ended its wait, the monitor hears
    /// that it dials now. Its link's thread is the one witness of every
    /// such dial: the store's watcher misses a disconnect and a
    /// reconnect that are both stored between two of its looks (#733).
    /// A wait begins when the thread first reads it, at a turn or when it
    /// withdraws a dial or a link, so a reconnect stored before the next
    /// turn still ends a wait that was told (#817).
    fn leaves_wait(&self) {
        if self.told.take().is_some() | self.woke.take() {
            self.tell(Heard::Reported(self.relay, Report::Dialling));
        }
    }

    /// A reconnect stored while a dial or a link was under way asks for
    /// nothing: only one stored while the relay waits dials at once
    /// (#776, item 3). The counter is taken as the snapshot has it.
    fn used_up(&self) {
        if let Some(current) = self.current() {
            self.reconnects.set(current.reconnects);
        }
    }

    /// When to dial `relay` again after `ending`, having been linked for
    /// `up`. A relay that answered "not paired" is recorded as having
    /// forgotten this hub monitor, and is never dialled again; when that
    /// record cannot be written, it is dialled again at the slow pace,
    /// so that the mark is tried again (#778, item 7).
    fn after(&mut self, relay: &Relay, ending: Ending, up: Duration) -> Option<Instant> {
        if ending == redial::NOT_PAIRED && !self.forgotten_by_relay(relay) {
            return Some(self.clock.now() + UNMARKED);
        }
        self.next(ending, up)
    }

    /// Records that the relay forgot the pairing `dialled` was dialled
    /// with, so that no monitor dials it until a new pairing: whether it
    /// was recorded. A refusal is logged and costs nothing else.
    fn forgotten_by_relay(&self, dialled: &Relay) -> bool {
        let marked = crate::links::change_relays(&self.store, |relays| {
            super::mark(relays, dialled, |record| record.forgotten_by_relay = true);
            io::Result::Ok(())
        });
        self.snapshots.look_now();
        let Err(error) = marked else {
            return true;
        };
        tracing::warn!(%error, relay = dialled.name, "relay's forgetting not recorded");
        false
    }

    /// Records that the pairing `dialled` was dialled with linked at
    /// `at`, unless the snapshot says a monitor of the home linked with it
    /// within [`LINKED_WITHIN`] of then, or the store says one linked later
    /// still: when the home last linked never moves backwards (#786).
    fn linked_at(&self, dialled: &Relay, at: u64) {
        let stored = self.current().and_then(|relay| relay.last_linked_at);
        if stored.is_some_and(|stored| at.saturating_sub(stored) <= LINKED_WITHIN.as_secs()) {
            return;
        }
        let marked = crate::links::change_relays(&self.store, |relays| {
            super::mark(relays, dialled, |record| {
                record.last_linked_at = record.last_linked_at.max(Some(at));
            });
            io::Result::Ok(())
        });
        if let Err(error) = marked {
            tracing::warn!(%error, relay = dialled.name, "relay's link not recorded");
        }
        self.snapshots.look_now();
    }

    /// When to dial again after `ending`, having been linked for `up`.
    fn next(&mut self, ending: Ending, up: Duration) -> Option<Instant> {
        let wait = self.redial.after(ending, up, backoff::random())?;
        Some(self.clock.now() + wait)
    }

    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    /// The relay's record at the watcher's latest good look, while it is
    /// remembered.
    fn current(&self) -> Option<Relay> {
        self.snapshots.record(&self.relay)
    }

    /// Whether to turn again at once when an ending means no dial again:
    /// while the snapshot says the relay waits for a reconnect or a new
    /// pairing, or no longer holds it. A link the store withdrew, as its
    /// user's Disconnect does, reports no ending and turns again at once
    /// (CMD-03, #549; #789).
    fn goes_on(&self) -> bool {
        self.current().is_none_or(|relay| super::waits(&relay))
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
    /// monitor stops, the thread is told to end, or the store withdrew
    /// it, which the log says.
    fn abandons(&self, relay: &Relay) -> bool {
        let withdrawn = self.withdrawn(relay);
        if let Some(withdrawn) = withdrawn {
            abandoned(relay, withdrawn);
        }
        self.leaving(withdrawn, false).is_some()
    }

    /// Why the latest snapshot ends the connection dialled with the
    /// pairing of `dialled`, if it does.
    fn withdrawn(&self, dialled: &Relay) -> Option<Withdrawn> {
        Withdrawn::of(self.current().as_ref(), dialled)
    }

    /// One link connection to `relay` over `stream`, driven until it
    /// ends: how it ended, and how long it was linked; nothing when the
    /// store withdrew it, with a Close or without: the next turn reads
    /// the record that withdrew it, and the "disconnected" and
    /// "forgotten" endings are never reported (#775, item 6).
    fn link(&self, relay: &Relay, stream: LinkStream) -> Option<(Ending, Duration)> {
        let own = StaticKey::from_private(*relay.private_key.expose());
        let name = display_name(&host_name::get().unwrap_or_default());
        let hello = self.greeting.hello(&name);
        let mut end = HubEnd::dialling(Revisions::published(), own, self.relay, hello);
        let mut linked = None;
        let mut wire = Wire {
            stream,
            clock: &*self.clock,
            base: self.base,
            sent: 0,
            received: 0,
        };
        let left = Cell::new(None);
        self.contradicted.set(false);
        let between = |end: &mut HubEnd| {
            let (next, leaving) = self.between(end, relay, &mut linked);
            left.set(left.get().or(leaving));
            Ok(next)
        };
        let mut noted = Noted::new(&mut wire);
        let _ = drive(&mut end, &mut noted, &mut System, between);
        let cause = noted.cause().to_owned();
        let ending = redial::ended(end.opening(), end.link());
        let Some(withdrawn) = left.get() else {
            return Some(self.ended(relay, &end, linked, &wire, &cause));
        };
        // A withdrawn connection that ended with no Close was left.
        if ending == redial::LOST {
            self.left(relay, linked, &wire, withdrawn);
        } else {
            self.ended(relay, &end, linked, &wire, &cause);
        }
        None
    }

    /// Between two steps of the link: its establishment and what the
    /// relay advertised go to the monitor, the session streams' records
    /// both ways, and a stopping monitor, a thread told to end, or a
    /// snapshot that withdrew the relay, ends it: what the link does
    /// next, and why the store withdrew it when that ends it now.
    fn between(
        &self,
        end: &mut HubEnd,
        relay: &Relay,
        linked: &mut Option<Linked>,
    ) -> (Next, Option<Withdrawn>) {
        #[cfg(feature = "test-hooks")]
        crate::hooks::link_kept(end.quiet());
        let sent = self.heard(end, relay, linked);
        let withdrawn = self.withdrawn(relay);
        self.contradicts(relay, withdrawn, linked.is_some());
        let Some((leave, withdrawn)) = self.leaving(withdrawn, linked.is_some()) else {
            return ([Next::Wait, Next::Step][usize::from(sent)], None);
        };
        (left(end, leave), withdrawn)
    }

    /// The record says the relay forgot the home, as `withdrawn` says,
    /// while the link to `relay` is `established`: the link is kept, as
    /// only the relay's Close ends it, and the log warns of it once
    /// (#782).
    fn contradicts(&self, relay: &Relay, withdrawn: Option<Withdrawn>, established: bool) {
        let marked = established && withdrawn == Some(Withdrawn::NotPaired);
        if marked && !self.contradicted.replace(true) {
            tracing::warn!(
                relay = relay.name,
                "relay link kept, though the record says the relay forgot this home"
            );
        }
    }

    /// How the connection, `established` or not yet, must be left now,
    /// if it must: the monitor is stopping, the roster told the thread to
    /// end, which it does only for a relay it no longer remembers, or the
    /// store withdrew the relay as `withdrawn` says, which is then given
    /// too. A record that withdraws it to wait for a reconnect or a new
    /// pairing tells the monitor at once that it does not dial: a
    /// reconnect stored before the next turn reads the record would
    /// otherwise leave the wait untold, and the monitor would show the
    /// link as it last was while the relay is dialled again (#817).
    fn leaving(
        &self,
        withdrawn: Option<Withdrawn>,
        established: bool,
    ) -> Option<(Leave, Option<Withdrawn>)> {
        if self.stopping() {
            return Some((Leave::Close(HubClose::Stopped), None));
        }
        let ending = self.ending.load(Ordering::Relaxed);
        let withdrawn = withdrawn.or(ending.then_some(Withdrawn::Forgotten));
        let leave = withdrawn?.leave(established)?;
        if withdrawn.is_some_and(Withdrawn::waits) {
            self.waiting_for();
        }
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
        let at = self.clock.wall().duration_since(UNIX_EPOCH);
        let at = at.unwrap_or_default().as_secs();
        self.linked_at(relay, at);
        self.tell(Heard::Linked {
            relay: self.relay,
            release,
        });
    }

    /// What the relay sent goes to the monitor, or to its stream.
    fn record(&self, connection: u64, record: RelayRecord, counters: &mut Counters) {
        match record {
            RelayRecord::Advertisement(advertisement) => {
                self.relayed.advertised(&advertisement);
                self.tell(Heard::Advertised(self.relay, advertisement));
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

    /// Waits until `next` on the links' clock, if ever, or until the
    /// relay is to be dialled at once: a reconnect, an edit of its address,
    /// or its record gone from the snapshot. A stopping monitor, or the
    /// roster telling the thread to end, ends the wait.
    fn rest(&self, next: Option<Instant>, relay: &Relay) {
        while !self.rested(next, relay) {
            thread::sleep(REST);
        }
    }

    /// Whether the wait for `next` is over: the monitor stops, the
    /// thread is told to end, the moment has come, a reconnect was
    /// stored, or the snapshot's record changed.
    fn rested(&self, next: Option<Instant>, relay: &Relay) -> bool {
        let due = next.is_some_and(|next| self.due(next));
        self.over() || due || self.woken() || self.changed(relay)
    }

    /// Whether the moment `next` has come on the links' clock.
    fn due(&self, next: Instant) -> bool {
        let now = self.clock.now();
        let due = now >= next;
        #[cfg(feature = "test-hooks")]
        crate::hooks::redial_evaluated(now, due);
        due
    }

    /// Whether a reconnect asked for a dial at once: the snapshot's
    /// reconnects counter is not the one last taken, which it takes; a
    /// record gone from the snapshot asks nothing. A
    /// reconnect raised it, or a new pairing started it afresh, which
    /// dials at once anyway (#776, items 3 and 4). The monitor then hears
    /// that it dials.
    fn woken(&self) -> bool {
        let taken = self.reconnects.get();
        let seen = self.current().map_or(taken, |current| current.reconnects);
        let woken = self.reconnects.replace(seen) != seen;
        self.woke.set(self.woke.get() | woken);
        woken
    }

    /// Whether the snapshot no longer holds `relay` as it was dialled:
    /// its address was edited, it is disconnected or forgotten, the
    /// relay forgot the home (M5), or the home paired with it again
    /// (M3). Each ends the wait at once.
    fn changed(&self, relay: &Relay) -> bool {
        self.withdrawn(relay).is_some()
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

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::pairing::{PrivateKey, PublicKey as Stored};
    use std::sync::{Mutex, mpsc};

    /// How long a wait for an effect goes on before a test gives up: a
    /// slow machine never fails one.
    const GENEROUS: Duration = Duration::from_secs(300);
    /// No jitter, a first delay of 1 second.
    const STEADY: Backoff = Backoff {
        initial_ms: 1000,
        cap_ms: 8000,
        jitter_percent: 0,
    };

    pub(super) fn waiting(disconnected: bool, forgotten_by_relay: bool) -> Relay {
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
            reconnects: 0,
        }
    }

    /// The record of `waiting(false, false)` after `reconnects`
    /// reconnects.
    fn reconnected(reconnects: u64) -> Relay {
        Relay {
            reconnects,
            ..waiting(false, false)
        }
    }

    /// The record of `waiting(false, false)` paired again with the hub
    /// monitor key byte `own`.
    fn paired_with(own: u8) -> Relay {
        Relay {
            public_key: Stored::new([own; 32]),
            private_key: PrivateKey::new([own; 32]),
            ..waiting(false, false)
        }
    }

    /// A relay's link, number 7, its reports going to the receiver
    /// given.
    pub(super) fn linking() -> (Linking, mpsc::Receiver<(u64, Heard)>, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        let (report, heard) = mpsc::channel();
        let clock: super::super::LinkClock = super::super::tests::Still::new();
        let linking = Linking {
            store: KeyStore::open(&directory.path().join("links")).unwrap(),
            snapshots: Arc::default(),
            relay: PublicKey::from_bytes([3; 32]),
            keypair: [4; 32],
            greeting: Greeting::starting(1024),
            retry: STEADY,
            redial: Redial::new(STEADY),
            report,
            number: 7,
            stopping: Arc::default(),
            ending: Arc::default(),
            relayed: Arc::new(Relayed::new().unwrap()),
            connect: Arc::new(link_socket::dial_named),
            refused: Cell::new(None),
            reconnects: Cell::new(0),
            told: Cell::new(None),
            woke: Cell::default(),
            contradicted: Cell::default(),
            base: clock.now(),
            clock,
            dials: Cell::new(0),
            failed: Cell::new(false),
        };
        (linking, heard, directory)
    }

    /// What `heard` was told since last asked, each as thread 7's.
    fn told(heard: &mpsc::Receiver<(u64, Heard)>) -> Vec<Heard> {
        let ours = |(number, heard): (u64, Heard)| {
            assert_eq!(number, 7, "{heard:?}");
            heard
        };
        heard.try_iter().map(ours).collect()
    }

    /// Owner decision on #512, #789: a relay whose record waits for it
    /// to change is told to the monitor as not dialling once for each
    /// wait, whatever it waits for; one that leaves its wait is told as
    /// dialling, and its next wait is told again.
    #[test]
    fn a_waiting_relay_is_told_once_for_each_wait() {
        let (linking, heard, _directory) = linking();
        let relay = PublicKey::from_bytes([3; 32]);
        let waits = || {
            linking.waiting_for();
            told(&heard)
        };
        assert_eq!(waits(), [Heard::Reported(relay, Report::NotDialling)]);
        assert_eq!(waits(), []);
        linking.leaves_wait();
        assert_eq!(told(&heard), [Heard::Reported(relay, Report::Dialling)]);
        linking.leaves_wait();
        assert_eq!(told(&heard), [], "told once");
        assert_eq!(waits(), [Heard::Reported(relay, Report::NotDialling)]);
    }

    /// LOSS-08 (#477, item 11; #789; #776, item 3): a reconnect that
    /// ends a wait to dial again, read as a raised counter in the
    /// snapshot, is told to the monitor as dialling, once; a wait that
    /// ends for any other reason tells nothing.
    #[test]
    fn a_reconnect_that_ends_a_wait_is_told_as_dialling() {
        let (linking, heard, _directory) = linking();
        let dialled = waiting(false, false);
        linking.snapshots.publish(vec![dialled.clone()]);
        let past = linking.clock.now();
        assert!(linking.rested(Some(past), &dialled));
        linking.leaves_wait();
        assert_eq!(told(&heard), []);
        linking.snapshots.publish(vec![reconnected(1)]);
        assert!(linking.rested(None, &dialled));
        linking.leaves_wait();
        assert_eq!(
            told(&heard),
            [Heard::Reported(linking.relay, Report::Dialling)]
        );
        linking.leaves_wait();
        assert_eq!(told(&heard), []);
    }

    /// A relay ended for good turns again at once while its record
    /// waits, or is gone from the snapshot, and rests otherwise.
    #[test]
    fn a_relay_ended_for_good_turns_again_only_for_its_record() {
        let (linking, _heard, _directory) = linking();
        let snapshot = |relays: &[Relay]| linking.snapshots.publish(relays.to_vec());
        snapshot(&[waiting(false, false)]);
        assert!(!linking.goes_on());
        snapshot(&[waiting(true, false)]);
        assert!(linking.goes_on());
        snapshot(&[waiting(false, true)]);
        assert!(linking.goes_on());
        snapshot(&[]);
        assert!(linking.goes_on());
    }

    /// A relay never to be dialled again rests until its record changes,
    /// a reconnect raises its counter, or the thread is told to end; a
    /// wait with a moment ends when it comes. Each new value of the
    /// counter ends one wait (#776, item 3): a raised one, and one a new
    /// pairing started afresh.
    #[test]
    fn a_relay_never_dialled_again_rests_until_something_asks_for_a_dial() {
        let (linking, _heard, _directory) = linking();
        let dialled = waiting(false, false);
        linking.snapshots.publish(vec![dialled.clone()]);
        assert!(!linking.rested(None, &dialled));
        let past = linking.clock.now();
        assert!(linking.rested(Some(past), &dialled));
        assert!(!linking.rested(Some(past + Duration::from_secs(1)), &dialled));
        linking.snapshots.publish(vec![reconnected(2)]);
        assert!(linking.rested(None, &dialled));
        assert!(!linking.rested(None, &dialled), "the reconnect was used up");
        linking.snapshots.publish(vec![reconnected(1)]);
        assert!(linking.rested(None, &dialled));
        assert!(!linking.rested(None, &dialled));
        let moved = Relay {
            address: "127.0.0.1:10".to_owned(),
            ..dialled.clone()
        };
        linking.snapshots.publish(vec![moved]);
        assert!(linking.rested(None, &dialled));
        linking.snapshots.publish(vec![dialled.clone()]);
        linking.ending.store(true, Ordering::Relaxed);
        assert!(linking.rested(None, &dialled));
        linking.ending.store(false, Ordering::Relaxed);
        linking.stopping.store(true, Ordering::Relaxed);
        assert!(linking.rested(None, &dialled));
    }

    /// M3 (#785, item 2): a new keypair starts the backoff afresh; the
    /// same keypair dialled again keeps counting.
    #[test]
    fn a_new_keypair_starts_the_backoff_afresh() {
        let (mut linking, _heard, _directory) = linking();
        let next = |linking: &mut Linking| {
            let wait = linking.redial.after(redial::LOST, Duration::ZERO, 0);
            wait.unwrap().as_secs()
        };
        assert_eq!([next(&mut linking), next(&mut linking)], [1, 2]);
        linking.paired_again(&paired_with(4));
        assert_eq!(next(&mut linking), 4, "the same keypair");
        linking.paired_again(&paired_with(5));
        assert_eq!(next(&mut linking), 1, "a new keypair");
        assert_eq!(linking.keypair, [5; 32]);
        linking.paired_again(&paired_with(5));
        assert_eq!(next(&mut linking), 2);
    }

    /// A dial that tells `under_way` the address it dials and then
    /// reaches nothing until the test lets it go: no clock ends it.
    fn held_dial(under_way: mpsc::Sender<String>) -> (Connect, mpsc::Sender<()>) {
        let (let_go, held) = mpsc::channel::<()>();
        let held = Mutex::new(held);
        let connect = move |address: &str, _: Duration| {
            under_way.send(address.to_owned()).unwrap();
            let _ = held.lock().unwrap().recv();
            Err(io::Error::other("let go"))
        };
        (Arc::new(connect), let_go)
    }

    /// #762 (spec #705, M5 and M6): a monitor dialling a relay that does
    /// not answer abandons the dial once the snapshot disconnects the
    /// relay or says the relay forgot the home, and tells its monitor
    /// that it does not dial (#789) while the dial itself has not ended. It dials no more until the
    /// record says so. The links' clock stands still and the dial ends
    /// only when the test lets it, so nothing but the snapshot ends it.
    #[test]
    fn a_dial_under_way_is_abandoned_on_a_disconnect_and_a_mark() {
        let dialled = waiting(false, false);
        for record in [waiting(true, false), waiting(false, true)] {
            let (mut linking, heard, _directory) = linking();
            linking.snapshots.publish(vec![dialled.clone()]);
            let (under_way, dials) = mpsc::channel();
            let (connect, let_go) = held_dial(under_way);
            linking.connect = connect;
            let (relay, stopping) = (linking.relay, Arc::clone(&linking.stopping));
            let snapshots = Arc::clone(&linking.snapshots);
            let link = thread::spawn(move || linking.hold());
            dials.recv_timeout(GENEROUS).expect("a dial under way");

            snapshots.publish(vec![record]);
            let (_, told) = heard.recv_timeout(GENEROUS).expect("the dial was left");
            assert_eq!(told, Heard::Reported(relay, Report::NotDialling));
            stopping.store(true, Ordering::Relaxed);
            link.join().unwrap();
            assert!(dials.try_recv().is_err(), "dialled again");
            assert!(heard.try_recv().is_err(), "told more");
            let_go.send(()).unwrap();
        }
    }

    /// #785, item 1: a dial under way is abandoned once its record is
    /// gone from the snapshot, and the monitor is told nothing. The
    /// thread does not end on its own reading: with its record back, it
    /// dials again. Told to end, it ends, still telling nothing, while
    /// the abandoned dial has not ended.
    #[test]
    fn a_thread_whose_record_is_gone_tells_nothing_and_waits_to_be_told_to_end() {
        let (mut linking, heard, _directory) = linking();
        let dialled = waiting(false, false);
        linking.snapshots.publish(vec![dialled.clone()]);
        let (under_way, dials) = mpsc::channel();
        let (connect, let_go) = held_dial(under_way);
        linking.connect = connect;
        let (snapshots, ending) = (Arc::clone(&linking.snapshots), Arc::clone(&linking.ending));
        let (dispatch, log) = crate::tests::shared_log();
        let link = thread::spawn(move || {
            tracing::dispatcher::with_default(&dispatch, || linking.hold());
        });
        dials.recv_timeout(GENEROUS).expect("a dial under way");

        snapshots.publish(Vec::new());
        let deadline = std::time::Instant::now() + GENEROUS;
        while !log().contains("relay dial abandoned") {
            assert!(std::time::Instant::now() < deadline, "{}", log());
            thread::yield_now();
        }
        assert!(log().contains("why=\"forgotten\""), "{}", log());
        snapshots.publish(vec![dialled]);
        dials.recv_timeout(GENEROUS).expect("dialled again");
        snapshots.publish(Vec::new());
        ending.store(true, Ordering::Relaxed);
        link.join().unwrap();
        assert!(heard.try_recv().is_err(), "told something");
        drop(let_go);
    }

    /// M3: a dial under way with a pairing the home has since replaced
    /// is abandoned, and the relay is dialled at once with the new one;
    /// and a stopping monitor abandons its dial.
    #[test]
    fn a_dial_under_way_gives_way_to_a_new_pairing_and_to_a_stop() {
        let (mut linking, heard, _directory) = linking();
        linking.snapshots.publish(vec![waiting(false, false)]);
        let (under_way, dials) = mpsc::channel();
        let (connect, let_go) = held_dial(under_way);
        linking.connect = connect;
        let stopping = Arc::clone(&linking.stopping);
        let snapshots = Arc::clone(&linking.snapshots);
        let link = thread::spawn(move || linking.hold());
        dials.recv_timeout(GENEROUS).expect("a dial under way");

        snapshots.publish(vec![paired_with(5)]);
        dials.recv_timeout(GENEROUS).expect("a dial at once");
        assert!(heard.try_recv().is_err(), "nothing ended");

        stopping.store(true, Ordering::Relaxed);
        link.join().unwrap();
        assert!(heard.try_recv().is_err(), "nothing ended");
        drop(let_go);
    }

    /// #790 (#776, item 7): a dial under way to a relay's old address is
    /// abandoned once the snapshot gives it another, which is dialled at
    /// once; the monitor is told nothing, as the dial goes on under way,
    /// and the log says why. The links' clock stands still and the dial
    /// ends only when the test lets it, so nothing but the snapshot ends
    /// it.
    #[test]
    fn a_dial_under_way_gives_way_to_an_address_edit() {
        let (mut linking, heard, _directory) = linking();
        linking.snapshots.publish(vec![waiting(false, false)]);
        let (under_way, dials) = mpsc::channel();
        let (connect, let_go) = held_dial(under_way);
        linking.connect = connect;
        let (snapshots, stopping) = (
            Arc::clone(&linking.snapshots),
            Arc::clone(&linking.stopping),
        );
        let (dispatch, log) = crate::tests::shared_log();
        let link = thread::spawn(move || {
            tracing::dispatcher::with_default(&dispatch, || linking.hold());
        });
        let first = dials.recv_timeout(GENEROUS).expect("a dial under way");
        assert_eq!(first, "127.0.0.1:9");

        let moved = Relay {
            address: "127.0.0.1:10".to_owned(),
            ..waiting(false, false)
        };
        snapshots.publish(vec![moved]);
        let second = dials.recv_timeout(GENEROUS).expect("a dial at once");
        assert_eq!(second, "127.0.0.1:10");
        assert!(log().contains("relay dial abandoned"), "{}", log());
        assert!(log().contains("why=\"address edited\""), "{}", log());
        stopping.store(true, Ordering::Relaxed);
        link.join().unwrap();
        assert!(heard.try_recv().is_err(), "told something");
        drop(let_go);
    }

    /// #776, item 3: a reconnect stored while the relay was dialled, or
    /// linked, is used up by that dial or link: the wait after it is not
    /// cut short by it.
    #[test]
    fn a_reconnect_stored_while_dialling_or_linked_is_used_up() {
        let (mut linking, heard, _directory) = linking();
        let dialled = Relay {
            address: "no port".to_owned(),
            ..reconnected(1)
        };
        linking.snapshots.publish(vec![dialled.clone()]);
        linking.stopping.store(true, Ordering::Relaxed);
        linking.turn(&dialled);
        assert!(matches!(told(&heard)[..], [Heard::Down { .. }]));
        linking.stopping.store(false, Ordering::Relaxed);
        assert!(!linking.rested(None, &dialled), "the reconnect was used up");
    }

    /// What one turn of `linking` told its monitor, for a record that
    /// is dialled: the dial reaches nothing, and the wait after it ends
    /// at once.
    fn turned(linking: &mut Linking, heard: &mpsc::Receiver<(u64, Heard)>) -> Vec<Heard> {
        linking.stopping.store(true, Ordering::Relaxed);
        let dialled = Relay {
            address: "no port".to_owned(),
            ..waiting(false, false)
        };
        linking.turn(&dialled);
        told(heard)
    }

    /// #733: a link that leaves a wait for a reconnect or for a new
    /// pairing tells the monitor that it dials, though the store's
    /// watcher saw no change: a disconnect and a reconnect both stored
    /// between two of its looks. A link that waited for nothing tells
    /// only how its dial went.
    #[test]
    fn a_link_that_leaves_its_wait_tells_that_it_dials() {
        let (mut linking, heard, _directory) = linking();
        linking.waiting_for();
        assert_eq!(
            told(&heard),
            [Heard::Reported(linking.relay, Report::NotDialling)]
        );
        let said = turned(&mut linking, &heard);
        assert_eq!(
            said.first(),
            Some(&Heard::Reported(linking.relay, Report::Dialling))
        );
        assert!(
            matches!(
                said[1..],
                [Heard::Down {
                    ending: redial::LOST,
                    next: Some(_),
                    ..
                }]
            ),
            "then how the dial went: {said:?}"
        );

        let (mut plain, heard, _directory) = self::linking();
        let said = turned(&mut plain, &heard);
        assert!(matches!(said[..], [Heard::Down { .. }]), "{said:?}");
    }

    /// #817: a dial the store withdraws because the record waits, for a
    /// reconnect or for a new pairing, tells the monitor at once that it
    /// does not dial. A reconnect stored before the thread's next turn
    /// reads the record then leaves that wait, and the next dial is told
    /// as dialling, so nothing shows the link as it last was.
    #[test]
    fn a_dial_withdrawn_for_a_wait_is_told_before_the_next_turn() {
        let dialled = waiting(false, false);
        for record in [waiting(true, false), waiting(false, true)] {
            let (mut linking, heard, _directory) = linking();
            let (under_way, _dials) = mpsc::channel();
            let (connect, let_go) = held_dial(under_way);
            linking.connect = connect;
            linking.snapshots.publish(vec![record]);
            linking.turn(&dialled);
            assert_eq!(
                told(&heard),
                [Heard::Reported(linking.relay, Report::NotDialling)]
            );
            linking.connect = Arc::new(link_socket::dial_named);
            let said = turned(&mut linking, &heard);
            assert_eq!(
                said.first(),
                Some(&Heard::Reported(linking.relay, Report::Dialling))
            );
            drop(let_go);
        }
    }

    /// #778, item 7: a relay that refused this monitor as not paired is
    /// never dialled again once the mark is recorded; when the store
    /// refuses the mark, it is dialled again a minute later, so that the
    /// mark is tried again.
    #[test]
    fn a_refused_mark_is_tried_again_a_minute_later() {
        let (mut linking, _heard, directory) = linking();
        let dialled = waiting(false, false);
        let mut relays = climon2_core::pairing::Pairings::default();
        relays.insert(dialled.clone()).unwrap();
        climon2_core::pairing::save_relays(&linking.store, &relays).unwrap();
        assert_eq!(
            linking.after(&dialled, redial::NOT_PAIRED, Duration::ZERO),
            None
        );
        let lock = directory.path().join("links/relays.lock");
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
        let later = linking.clock.now() + Duration::from_secs(60);
        let next = linking.after(&dialled, redial::NOT_PAIRED, Duration::ZERO);
        assert_eq!(next, Some(later));
    }
}
