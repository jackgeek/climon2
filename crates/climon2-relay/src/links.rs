//! The relay's side of monitor links (spec #488, ADR 0011), built on the
//! link code: it accepts every connection on its listener and runs the link
//! code's relay end over each, on a thread of its own: pairing under the
//! relay's link invitation, and links with the hub monitors it remembers
//! (#501). While a link is established, discovery runs and the relay
//! advertises its home's sessions over it (#502), and each session stream
//! its hub monitor opens runs a client instance (#503). When a link ends,
//! every stream's client is stopped, cleaned up and joined before its
//! connection's thread ends: each attempts a deliberate Leave, so no
//! session ends because a link ended (#198). A relay that stops waits for
//! those threads, but not for ever (`stop.rs`, #1275).
//!
//! The remembered hub monitors have one writer at a time: [`Remembered`]
//! holds them behind one lock, with the store they are written to. So does
//! the relay's consent: one [`Authority`] decides, for every connection,
//! whether a hub monitor is admitted when its Hello arrives and when a link
//! must close, and why (#506). When the relay restarts for an upgrade,
//! every link closes as "restarting for an upgrade" and every connection's
//! thread ends, its clients left, before the listener is handed back
//! (#509), or the relay gives up on those that have not ended.

use crate::{
    admit::Connection,
    advertise::{Advertiser, coalesced, concerned},
    authority::{Authority, Incompatible, Linked, Sessions as Serving, Shown},
    counters::{self, Counted, Counters, Unauthenticated},
    discover::{Discovery, Heard},
    door::{Door, Place},
    logs,
    stop::{self, Connected, Patience, StillRunning},
    streams::{
        Embedding, Outbox, Streams,
        turns::{self, Paced},
    },
    wire::{LinkClock, TICK, Wire},
};
use climon2_core::{
    SessionId,
    pairing::{self, HubMonitor, PublicKey as StoredKey, RelayPairings},
};
use climon2_link::HubRecord;
use climon2_link::{
    Advertisement, Doing, Ended, Hello, HubClose, Introduction, Invitation, Invitations, Link,
    MonitorInstance, Next, Noted, Opening, PairingRun, PublicKey, Randomness, RelayClose, RelayEnd,
    RelayRecord, Revisions, StaticKey, Time, display_name, drive,
};
use climon2_platform::{
    clock,
    key_storage::KeyStore,
    link_socket::{LinkListener, LinkStream},
    randomness,
};
use std::{
    collections::BTreeSet,
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

/// How long the acceptor waits for a connection before it checks whether
/// the relay is stopping.
const ACCEPT_TICK: Duration = Duration::from_millis(50);
/// How long the acceptor rests after the listener fails to accept.
const ACCEPT_REST: Duration = Duration::from_millis(100);
/// Where the tests put the wall clock: a moment no real clock reads now.
#[cfg(test)]
const WALL: u64 = 1_000_000_000;
/// The longest record the tests' hub monitors accept.
#[cfg(test)]
const LARGEST_RECORD: u32 = 1_048_576;

/// The time now on this process's clock, as the link code takes it.
pub(crate) fn now() -> Time {
    Time::since_start(clock::monotonic())
}

/// The hub monitors this relay remembers, and the store that keeps them.
#[derive(Clone)]
pub(crate) struct Remembered(Arc<Mutex<Store>>);

struct Store {
    files: KeyStore,
    pairings: RelayPairings,
    /// The invitation told whether the relay is full, once it has one.
    invitations: Option<Invitations>,
}

impl Store {
    /// Tells the invitation whether the relay remembers as many hub monitors
    /// as it can, so that it refuses a new pairing as full (PAIR-09).
    fn tell(&self) {
        let full = self.pairings.hub_monitors.records().len() >= pairing::MAX_PAIRINGS;
        if let Some(invitations) = &self.invitations {
            invitations.set_full(full);
        }
    }
}

impl Remembered {
    /// What `files` holds, read once at the relay's start.
    pub(crate) fn new(files: KeyStore, pairings: RelayPairings) -> Self {
        let store = Store {
            files,
            pairings,
            invitations: None,
        };
        Self(Arc::new(Mutex::new(store)))
    }

    /// Keeps `invitations` told, from now on, whether the relay is full.
    fn told(&self, invitations: &Invitations) {
        let mut store = self.store();
        store.invitations = Some(invitations.clone());
        store.tell();
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        // Every change is written whole before the lock is let go, so a
        // panic elsewhere leaves nothing half-done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The keys of every remembered hub monitor.
    fn keys(&self) -> Vec<PublicKey> {
        let store = self.store();
        let records = store.pairings.hub_monitors.records();
        let key = |record: &HubMonitor| PublicKey::from_bytes(*record.public_key.as_bytes());
        records.iter().map(key).collect()
    }

    /// The name the hub monitor with `key` is remembered by, or its key's
    /// fingerprint when it is not remembered.
    fn name(&self, key: &PublicKey) -> String {
        let stored = StoredKey::new(*key.as_bytes());
        let hubs = self.hubs();
        let found = hubs.into_iter().find(|hub| hub.public_key == stored);
        found.map_or_else(|| key.fingerprint(), |hub| display_name(&hub.name))
    }

    /// Every remembered hub monitor's record.
    fn hubs(&self) -> Vec<HubMonitor> {
        self.store().pairings.hub_monitors.records().to_vec()
    }

    /// Whether the hub monitor with `key` is remembered now.
    fn knows(&self, key: &PublicKey) -> bool {
        let key = StoredKey::new(*key.as_bytes());
        let store = self.store();
        let records = store.pairings.hub_monitors.records();
        records.iter().any(|record| record.public_key == key)
    }

    /// Forgets the hub monitor with `key`: its record, if it had one.
    fn forget(&self, key: &PublicKey) -> io::Result<Option<HubMonitor>> {
        let key = StoredKey::new(*key.as_bytes());
        let mut forgotten = None;
        self.change(|pairings| {
            forgotten = pairings.hub_monitors.remove(&key);
            Ok(())
        })?;
        Ok(forgotten)
    }

    /// Remembers `hub`, which has just paired, at `now` in seconds since
    /// the Unix epoch. A hub monitor already remembered is replaced; none
    /// is evicted (P17).
    fn pin(&self, hub: &Introduction, now: u64) -> io::Result<()> {
        let record = HubMonitor {
            public_key: StoredKey::new(*hub.key()),
            name: display_name(hub.name()),
            paired_at: now,
            last_linked_at: None,
        };
        self.change(|pairings| {
            pairings.hold = false;
            pairings.hub_monitors.insert(record).map_err(|_| full())
        })
    }

    /// Whether the store records a hold, which only the upgrade restart
    /// has kept by the time the links start (#509).
    fn held(&self) -> bool {
        self.store().pairings.hold
    }

    /// Records whether the relay is on hold, which only its upgrade restart
    /// keeps (#509).
    fn hold(&self, hold: bool) -> io::Result<()> {
        self.change(|pairings| {
            pairings.hold = hold;
            Ok(())
        })
    }

    /// Records that the hub monitor with `key` linked at `now`, under the
    /// name its Hello suggests.
    fn linked(&self, key: &PublicKey, name: &str, now: u64) -> io::Result<()> {
        let key = StoredKey::new(*key.as_bytes());
        self.change(|pairings| {
            let records = pairings.hub_monitors.records();
            let Some(record) = records.iter().find(|record| record.public_key == key) else {
                return Ok(());
            };
            let mut record = record.clone();
            record.last_linked_at = Some(now);
            record.name = display_name(name);
            pairings.hub_monitors.insert(record).map_err(|_| full())
        })
    }

    /// Applies `change` and writes the result; a change that fails, or is
    /// not written, is not kept.
    fn change(&self, change: impl FnOnce(&mut RelayPairings) -> io::Result<()>) -> io::Result<()> {
        let mut store = self.store();
        let mut pairings = store.pairings.clone();
        change(&mut pairings)?;
        pairing::save_hub_monitors(&store.files, &pairings)?;
        store.pairings = pairings;
        store.tell();
        Ok(())
    }
}

fn full() -> io::Error {
    io::Error::other(format!(
        "this relay already remembers {} hub monitors",
        pairing::MAX_PAIRINGS
    ))
}

/// What every connection's end is made from.
struct Relay {
    identity: StaticKey,
    hello: Hello,
    invitations: Invitations,
    remembered: Remembered,
    authority: Consent,
    /// The number the next connection is known by.
    connections: AtomicU64,
    sessions: Sessions,
    embedding: Embedding,
    /// The places of connections that have not authenticated yet.
    door: Door,
    /// The connections that failed before authentication (R8, R12).
    unauthenticated: Arc<Mutex<Unauthenticated>>,
    /// The clock every connection's link runs on.
    clock: LinkClock,
}

impl Relay {
    fn unauthenticated(&self) -> MutexGuard<'_, Unauthenticated> {
        self.unauthenticated
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// The relay's one [`Authority`], shared by its connections and its
/// screen.
#[derive(Clone)]
struct Consent {
    authority: Arc<Mutex<Authority>>,
    /// The clock the moments it records are read from.
    clock: LinkClock,
    /// How many times it has been locked or waited for, so that a test
    /// knows a thread waits on it.
    #[cfg(test)]
    asked: Arc<AtomicU64>,
}

impl Consent {
    fn new(authority: Authority, clock: LinkClock) -> Self {
        Self {
            authority: Arc::new(Mutex::new(authority)),
            clock,
            #[cfg(test)]
            asked: Arc::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Authority> {
        #[cfg(test)]
        self.asked.fetch_add(1, Ordering::Relaxed);
        // Each decision is whole before the lock is let go.
        self.authority
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Now on the wall clock, in seconds since the Unix epoch.
    fn wall(&self) -> u64 {
        self.clock.wall()
    }
}

/// The sessions an established link is told of: discovery of the relay's
/// home, started for each link, and the session the relay runs in, which
/// is never advertised.
pub(crate) struct Sessions {
    pub(crate) own: Option<SessionId>,
    pub(crate) discover: Box<dyn Fn() -> Discovery + Send + Sync>,
}

/// The relay's links: its listeners, one per address, accepting on a
/// thread of their own until this is dropped.
pub(crate) struct Links {
    invitations: Invitations,
    remembered: Remembered,
    authority: Consent,
    stopping: Arc<AtomicBool>,
    /// Gives what it accepted with, and on, once it has stopped accepting.
    acceptor: Option<Receiver<Accepted>>,
    /// How long a stop waits for the connections to end.
    limit: Duration,
    /// The connections' clock, which the tests move on.
    clock: LinkClock,
    /// What the tests read of the connections that failed before
    /// authentication.
    #[cfg(test)]
    unauthenticated: Arc<Mutex<Unauthenticated>>,
    /// The places the tests read of connections that have not
    /// authenticated.
    #[cfg(test)]
    door: Door,
}

/// The listeners, and the connections whose threads had not ended when
/// their acceptor stopped.
type Accepted = (Vec<LinkListener>, Vec<Connected>);

impl Links {
    /// Starts accepting on `listeners`. `identity` is the relay's identity
    /// key, `name` the name it suggests, `remembered` its hub monitors,
    /// `sessions` what each link is told of and `embedding` what each
    /// session stream's client is made from.
    pub(crate) fn start(
        listeners: Vec<LinkListener>,
        identity: StaticKey,
        name: &str,
        remembered: Remembered,
        sessions: Sessions,
        embedding: Embedding,
    ) -> Self {
        let introduction = Introduction::new(*identity.public().as_bytes(), name)
            .expect("a name cut to 64 bytes fits");
        let invitations = Invitations::new(introduction);
        remembered.told(&invitations);
        let clock = LinkClock::default();
        let authority = Consent::new(Authority::starting(remembered.held()), clock.clone());
        let unauthenticated = Arc::new(Mutex::new(Unauthenticated::new(moved())));
        let door = Door::default();
        let limit = stop::limit(&embedding.limits);
        let relay = Arc::new(Relay {
            identity,
            hello: largest(name, embedding.limits.wire_frame_bytes),
            invitations: invitations.clone(),
            remembered: remembered.clone(),
            authority: authority.clone(),
            connections: AtomicU64::default(),
            sessions,
            embedding,
            unauthenticated: Arc::clone(&unauthenticated),
            door: door.clone(),
            clock: clock.clone(),
        });
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopping);
        let (accepted, acceptor) = mpsc::channel();
        thread::spawn(move || {
            let connections = accept(&listeners, &stop, &relay);
            let _ = accepted.send((listeners, connections));
        });
        Self {
            invitations,
            remembered,
            authority,
            stopping,
            acceptor: Some(acceptor),
            limit,
            clock,
            #[cfg(test)]
            unauthenticated,
            #[cfg(test)]
            door,
        }
    }

    /// The relay's link invitation, which its user mints and cancels.
    pub(crate) fn invitations(&self) -> &Invitations {
        &self.invitations
    }

    /// What the screen shows of the relay's links.
    pub(crate) fn shown(&self) -> Shown {
        let now = self.clock.wall();
        self.authority
            .lock()
            .shown_at(now, climon2_platform::presentation::utc_offset)
    }

    /// The relay's user cuts the link, and the relay goes on hold (U8):
    /// nothing happens while no hub monitor is linked.
    pub(crate) fn cut(&self) {
        let cut = self.authority.lock().cut(self.clock.wall());
        if cut {
            self.held(true);
        }
    }

    /// The relay's user accepts links again (U9): nothing happens while the
    /// relay is not on hold.
    pub(crate) fn accept(&self) {
        let accepted = self.authority.lock().accept(self.clock.wall());
        if accepted {
            self.held(false);
        }
    }

    /// The hub monitors the relay remembers (STO-07).
    pub(crate) fn remembered(&self) -> Vec<HubMonitor> {
        self.remembered.hubs()
    }

    /// The relay's user forgets the hub monitor with `key` (RT12, ST8):
    /// its record goes, and its link closes now as "not paired". The
    /// relay's consent is held throughout, so no Hello of that hub monitor
    /// is admitted part-way through (#507).
    pub(crate) fn forget(&self, key: &PublicKey) {
        let wall = self.clock.wall();
        let mut authority = self.authority.lock();
        if let Some(hub) = delete(&self.remembered, &mut authority, key, wall) {
            authority.forget(key, &hub.name, wall);
        }
    }

    /// The relay's user minted an invitation (RT10).
    pub(crate) fn minted(&self) {
        self.authority.lock().minted();
    }

    /// Records `line` as an event line now.
    pub(crate) fn note(&self, line: &str) {
        self.authority.lock().event(self.clock.wall(), line);
    }

    /// The relay restarts for an upgrade (#509): every link closes as
    /// "restarting for an upgrade", a connection with no link yet just
    /// ends, and once every connection's thread has ended, each stream's
    /// client left, or the relay has given up on it, the listeners come
    /// back, still bound. A dial made meanwhile waits in its listener's
    /// queue.
    pub(crate) fn restart(mut self) -> io::Result<Vec<LinkListener>> {
        self.authority.lock().restart();
        self.end()
            .ok_or_else(|| io::Error::other("the relay's acceptor failed"))
    }

    /// Stops accepting and waits for every connection's thread to end, or
    /// gives up on it (#1275); the listeners, unless the acceptor failed
    /// or the relay's links were ended before.
    fn end(&mut self) -> Option<Vec<LinkListener>> {
        let acceptor = self.acceptor.take()?;
        self.stopping.store(true, Ordering::Relaxed);
        let patience = Patience::new(&self.clock, self.limit);
        let mut accepted = Err(TryRecvError::Empty);
        let ended = patience.wait(|| {
            accepted = acceptor.try_recv();
            !matches!(accepted, Err(TryRecvError::Empty))
        });
        if !ended {
            tracing::warn!("relay ends without waiting longer for its acceptor");
        }
        let (listeners, connections) = accepted.ok()?;
        patience.end(connections);
        Some(listeners)
    }

    /// Records the hold, for the upgrade restart to keep (#509).
    fn held(&self, hold: bool) {
        if let Err(error) = self.remembered.hold(hold) {
            tracing::error!(%error, hold, "relay cannot record its hold");
        }
    }
}

/// The Hello this relay states, under `name`: the longest record it
/// accepts is `relay.limits.payload.wire_frame_bytes`, `largest`.
fn largest(name: &str, largest: u32) -> Hello {
    Hello::new(env!("CARGO_PKG_VERSION"), name, largest)
        .and_then(|hello| hello.listing(CAPABILITIES))
        .expect("this release's Hello is valid")
}

/// The link capabilities this relay lists: `yield-v1`, which carries Yield
/// and Retake (#1312; ADR 0019).
const CAPABILITIES: [&str; 1] = [climon2_link::client::YIELD];

impl Drop for Links {
    /// Every link closes as "relay stopping", and the listener closes once
    /// the acceptor has seen the relay stop and every connection's thread
    /// has ended, or the relay has given up on it. After a restart there is
    /// nothing left to end.
    fn drop(&mut self) {
        self.authority.lock().stop();
        self.end();
    }
}

/// Accepts on every one of `listeners` until the relay stops, giving each
/// connection a thread; the connections whose threads have not ended.
fn accept(listeners: &[LinkListener], stopping: &AtomicBool, relay: &Arc<Relay>) -> Vec<Connected> {
    let mut connections = Vec::new();
    while !stopping.load(Ordering::Relaxed) {
        let next = LinkListener::accept_any(listeners, ACCEPT_TICK);
        connections.extend(accepted(next, relay));
        connections.retain(|connection: &Connected| !connection.ended());
        let links = || relay.authority.lock().described();
        relay.unauthenticated().tick(moved(), links);
        #[cfg(feature = "test-hooks")]
        crate::hooks::long_kept();
    }
    connections
}

/// Gives an accepted connection its thread while a place is free for a
/// connection that has not authenticated, and closes it at once, with
/// nothing sent, while none is; rests after the listener failed.
fn accepted(accepted: io::Result<LinkStream>, relay: &Arc<Relay>) -> Option<Connected> {
    match accepted {
        Ok(stream) => admitted(stream, relay),
        Err(error) => {
            if let Some(rest) = rest(&error) {
                tracing::warn!(%error, "relay cannot accept a connection");
                relay.clock.rest(rest);
            }
            None
        }
    }
}

/// The thread of `stream`, a connection just accepted, while a place is
/// free for a connection that has not authenticated; otherwise, or when
/// it is already gone and its peer's address cannot be read any more, it
/// closes at once, with nothing sent, and is counted as unauthenticated
/// (R8).
fn admitted(stream: LinkStream, relay: &Arc<Relay>) -> Option<Connected> {
    let address = stream.peer_address().ok();
    let (Some(place), Some(address)) = (relay.door.enter(), address) else {
        relay.unauthenticated().failed(address);
        return None;
    };
    let relay = Arc::clone(relay);
    let admitted = relay.embedding.admitting.connection();
    let running = StillRunning::default();
    let said = running.clone();
    let thread = thread::spawn(move || {
        connection(stream, address, &relay, &admitted, place, &said);
    });
    Some(Connected { thread, running })
}

/// How long to rest after a failed accept: not at all when nothing arrived
/// in time, and briefly when the listener itself failed.
fn rest(error: &io::Error) -> Option<Duration> {
    (error.kind() != io::ErrorKind::TimedOut).then_some(ACCEPT_REST)
}

/// Runs the relay's end of one connection from `address` to its end, then
/// stops every session stream's client and waits until each is cleaned up
/// and joined, however long that takes: what has not ended still holds what
/// admission counts for it. `running` says all along what that is, for a
/// relay that stops (#1275). `admitted` holds the connection's socket and
/// buffers in admission, and `place` its place until its link is
/// established.
fn connection(
    stream: LinkStream,
    address: SocketAddr,
    relay: &Relay,
    admitted: &Connection,
    mut place: Place,
    running: &StillRunning,
) {
    let number = relay.connections.fetch_add(1, Ordering::Relaxed);
    let remembered = relay.remembered.keys();
    let end = RelayEnd::new(Revisions::published(), relay.invitations.clone());
    let end = end.linking(relay.identity.clone(), remembered, relay.hello.clone());
    let (remembered, authority) = (relay.remembered.clone(), relay.authority.clone());
    // The monitor instance the connection's Hello states names each of
    // its streams' library logs (#746) and its records in the relay's log.
    let instance = Arc::<OnceLock<MonitorInstance>>::default();
    let stated = Arc::clone(&instance);
    let from = (number, address);
    let mut end = end.admitting(move |hub, monitor| {
        let _ = stated.set(monitor);
        admission(&remembered, &authority, from, hub, monitor)
    });
    let mut held = Held::new(number, address, Arc::clone(&instance));
    let mut advertising = None;
    let mut streams = Streams::new(&relay.embedding, admitted.id()).of(instance);
    limited(&stream);
    let clear = Arc::<AtomicBool>::default();
    let working = || relay.clock.working();
    let doing = Doing::new(&working, "accepting the connection");
    let between = |end: &mut RelayEnd| {
        #[cfg(feature = "test-hooks")]
        crate::hooks::link_kept(end.quiet(), held.monitor.get());
        doing.turn("recording the link");
        held.lapsed(end, &doing);
        keep(end, relay, &mut held)?;
        if let Link::Established(peer) = end.link() {
            streams.carrying(&peer.shared, peer.hello.largest_record());
        }
        place.settled(held.key.is_some());
        doing.turn("advertising sessions");
        let next = advertise(end, &relay.sessions, &mut advertising);
        doing.turn("serving session streams");
        let heard = (end.records(), end.violations());
        held.violated(&relay.authority, heard.1.len());
        let mut paced = Paced::new(end, clear.load(Ordering::Relaxed));
        let mut counted = Counted {
            outbox: &mut paced,
            counters: &mut held.counters,
        };
        let sent = stream_sessions(
            heard,
            &mut counted,
            &mut streams,
            advertising.as_ref(),
            relay.clock.instant(),
        );
        running.still(streams.running());
        doing.turn("asking the relay's consent");
        held.sessions(&relay.authority, serving(advertising.as_ref(), &streams));
        Ok(ordered(end, &relay.authority, number).unwrap_or([next, Next::Step][usize::from(sent)]))
    };
    let unsent = relay.embedding.unsent_bytes;
    let mut wire = Wire::new(stream, unsent, Arc::clone(&clear), relay.clock.clone());
    let mut noted = Noted::new(&mut wire, &doing);
    if let Err(error) = drive(&mut end, &mut noted, &mut System, between) {
        tracing::error!(%error, "relay cannot remember a hub monitor");
    }
    // The connection's place is free and its link's end is told once the
    // link is over, before its socket lingers for the hub monitor's end
    // (#549): a monitor that reads nothing is not linked while it lingers.
    place.authenticated();
    let waited = over(&end, relay, number, address);
    logs::link_lost(waited.as_deref(), noted.cause());
    forsaken(end.link(), relay, held.key);
    // Every client is asked to part before the socket lingers: a Yield a
    // client owes its session is with the library before a newer link of
    // the same hub monitor, already up, can have a Retake answered late
    // for want of it (#1312).
    streams.close();
    wire.finish();
    held.counted(&end, &wire, relay);
    while !streams.idle() {
        running.still(streams.running());
        streams.serve(&mut Over, relay.clock.instant());
        relay.clock.rest(TICK);
    }
}

/// Keeps at most [`turns::UNSENT`] of what `stream` has written but not
/// sent in the system's buffer; a socket that cannot is logged, and keeps
/// what it has not sent.
fn limited(stream: &LinkStream) {
    if let Err(error) = stream.limit_unsent(turns::UNSENT) {
        tracing::warn!(%error, "the link's socket keeps what it has not sent");
    }
}

/// Deletes the remembered hub monitor with `key` at `wall`, while the
/// relay's consent `authority` is held: its record, if it had one. A store
/// that cannot be written is logged and told as an event line.
fn delete(
    remembered: &Remembered,
    authority: &mut Authority,
    key: &PublicKey,
    wall: u64,
) -> Option<HubMonitor> {
    remembered.forget(key).unwrap_or_else(|error| {
        tracing::error!(%error, "relay cannot forget a hub monitor");
        let line = format!("cannot forget {}: {error}", key.fingerprint());
        authority.event(wall, &line);
        None
    })
}

/// A link that the hub monitor with `key` closed as "forgotten by the hub
/// monitor": the relay deletes its entry for it, and an event line says so
/// (ST9; #507).
fn forsaken(link: &Link<RelayClose, HubClose>, relay: &Relay, key: Option<PublicKey>) {
    let (Link::Ended(Ended::Closed(HubClose::Forgotten)), Some(key)) = (link, key) else {
        return;
    };
    let wall = relay.clock.wall();
    let mut authority = relay.authority.lock();
    if let Some(hub) = delete(&relay.remembered, &mut authority, &key, wall) {
        let (name, print) = (display_name(&hub.name), key.fingerprint());
        let line = format!("{name} {print} forgot this relay; its pairing is deleted");
        authority.event(wall, &line);
    }
}

/// What answers the Hello of the monitor `monitor` of the hub home `hub` on
/// connection `number` from `from`: "not paired" once that home is forgotten, though it
/// was remembered when its connection began, and otherwise the relay's
/// consent. It is decided under
/// the consent's lock, which a forget holds while it forgets, so a Hello
/// that arrives during a forget is judged once the forget is done (#507).
/// A refusal by the consent is recorded.
fn admission(
    remembered: &Remembered,
    authority: &Consent,
    (number, from): (u64, SocketAddr),
    hub: &PublicKey,
    monitor: MonitorInstance,
) -> Option<RelayClose> {
    let mut consent = authority.lock();
    if !remembered.knows(hub) {
        return Some(RelayClose::NotPaired);
    }
    let refusal = consent.admit(number, *hub, monitor, now());
    if let Some(reason) = refusal {
        // Recorded under the name the relay remembers it by (R6, R9).
        let wall = authority.wall();
        consent.refused(hub, &remembered.name(hub), from, reason, wall);
    }
    refusal
}

/// Connection `number` from `from` is over as `end` says: the relay's
/// consent learns how its link ended, of a pairing attempt that failed,
/// and of a hub monitor that could not link, sharing no link revision.
/// The name of the hub home the relay waits for from now on, if this was
/// its last link, lost.
fn over(end: &RelayEnd, relay: &Relay, number: u64, from: SocketAddr) -> Option<String> {
    let wall = relay.clock.wall();
    let mut authority = relay.authority.lock();
    let waited = authority.ended(number, end.link(), wall);
    if let PairingRun::Failed { counted: true } = end.pairing() {
        let left = match relay.invitations.invitation(now()) {
            Invitation::Live { attempts_left, .. } => attempts_left,
            _ => 0,
        };
        authority.failed(from, left, wall);
    }
    if let Opening::Incompatible { theirs } = end.opening() {
        let theirs = theirs.clone();
        authority.incompatible(Incompatible { from, theirs }, wall);
    }
    waited
}

/// Between two steps of a connection: a link the relay's consent says
/// must close is closed with its reason, and the next step sends the
/// Close; a connection with no link yet just stops.
fn ordered(end: &mut RelayEnd, authority: &Consent, connection: u64) -> Option<Next> {
    let reason = authority.lock().order(connection)?;
    Some(match end.close(reason) {
        Ok(()) => Next::Step,
        Err(_) => Next::Stop,
    })
}

/// The link once it has ended: nothing more is sent.
struct Over;

impl Outbox for Over {
    fn send(&mut self, _: &RelayRecord) -> Result<(), climon2_link::Refused> {
        Err(climon2_link::Refused::NotLinked)
    }
}

/// Between two steps of a connection, at `now`: what the hub monitor sent
/// on session streams, its `records` and the streams it broke a rule of, is
/// acted on, against the sessions advertised to it, and each stream is
/// served through `outbox`. Whether that gave the link something to send.
fn stream_sessions(
    (records, broken): (Vec<HubRecord>, Vec<u32>),
    outbox: &mut dyn Outbox,
    streams: &mut Streams<'_>,
    advertising: Option<&Advertising>,
    now: Instant,
) -> bool {
    let advertised = |id: &SessionId| {
        let advertising = advertising?;
        advertising.advertiser.advertised(id).cloned()
    };
    streams.hear(records, advertised, outbox);
    streams.broken(broken);
    streams.serve(outbox, now)
}

/// What one connection has made known so far: to the store, that its hub
/// monitor paired and linked, and to the relay's consent, how it is shown
/// and the sessions it has open.
struct Held {
    connection: u64,
    /// Where it comes from, unauthenticated.
    address: SocketAddr,
    /// The key of the hub monitor it linked, once it has, and its name.
    key: Option<PublicKey>,
    linked: Option<String>,
    /// The monitor instance its Hello stated, once it has.
    monitor: Arc<OnceLock<MonitorInstance>>,
    sessions: Serving,
    /// What its link did (R11).
    counters: Counters,
}

impl Held {
    fn new(connection: u64, address: SocketAddr, monitor: Arc<OnceLock<MonitorInstance>>) -> Self {
        Self {
            connection,
            address,
            key: None,
            linked: None,
            monitor,
            sessions: Serving::default(),
            counters: Counters::default(),
        }
    }

    /// The hub monitor broke a rule of `streams` session streams (R6).
    fn violated(&mut self, authority: &Consent, streams: usize) {
        if streams > 0 {
            self.counters.violations += streams as u64;
            let wall = authority.wall();
            authority
                .lock()
                .violated(self.connection, "stream violation", wall);
        }
    }

    /// Records each silence of the link `end` holds that was too long, with
    /// what its thread was `doing` (#740).
    fn lapsed(&self, end: &mut RelayEnd, doing: &Doing<'_>) {
        for lapse in end.lapses() {
            logs::link_lapsed(self.linked.as_deref(), &self.monitor(), doing.lapsed(lapse));
        }
    }

    /// The connection is over as `end` says, over `wire`: a link that was
    /// established leaves its counters (R11); a connection that proved
    /// nothing is counted as unauthenticated (R8).
    fn counted(&mut self, end: &RelayEnd, wire: &Wire, relay: &Relay) {
        self.counters.sent = wire.sent;
        self.counters.received = wire.received;
        if let Some(hub) = &self.linked {
            self.counters.record(hub, &self.monitor(), end.link());
        }
        let linked = self.linked.is_some();
        if counters::unauthenticated(end.opening(), end.pairing(), end.link(), linked) {
            relay.unauthenticated().failed(Some(self.address));
        }
    }

    /// The monitor instance the connection's Hello stated: a link is
    /// established only once it has.
    fn monitor(&self) -> MonitorInstance {
        *self.monitor.get().unwrap_or(&MonitorInstance::RELAY)
    }

    /// The relay's consent learns the sessions served and open now, when
    /// they change.
    fn sessions(&mut self, authority: &Consent, sessions: Serving) {
        if sessions != self.sessions {
            self.sessions.clone_from(&sessions);
            authority.lock().sessions(self.connection, sessions);
        }
    }
}

/// Between two steps of a connection: a hub monitor that has just paired
/// is remembered before the relay's confirmation is sent, and replaces any
/// current link (U11); the first moment a link is established is recorded
/// and shown (U13, U15). The step that pairs also closes the connection,
/// so no later step sees it paired. A store that refuses to remember a
/// pairing fails it; one that refuses to record a link costs only the
/// record, and the link is kept (#778, item 8).
fn keep(end: &RelayEnd, relay: &Relay, held: &mut Held) -> io::Result<()> {
    let wall = relay.clock.wall();
    refused_if_full(end, relay, wall);
    if let PairingRun::Paired(hub) = end.pairing() {
        relay.remembered.pin(hub, wall)?;
        let key = PublicKey::from_bytes(*hub.key());
        let name = display_name(hub.name());
        relay.authority.lock().paired(key, &name, now(), wall);
    }
    if let (Link::Established(peer), None) = (end.link(), held.key) {
        let recorded = relay.remembered.linked(&peer.key, peer.hello.name(), wall);
        if let Err(error) = recorded {
            let line = logs::link_unrecorded(&display_name(peer.hello.name()), &error);
            relay.authority.lock().event(wall, &line);
        }
        let linked = Linked {
            name: display_name(peer.hello.name()),
            fingerprint: peer.key.fingerprint(),
            address: held.address,
            since: wall,
            release: display_name(peer.hello.release()),
        };
        held.linked = Some(linked.name.clone());
        let named = linked.clone();
        let monitors = relay.authority.lock().linked(held.connection, named, wall);
        logs::link_up(&linked, &held.monitor(), monitors, revision(end.opening()));
        held.key = Some(peer.key);
    }
    Ok(())
}

/// The link revision a connection whose opening exchange ended as
/// `opening` continues in; none before it opened.
fn revision(opening: &Opening) -> Option<u16> {
    match opening {
        Opening::Opened(opened) => Some(opened.revision),
        _ => None,
    }
}

/// What the relay's screen shows of the sessions `advertising` serves and
/// `streams` has open: none while no link advertises, and how many live
/// sessions are not served for want of room (#412, item 3).
fn serving(advertising: Option<&Advertising>, streams: &Streams<'_>) -> Serving {
    let advertiser = advertising.map(|advertising| &advertising.advertiser);
    Serving {
        served: advertiser.map(Advertiser::served).unwrap_or_default(),
        open: streams.sessions(),
        unserved: advertiser.map_or(0, Advertiser::unserved),
    }
}

/// A pairing `end` refused because the relay is full is an event line at
/// `wall` (PAIR-09).
fn refused_if_full(end: &RelayEnd, relay: &Relay, wall: u64) {
    if end.pairing() != &PairingRun::Full {
        return;
    }
    let refused = format!(
        "refused a pairing: this relay remembers {} hub monitors; forget one first",
        pairing::MAX_PAIRINGS
    );
    relay.authority.lock().event(wall, &refused);
}

/// One link's advertisement: its discovery and what it has advertised.
struct Advertising {
    discovery: Discovery,
    advertiser: Advertiser,
}

impl Advertising {
    /// Advertises over `end` what discovery found since the last call, at
    /// most one change per session, once stream 0 has sent everything
    /// queued before; until then what discovery finds waits, so the relay
    /// keeps at most one pending change per session (ADV-06, W17).
    /// [`Next::Step`] when that queued a record, so it goes out at once.
    fn tell(&mut self, end: &mut RelayEnd) -> Next {
        if end.control_queued() {
            return Next::Wait;
        }
        let held = self.advertiser.held();
        let heard = self.discovery.heard();
        let advertisements = heard
            .into_iter()
            .flat_map(|heard| self.advertisements(heard));
        let changes = coalesced(advertisements.collect(), |id| held.contains(&id));
        let next = [Next::Wait, Next::Step][usize::from(!changes.is_empty())];
        for advertisement in changes {
            self.send(end, advertisement, &held);
        }
        next
    }

    /// Sends `advertisement`. A session longer than the hub monitor
    /// accepts is not advertised, and one the hub monitor held, as `held`
    /// says, is withdrawn.
    fn send(
        &mut self,
        end: &mut RelayEnd,
        advertisement: Advertisement,
        held: &BTreeSet<[u8; 16]>,
    ) {
        let session = concerned(&advertisement);
        match end.send(&RelayRecord::Advertisement(advertisement)) {
            Ok(()) => {}
            Err(climon2_link::Refused::TooLong) => self.too_long(end, session, held),
            Err(refused) => tracing::warn!(?refused, "relay cannot advertise a session"),
        }
    }

    /// The link would not take the advertisement of `session`, if it
    /// concerns one, as longer than the hub monitor accepts: it is not
    /// advertised, and withdrawn if the hub monitor held it, as `held`
    /// says. Only a Session record can be that long.
    fn too_long(
        &mut self,
        end: &mut RelayEnd,
        session: Option<[u8; 16]>,
        held: &BTreeSet<[u8; 16]>,
    ) {
        let Some(id) = session else {
            return;
        };
        tracing::warn!("a session is too long for the hub monitor to accept");
        self.advertiser.unsendable(id);
        if held.contains(&id) {
            let _ = end.send(&RelayRecord::Advertisement(Advertisement::Withdrawn(id)));
        }
    }

    fn advertisements(&mut self, heard: Heard) -> Vec<Advertisement> {
        match heard {
            Heard::Found(found) => self.advertiser.found(found).into_iter().collect(),
            Heard::Passed { complete } => self.advertiser.passed(complete),
        }
    }
}

/// Between two steps of a connection: while its link is established, what
/// discovery found since the last step is advertised. Discovery starts
/// with the link and stops when it ends, so a connection that never links
/// touches no session daemon (X12).
fn advertise(
    end: &mut RelayEnd,
    sessions: &Sessions,
    advertising: &mut Option<Advertising>,
) -> Next {
    if !matches!(end.link(), Link::Established(_)) {
        *advertising = None;
        return Next::Wait;
    }
    let advertising = advertising.get_or_insert_with(|| Advertising {
        discovery: (sessions.discover)(),
        advertiser: Advertiser::holding(sessions.own.clone(), crate::advertise::most()),
    });
    advertising.tell(end)
}

/// The time now on the clock the relay's long timers run on (R8, R12):
/// this process's, moved on in a test build as `hooks::long_time` says, so
/// that a packaged scenario can wait out a minute or a day.
fn moved() -> Time {
    let system = clock::monotonic();
    #[cfg(feature = "test-hooks")]
    let system = crate::hooks::long_time(system);
    Time::since_start(system)
}

/// The operating system's generator, which is all the link code draws on.
pub(crate) struct System;

impl Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        randomness::fill(bytes).expect("the operating system's generator gives bytes");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1312: the relay's Hello lists the `yield-v1` link capability, and
    /// nothing else, with the name and the ceiling it is given.
    #[test]
    fn the_relays_hello_lists_the_yield_capability() {
        let hello = largest("forge", 16_384);
        let listed: Vec<&str> = hello.capabilities().iter().map(String::as_str).collect();
        assert_eq!(listed, ["yield-v1"]);
        assert_eq!((hello.name(), hello.largest_record()), ("forge", 16_384));
    }
    use crate::advertise::{
        Found,
        tests::{id, live},
    };
    use crate::authority::State;
    use bounded::{Refusals, Stopping, drive};
    use climon2_link::Carrier;
    use climon2_link::{HubEnd, HubRecord, HubStream, Invitation, OpenStream, Pin, RelayStream};
    use climon2_platform::link_socket;
    use climon2_test_net::{OwnPort, listens};
    use climon2_test_term::give_up::wait_for;
    use std::{net::Ipv4Addr, sync::mpsc::Sender, thread::JoinHandle};

    const WAIT: Duration = Duration::from_secs(20);

    mod refused {
        //! STO-09, the relay's half (#787; resolution #778, item 8): what a store
        //! that refuses a write costs. The link-up write of the last-linked time
        //! and the hub monitor's name never costs the link; the write that
        //! remembers a hub monitor that pairs still fails the pairing.
        //!
        //! The test makes the refusal: a folder that is not empty stands where
        //! `hub-monitors.json` belongs, which no platform replaces with a file. On
        //! Windows the relay first retries for the key store's one second.

        use super::*;

        /// From now on the store of `relay` refuses every write of what it
        /// remembers. The relay read that file once, at its start.
        fn refuse_writes(relay: &Running) {
            let file = relay._folder.path().join("links").join("hub-monitors.json");
            let _ = std::fs::remove_file(&file);
            std::fs::create_dir(&file).unwrap();
            std::fs::write(file.join("held"), b"x").unwrap();
        }

        /// STO-09: a relay whose link-up write is refused keeps the link. The link
        /// is shown and is the hub monitor's to end; the refusal is one event line
        /// and one warning in the log, naming the hub monitor and the file; and
        /// the relay goes on with the name and the last-linked time it had.
        #[test]
        fn sto_09_a_refused_link_up_write_keeps_the_link_and_is_logged() {
            crate::tests::everywhere();
            let relay = running();
            let (own, _) = relay.pair(relay.mint(), "write-refused-laptop");
            refuse_writes(&relay);

            let linked = || matches!(relay.links.shown().state, State::Linked(..));
            let link = relay.link_until(own, "write-refused-laptop-2", linked);

            assert_eq!(link, Link::Ended(Ended::Left(HubClose::Disconnected)));
            let events = relay.links.shown().events;
            let refusal =
                " cannot record the link with write-refused-laptop-2: cannot replace key file ";
            let refusals = events.iter().filter(|line| line.contains(refusal));
            assert_eq!(refusals.count(), 1, "{events:?}");
            let up = " linked to write-refused-laptop-2 ";
            assert!(events.iter().any(|line| line.contains(up)), "{events:?}");
            let [hub] = relay.links.remembered().try_into().unwrap();
            assert_eq!(hub.name, "write-refused-laptop");
            assert_eq!(hub.last_linked_at, None);
            let warned: Vec<String> = crate::tests::everywhere()
                .lines()
                .filter(|line| line.contains("relay cannot record a link; the link is kept"))
                .filter(|line| line.contains("write-refused-laptop-2"))
                .map(str::to_owned)
                .collect();
            assert_eq!(warned.len(), 1, "{warned:?}");
            assert!(warned[0].contains("WARN"), "{warned:?}");
            assert!(warned[0].contains("hub-monitors.json"), "{warned:?}");
        }

        /// #1268: a test whose relay cannot record a pairing fails there and
        /// says so. PAIR-08 and HOME-06 waited for ever for a new pairing to
        /// replace the old links.
        #[test]
        #[should_panic(expected = "the store refused a write")]
        fn a_test_whose_pairing_is_not_recorded_fails_at_once() {
            let relay = running();
            refuse_writes(&relay);
            relay.pair(relay.mint(), "laptop");
        }

        /// STO-09: a refused write while pairing still fails the pairing. The hub
        /// monitor never learns it paired, the relay remembers nobody, and a dial
        /// with the key that tried is not paired.
        #[test]
        fn sto_09_a_refused_write_while_pairing_fails_the_pairing() {
            let relay = running();
            refuse_writes(&relay);

            let own = key();
            let introduction = Introduction::new(*own.public().as_bytes(), "laptop").unwrap();
            let mut hub = HubEnd::pair(Revisions::published(), relay.mint(), introduction);
            let driven = drive(&mut hub, &mut relay.dial(), &mut System, |_| Ok(Next::Wait));

            assert!(
                !matches!(hub.pairing(), PairingRun::Paired(_)),
                "{driven:?}: {:?}",
                hub.pairing()
            );
            assert!(relay.links.remembered().is_empty());
            assert!(!matches!(relay.links.shown().state, State::Linked(..)));
            let link = relay.link(own, "laptop");
            assert_eq!(link, Link::Ended(Ended::Closed(RelayClose::NotPaired)));
        }
    }

    mod several {
        //! Several monitors of one hub home over real links (#708; spec #705): the
        //! relay's links on loopback, with a stand-in hub monitor built from the
        //! link code's own hub end for each linked monitor. Each states a monitor
        //! instance of its own, as the monitors of one climon2 home do. Expectations
        //! come from the relay admission resolution (#684, A2-A10) and the link
        //! revision 1 resolution (#687, R5-R7).

        use super::*;
        use std::sync::atomic::AtomicUsize;

        fn instance(byte: u8) -> MonitorInstance {
            MonitorInstance::from_bytes([byte; 16])
        }

        fn left() -> Link<HubClose, RelayClose> {
            Link::Ended(Ended::Left(HubClose::Disconnected))
        }

        /// How many of `shown`'s event lines end with `text`.
        fn lines(shown: &Shown, text: &str) -> usize {
            let ends = |line: &&String| line.ends_with(text);
            shown.events.iter().filter(ends).count()
        }

        impl Running {
            /// The monitor `byte` of the hub home with `own` links, named
            /// "laptop", and holds its link.
            fn monitor(&self, own: &StaticKey, byte: u8) -> Holding {
                let holding = self.hold_as(own.clone(), "laptop", instance(byte));
                if !holding.linked() {
                    let (ended, shown) = (holding.held.join(), self.links.shown());
                    panic!(
                        "monitor {byte} did not link: {ended:?}
{shown:?}"
                    );
                }
                holding
            }

            /// `count` monitors of the hub home with `own`, from 1, each holding
            /// its link.
            fn monitors(&self, own: &StaticKey, count: u8) -> Vec<Holding> {
                (1..=count).map(|byte| self.monitor(own, byte)).collect()
            }

            /// The monitor `byte` of the hub home with `own` dials, and leaves as
            /// "hub monitor disconnected" if it is admitted; how its link ended.
            fn dials(&self, own: &StaticKey, byte: u8) -> Link<HubClose, RelayClose> {
                let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
                let hello = hello.from_monitor(instance(byte));
                let relay = self.identity.public();
                let mut hub = HubEnd::dialling(Revisions::published(), own.clone(), relay, hello);
                let leave = |hub: &mut HubEnd| {
                    let linked = matches!(hub.link(), Link::Established(_));
                    let left = linked && hub.close(HubClose::Disconnected).is_ok();
                    Ok([Next::Wait, Next::Step][usize::from(left)])
                };
                drive(&mut hub, &mut self.dial(), &mut System, leave).unwrap();
                hub.link().clone()
            }

            /// Waits until what the relay's screen would show is as `wanted` says.
            fn until(&self, wanted: impl Fn(&Shown) -> bool) -> Shown {
                wait_for("the relay's screen to show what the test wants", || {
                    let shown = self.links.shown();
                    wanted(&shown).then_some(shown)
                })
            }
        }

        /// How each of `linked` ended, once the relay ended it.
        fn ended(linked: Vec<Holding>) -> Vec<Link<HubClose, RelayClose>> {
            linked.into_iter().map(Holding::ended).collect()
        }

        /// HOME-04 (A2, A9) over real links: a monitor that states another monitor
        /// instance joins the linked one, whose link stays. When one of them ends
        /// the relay is still linked, with an event line and nothing else; only
        /// the last one's end leaves it unlinked.
        #[test]
        fn home_04_another_monitor_instance_joins_and_only_the_last_end_unlinks() {
            let relay = running();
            let (own, _) = relay.pair(relay.mint(), "laptop");
            let first = relay.monitor(&own, 1);
            let second = relay.monitor(&own, 2);
            relay.until(|shown| lines(shown, "(unauthenticated) · 2 monitors linked") == 1);

            assert_eq!(second.let_go(), left(), "it was not superseded");
            let ended = "link to laptop ended: hub monitor disconnected by its user";
            let still = format!("a {ended} · 1 monitor still linked");
            let shown = relay.until(|shown| lines(shown, &still) == 1);
            assert!(matches!(shown.state, State::Linked(..)), "{shown:?}");
            assert_eq!(first.let_go(), left(), "the first link stayed");
            let shown = relay.until(|shown| shown.state == State::Listening);
            assert_eq!(lines(&shown, ended), 1, "{shown:?}");
            assert_eq!(relay.remembered().len(), 1, "one remembered entry");
        }

        /// HOME-04 (A4, R5, R6) over real links: with 8 monitors of the hub home
        /// linked, a ninth is refused with "relay full", and an event line says
        /// so. One of the 8 that dials again supersedes its own connection and is
        /// not refused. Once one leaves, the ninth links.
        #[test]
        fn home_04_a_ninth_monitor_is_refused_as_relay_full_until_one_leaves() {
            let relay = running();
            let (own, _) = relay.pair(relay.mint(), "laptop");
            let mut linked = relay.monitors(&own, 8);
            assert_eq!(relay.dials(&own, 9), closed(RelayClose::Full));
            let refused = "(unauthenticated): relay full, 8 monitors linked";
            let shown = relay.until(|shown| lines(shown, refused) == 1);
            assert!(matches!(shown.state, State::Linked(..)), "{shown:?}");

            let again = relay.monitor(&own, 3);
            let third = linked.remove(2);
            assert_eq!(third.ended(), closed(RelayClose::Superseded));
            assert_eq!(relay.dials(&own, 9), closed(RelayClose::Full), "still 8");

            assert_eq!(linked.remove(0).let_go(), left());
            let ended = "ended: hub monitor disconnected by its user · 7 monitors still linked";
            relay.until(|shown| lines(shown, ended) == 1);
            let ninth = relay.monitor(&own, 9);
            assert_eq!(relay.dials(&own, 1), closed(RelayClose::Full), "8 again");
            for held in linked.into_iter().chain([again, ninth]) {
                assert_eq!(held.let_go(), left());
            }
        }

        /// HOME-06 (A7) over real links: a cut closes every link of the hub home
        /// as cut, and the hold refuses every one of its monitors; a forget closes
        /// every link as "not paired".
        #[test]
        fn home_06_a_cut_a_hold_and_a_forget_reach_every_linked_monitor() {
            let relay = running();
            let (own, _) = relay.pair(relay.mint(), "laptop");
            let linked = relay.monitors(&own, 3);
            relay.until(|shown| matches!(shown.state, State::Linked(..)));
            relay.links.cut();
            assert_eq!(ended(linked), vec![closed(RelayClose::Cut); 3]);
            for monitor in [1, 2, 4] {
                let refused = relay.dials(&own, monitor);
                assert_eq!(refused, closed(RelayClose::OnHold), "{monitor}");
            }

            relay.links.accept();
            let linked = relay.monitors(&own, 3);
            relay.links.forget(&own.public());
            assert_eq!(ended(linked), vec![closed(RelayClose::NotPaired); 3]);
            assert_eq!(relay.dials(&own, 1), closed(RelayClose::NotPaired));
            assert!(relay.remembered().is_empty());
        }

        /// HOME-06 (A7) over real links: a relay that stops closes every link of
        /// the hub home as "relay stopping", and one that restarts for an upgrade
        /// as "restarting for an upgrade".
        #[test]
        fn home_06_a_stop_and_an_upgrade_restart_close_every_linked_monitor() {
            let stopping = running();
            let (own, _) = stopping.pair(stopping.mint(), "laptop");
            let linked = stopping.monitors(&own, 3);
            drop(stopping.links);
            assert_eq!(ended(linked), vec![closed(RelayClose::Stopping); 3]);

            let restarting = running();
            let (own, _) = restarting.pair(restarting.mint(), "laptop");
            let linked = restarting.monitors(&own, 3);
            let _listener = restarting.links.restart().unwrap();
            assert_eq!(ended(linked), vec![closed(RelayClose::Restarting); 3]);
        }

        /// HOME-06 (A7, A8) over real links: a new pairing closes every link of
        /// the hub home it replaces as replaced. Until its reservation ends the
        /// relay admits every monitor of the newly paired home and nobody else,
        /// and while at least one of them is linked another hub home is busy.
        #[test]
        fn home_06_a_new_pairing_replaces_every_link_and_admits_its_whole_home() {
            let relay = running();
            let (old, _) = relay.pair(relay.mint(), "laptop");
            let linked = relay.monitors(&old, 3);
            let (new, _) = relay.pair(relay.mint(), "desktop");
            assert_eq!(ended(linked), vec![closed(RelayClose::Replaced); 3]);
            assert_eq!(relay.dials(&old, 1), closed(RelayClose::Replaced));

            let mut newly = relay.monitors(&new, 2);
            assert_eq!(relay.dials(&old, 1), closed(RelayClose::Busy));
            assert_eq!(newly.remove(0).let_go_as(HubClose::Stopped), {
                Link::Ended(Ended::Left(HubClose::Stopped))
            });
            let ended = "ended: hub monitor stopped · 1 monitor still linked";
            relay.until(|shown| lines(shown, ended) == 1);
            assert_eq!(relay.dials(&old, 1), closed(RelayClose::Busy), "one is up");
            assert_eq!(newly.remove(0).let_go(), left());
        }

        /// A hub monitor's side of a link that sends and reads nothing more:
        /// each wait for bytes moves its wire's clock on a tick, and nothing
        /// comes.
        struct Deaf<'a>(&'a mut Wire, &'a LinkClock);

        impl Carrier for Deaf<'_> {
            fn now(&mut self) -> Time {
                self.0.now()
            }

            fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
                self.0.send(bytes)
            }

            fn receive(&mut self, _: &mut [u8], _: Option<Duration>) -> io::Result<usize> {
                self.1.move_on(TICK);
                Err(io::ErrorKind::TimedOut.into())
            }
        }

        /// HOME-07 (V1, V5; #713): a link's end is recorded when the link ends,
        /// not once its socket has lingered for a hub monitor that reads nothing
        /// (#549). A monitor closes its link while the relay has far more to send
        /// it than it reads. Another monitor of the hub home that links next is
        /// the only one linked: its line counts nobody else, and the log has the
        /// first link's end before the counters its lingering socket leaves.
        #[test]
        fn a_links_end_is_recorded_before_its_socket_lingers() {
            crate::tests::everywhere();
            let relay = running();
            // The hub monitor sends nothing from its link to its Close (#802).
            // On a clock that runs, a machine that takes 15 seconds to feed
            // the relay loses the link to silence before the Close: this one
            // stands still, so no machine does, and a relay that never read
            // the Close would show the link still up when the wait gives up.
            relay.links.clock.stand_still();
            let (own, _) = relay.pair(relay.mint(), "lingerer");
            let hello = Hello::new("9.9.9", "lingerer", LARGEST_RECORD).unwrap();
            let (hello, identity) = (hello.from_monitor(instance(1)), relay.identity.public());
            let mut hub = HubEnd::dialling(Revisions::published(), own.clone(), identity, hello);
            let hub_clock = LinkClock::default();
            let mut wire = relay.dial_on(hub_clock.clone());
            let linked = |hub: &mut HubEnd| {
                Ok([Next::Wait, Next::Stop]
                    [usize::from(matches!(hub.link(), Link::Established(_)))])
            };
            drive(&mut hub, &mut wire, &mut System, linked).unwrap();
            relay.until(|_| relay.fed.started() == 1);
            let long = "x".repeat(60_000);
            (0..40).for_each(|last| relay.fed.feed(Heard::Found(live(last, &long))));
            relay.fed.feed(Heard::Passed { complete: false });
            relay.until(
                |shown| matches!(&shown.state, State::Linked(_, all) if all.served.len() == 40),
            );
            hub.close(HubClose::Disconnected).unwrap();
            drive(
                &mut hub,
                &mut Deaf(&mut wire, &hub_clock),
                &mut System,
                |_| Ok(Next::Wait),
            )
            .unwrap();
            // Its Close may wait on the wire for a socket that takes no more at
            // once, and nothing else sends it: it goes out now (#802).
            wire.send_waiting();

            let ended = "link to lingerer ended: hub monitor disconnected by its user";
            relay.until(|shown| lines(shown, ended) == 1 && shown.state == State::Listening);
            let second = relay.monitor(&own, 2);
            let shown = relay.until(|shown| matches!(shown.state, State::Linked(..)));
            let joined = |text: &str| {
                shown
                    .events
                    .iter()
                    .filter(|line| line.contains(text))
                    .count()
            };
            assert_eq!(
                (joined("linked to laptop"), joined("monitors linked")),
                (1, 0),
                "{shown:?}"
            );
            // The first monitor's socket has lingered unread until here, with
            // its link's end already recorded and the second monitor linked.
            // Closing it lets the relay's wait for it end at once: left alone
            // the relay waits a second for a monitor that reads nothing.
            drop(wire);
            let counters = "relay link counters hub=\"lingerer\"";
            relay.until(|_| crate::tests::everywhere().contains(counters));
            let log = crate::tests::everywhere();
            assert!(
                log.find(ended) < log.find(counters),
                "the end is recorded first"
            );
            assert_eq!(second.let_go(), left());
        }

        /// A monitor that holds its link and counts the sessions advertised to it.
        struct Watching {
            sessions: Arc<AtomicUsize>,
            letting_go: Arc<AtomicBool>,
            held: JoinHandle<Link<HubClose, RelayClose>>,
        }

        impl Running {
            /// The monitor `byte` of the hub home with `own` links and holds its
            /// link, counting the sessions advertised to it, until it is let go.
            /// It is given once its link's discovery has started, the latest the
            /// relay started.
            fn watching(&self, own: &StaticKey, byte: u8) -> Watching {
                let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
                let hello = hello.from_monitor(instance(byte));
                let relay = self.identity.public();
                let mut hub = HubEnd::dialling(Revisions::published(), own.clone(), relay, hello);
                let mut wire = self.dial();
                let sessions = Arc::new(AtomicUsize::new(0));
                let letting_go = Arc::new(AtomicBool::new(false));
                let (told, go) = (Arc::clone(&sessions), Arc::clone(&letting_go));
                let before = self.fed.started();
                let held = thread::spawn(move || {
                    let between = |hub: &mut HubEnd| {
                        let session = |record: &RelayRecord| {
                            matches!(
                                record,
                                RelayRecord::Advertisement(Advertisement::Session(_))
                            )
                        };
                        let advertised = hub.records().into_iter().filter(session).count();
                        told.fetch_add(advertised, Ordering::Relaxed);
                        let linked = matches!(hub.link(), Link::Established(_));
                        let leaving = linked && go.load(Ordering::Relaxed);
                        let left = leaving && hub.close(HubClose::Disconnected).is_ok();
                        Ok([Next::Wait, Next::Step][usize::from(left)])
                    };
                    drive(&mut hub, &mut wire, &mut System, between).unwrap();
                    hub.link().clone()
                });
                wait_for("the link's discovery to start", || {
                    (self.fed.started() != before).then_some(())
                });
                Watching {
                    sessions,
                    letting_go,
                    held,
                }
            }

            /// The discovery the relay started `index`th hears of `count` live
            /// sessions, numbered from 0, and of the end of its pass.
            fn finds(&self, index: usize, count: u8) {
                let fed = self.fed.0.lock().unwrap();
                let hear = |heard| fed[index].0.send(heard).unwrap();
                (0..count).for_each(|last| hear(Heard::Found(live(last, "vim"))));
                hear(Heard::Passed { complete: true });
            }
        }

        impl Watching {
            /// Waits until `count` sessions have been advertised to it.
            fn told(&self, count: usize) {
                let what = format!("{count} sessions to be advertised");
                wait_for(&what, || {
                    (self.sessions.load(Ordering::Relaxed) == count).then_some(())
                });
            }

            fn let_go(self) -> Link<HubClose, RelayClose> {
                self.letting_go.store(true, Ordering::Relaxed);
                self.held.join().unwrap()
            }
        }

        /// HOME-05 (A6) over real links: the 128 advertised sessions are each
        /// connection's own. With 129 live sessions, a linked monitor is told of
        /// 128, and so is a second monitor of the same hub home beside it.
        #[test]
        fn home_05_each_linked_monitor_is_advertised_its_own_128_sessions() {
            let relay = running();
            let (own, _) = relay.pair(relay.mint(), "laptop");
            let first = relay.watching(&own, 1);
            let second = relay.watching(&own, 2);
            relay.finds(0, 129);
            first.told(128);
            assert_eq!(
                second.sessions.load(Ordering::Relaxed),
                0,
                "its own discovery"
            );
            relay.finds(1, 129);
            second.told(128);
            assert_eq!(first.sessions.load(Ordering::Relaxed), 128);
            assert_eq!(second.let_go(), left());
            assert_eq!(first.let_go(), left());
        }
    }

    mod slow {
        //! A link whose relay does something slow (#740).

        use super::*;

        /// How long an end sends nothing before it sends a keepalive.
        const KEEPALIVE: Duration = Duration::from_secs(5);

        /// Something the relay does that says it has begun, then waits until
        /// the test lets it go.
        struct Slow {
            begun: Receiver<()>,
            go: Sender<()>,
        }

        /// Something slow: what does it, for the relay, and the test's end.
        fn slow() -> (impl Fn() + Send + Sync, Slow) {
            let (begins, begun) = mpsc::channel();
            let (go, gone) = mpsc::channel::<()>();
            let gone = Mutex::new(gone);
            let wait = move || {
                let _ = begins.send(());
                let _ = gone.lock().unwrap().recv();
            };
            (wait, Slow { begun, go })
        }

        /// A relay whose every load of a client library is slow, as the
        /// first load of a new library can wait for the operating system to
        /// check it. Its links' clock stands still.
        fn loading() -> (Running, Slow) {
            let (folder, mut embedding) = crate::streams::tests::embedding(&["2.4.0"]);
            let (wait, slow) = slow();
            let load = embedding.load;
            embedding.load = Arc::new(move |version| {
                wait();
                load(version)
            });
            let embedding = (folder, embedding);
            let relay = running_from(
                any_port(),
                RelayPairings::default(),
                embedding,
                |sessions| sessions,
            );
            relay.links.clock.stand_still();
            (relay, slow)
        }

        /// A relay whose every start of a link's discovery is slow, which the
        /// link's own thread waits for. Its links' clock stands still.
        fn discovering() -> (Running, Slow) {
            let embedding = crate::streams::tests::embedding(&["2.4.0"]);
            let (wait, slow) = slow();
            let found = |Sessions { own, discover }| {
                let discover = move || {
                    wait();
                    discover()
                };
                let discover = Box::new(discover);
                Sessions { own, discover }
            };
            let relay = running_from(any_port(), RelayPairings::default(), embedding, found);
            relay.links.clock.stand_still();
            (relay, slow)
        }

        /// A hub monitor's wire that counts the times bytes arrived on it.
        struct Counting {
            wire: Wire,
            heard: Arc<AtomicU64>,
        }

        impl Carrier for Counting {
            fn now(&mut self) -> Time {
                self.wire.now()
            }

            fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
                self.wire.send(bytes)
            }

            fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
                let received = self.wire.receive(buffer, wait)?;
                self.heard.fetch_add(1, Ordering::Relaxed);
                Ok(received)
            }
        }

        /// LOSS-01 (#740): a relay that takes far longer than the silence
        /// threshold to load a session's client library still sends its
        /// keepalives, so the link stays up, and the stream is opened once
        /// the library is loaded. Both ends run on one clock, which only the
        /// test moves.
        #[test]
        fn loss_01_a_slow_library_load_does_not_silence_the_link() {
            let (relay, load) = loading();
            let (own, _) = relay.pair(relay.mint(), "laptop");
            let (opened, stream_opened) = mpsc::channel();
            let heard = Arc::new(AtomicU64::new(0));
            let clock = relay.links.clock.clone();
            let wire = Counting {
                wire: relay.dial_on(clock.clone()),
                heard: Arc::clone(&heard),
            };
            let hub = held_open(&relay, own, 0x24, opened, wire);
            wait_for("the load to begin", || load.begun.try_recv().ok());
            for _ in 0..5 {
                let before = heard.load(Ordering::Relaxed);
                clock.move_on(KEEPALIVE);
                wait_for("the relay's keepalive", || {
                    (heard.load(Ordering::Relaxed) > before).then_some(())
                });
            }
            assert!(stream_opened.try_recv().is_err(), "opened while loading");
            load.go.send(()).unwrap();
            wait_for("the stream to open", || stream_opened.try_recv().ok());
            drop(relay.links);
            assert_eq!(hub.join().unwrap(), closed(RelayClose::Stopping));
        }

        /// Restarts `relay`, or else stops it: once each of `hubs` has heard
        /// its link close, the links' clock is moved on until the relay has
        /// ended. The restart's listeners.
        fn ended_in_time(
            mut relay: Running,
            hubs: Vec<HubDriver>,
            restart: bool,
        ) -> io::Result<Vec<LinkListener>> {
            let links = relay.links.taken();
            let clock = links.clock.clone();
            let stopping = Arc::clone(&links.stopping);
            let ending = thread::spawn(move || {
                if restart {
                    return links.restart();
                }
                drop(links);
                Ok(Vec::new())
            });
            let why = [RelayClose::Stopping, RelayClose::Restarting][usize::from(restart)];
            for hub in hubs {
                assert_eq!(hub.join().unwrap(), closed(why));
            }
            // The acceptor has gone once only the links and the test hold this.
            wait_for("the acceptor to stop", || {
                (Arc::strong_count(&stopping) == 2).then_some(())
            });
            assert!(!ending.is_finished(), "nothing has let it end");
            wait_for("the relay to give up on its links", || {
                clock.move_on(Duration::from_secs(1));
                ending.is_finished().then_some(())
            });
            ending.join().unwrap()
        }

        /// The relay's log says once that it ended with `links` links, for
        /// which `loads` libraries were loading and `clients` clients had
        /// not left.
        fn gave_up(links: usize, loads: usize, clients: usize) {
            let left = format!("limit_ms=30000 links={links} loads={loads} clients={clients}");
            let said = "relay ends without waiting longer for its links";
            assert_eq!(records(&["WARN", said, &left]), 1, "{left}");
        }

        /// #1275: a library load that never returns keeps no relay from
        /// stopping. It gives up after the limit and says so, and its
        /// listener closes.
        #[test]
        fn a_load_that_never_returns_holds_up_no_stop() {
            crate::tests::everywhere();
            let (relay, load) = loading();
            let (own, _) = relay.pair(relay.mint(), "laptop");
            let (opened, _unopened) = mpsc::channel();
            let hub = held_open(&relay, own, 0x26, opened, relay.dial());
            wait_for("the load to begin", || load.begun.try_recv().ok());
            let address = relay.address;
            ended_in_time(relay, vec![hub], false).unwrap();
            assert!(link_socket::dial(address, WAIT).is_err());
            gave_up(1, 1, 0);
        }

        /// #1275: clients that never leave keep no relay from restarting:
        /// one limit holds for every link, and the listener comes back
        /// still bound.
        #[test]
        fn clients_that_never_leave_hold_up_no_restart() {
            crate::tests::everywhere();
            let relay = running();
            relay.links.clock.stand_still();
            let (own, _) = relay.pair(relay.mint(), "laptop");
            let hubs = [0x27, 0x28].map(|session| {
                crate::streams::tests::never_leaves(session);
                let (opened, stream_opened) = mpsc::channel();
                let hub = held_open(&relay, own.clone(), session, opened, relay.dial());
                wait_for("the stream to open", || stream_opened.try_recv().ok());
                hub
            });
            let address = relay.address;
            let restarted = ended_in_time(relay, hubs.into(), true);
            let [listener] = restarted.unwrap().try_into().unwrap();
            assert_eq!(listener.local_address().unwrap(), address);
            gave_up(2, 0, 2);
        }

        /// #1275: an acceptor that does not stop keeps no relay from
        /// ending, but there is no listener to restart with.
        #[test]
        fn an_acceptor_that_never_stops_holds_up_no_restart() {
            crate::tests::everywhere();
            let mut relay = running();
            relay.links.clock.stand_still();
            let (_stuck, acceptor) = mpsc::channel();
            relay.links.given(acceptor);
            let failed = ended_in_time(relay, Vec::new(), true).err().unwrap();
            assert_eq!(failed.to_string(), "the relay's acceptor failed");
            let said = "relay ends without waiting longer for its acceptor";
            assert_eq!(records(&["WARN", said]), 1);
        }

        /// How many records of the relay's log say all of `said`.
        fn records(said: &[&str]) -> usize {
            let log = crate::tests::everywhere();
            let says = |line: &&str| said.iter().all(|said| line.contains(said));
            log.lines().filter(says).count()
        }

        /// #740: a link silenced by its own relay's thread leaves one DEBUG
        /// record for each way it was silent, once the silence is over, with
        /// how long it lasted and what the thread did meanwhile.
        #[test]
        fn a_silence_is_recorded_once_with_what_the_thread_was_doing() {
            crate::tests::everywhere();
            let (relay, discovery) = discovering();
            let (own, _) = relay.pair(relay.mint(), "laptop");
            let (opened, stream_opened) = mpsc::channel();
            let clock = relay.links.clock.clone();
            let hub = held_open(&relay, own, 0x25, opened, relay.dial_on(clock.clone()));
            wait_for("discovery to start", || discovery.begun.try_recv().ok());
            clock.move_on(Duration::from_secs(8));
            discovery.go.send(()).unwrap();
            wait_for("the stream to open", || stream_opened.try_recv().ok());
            let silent = |what| {
                let doing = "gap_ms=8000 doing=\"advertising sessions\" took_ms=8000";
                records(&["DEBUG", "hub=\"laptop\" monitor=", doing, what])
            };
            let sent = "relay link sent nothing for longer than the keepalive interval";
            let heard = "relay link heard nothing for much longer than the keepalive interval";
            wait_for("both records", || {
                (silent(sent) > 0 && silent(heard) > 0).then_some(())
            });
            drop(relay.links);
            assert_eq!(hub.join().unwrap(), closed(RelayClose::Stopping));
            assert_eq!((silent(sent), silent(heard)), (1, 1));
        }
    }

    fn key() -> StaticKey {
        let mut private = [0; 32];
        System.fill(&mut private);
        StaticKey::from_private(private)
    }

    /// The discoveries the relay's links started, each with what feeds it
    /// and what sees it stop, as the test drives them.
    #[derive(Clone, Default)]
    struct Fed(Arc<Mutex<Vec<Feeding>>>);

    /// What feeds one discovery, and what sees it stop.
    type Feeding = (Sender<Heard>, Receiver<()>);

    impl Fed {
        /// Sessions whose discovery the test feeds, and whose own session
        /// is `own`.
        fn sessions(&self, own: Option<SessionId>) -> Sessions {
            let fed = self.clone();
            let discover = move || {
                let (report, heard) = mpsc::channel();
                let (stop, stopped) = mpsc::channel();
                fed.0.lock().unwrap().push((report, stopped));
                Discovery::new(heard, stop)
            };
            Sessions {
                own,
                discover: Box::new(discover),
            }
        }

        fn started(&self) -> usize {
            self.0.lock().unwrap().len()
        }

        /// The latest discovery hears `heard`.
        fn feed(&self, heard: Heard) {
            let fed = self.0.lock().unwrap();
            fed.last().unwrap().0.send(heard).unwrap();
        }

        /// Whether the discovery `index` started has been told to stop.
        fn stopped(&self, index: usize) -> bool {
            let fed = self.0.lock().unwrap();
            fed[index].1.try_recv() == Err(TryRecvError::Disconnected)
        }
    }

    /// A relay's links over a listener on loopback, remembering into a
    /// folder of its own, running in session 0xee and fed its discoveries.
    struct Running {
        _folder: tempfile::TempDir,
        _embedded: tempfile::TempDir,
        files: KeyStore,
        identity: StaticKey,
        address: std::net::SocketAddr,
        links: Stopping,
        fed: Fed,
        refused: Refusals,
    }

    fn running() -> Running {
        running_with(RelayPairings::default())
    }

    /// A relay's links, as [`running`] makes them, remembering `pairings`
    /// from the start.
    fn running_with(pairings: RelayPairings) -> Running {
        running_at(any_port(), pairings)
    }

    fn any_port() -> SocketAddr {
        SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
    }

    /// A relay's links, as [`running_with`] makes them, listening on
    /// `listen`.
    fn running_at(listen: SocketAddr, pairings: RelayPairings) -> Running {
        let embedding = crate::streams::tests::embedding(&["2.4.0"]);
        running_from(listen, pairings, embedding, |sessions| sessions)
    }

    /// A relay's links, as [`running_with`] makes them, whose streams'
    /// clients are made from `embedding`, kept in its folder, and whose
    /// sessions are what `found` makes of those the test feeds.
    fn running_from(
        listen: SocketAddr,
        pairings: RelayPairings,
        (embedded, embedding): (tempfile::TempDir, Embedding),
        found: impl FnOnce(Sessions) -> Sessions,
    ) -> Running {
        let folder = tempfile::tempdir().unwrap();
        let refused = Refusals::of(folder.path());
        let files = KeyStore::open(&folder.path().join("links")).unwrap();
        let listener = link_socket::listen(listen).unwrap();
        let address = listener.local_address().unwrap();
        let identity = key();
        let remembered = Remembered::new(
            KeyStore::open(&folder.path().join("links")).unwrap(),
            pairings,
        );
        let fed = Fed::default();
        let sessions = found(fed.sessions(Some(id(0xee))));
        let links = Links::start(
            vec![listener],
            identity.clone(),
            "buildbox",
            remembered,
            sessions,
            embedding,
        );
        Running {
            _folder: folder,
            _embedded: embedded,
            files,
            identity,
            address,
            links: Stopping::new(links),
            fed,
            refused,
        }
    }

    impl Running {
        fn remembered(&self) -> Vec<HubMonitor> {
            let pairings = pairing::load_hub_monitors(&self.files).unwrap();
            pairings.hub_monitors.records().to_vec()
        }

        fn mint(&self) -> Pin {
            self.links.invitations().mint(now(), &mut System)
        }

        fn dial(&self) -> Wire {
            self.dial_on(LinkClock::default())
        }

        /// A connection to the relay whose hub monitor's end runs on
        /// `clock`.
        fn dial_on(&self, clock: LinkClock) -> Wire {
            let stream = link_socket::dial(self.address, WAIT).unwrap();
            Wire::new(stream, u64::MAX, Arc::default(), clock)
        }

        /// A hub monitor named `name` pairs with `pin`; its key, and the
        /// relay it paired with. A relay that could not record the pairing
        /// fails the test here, not where it waits for what pairing does.
        fn pair(&self, pin: Pin, name: &str) -> (StaticKey, PairingRun) {
            let own = key();
            let introduction = Introduction::new(*own.public().as_bytes(), name).unwrap();
            let mut hub = HubEnd::pair(Revisions::published(), pin, introduction);
            drive(&mut hub, &mut self.dial(), &mut System, |_| Ok(Next::Wait)).unwrap();
            self.refused.none();
            (own, hub.pairing().clone())
        }

        /// A hub monitor with `own` links, suggesting `name`, and closes the
        /// link once it is established; how its link ended.
        fn link(&self, own: StaticKey, name: &str) -> Link<HubClose, RelayClose> {
            self.link_until(own, name, || true)
        }

        /// A hub monitor with `own` links, suggesting `name`, and closes the
        /// link at the first step after it is established that `done` says
        /// so; how its link ended.
        fn link_until(
            &self,
            own: StaticKey,
            name: &str,
            mut done: impl FnMut() -> bool,
        ) -> Link<HubClose, RelayClose> {
            let hello = Hello::new("9.9.9", name, LARGEST_RECORD).unwrap();
            let relay = self.identity.public();
            let mut hub = HubEnd::dialling(Revisions::published(), own, relay, hello);
            let mut close = |hub: &mut HubEnd| match hub.link() {
                Link::Established(_) if done() => {
                    hub.close(HubClose::Disconnected).map(|()| Next::Step)
                }
                _ => Ok(Next::Wait),
            };
            let close = |hub: &mut HubEnd| close(hub).map_err(|_| io::Error::other("refused"));
            drive(&mut hub, &mut self.dial(), &mut System, close).unwrap();
            hub.link().clone()
        }

        /// A hub monitor with `own` links, feeds its discovery each of
        /// `batches` in turn, each once the one before has been advertised,
        /// and closes the link once each batch's count of advertisements
        /// has arrived; what it was told.
        fn advertised(
            &self,
            own: StaticKey,
            batches: Vec<(Vec<Heard>, usize)>,
        ) -> Vec<Advertisement> {
            self.advertised_within(own, 1_048_576, batches)
        }

        /// As [`Running::advertised`], by a hub monitor that accepts
        /// records of at most `largest` bytes.
        fn advertised_within(
            &self,
            own: StaticKey,
            largest: u32,
            batches: Vec<(Vec<Heard>, usize)>,
        ) -> Vec<Advertisement> {
            let hello = Hello::new("9.9.9", "laptop", largest).unwrap();
            let relay = self.identity.public();
            let mut hub = HubEnd::dialling(Revisions::published(), own, relay, hello);
            let total: usize = batches.iter().map(|(_, count)| count).sum();
            let mut batches = batches.into_iter();
            let mut due = 0;
            let mut advertised = Vec::new();
            let before = self.fed.started();
            let mut between = |hub: &mut HubEnd| {
                for record in hub.records() {
                    let RelayRecord::Advertisement(advertisement) = record else {
                        panic!("only advertisement: {record:?}");
                    };
                    advertised.push(advertisement);
                }
                if self.fed.started() > before
                    && advertised.len() >= due
                    && let Some((heard, count)) = batches.next()
                {
                    due += count;
                    heard.into_iter().for_each(|heard| self.fed.feed(heard));
                }
                if advertised.len() < total || !matches!(hub.link(), Link::Established(_)) {
                    return Ok(Next::Wait);
                }
                hub.close(HubClose::Disconnected).unwrap();
                Ok(Next::Step)
            };
            drive(&mut hub, &mut self.dial(), &mut System, &mut between).unwrap();
            advertised
        }
    }

    /// What a hub monitor saw of one session stream it opened over a real
    /// link: every record on stream 1, and how the link ended.
    struct Streamed {
        records: Vec<RelayStream>,
        link: Link<HubClose, RelayClose>,
    }

    impl Running {
        /// A hub monitor with `own` links, feeds discovery `session`'s
        /// live session and opens stream 1 for it once it is advertised.
        /// Once the stream is opened it sends Close stream and ends the link
        /// after Stream ended, when `close`; otherwise it drops the link.
        fn stream(&self, own: StaticKey, session: u8, close: bool) -> Streamed {
            let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
            let relay = self.identity.public();
            let mut hub = HubEnd::dialling(Revisions::published(), own, relay, hello);
            let before = self.fed.started();
            let mut fed = false;
            let mut closing = false;
            let mut records = Vec::new();
            let mut between = |hub: &mut HubEnd| {
                if !fed && self.fed.started() > before {
                    self.fed.feed(Heard::Found(live(session, "vim")));
                    fed = true;
                }
                let mut next = Next::Wait;
                for record in hub.records() {
                    match record {
                        RelayRecord::Advertisement(Advertisement::Session(_)) => {
                            let open = OpenStream {
                                session: id(session).bytes(),
                                generation: 5,
                                credit: 1 << 20,
                            };
                            let open = HubRecord {
                                stream: 1,
                                record: HubStream::Open(open),
                            };
                            hub.send(&open).unwrap();
                            next = Next::Step;
                        }
                        RelayRecord::Stream { stream: 1, record } => records.push(record),
                        other => panic!("{other:?}"),
                    }
                }
                let ended = matches!(records.last(), Some(RelayStream::Ended(_)));
                match (records.len(), close, closing) {
                    (1, false, _) => Ok(Next::Stop),
                    (1, true, false) => {
                        let close = HubRecord {
                            stream: 1,
                            record: HubStream::Close,
                        };
                        hub.send(&close).unwrap();
                        closing = true;
                        Ok(Next::Step)
                    }
                    _ if ended && matches!(hub.link(), Link::Established(_)) => {
                        hub.close(HubClose::Disconnected).unwrap();
                        Ok(Next::Step)
                    }
                    _ => Ok(next),
                }
            };
            drive(&mut hub, &mut self.dial(), &mut System, &mut between).unwrap();
            Streamed {
                records,
                link: hub.link().clone(),
            }
        }
    }

    /// A hub monitor's link, held open on a thread of its own until the
    /// test lets it go.
    struct Holding {
        established: Receiver<()>,
        letting_go: Arc<Mutex<Option<HubClose>>>,
        held: JoinHandle<Link<HubClose, RelayClose>>,
    }

    impl Holding {
        /// Waits until the link is established; false if it ended first.
        fn linked(&self) -> bool {
            wait_for("the link to be established or to end", || {
                match self.established.try_recv() {
                    Ok(()) => Some(true),
                    Err(TryRecvError::Disconnected) => Some(false),
                    Err(TryRecvError::Empty) => None,
                }
            })
        }

        /// How the link ended, once the relay ended it.
        fn ended(self) -> Link<HubClose, RelayClose> {
            self.held.join().unwrap()
        }

        /// How the link ended, once let go as "hub monitor disconnected".
        fn let_go(self) -> Link<HubClose, RelayClose> {
            self.let_go_as(HubClose::Disconnected)
        }

        /// How the link ended, once let go as `reason`.
        fn let_go_as(self, reason: HubClose) -> Link<HubClose, RelayClose> {
            *self.letting_go.lock().unwrap() = Some(reason);
            self.ended()
        }
    }

    impl Running {
        /// A hub monitor with `own` links, suggesting `name`, and holds the
        /// link until it is let go or the relay ends it.
        fn hold(&self, own: StaticKey, name: &str) -> Holding {
            self.hold_as(own, name, MonitorInstance::RELAY)
        }

        /// [`Running::hold`], by the monitor `instance` of its home.
        fn hold_as(&self, own: StaticKey, name: &str, instance: MonitorInstance) -> Holding {
            let hello = Hello::new("9.9.9", name, LARGEST_RECORD).unwrap();
            let hello = hello.from_monitor(instance);
            let mut hub =
                HubEnd::dialling(Revisions::published(), own, self.identity.public(), hello);
            let mut wire = self.dial();
            let (linked, established) = mpsc::channel();
            let letting_go = Arc::new(Mutex::new(None));
            let go = Arc::clone(&letting_go);
            let held = thread::spawn(move || {
                let between = |hub: &mut HubEnd| {
                    hub.records();
                    if !matches!(hub.link(), Link::Established(_)) {
                        return Ok(Next::Wait);
                    }
                    let _ = linked.send(());
                    let Some(reason) = *go.lock().unwrap() else {
                        return Ok(Next::Wait);
                    };
                    hub.close(reason).unwrap();
                    Ok(Next::Step)
                };
                drive(&mut hub, &mut wire, &mut System, between).unwrap();
                hub.link().clone()
            });
            Holding {
                established,
                letting_go,
                held,
            }
        }

        fn hold_recorded(&self) -> bool {
            pairing::load_hub_monitors(&self.files).unwrap().hold
        }

        /// Waits until the relay's screen would show `state`.
        fn shows(&self, wanted: impl Fn(&State) -> bool) -> crate::authority::Shown {
            wait_for(
                "the relay's screen to show the state the test wants",
                || {
                    let shown = self.links.shown();
                    wanted(&shown.state).then_some(shown)
                },
            )
        }
    }

    fn closed(reason: RelayClose) -> Link<HubClose, RelayClose> {
        Link::Ended(Ended::Closed(reason))
    }

    /// A hub monitor of link revisions 2 and 3 dials for `purpose`, and is
    /// refused.
    fn dial_incompatible(relay: &Running, purpose: climon2_link::Purpose) {
        let mut hub = HubEnd::new(purpose, Revisions::new(&[2, 3]).unwrap());
        drive(&mut hub, &mut relay.dial(), &mut System, |_| Ok(Next::Wait)).unwrap();
        let theirs = Revisions::published();
        assert_eq!(hub.opening(), &Opening::Incompatible { theirs });
    }

    /// REV-02 and V18 over a real link: a hub monitor that shares no link
    /// revision, come to pair or to link, is what the screen shows, from
    /// the address it dialled from and with its list, until a pairing or
    /// a link succeeds; an event line records it once per list. The
    /// refusal spends none of the invitation's attempts, so the same PIN
    /// still pairs.
    #[test]
    fn rev_02_a_hub_monitor_sharing_no_revision_shows_until_one_links() {
        let relay = running();
        let pin = relay.mint();
        dial_incompatible(&relay, climon2_link::Purpose::Pair);
        let shown = relay.shows(|state| matches!(state, State::Incompatible(_)));
        let State::Incompatible(refused) = &shown.state else {
            unreachable!()
        };
        assert_eq!(refused.from.ip(), std::net::Ipv4Addr::LOCALHOST);
        assert_ne!(refused.from.port(), relay.address.port());
        assert_eq!(refused.theirs, Revisions::new(&[2, 3]).unwrap());
        let line = format!(
            "hub monitor at {} (unauthenticated) shares no link revision \
             (relay 1; hub monitor 2, 3): upgrade climon2 on this machine",
            refused.from
        );
        assert!(shown.events.last().unwrap().ends_with(&line), "{shown:?}");
        let Invitation::Live { attempts_left, .. } = relay.links.invitations().invitation(now())
        else {
            panic!("the invitation is untouched");
        };
        assert_eq!(attempts_left, 3);

        let (own, paired) = relay.pair(pin, "laptop");
        assert!(matches!(paired, PairingRun::Paired(_)), "{paired:?}");
        relay.shows(|state| *state == State::Listening);
        dial_incompatible(&relay, climon2_link::Purpose::Link);
        dial_incompatible(&relay, climon2_link::Purpose::Link);
        let shown = relay.shows(|state| matches!(state, State::Incompatible(_)));
        let recorded = shown
            .events
            .iter()
            .filter(|event| event.contains("shares no link"));
        assert_eq!(recorded.count(), 2, "once before the pairing, once after");
        relay.link(own, "laptop");
        relay.shows(|state| *state == State::Listening);
    }

    /// AUTH-01, AUTH-02, AUTH-06 over real links: a remembered hub monitor
    /// links with no prompt and is shown by its name, fingerprint and
    /// source address; while it is linked another remembered one is
    /// refused as busy and the link stays; once it disconnects, the relay
    /// shows why. It paired last, so the relay stays reserved for it, and
    /// the other is refused as replaced (PAIR-08).
    #[test]
    fn auth_02_one_hub_monitor_is_linked_at_a_time() {
        let relay = running();
        let (second, _) = relay.pair(relay.mint(), "desktop");
        let (first, _) = relay.pair(relay.mint(), "laptop");
        let holding = relay.hold(first.clone(), "laptop");
        assert!(holding.linked());
        let shown = relay.shows(|state| matches!(state, State::Linked(..)));
        let State::Linked(linked, open) = shown.state else {
            unreachable!()
        };
        assert_eq!(linked.name, "laptop");
        assert_eq!(linked.fingerprint, first.public().fingerprint());
        assert_eq!(linked.address.ip(), std::net::Ipv4Addr::LOCALHOST);
        assert_eq!(linked.release, "9.9.9", "the release its Hello names");
        assert!(open.open.is_empty());

        assert_eq!(
            relay.link(second.clone(), "desktop"),
            closed(RelayClose::Busy)
        );
        assert!(matches!(relay.links.shown().state, State::Linked(..)));
        let refused = format!(
            "refused desktop {}: busy with another hub monitor",
            second.public().fingerprint()
        );
        let events = relay.links.shown().events;
        assert!(
            events.iter().any(|line| line.ends_with(&refused)),
            "{events:?}"
        );
        assert_eq!(
            holding.let_go(),
            Link::Ended(Ended::Left(HubClose::Disconnected))
        );
        let events = relay.shows(|state| *state == State::Listening).events;
        let last = events.last().unwrap();
        assert!(
            last.ends_with("link to laptop ended: hub monitor disconnected by its user"),
            "{events:?}"
        );
        assert_eq!(
            relay.link(second, "desktop"),
            closed(RelayClose::Replaced),
            "a disconnect keeps the relay reserved for the newly paired laptop"
        );
    }

    /// AUTH-03 over real links: a cut closes the link as cut and holds the
    /// relay, recorded in the store; every remembered hub monitor is
    /// refused as on hold until the relay's user accepts links.
    #[test]
    fn auth_03_a_cut_link_holds_the_relay_until_it_accepts_links() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        relay.links.cut();
        assert!(!relay.hold_recorded(), "an idle relay is not held");
        let holding = relay.hold(own.clone(), "laptop");
        assert!(holding.linked());
        relay.shows(|state| matches!(state, State::Linked(..)));
        relay.links.cut();
        assert_eq!(holding.ended(), closed(RelayClose::Cut));
        assert!(matches!(relay.links.shown().state, State::OnHold(_)));
        assert!(relay.hold_recorded());
        assert_eq!(
            relay.link(own.clone(), "laptop"),
            closed(RelayClose::OnHold)
        );
        relay.links.accept();
        assert!(!relay.hold_recorded());
        assert_eq!(
            relay.link(own, "laptop"),
            Link::Ended(Ended::Left(HubClose::Disconnected))
        );
    }

    /// PAIR-08 over real links: minting changes nothing; a new pairing
    /// closes the current link as replaced, and until the new hub monitor
    /// links the displaced one is refused as replaced.
    #[test]
    fn pair_08_a_new_pairing_replaces_the_current_link() {
        let relay = running();
        let (first, _) = relay.pair(relay.mint(), "laptop");
        let holding = relay.hold(first.clone(), "laptop");
        assert!(holding.linked());
        relay.mint();
        relay.links.invitations().cancel();
        relay.shows(|state| matches!(state, State::Linked(..)));
        let (second, _) = relay.pair(relay.mint(), "desktop");
        assert_eq!(holding.ended(), closed(RelayClose::Replaced));
        assert_eq!(relay.link(first, "laptop"), closed(RelayClose::Replaced));
        assert_eq!(
            relay.link(second, "desktop"),
            Link::Ended(Ended::Left(HubClose::Disconnected))
        );
    }

    /// AUTH-04, X8: a relay that stops closes its link as "relay stopping".
    #[test]
    fn a_stopping_relay_closes_its_link_as_stopping() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let holding = relay.hold(own, "laptop");
        assert!(holding.linked());
        drop(relay.links);
        assert_eq!(holding.ended(), closed(RelayClose::Stopping));
    }

    /// STR-02 over a real link: a stream the hub monitor opens for an
    /// advertised session starts that session's client and is answered
    /// Stream opened; Close stream ends it with Stream ended, its last
    /// record, and the link carries on.
    #[test]
    fn str_02_a_stream_opened_over_a_link_runs_its_client_until_closed() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        // A session of its own: the fake clients are shared by every test.
        let streamed = relay.stream(own, 0x2e, true);
        assert!(
            matches!(streamed.records[0], RelayStream::Opened(_)),
            "{:?}",
            streamed.records
        );
        let RelayStream::Ended(ended) = &streamed.records[1] else {
            panic!("{:?}", streamed.records);
        };
        assert_eq!(ended.reason, climon2_link::EndReason::ClientEnded);
        assert_eq!(
            streamed.link,
            Link::Ended(Ended::Left(HubClose::Disconnected))
        );
        let events = relay.links.shown().events;
        assert!(
            !events
                .iter()
                .any(|event| event.contains("broke the protocol")),
            "the stream's records broke no rule: {events:?}"
        );
        // The client is destroyed once its owner thread has let it go,
        // which can come after the link's end on a loaded machine.
        destroyed(crate::streams::tests::the_fake(0x2e));
    }

    /// LOSS-02 (#198, item 1): when a link is lost every stream's client is
    /// stopped, cleaned up and destroyed.
    #[test]
    fn a_lost_link_stops_its_streams_clients() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let streamed = relay.stream(own, 0x22, false);
        assert!(matches!(streamed.records[..], [RelayStream::Opened(_)]));
        let fake = crate::streams::tests::the_fake(0x22);
        destroyed(fake);
        assert!(fake.calls().contains(&"shutdown".to_owned()));
    }

    /// #1312: when a link ends, its clients are asked to part before its
    /// socket is given the time to send what still waits, so a Yield a
    /// client owes its session is with the client library first. A hub
    /// monitor that lists `yield-v1` controls a session and drops its
    /// link: the relay records the Yield before the counters it records
    /// once the socket is done with. Once the Yield is answered the client
    /// leaves.
    #[test]
    fn a_links_clients_part_before_its_socket_is_finished_with() {
        use crate::streams::tests::{monitor_open, parting, plain, submits, the_fake};
        crate::tests::everywhere();
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "yielder");
        let hello = Hello::new("9.9.9", "yielder", LARGEST_RECORD).unwrap();
        let hello = hello.listing([climon2_link::client::YIELD]).unwrap();
        let identity = relay.identity.public();
        let mut hub = HubEnd::dialling(Revisions::published(), own, identity, hello);
        let before = relay.fed.started();
        let (mut fed, mut asked, mut answered) = (false, false, false);
        let on = |record| HubRecord { stream: 1, record };
        let mut between = |hub: &mut HubEnd| {
            if !fed && relay.fed.started() > before {
                relay.fed.feed(Heard::Found(live(0x98, "vim")));
                fed = true;
            }
            // The library answers Take control once it has it.
            if asked && !answered && !submits(the_fake(0x98)).is_empty() {
                let granted = plain(climon2_core::native::GRANTED);
                the_fake(0x98).deliver(vec![parting::opened_with(parting::YIELD), granted]);
                answered = true;
            }
            let mut next = Next::Wait;
            for record in hub.records() {
                next = Next::Step;
                match record {
                    RelayRecord::Advertisement(Advertisement::Session(_)) => {
                        let open = OpenStream {
                            session: id(0x98).bytes(),
                            generation: 5,
                            credit: 1 << 20,
                        };
                        hub.send(&on(HubStream::Open(open))).unwrap();
                    }
                    RelayRecord::Stream {
                        stream: 1,
                        record: RelayStream::Opened(_),
                    } => {
                        hub.send(&on(monitor_open())).unwrap();
                        asked = true;
                    }
                    RelayRecord::Stream {
                        stream: 1,
                        record: RelayStream::Event(event),
                    } if matches!(event.data, climon2_link::client::Data::Granted(_)) => {
                        return Ok(Next::Stop);
                    }
                    _ => {}
                }
            }
            Ok(next)
        };
        drive(&mut hub, &mut relay.dial(), &mut System, &mut between).unwrap();

        let yielded = format!("session yielded as its link ended session={}", id(0x98));
        let counters = "relay link counters hub=\"yielder\"";
        wait_for("the link's counters to be recorded", || {
            crate::tests::everywhere().contains(counters).then_some(())
        });
        let log = crate::tests::everywhere();
        let (parted, finished) = (log.find(&yielded), log.find(counters));
        assert!(parted.is_some() && parted < finished, "{log}");
        let fake = the_fake(0x98);
        fake.deliver(vec![parting::yielded(2)]);
        destroyed(fake);
    }

    /// Waits until `fake`'s client is destroyed, once its owner thread has
    /// let it go, which can come after the link's end on a loaded machine.
    fn destroyed(fake: &crate::streams::tests::Fake) {
        wait_for("the client to be destroyed", || {
            fake.calls().contains(&"destroy".to_owned()).then_some(())
        });
    }

    fn session(advertisement: &Advertisement) -> [u8; 16] {
        match advertisement {
            Advertisement::Session(session) => session.id,
            other => panic!("a session: {other:?}"),
        }
    }

    /// ADV-01, ADV-03, ADV-04 (X13, U3): an established link is told what
    /// its discovery finds: each live session but the relay's own, then
    /// Snapshot complete once its first pass ends, then each change; a
    /// session proven stale is withdrawn, an uncertain one is not.
    #[test]
    fn adv_01_an_established_link_is_told_what_its_discovery_finds() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let first = vec![
            Heard::Found(live(1, "vim")),
            Heard::Found(live(0xee, "c2 relay")),
            Heard::Passed { complete: false },
        ];
        let later = vec![
            Heard::Found(live(2, "top")),
            Heard::Found(Found::Uncertain(id(3))),
            Heard::Passed { complete: false },
        ];
        let stale = vec![Heard::Found(Found::Stale(id(1)))];
        let advertised = relay.advertised(own, vec![(first, 2), (later, 1), (stale, 1)]);

        assert_eq!(session(&advertised[0]), id(1).bytes());
        assert_eq!(advertised[1], Advertisement::SnapshotComplete);
        assert_eq!(session(&advertised[2]), id(2).bytes());
        assert_eq!(advertised[3], Advertisement::Withdrawn(id(1).bytes()));
        assert_eq!(relay.fed.started(), 1, "one discovery for the link");
    }

    /// ADV-06 (W13): a session longer than the hub monitor's stated
    /// ceiling is not advertised, and one the hub monitor held that grows
    /// past it is withdrawn, while one that fits is still advertised.
    #[test]
    fn adv_06_a_session_too_long_for_the_hub_monitor_is_not_advertised() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let long = "x".repeat(20_000);
        let first = vec![
            Heard::Found(live(1, "vim")),
            Heard::Passed { complete: false },
        ];
        let grown = vec![
            Heard::Found(live(1, &long)),
            Heard::Found(live(2, &long)),
            Heard::Found(live(3, "top")),
        ];
        let advertised = relay.advertised_within(own, 16_384, vec![(first, 2), (grown, 2)]);
        assert_eq!(session(&advertised[0]), id(1).bytes());
        assert_eq!(advertised[1], Advertisement::SnapshotComplete);
        assert_eq!(advertised[2], Advertisement::Withdrawn(id(1).bytes()));
        assert_eq!(session(&advertised[3]), id(3).bytes());
    }

    /// Whether the relay closed `stream`, sending nothing, once it closed
    /// it: the read waits as give-up code does.
    fn shut(stream: &std::net::TcpStream) -> bool {
        use std::io::Read;
        let mut reading = stream.try_clone().unwrap();
        let (read, got) = mpsc::channel();
        thread::spawn(move || {
            let _ = read.send(matches!(reading.read(&mut [0; 1]), Ok(0)));
        });
        climon2_test_term::give_up::received("the relay to close a connection", &got)
    }

    /// Whether `stream` is open with nothing to read, as it stands now.
    fn open(stream: &std::net::TcpStream) -> bool {
        stream.set_nonblocking(true).unwrap();
        let peeked = stream.peek(&mut [0; 1]);
        stream.set_nonblocking(false).unwrap();
        peeked.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
    }

    impl Running {
        /// Once `taken` places of connections that have not authenticated
        /// are taken.
        fn places_taken(&self, taken: usize) {
            let what = format!("{taken} unauthenticated places to be taken");
            wait_for(&what, || (self.links.door.taken() == taken).then_some(()));
        }
    }

    /// SEC-05 (T5, LM8): while a hub monitor is linked, eight connections
    /// that have not authenticated are held, a ninth is closed at once
    /// with nothing sent, and the established link is never cut; once one
    /// of the eight goes, a new connection is held again. The clock stands
    /// still, so no connection's deadline passes (#1701).
    #[test]
    fn sec_05_a_ninth_unauthenticated_connection_is_closed_at_once() {
        let relay = running();
        relay.links.clock.stand_still();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let dial = || std::net::TcpStream::connect(relay.address).unwrap();
        let mut flooded = false;
        let link = relay.link_until(own, "laptop", || {
            if !std::mem::replace(&mut flooded, true) {
                let mut held: Vec<_> = (0..8).map(|_| dial()).collect();
                relay.places_taken(8);
                let ninth = dial();
                assert!(shut(&ninth), "ninth held");
                // LOG-04 (R8): the refusal at the cap is counted.
                assert_eq!(relay.unauthenticated(1), 1, "the ninth is counted");
                for stream in &held {
                    assert!(open(stream), "one of the eight was closed");
                }
                held.pop();
                relay.places_taken(7);
                let next = dial();
                relay.places_taken(8);
                assert!(open(&next), "next refused");
            }
            true
        });
        assert_eq!(link, Link::Ended(Ended::Left(HubClose::Disconnected)));
    }

    /// LIM-11 and LOSS-01 (owner's decision on #514, 2026-11-29): a hub
    /// monitor that links and then reads nothing, while the relay has far
    /// more to send than the sockets between them hold, never stops the
    /// relay's own timers. The relay still hears the silence and loses the
    /// link 15 seconds after the hub monitor last sent anything.
    #[test]
    fn a_hub_monitor_that_reads_nothing_never_stops_the_relays_timers() {
        let relay = running();
        relay.links.clock.stand_still();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
        let identity = relay.identity.public();
        let mut hub = HubEnd::dialling(Revisions::published(), own, identity, hello);
        let before = relay.fed.started();
        let mut wire = relay.dial();
        let linked = |hub: &mut HubEnd| {
            Ok([Next::Wait, Next::Stop][usize::from(matches!(hub.link(), Link::Established(_)))])
        };
        drive(&mut hub, &mut wire, &mut System, linked).unwrap();
        wait_for("the link's discovery to start", || {
            (relay.fed.started() != before).then_some(())
        });
        let long = "x".repeat(60_000);
        for last in 0..100 {
            relay.fed.feed(Heard::Found(live(last, &long)));
        }
        relay.fed.feed(Heard::Passed { complete: false });
        let lost = || matches!(relay.links.shown().state, crate::authority::State::Lost(_));
        // Not before the 15 seconds: the clock has stood still since the
        // relay began.
        assert!(!lost(), "lost on a clock that stands still");
        relay.links.clock.move_on(Duration::from_secs(15));
        wait_for("the relay to hear the silence", || lost().then_some(()));
        drop(wire);
    }

    /// X12: a connection that never links starts no discovery, so it
    /// touches no session daemon; a link's discovery stops when the link
    /// ends, and the next link starts afresh, with nothing held.
    #[test]
    fn only_an_established_link_runs_discovery_and_only_while_it_lasts() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        relay.link(key(), "stranger");
        assert_eq!(
            relay.fed.started(),
            0,
            "pairing and refusals discover nothing"
        );

        let heard = vec![Heard::Found(live(1, "vim"))];
        relay.advertised(own.clone(), vec![(heard, 1)]);
        wait_for("the first discovery to stop", || {
            relay.fed.stopped(0).then_some(())
        });
        let heard = vec![
            Heard::Found(live(1, "vim")),
            Heard::Passed { complete: false },
        ];
        let advertised = relay.advertised(own, vec![(heard, 2)]);
        assert_eq!(session(&advertised[0]), id(1).bytes(), "advertised again");
        assert_eq!(relay.fed.started(), 2);
    }

    /// P17, P20, PAIR-01: a hub monitor that pairs is remembered, under the
    /// name it suggested, before the relay sends its confirmation: by the
    /// time the hub monitor has paired, the store holds it.
    #[test]
    fn a_hub_monitor_that_pairs_is_remembered_before_it_learns_it_paired() {
        let relay = running();
        relay.links.clock.put_wall(WALL);
        let pin = relay.mint();
        let (own, paired) = relay.pair(pin, "laptop\x07");
        let PairingRun::Paired(introduction) = paired else {
            panic!("the hub monitor paired: {paired:?}");
        };
        assert_eq!(introduction.key(), relay.identity.public().as_bytes());
        assert_eq!(introduction.name(), "buildbox");
        let [hub] = relay.remembered().try_into().unwrap();
        assert_eq!(hub.public_key.as_bytes(), own.public().as_bytes());
        assert_eq!(hub.name, "laptop");
        assert_eq!(hub.paired_at, WALL);
        assert_eq!(hub.last_linked_at, None);
        let Invitation::Paired(_) = relay.links.invitations().invitation(now()) else {
            panic!("the invitation is consumed");
        };
    }

    /// P17: a second pairing evicts nobody.
    #[test]
    fn every_hub_monitor_that_pairs_is_remembered() {
        let relay = running();
        let (first, _) = relay.pair(relay.mint(), "laptop");
        let (second, _) = relay.pair(relay.mint(), "desktop");
        let keys: Vec<_> = relay
            .remembered()
            .iter()
            .map(|hub| *hub.public_key.as_bytes())
            .collect();
        assert_eq!(
            keys,
            [*first.public().as_bytes(), *second.public().as_bytes()]
        );
    }

    /// PAIR-01, ST2, Hello rules: a remembered hub monitor links, and the
    /// relay records when, under the name its Hello suggests.
    #[test]
    fn a_remembered_hub_monitor_links_and_the_link_is_recorded() {
        let relay = running();
        relay.links.clock.put_wall(WALL);
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let link = relay.link(own, "laptop-2");
        assert_eq!(link, Link::Ended(Ended::Left(HubClose::Disconnected)));
        let [hub] = relay.remembered().try_into().unwrap();
        assert_eq!(hub.name, "laptop-2");
        assert_eq!(hub.last_linked_at, Some(WALL), "the link is recorded");
    }

    /// ST2: the relay records the moment a link is established, not the
    /// later moments it lasts: a link held into a later second keeps the
    /// second it began. The wall clock moves on once the link is recorded,
    /// and the link is held until the connection has read it twice since,
    /// so a step that read the later second has ended.
    #[test]
    fn a_link_is_recorded_as_of_its_establishment() {
        let relay = running();
        let clock = relay.links.clock.clone();
        clock.put_wall(WALL);
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let (mut first, mut moved) = (None, None);
        let held = || {
            relay.refused.none();
            first = first.or(relay.remembered()[0].last_linked_at);
            if first.is_none() {
                return false;
            }
            let since = *moved.get_or_insert_with(|| {
                clock.put_wall(WALL + 1);
                clock.walls()
            });
            clock.walls() >= since + 2
        };
        relay.link_until(own, "laptop", held);
        let [hub] = relay.remembered().try_into().unwrap();
        assert!(first.is_some(), "the link is recorded");
        assert_eq!(hub.last_linked_at, first);
    }

    /// SEC-04: a key the relay does not remember gets "not paired".
    #[test]
    fn an_unknown_hub_monitor_is_refused_as_not_paired() {
        let relay = running();
        relay.pair(relay.mint(), "laptop");
        let link = relay.link(key(), "stranger");
        assert_eq!(link, Link::Ended(Ended::Closed(RelayClose::NotPaired)));
        assert_eq!(relay.remembered()[0].last_linked_at, None);
    }

    impl Running {
        /// How many connections have failed before authentication, once
        /// the relay has counted `wanted`.
        fn unauthenticated(&self, wanted: u64) -> u64 {
            let what = format!("{wanted} connections to be counted as unauthenticated");
            wait_for(&what, || {
                let total = self.links.unauthenticated.lock().unwrap().total();
                (total >= wanted).then_some(total)
            })
        }
    }

    /// LOG-04 (R8): a connection that proves nothing is counted as
    /// unauthenticated; a pairing and a remembered hub monitor's link, or
    /// its refusal, are not. A link is counted, if at all, as its
    /// connection leaves its counters, so the test waits for those.
    #[test]
    fn log_04_connections_that_fail_before_authentication_are_counted() {
        crate::tests::everywhere();
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let link = relay.link(key(), "stranger");
        assert_eq!(link, Link::Ended(Ended::Closed(RelayClose::NotPaired)));
        assert_eq!(relay.unauthenticated(1), 1, "an unknown key");
        drop(relay.dial());
        assert_eq!(relay.unauthenticated(2), 2, "a bare connection");
        let holding = relay.hold(own.clone(), "counted-log-04");
        assert!(holding.linked());
        assert_eq!(relay.link(key(), "busy"), closed(RelayClose::NotPaired));
        assert_eq!(relay.unauthenticated(3), 3);
        holding.let_go();
        let counters = "relay link counters hub=\"counted-log-04\"";
        wait_for("the link's counters", || {
            crate::tests::everywhere().contains(counters).then_some(())
        });
        assert_eq!(
            relay.unauthenticated(3),
            3,
            "a link and a pairing count not"
        );
    }

    /// LOG-05 (R11): a link that ends leaves one line of counters, with
    /// the bytes it carried each way.
    #[test]
    fn log_05_an_ended_link_leaves_its_counters_in_the_log() {
        crate::tests::everywhere();
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "counted-laptop");
        let holding = relay.hold(own, "counted-laptop");
        assert!(holding.linked());
        holding.let_go();
        let line = wait_for("the link's counters in the log", || {
            let log = crate::tests::everywhere();
            let mut lines = log.lines();
            let found =
                lines.find(|line| line.contains("relay link counters hub=\"counted-laptop\""));
            found.map(str::to_owned)
        });
        let count = |field: &str| -> u64 {
            let at = line.find(&format!("{field}=")).unwrap() + field.len() + 1;
            let digits: String = line[at..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().unwrap()
        };
        assert!(count("bytes_to_hub_monitor") > 0, "{line}");
        assert!(count("bytes_from_hub_monitor") > 0, "{line}");
        assert_eq!(count("streams_opened"), 0, "{line}");
        let log = crate::tests::everywhere();
        assert!(
            log.contains("relay link up hub=\"counted-laptop\"")
                && log.contains("revision=1 release=\"9.9.9\""),
            "{log}"
        );
    }

    /// LOG-03, LOG-05 (R6, R11): the streams a linked hub monitor broke a
    /// rule of are counted for its link, and an event line records the
    /// violation; none broken changes nothing.
    #[test]
    fn a_connections_stream_violations_are_counted_and_recorded() {
        let mut authority = Authority::starting(false);
        assert_eq!(
            authority.admit(1, key().public(), MonitorInstance::RELAY, now()),
            None
        );
        let linked = Linked {
            name: "laptop".into(),
            fingerprint: "print".into(),
            address: SocketAddr::from(([127, 0, 0, 1], 9)),
            since: 0,
            release: "9.9.9".into(),
        };
        authority.linked(1, linked, 0);
        let consent = Consent::new(authority, LinkClock::default());
        let mut held = Held::new(1, SocketAddr::from(([127, 0, 0, 1], 9)), Arc::default());
        let events = || consent.lock().shown_at(0, |_| 0).events;
        let linked = events();
        held.violated(&consent, 0);
        assert_eq!(held.counters.violations, 0);
        assert_eq!(events(), linked, "none broken records nothing");
        held.violated(&consent, 1);
        assert_eq!(held.counters.violations, 1);
        held.violated(&consent, 2);
        assert_eq!(held.counters.violations, 3);
        let events = events();
        assert_eq!(events.len(), linked.len() + 1, "{events:?}");
        assert!(events[linked.len()].ends_with("laptop broke the protocol: stream violation"));
    }

    /// While no link advertises, the screen shows no session served, open
    /// or left unserved.
    #[test]
    fn no_session_is_shown_while_no_link_advertises() {
        let (_folder, embedding) = crate::streams::tests::embedding(&["2.4.0"]);
        let streams = Streams::new(&embedding, 0);
        assert_eq!(serving(None, &streams), Serving::default());
    }

    #[test]
    fn a_link_continues_in_the_revision_its_opening_chose() {
        assert_eq!(revision(&Opening::Pending), None);
        assert_eq!(revision(&Opening::Failed), None);
    }

    /// LOSS-09 as amended (U7, U19-20; spec #705, R7): superseding holds
    /// per monitor instance. While a link is established, a new connection
    /// whose Hello states the same monitor instance takes its place: the
    /// old one is closed as "superseded by your own new connection". The
    /// screen named the linked hub monitor, and nobody is forgotten. A
    /// connection that states another instance joins it
    /// (`links/tests/several.rs`).
    #[test]
    fn loss_09_a_new_link_from_the_same_monitor_instance_supersedes_its_old_one() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let seven = MonitorInstance::from_bytes([7; 16]);
        let old = relay.hold_as(own.clone(), "laptop", seven);
        assert!(old.linked());
        relay.shows(|state| matches!(state, State::Linked(linked, _) if linked.name == "laptop"));

        let new = relay.hold_as(own, "laptop", seven);
        assert!(new.linked());
        assert_eq!(old.ended(), closed(RelayClose::Superseded));
        let left = Link::Ended(Ended::Left(HubClose::Disconnected));
        assert_eq!(new.let_go(), left);
        assert_eq!(relay.remembered().len(), 1, "nobody is forgotten");
    }

    /// STO-03 (ST8, RT12): forgetting the linked hub monitor deletes its
    /// record and closes its link now as "not paired", and its next dial
    /// gets "not paired"; forgetting a key nobody remembers does nothing.
    #[test]
    fn sto_03_forgetting_a_linked_hub_monitor_closes_its_link_as_not_paired() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let holding = relay.hold(own.clone(), "laptop");
        assert!(holding.linked());
        relay.shows(|state| matches!(state, State::Linked(..)));
        let events = relay.links.shown().events.len();
        relay.links.forget(&key().public());
        assert_eq!(relay.links.shown().events.len(), events, "nobody to forget");
        assert_eq!(relay.links.remembered().len(), 1);
        relay.links.forget(&own.public());
        assert_eq!(holding.ended(), closed(RelayClose::NotPaired));
        assert!(relay.remembered().is_empty(), "its record is deleted");
        assert!(relay.links.remembered().is_empty());
        let events = relay.links.shown().events;
        let forgot = format!(" forgot laptop {}", own.public().fingerprint());
        assert!(
            events.iter().any(|event| event.ends_with(&forgot)),
            "{events:?}"
        );
        assert_eq!(relay.link(own, "laptop"), closed(RelayClose::NotPaired));
    }

    /// ST5: a forgetting the store cannot write is not kept: the hub
    /// monitor stays remembered, and an event line says why. The test
    /// refuses the write as `refused` does, then puts the store back.
    #[test]
    fn a_forgetting_the_store_cannot_write_is_reported_and_not_kept() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let path = relay
            ._folder
            .path()
            .join("links")
            .join(pairing::HUB_MONITORS_FILE);
        let kept = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("held"), b"x").unwrap();
        relay.links.forget(&own.public());
        std::fs::remove_dir_all(&path).unwrap();
        climon2_platform::private::create_private_file(&path)
            .and_then(|mut file| io::Write::write_all(&mut file, &kept))
            .unwrap();
        let events = relay.links.shown().events;
        let line = format!(" cannot forget {}: ", own.public().fingerprint());
        assert!(events.last().unwrap().contains(&line), "{events:?}");
        assert_eq!(relay.links.remembered().len(), 1);
        assert_eq!(relay.remembered().len(), 1);
    }

    /// PAIR-03 (RT10): a pairing attempt that fails after the relay's share
    /// is reported with its source address, marked unauthenticated, and
    /// the attempts left; a bare connection is not; the next mint clears
    /// the box's report.
    #[test]
    fn pair_03_a_failed_pairing_attempt_is_reported_with_its_address() {
        let relay = running();
        let wrong = wrong(&relay.mint());
        drop(relay.dial());
        relay.pair(wrong, "laptop");
        failures(&relay, 1);
        let shown = relay.links.shown();
        assert_eq!(shown.failed.unwrap().ip(), std::net::Ipv4Addr::LOCALHOST);
        let [event] = shown.events.try_into().unwrap();
        let from = format!(
            "from 127.0.0.1:{} (unauthenticated): 2 attempts left",
            shown.failed.unwrap().port()
        );
        assert!(
            event.ends_with(&format!("pairing attempt failed {from}")),
            "{event}"
        );
        relay.links.minted();
        assert_eq!(relay.links.shown().failed, None);
    }

    /// A PIN that differs from `pin` in its last digit.
    fn wrong(pin: &Pin) -> Pin {
        let wrong: String = pin.to_string().replace('-', "");
        let last = (wrong.as_bytes()[7] - b'0' + 1) % 10;
        Pin::parse(&format!("{}{last}", &wrong[..7])).unwrap()
    }

    /// Waits until `relay`'s events report `count` failed pairing attempts.
    fn failures(relay: &Running, count: usize) {
        let failed = |relay: &Running| {
            let events = relay.links.shown().events;
            let failed = events
                .iter()
                .filter(|event| event.contains("pairing attempt failed"));
            failed.count()
        };
        let what = format!("{count} failed pairing attempts to be reported");
        wait_for(&what, || (failed(relay) >= count).then_some(()));
    }

    /// PAIR-03 (RT10): the failed attempt that uses the invitation up is
    /// reported with no attempts left.
    #[test]
    fn pair_03_the_attempt_that_uses_an_invitation_up_leaves_none() {
        let relay = running();
        let wrong = wrong(&relay.mint());
        for count in 1..=3 {
            relay.pair(wrong.clone(), "laptop");
            failures(&relay, count);
        }
        let events = relay.links.shown().events;
        let last = events.last().unwrap();
        assert!(
            last.ends_with("(unauthenticated): 0 attempts left"),
            "{last}"
        );
    }

    /// RT2, AUTH-06: while linked, the sessions served are shown by ID and
    /// program as discovery finds them.
    #[test]
    fn the_sessions_served_are_shown_while_linked() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let holding = relay.hold(own, "laptop");
        assert!(holding.linked());
        wait_for("the link's discovery to start", || {
            (relay.fed.started() != 0).then_some(())
        });
        relay.fed.feed(Heard::Found(live(1, "vim")));
        let shown = relay.shows(
            |state| matches!(state, State::Linked(_, sessions) if !sessions.served.is_empty()),
        );
        let State::Linked(_, sessions) = shown.state else {
            unreachable!()
        };
        let served = crate::authority::Served {
            id: id(1),
            command: "vim".into(),
        };
        assert_eq!(sessions.served, [served]);
        holding.let_go();
    }

    /// Story 109: a line noted by the screen is an event line.
    #[test]
    fn a_noted_line_is_an_event_line() {
        let relay = running();
        relay.links.note("invitation expired");
        let [event] = relay.links.shown().events.try_into().unwrap();
        assert!(event.ends_with(" invitation expired"), "{event}");
        assert_eq!(event.len(), "00:00:00 invitation expired".len());
    }

    /// LOG-02 (R5): the screen shows each event line as of now, so one from
    /// an earlier day, here in the middle of 1971, has its date.
    #[test]
    fn log_02_an_event_line_of_an_earlier_day_shows_its_date() {
        const MIDDLE_OF_1971: u64 = 545 * 86_400;
        let relay = running();
        let mut authority = relay.links.authority.lock();
        authority.event(MIDDLE_OF_1971, "noted");
        drop(authority);
        let [event] = relay.links.shown().events.try_into().unwrap();
        assert!(event.starts_with("1971-"), "{event}");
        assert_eq!(event.len(), "1971-06-30 00:00:00 noted".len(), "{event}");
    }

    /// X8: a stopped relay listens no more.
    #[test]
    fn dropping_the_links_closes_the_listener() {
        let port = OwnPort::claim();
        let relay = running_at(port.address(), RelayPairings::default());
        assert!(listens(port.address()).unwrap());
        drop(relay.links);
        assert!(!listens(port.address()).unwrap());
    }

    /// A hub monitor with `own` links over `wire`, opens a stream on session
    /// `session` once it is advertised, says so on `opened` once the stream
    /// is, and drives the link until the relay ends it; how the link ended.
    /// Its monitor instance is the session's, so two link side by side.
    fn held_open(
        relay: &Running,
        own: StaticKey,
        session: u8,
        opened: Sender<()>,
        mut wire: impl Carrier + Send + 'static,
    ) -> HubDriver {
        let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
        let hello = hello.from_monitor(MonitorInstance::from_bytes([session; 16]));
        let mut hub = HubEnd::dialling(Revisions::published(), own, relay.identity.public(), hello);
        let fed = relay.fed.clone();
        let before = fed.started();
        thread::spawn(move || {
            let mut feeding = true;
            let between = |hub: &mut HubEnd| {
                if feeding && fed.started() > before {
                    fed.feed(Heard::Found(live(session, "vim")));
                    feeding = false;
                }
                let mut next = Next::Wait;
                for record in hub.records() {
                    match record {
                        RelayRecord::Advertisement(Advertisement::Session(_)) => {
                            let open = OpenStream {
                                session: id(session).bytes(),
                                generation: 5,
                                credit: 1 << 20,
                            };
                            let stream = HubStream::Open(open);
                            hub.send(&HubRecord {
                                stream: 1,
                                record: stream,
                            })
                            .unwrap();
                            next = Next::Step;
                        }
                        RelayRecord::Stream {
                            record: RelayStream::Opened(_),
                            ..
                        } => opened.send(()).unwrap(),
                        _ => {}
                    }
                }
                Ok(next)
            };
            drive(&mut hub, &mut wire, &mut System, between).unwrap();
            hub.link().clone()
        })
    }

    type HubDriver = JoinHandle<Link<HubClose, RelayClose>>;

    /// REV-08, LOSS-02 and AUTH-04 (X16, L1): a restart for an upgrade
    /// closes the link as "restarting for an upgrade", and has left every
    /// stream's client by the time it gives the listener back. The
    /// listener is still bound: a dial made after the restart began is
    /// accepted from it.
    #[test]
    fn rev_08_a_restart_closes_the_link_leaves_every_client_and_keeps_the_listener() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let (opened, stream_opened) = mpsc::channel();
        let hub = held_open(&relay, own, 0x23, opened, relay.dial());
        climon2_test_term::give_up::received("the stream to open", &stream_opened);
        let fake = crate::streams::tests::the_fake(0x23);
        assert!(!fake.calls().contains(&"destroy".to_owned()));

        let listeners = relay.links.restart().unwrap();
        let [listener] = &listeners[..] else {
            panic!("one listener");
        };
        let calls = fake.calls();
        assert!(calls.contains(&"shutdown".to_owned()), "{calls:?}");
        assert!(calls.contains(&"destroy".to_owned()), "{calls:?}");
        assert_eq!(
            hub.join().unwrap(),
            Link::Ended(Ended::Closed(RelayClose::Restarting))
        );
        assert_eq!(listener.local_address().unwrap(), relay.address);
        let _queued = link_socket::dial(relay.address, WAIT).unwrap();
        listener
            .accept(WAIT)
            .expect("a dial during the restart waits for it");
    }

    /// A connection that has not linked when the relay restarts just ends,
    /// with nothing more sent: a pairing run that has begun is closed, not
    /// left waiting. The restart gives the listener back only once the
    /// connection's thread has ended.
    #[test]
    fn a_restart_ends_a_connection_with_no_link() {
        let relay = running();
        relay.links.clock.stand_still();
        let pin = relay.mint();
        let introduction = Introduction::new([9; 32], "laptop").unwrap();
        let mut hub = HubEnd::pair(Revisions::published(), pin, introduction);
        let mut wire = relay.dial();
        let opening =
            climon2_link::End::step(&mut hub, now(), climon2_link::Input::Tick, &mut System);
        wire.send(&opening.bytes).unwrap();
        let mut buffer = [0; 64];
        assert_ne!(arrived(&mut wire, &mut buffer).unwrap(), 0, "accepted");

        let authority = Arc::clone(&relay.links.authority.authority);
        // The clock stands still, so the pairing run's 30-second deadline
        // never passes: the restart ends it. Should the restart wait for
        // that deadline instead, give-up code moves the clock past it, and
        // the test fails.
        let gave_up = Arc::new(AtomicBool::new(false));
        let _watch = climon2_test_term::give_up::watch({
            let (clock, gave_up) = (relay.links.clock.clone(), Arc::clone(&gave_up));
            move || {
                gave_up.store(true, Ordering::Relaxed);
                clock.move_on(Duration::from_secs(3_600));
            }
        });
        drop(relay.links.restart().unwrap());
        assert!(
            !gave_up.load(Ordering::Relaxed),
            "the pairing run ended at once, not at its 30-second deadline"
        );
        // The connection's thread waits a moment for this end, which reads
        // nothing yet; the restart waits for that thread to end.
        assert_eq!(
            Arc::strong_count(&authority),
            1,
            "a connection's thread outlived the restart"
        );
        let mut rest = Vec::new();
        while let Ok(received @ 1..) = arrived(&mut wire, &mut buffer) {
            rest.extend_from_slice(&buffer[..received]);
        }
        assert!(
            rest.len() < 20,
            "nothing more than the opening's reply: {rest:?}"
        );
    }

    /// What arrives on `wire`: bytes, the end of the stream or its
    /// failure. A wire waits for bytes only a tick at a time, so a loaded
    /// relay's reply can take several.
    fn arrived(wire: &mut Wire, buffer: &mut [u8]) -> io::Result<usize> {
        wait_for("bytes or the end of the stream", || {
            match wire.receive(buffer, None) {
                Err(error) if error.kind() == io::ErrorKind::TimedOut => None,
                other => Some(other),
            }
        })
    }

    /// REV-08 (RT14): links that start from a store recording a hold, as
    /// only the upgrade restart leaves one, are on hold: a remembered hub
    /// monitor is refused as "on hold".
    #[test]
    fn rev_08_links_started_on_a_recorded_hold_refuse_as_on_hold() {
        let own = key();
        let mut pairings = RelayPairings {
            hold: true,
            ..RelayPairings::default()
        };
        let hub = HubMonitor {
            public_key: StoredKey::new(*own.public().as_bytes()),
            name: "laptop".into(),
            paired_at: 1,
            last_linked_at: None,
        };
        pairings.hub_monitors.insert(hub).unwrap();
        let relay = running_with(pairings);
        assert_eq!(
            relay.links.shown().state,
            crate::authority::State::OnHold(None)
        );
        assert_eq!(relay.link(own, "laptop"), closed(RelayClose::OnHold));
    }

    /// PAIR-09 (owner decision, 2026-11-29): a relay that remembers 64 hub
    /// monitors answers a 65th that proved the PIN as full, remembers it
    /// not, keeps its invitation live with every attempt, and says so in
    /// its events. Once its user forgets one, the same PIN pairs.
    #[test]
    fn pair_09_a_full_relay_refuses_a_new_pairing_until_it_forgets_one() {
        let mut pairings = RelayPairings::default();
        for byte in 0..64_u8 {
            let hub = HubMonitor {
                public_key: StoredKey::new([byte; 32]),
                name: format!("hub {byte}"),
                paired_at: 1,
                last_linked_at: None,
            };
            pairings.hub_monitors.insert(hub).unwrap();
        }
        let relay = running_with(pairings);
        let pin = relay.mint();
        let (_, refused) = relay.pair(pin.clone(), "laptop");
        assert_eq!(refused, PairingRun::Full);
        assert_eq!(relay.links.remembered().len(), 64);
        let Invitation::Live { attempts_left, .. } = relay.links.invitations().invitation(now())
        else {
            panic!("the invitation stays live");
        };
        assert_eq!(attempts_left, 3);
        let events = relay.links.shown().events;
        assert!(
            events.last().unwrap().ends_with(
                " refused a pairing: this relay remembers 64 hub monitors; forget one first"
            ),
            "{events:?}"
        );

        relay.links.forget(&PublicKey::from_bytes([0; 32]));
        let (own, paired) = relay.pair(pin, "laptop");
        assert!(matches!(paired, PairingRun::Paired(_)), "{paired:?}");
        let last = relay.links.remembered().pop().unwrap();
        assert_eq!(last.public_key.as_bytes(), own.public().as_bytes());
    }

    #[test]
    fn the_acceptor_rests_only_after_the_listener_fails() {
        assert_eq!(rest(&io::ErrorKind::TimedOut.into()), None);
        assert_eq!(rest(&io::Error::from_raw_os_error(24)), Some(ACCEPT_REST));
    }

    /// A remembered hub monitor, with key byte 1, named "laptop".
    fn remembering() -> (tempfile::TempDir, Remembered, PublicKey) {
        let folder = tempfile::tempdir().unwrap();
        let files = KeyStore::open(&folder.path().join("links")).unwrap();
        let mut pairings = RelayPairings::default();
        let record = HubMonitor {
            public_key: StoredKey::new([1; 32]),
            name: "laptop".into(),
            paired_at: 1,
            last_linked_at: None,
        };
        pairings.hub_monitors.insert(record).unwrap();
        let hub = PublicKey::from_bytes([1; 32]);
        (folder, Remembered::new(files, pairings), hub)
    }

    /// What answers the Hello of a monitor of `hub` on connection `number`.
    fn hello(
        known: &Remembered,
        consent: &Consent,
        number: u64,
        hub: &PublicKey,
    ) -> Option<RelayClose> {
        let from = (number, SocketAddr::from(([127, 0, 0, 1], 9)));
        admission(known, consent, from, hub, MonitorInstance::RELAY)
    }

    /// ST8 (#507): a hub monitor whose connection began while it was
    /// remembered, and which is forgotten before its Hello arrives, is
    /// answered "not paired"; a remembered one is admitted, and a key the
    /// relay never knew is not.
    #[test]
    fn a_hub_monitor_forgotten_before_its_hello_is_not_paired() {
        let (_folder, remembered, hub) = remembering();
        let authority = Consent::new(Authority::starting(false), LinkClock::default());
        let stranger = PublicKey::from_bytes([2; 32]);
        let refused = hello(&remembered, &authority, 1, &stranger);
        assert_eq!(refused, Some(RelayClose::NotPaired));
        remembered.forget(&hub).unwrap();
        let refused = hello(&remembered, &authority, 2, &hub);
        assert_eq!(refused, Some(RelayClose::NotPaired));
    }

    /// ST8 (#507): a Hello that arrives while the relay's user forgets its
    /// hub monitor waits for the forget, which holds the relay's consent,
    /// and is then answered "not paired": no forgotten key links once.
    #[test]
    fn a_hello_during_a_forget_is_not_paired() {
        let (_folder, remembered, hub) = remembering();
        let authority = Consent::new(Authority::starting(false), LinkClock::default());
        let forgetting = authority.lock();
        let admitted = thread::scope(|scope| {
            let waiting = scope.spawn(|| hello(&remembered, &authority, 1, &hub));
            let asked = || authority.asked.load(Ordering::Relaxed);
            wait_for("the Hello to wait for the consent", || {
                (asked() == 2).then_some(())
            });
            remembered.forget(&hub).unwrap();
            drop(forgetting);
            waiting.join().unwrap()
        });
        assert_eq!(admitted, Some(RelayClose::NotPaired));
    }

    /// STO-04 (ST9, P18; #507): a hub monitor that forgot this relay closes
    /// its link with "forgotten by the hub monitor", and the relay deletes
    /// its entry for it, saying so; another stays, and the forgotten key
    /// then gets only "not paired".
    #[test]
    fn sto_04_a_hub_monitor_that_forgot_the_relay_leaves_its_store() {
        let relay = running();
        // The relay is reserved for the hub monitor paired last (PAIR-08).
        let (other, _) = relay.pair(relay.mint(), "desktop");
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let holding = relay.hold(own.clone(), "laptop");
        assert!(holding.linked());
        let left = holding.let_go_as(HubClose::Forgotten);
        assert_eq!(left, Link::Ended(Ended::Left(HubClose::Forgotten)));
        let line = format!(
            " laptop {} forgot this relay; its pairing is deleted",
            own.public().fingerprint()
        );
        wait_for("the event line that the pairing is deleted", || {
            let events = relay.links.shown().events;
            events
                .iter()
                .any(|event| event.ends_with(&line))
                .then_some(())
        });
        let [kept] = relay.remembered().try_into().unwrap();
        assert_eq!(kept.public_key.as_bytes(), other.public().as_bytes());
        assert_eq!(relay.link(own, "laptop"), closed(RelayClose::NotPaired));
    }

    mod bounded {
        //! The waits of the links' tests that had no limit (#1268). Two of those
        //! tests waited for ever once one write of `hub-monitors.json` was refused,
        //! and a test program that hangs prints nothing. Here each wait is given up
        //! as every other wait of a test is, and [`Refusals`] adds to a failed
        //! test's output which writes its relay's store refused.

        use crate::links::{Accepted, Links};
        use climon2_link::{Carrier, HubEnd, Next, Randomness};
        use climon2_platform::link_socket::LinkListener;
        use climon2_test_term::give_up::wait_for;
        use std::{
            io,
            ops::Deref,
            panic::{self, Location},
            path::Path,
            sync::{
                Arc,
                atomic::{AtomicBool, Ordering},
                mpsc::Receiver,
            },
            thread::{self, JoinHandle},
        };

        /// Says that a run is over, however it ended.
        struct Over(Arc<AtomicBool>);

        impl Drop for Over {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Relaxed);
            }
        }

        /// [`climon2_link::drive`] for a test's stand-in hub monitor, given up once
        /// the run has lasted as long as a test waits for anything: then it says
        /// where it was started and how far the hub monitor had got. A test that
        /// joins a thread running this waits no longer either.
        #[track_caller]
        pub(super) fn drive(
            hub: &mut HubEnd,
            wire: &mut impl Carrier,
            randomness: &mut dyn Randomness,
            mut between: impl FnMut(&mut HubEnd) -> io::Result<Next>,
        ) -> io::Result<()> {
            let what = format!("the end of the run at {}", Location::caller());
            let over = Over(Arc::default());
            let ended = Arc::clone(&over.0);
            let waiting = thread::spawn(move || {
                wait_for(&what, || ended.load(Ordering::Relaxed).then_some(()))
            });
            let driven = climon2_link::drive(hub, wire, randomness, |hub| {
                if waiting.is_finished() {
                    let (link, pairing) = (hub.link(), hub.pairing());
                    eprintln!("the hub monitor's link is {link:?}, its pairing {pairing:?}");
                    return Err(io::Error::other("given up"));
                }
                between(hub)
            });
            drop(over);
            joined(waiting);
            driven
        }

        /// What `thread` gave, its panic passed on.
        fn joined<T>(thread: JoinHandle<T>) -> T {
            thread
                .join()
                .unwrap_or_else(|panicked| panic::resume_unwind(panicked))
        }

        /// What `work` gives on a thread of its own, given up as `what`.
        fn within<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
            let working = thread::spawn(work);
            wait_for(what, || working.is_finished().then_some(()));
            joined(working)
        }

        /// A relay's links, whose stop and restart a test gives up on: each waits
        /// for every connection's thread.
        pub(super) struct Stopping(Option<Links>);

        impl Stopping {
            pub(super) fn new(links: Links) -> Self {
                Self(Some(links))
            }

            /// The links, whose end is now the test's to give up on.
            pub(super) fn taken(&mut self) -> Links {
                self.0.take().expect("links until they stop")
            }

            /// The links end once `acceptor` gives what it accepted.
            pub(super) fn given(&mut self, acceptor: Receiver<Accepted>) {
                self.0.as_mut().expect("links until they stop").acceptor = Some(acceptor);
            }

            pub(super) fn restart(mut self) -> io::Result<Vec<LinkListener>> {
                let links = self.0.take().expect("links until they stop");
                within("the relay to close its links and restart", || {
                    links.restart()
                })
            }
        }

        impl Deref for Stopping {
            type Target = Links;

            fn deref(&self) -> &Links {
                self.0.as_ref().expect("links until they stop")
            }
        }

        impl Drop for Stopping {
            fn drop(&mut self) {
                let Some(links) = self.0.take() else {
                    return;
                };
                if thread::panicking() {
                    // The test has failed; what failed it can keep the relay up.
                    thread::spawn(|| drop(links));
                    return;
                }
                within("the relay to close its links and stop", || drop(links));
            }
        }

        /// The writes one relay's store refused, as the relay's log names them: by
        /// the file, whose folder is the test's own. A test that fails while it
        /// keeps this says which there were.
        pub(super) struct Refusals(String);

        impl Refusals {
            /// The refusals of the store somewhere in `folder`, from now on.
            pub(super) fn of(folder: &Path) -> Self {
                // The log holds what comes after the first call.
                crate::tests::everywhere();
                // The folder's own name alone: no system respells it in a log.
                let name = folder.file_name().expect("a test's folder has a name");
                Self(name.to_str().expect("a temporary name").to_owned())
            }

            fn all(&self) -> Vec<String> {
                crate::tests::everywhere()
                    .lines()
                    .filter(|line| line.contains("cannot replace key file"))
                    .filter(|line| line.contains(&self.0))
                    .map(str::to_owned)
                    .collect()
            }

            /// Fails the test at once if a write was refused: what it waits for
            /// next needs each to have gone through.
            #[track_caller]
            pub(super) fn none(&self) {
                let refused = self.all();
                assert!(
                    refused.is_empty(),
                    "the store refused a write: {refused:#?}"
                );
            }
        }

        impl Drop for Refusals {
            fn drop(&mut self) {
                if thread::panicking() {
                    eprintln!("writes the relay's store refused: {:#?}", self.all());
                }
            }
        }
    }
}
