//! The relay's side of monitor links (spec #488, ADR 0011), built on the
//! link code: it accepts every connection on its listener and runs the link
//! code's relay end over each, on a thread of its own: pairing under the
//! relay's link invitation, and links with the hub monitors it remembers
//! (#501). While a link is established, discovery runs and the relay
//! advertises its home's sessions over it (#502), and each session stream
//! its hub monitor opens runs a client instance (#503). When a link ends,
//! every stream's client is stopped, cleaned up and joined before its
//! connection's thread ends: each attempts a deliberate Leave, so no
//! session ends because a link ended (#198).
//!
//! The remembered hub monitors have one writer at a time: [`Remembered`]
//! holds them behind one lock, with the store they are written to. So does
//! the relay's consent: one [`Authority`] decides, for every connection,
//! whether a hub monitor is admitted when its Hello arrives and when a link
//! must close, and why (#506). When the relay restarts for an upgrade,
//! every link closes as "restarting for an upgrade" and every connection's
//! thread ends, its clients left, before the listener is handed back
//! (#509).

pub(crate) use crate::remembered::Remembered;
use crate::{
    advertise::Advertiser,
    authority::{Authority, Incompatible, Linked, Open, Shown},
    discover::{Discovery, Heard},
    streams::{Embedding, Outbox, Streams},
};
use climon2_core::{SessionId, pairing::HubMonitor};
use climon2_link::{
    Advertisement, Carrier, Ended, Hello, HubClose, Introduction, Invitations, Link, Next, Opening,
    PairingRun, PublicKey, Randomness, RelayClose, RelayEnd, RelayRecord, Revisions, StaticKey,
    Time, display_name, drive,
};
use climon2_platform::{
    clock,
    link_socket::{LinkListener, LinkStream},
    randomness,
};
use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// How long the acceptor waits for a connection before it checks whether
/// the relay is stopping.
const ACCEPT_TICK: Duration = Duration::from_millis(50);
/// How long the acceptor rests after the listener fails to accept.
const ACCEPT_REST: Duration = Duration::from_millis(100);
/// The longest one wait for bytes lasts, so that what discovery found and
/// what a session's client delivered go out within it.
const TICK: Duration = Duration::from_millis(10);
/// The longest record this relay accepts: `relay.limits` arrives later, and
/// this is the default receive ceiling of `payload.wire_frame_bytes`.
const LARGEST_RECORD: u32 = 1_048_576;

/// The time now on this process's clock, as the link code takes it.
pub(crate) fn now() -> Time {
    Time::since_start(clock::monotonic())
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
}

/// The relay's one [`Authority`], shared by its connections and its
/// screen.
#[derive(Clone)]
struct Consent(Arc<Mutex<Authority>>);

impl Consent {
    fn lock(&self) -> MutexGuard<'_, Authority> {
        // Each decision is whole before the lock is let go.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The sessions an established link is told of: discovery of the relay's
/// home, started for each link, and the session the relay runs in, which
/// is never advertised.
pub(crate) struct Sessions {
    pub(crate) own: Option<SessionId>,
    pub(crate) discover: Box<dyn Fn() -> Discovery + Send + Sync>,
}

/// The relay's links: its listener, accepting on a thread of its own until
/// this is dropped.
pub(crate) struct Links {
    invitations: Invitations,
    remembered: Remembered,
    authority: Consent,
    stopping: Arc<AtomicBool>,
    /// Gives the listener back once it has stopped accepting.
    acceptor: Option<JoinHandle<LinkListener>>,
}

impl Links {
    /// Starts accepting on `listener`. `identity` is the relay's identity
    /// key, `name` the name it suggests, `remembered` its hub monitors,
    /// `sessions` what each link is told of and `embedding` what each
    /// session stream's client is made from.
    pub(crate) fn start(
        listener: LinkListener,
        identity: StaticKey,
        name: &str,
        remembered: Remembered,
        sessions: Sessions,
        embedding: Embedding,
    ) -> Self {
        let introduction = Introduction::new(*identity.public().as_bytes(), name)
            .expect("a name cut to 64 bytes fits");
        let invitations = Invitations::new(introduction);
        let authority = Consent(Arc::new(Mutex::new(Authority::starting(remembered.held()))));
        let relay = Arc::new(Relay {
            identity,
            hello: Hello::new(env!("CARGO_PKG_VERSION"), name, LARGEST_RECORD)
                .expect("this release's Hello is valid"),
            invitations: invitations.clone(),
            remembered: remembered.clone(),
            authority: authority.clone(),
            connections: AtomicU64::new(1),
            sessions,
            embedding,
        });
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopping);
        let acceptor = thread::spawn(move || {
            accept(&listener, &stop, &relay);
            listener
        });
        Self {
            invitations,
            remembered,
            authority,
            stopping,
            acceptor: Some(acceptor),
        }
    }

    /// The relay's link invitation, which its user mints and cancels.
    pub(crate) fn invitations(&self) -> &Invitations {
        &self.invitations
    }

    /// What the screen shows of the relay's links.
    pub(crate) fn shown(&self) -> Shown {
        self.authority.lock().shown()
    }

    /// The relay's user cuts the link, and the relay goes on hold (U8):
    /// nothing happens while no hub monitor is linked.
    pub(crate) fn cut(&self) {
        let cut = self.authority.lock().cut(clock::wall().as_secs());
        if cut {
            self.held(true);
        }
    }

    /// The relay's user accepts links again (U9): nothing happens while the
    /// relay is not on hold.
    pub(crate) fn accept(&self) {
        let accepted = self.authority.lock().accept(clock::wall().as_secs());
        if accepted {
            self.held(false);
        }
    }

    /// Every hub monitor the relay remembers, oldest pairing first.
    pub(crate) fn hub_monitors(&self) -> Vec<HubMonitor> {
        self.remembered.hub_monitors()
    }

    /// The relay's user forgets the hub monitor with `key` (ST8): its link,
    /// if it holds one, closes at once with "not paired", and it needs a
    /// new PIN to pair again.
    pub(crate) fn forget(&self, key: &PublicKey) {
        let line = |name: &str| {
            let print = key.fingerprint();
            format!("forgot {name} {print}; it needs a new PIN to pair again")
        };
        forget(&self.remembered, &self.authority, key, line);
    }

    /// The relay restarts for an upgrade (#509): every link closes as
    /// "restarting for an upgrade", a connection with no link yet just
    /// ends, and once every connection's thread has ended, each stream's
    /// client left, the listener comes back, still bound. A dial made
    /// meanwhile waits in its queue.
    pub(crate) fn restart(mut self) -> io::Result<LinkListener> {
        self.authority.lock().restart();
        self.stopping.store(true, Ordering::Relaxed);
        let acceptor = self
            .acceptor
            .take()
            .expect("the acceptor runs until stopped");
        acceptor
            .join()
            .map_err(|_| io::Error::other("the relay's acceptor failed"))
    }

    /// Records the hold, for the upgrade restart to keep (#509).
    fn held(&self, hold: bool) {
        if let Err(error) = self.remembered.hold(hold) {
            tracing::error!(%error, hold, "relay cannot record its hold");
        }
    }
}

impl Drop for Links {
    /// Every link closes as "relay stopping", and the listener closes once
    /// the acceptor has seen the relay stop and every connection's thread
    /// has ended.
    fn drop(&mut self) {
        self.authority.lock().stop();
        self.stopping.store(true, Ordering::Relaxed);
        if let Some(acceptor) = self.acceptor.take() {
            let _ = acceptor.join();
        }
    }
}

/// Forgets the hub monitor with `key` (ST8-9): its entry leaves the store,
/// and the relay's consent closes its link, if it holds one, with "not
/// paired". The event line is `line` of the name it suggested. One not
/// remembered is not forgotten again.
fn forget(
    remembered: &Remembered,
    authority: &Consent,
    key: &PublicKey,
    line: impl FnOnce(&str) -> String,
) {
    match remembered.forget(key) {
        Ok(Some(record)) => {
            let line = line(&display_name(&record.name));
            authority.lock().forget(key, &line, clock::wall().as_secs());
        }
        Ok(None) => {}
        Err(error) => tracing::error!(%error, "relay cannot forget a hub monitor"),
    }
}

/// Accepts until the relay stops, giving each connection a thread, then
/// waits for every connection's thread to end.
fn accept(listener: &LinkListener, stopping: &AtomicBool, relay: &Arc<Relay>) {
    let mut connections = Vec::new();
    while !stopping.load(Ordering::Relaxed) {
        connections.extend(accepted(listener.accept(ACCEPT_TICK), relay));
        connections.retain(|connection: &JoinHandle<()>| !connection.is_finished());
    }
    for connection in connections {
        let _ = connection.join();
    }
}

/// Gives an accepted connection its thread, and rests after the listener
/// failed.
fn accepted(accepted: io::Result<LinkStream>, relay: &Arc<Relay>) -> Option<JoinHandle<()>> {
    match accepted {
        Ok(stream) => {
            let relay = Arc::clone(relay);
            Some(thread::spawn(move || connection(stream, &relay)))
        }
        Err(error) => {
            if let Some(rest) = rest(&error) {
                tracing::warn!(%error, "relay cannot accept a connection");
                thread::sleep(rest);
            }
            None
        }
    }
}

/// How long to rest after a failed accept: not at all when nothing arrived
/// in time, and briefly when the listener itself failed.
fn rest(error: &io::Error) -> Option<Duration> {
    (error.kind() != io::ErrorKind::TimedOut).then_some(ACCEPT_REST)
}

/// Runs the relay's end of one connection to its end, then stops every
/// session stream's client and waits until each is cleaned up and joined.
fn connection(stream: LinkStream, relay: &Relay) {
    let number = relay.connections.fetch_add(1, Ordering::Relaxed);
    let address = stream.peer_address().ok();
    let remembered = relay.remembered.keys();
    let end = RelayEnd::new(Revisions::published(), relay.invitations.clone());
    let end = end.linking(relay.identity.clone(), remembered, relay.hello.clone());
    let (remembered, authority) = (relay.remembered.clone(), relay.authority.clone());
    let mut end = end.admitting(move |hub| admission(&remembered, &authority, number, hub));
    let mut held = Held::new(number, address);
    let mut advertising = None;
    let mut streams = Streams::new(&relay.embedding);
    let between = |end: &mut RelayEnd| {
        keep(end, relay, &mut held)?;
        let next = advertise(end, &relay.sessions, &mut advertising);
        let sent = stream_sessions(end, &mut streams, advertising.as_ref());
        held.sessions(&relay.authority, streams.sessions());
        Ok(ordered(end, &relay.authority, number).unwrap_or([next, Next::Step][usize::from(sent)]))
    };
    if let Err(error) = drive(&mut end, &mut Wire(stream), &mut System, between) {
        tracing::error!(%error, "relay cannot remember a hub monitor");
    }
    over(&end, &relay.authority, number, address);
    forsaken(end.link(), relay, held.key);
    streams.close();
    while !streams.idle() {
        streams.serve(&mut Over);
        thread::sleep(TICK);
    }
}

/// What answers the Hello of the hub monitor `hub` on connection `number`:
/// "not paired" once it is forgotten, though it was remembered when its
/// connection began, and otherwise the relay's consent.
fn admission(
    remembered: &Remembered,
    authority: &Consent,
    number: u64,
    hub: &PublicKey,
) -> Option<RelayClose> {
    if !remembered.knows(hub) {
        return Some(RelayClose::NotPaired);
    }
    authority.lock().admit(number, *hub, now())
}

/// A link that the hub monitor with `key` closed as "forgotten by the hub
/// monitor": the relay deletes its entry for it (ST9).
fn forsaken(link: &Link<RelayClose, HubClose>, relay: &Relay, key: Option<PublicKey>) {
    let (Link::Ended(Ended::Closed(HubClose::Forgotten)), Some(key)) = (link, key) else {
        return;
    };
    let line = |name: &str| {
        let print = key.fingerprint();
        format!("{name} {print} forgot this relay; its pairing is deleted")
    };
    forget(&relay.remembered, &relay.authority, &key, line);
}

/// Connection `number` from `address` is over as `end` says: the relay's
/// consent learns how its link ended, and of a hub monitor that could not
/// link, sharing no link revision.
fn over(end: &RelayEnd, authority: &Consent, number: u64, address: Option<SocketAddr>) {
    let wall = clock::wall().as_secs();
    let mut authority = authority.lock();
    authority.ended(number, end.link(), wall);
    if let (Opening::Incompatible { theirs }, Some(from)) = (end.opening(), address) {
        let theirs = theirs.clone();
        authority.incompatible(Incompatible { from, theirs }, wall);
    }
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

/// Between two steps of a connection: what the hub monitor sent on session
/// streams is acted on, against the sessions advertised to it, and each
/// stream is served. Whether that gave the link something to send.
fn stream_sessions(
    end: &mut RelayEnd,
    streams: &mut Streams<'_>,
    advertising: Option<&Advertising>,
) -> bool {
    let advertised = |id: &SessionId| {
        let advertising = advertising?;
        advertising.advertiser.advertised(id).cloned()
    };
    let records = end.records();
    streams.hear(records, advertised, end);
    streams.broken(end.violations());
    streams.serve(end)
}

/// What one connection has made known so far: to the store, that its hub
/// monitor paired and linked, and to the relay's consent, how it is shown
/// and the sessions it has open.
struct Held {
    connection: u64,
    /// Where it comes from, unauthenticated.
    address: Option<SocketAddr>,
    /// The key of the hub monitor it linked, once it has.
    key: Option<PublicKey>,
    sessions: Vec<Open>,
}

impl Held {
    fn new(connection: u64, address: Option<SocketAddr>) -> Self {
        Self {
            connection,
            address,
            key: None,
            sessions: Vec::new(),
        }
    }

    /// The relay's consent learns the sessions open now, when they change.
    fn sessions(&mut self, authority: &Consent, sessions: Vec<Open>) {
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
/// so no later step sees it paired.
fn keep(end: &RelayEnd, relay: &Relay, held: &mut Held) -> io::Result<()> {
    let wall = clock::wall().as_secs();
    if let PairingRun::Paired(hub) = end.pairing() {
        relay.remembered.pin(hub, wall)?;
        let key = PublicKey::from_bytes(*hub.key());
        relay.authority.lock().paired(key, now(), wall);
    }
    if let (Link::Established(peer), None) = (end.link(), held.key) {
        relay
            .remembered
            .linked(&peer.key, peer.hello.name(), wall)?;
        let linked = Linked {
            name: display_name(peer.hello.name()),
            fingerprint: peer.key.fingerprint(),
            address: held.address.unwrap_or(SocketAddr::from(([0, 0, 0, 0], 0))),
            since: wall,
        };
        relay.authority.lock().linked(held.connection, linked, wall);
        held.key = Some(peer.key);
    }
    Ok(())
}

/// One link's advertisement: its discovery and what it has advertised.
struct Advertising {
    discovery: Discovery,
    advertiser: Advertiser,
}

impl Advertising {
    /// Advertises over `end` what discovery found since the last call:
    /// [`Next::Step`] when that queued a record, so it goes out at once.
    fn tell(&mut self, end: &mut RelayEnd) -> Next {
        let mut next = Next::Wait;
        for heard in self.discovery.heard() {
            for advertisement in self.advertisements(heard) {
                next = Next::Step;
                if let Err(refused) = end.send(&RelayRecord::Advertisement(advertisement)) {
                    tracing::warn!(?refused, "relay cannot advertise a session");
                }
            }
        }
        next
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
        advertiser: Advertiser::new(sessions.own.clone()),
    });
    advertising.tell(end)
}

/// One TCP connection and this process's clock, as the link code is
/// driven over them.
struct Wire(LinkStream);

impl Carrier for Wire {
    fn now(&mut self) -> Time {
        now()
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> io::Result<usize> {
        self.0
            .read(buffer, wait.map_or(TICK, |wait| wait.min(TICK)))
    }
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
    use crate::advertise::{
        Found,
        tests::{id, live},
    };
    use crate::authority::State;
    use climon2_core::pairing::{self, PublicKey as StoredKey, RelayPairings};
    use climon2_link::{HubEnd, HubRecord, HubStream, Invitation, OpenStream, Pin, RelayStream};
    use climon2_platform::{key_storage::KeyStore, link_socket};
    use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

    const WAIT: Duration = Duration::from_secs(20);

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
        links: Links,
        fed: Fed,
    }

    fn running() -> Running {
        running_with(RelayPairings::default())
    }

    /// A relay's links, as [`running`] makes them, remembering `pairings`
    /// from the start.
    fn running_with(pairings: RelayPairings) -> Running {
        let folder = tempfile::tempdir().unwrap();
        let files = KeyStore::open(&folder.path().join("links")).unwrap();
        let listener = link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap();
        let address = listener.local_address().unwrap();
        let identity = key();
        let remembered = Remembered::new(
            KeyStore::open(&folder.path().join("links")).unwrap(),
            pairings,
        );
        let fed = Fed::default();
        let sessions = fed.sessions(Some(id(0xee)));
        let (embedded, embedding) = crate::streams::tests::embedding(&["2.4.0"]);
        let links = Links::start(
            listener,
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
            links,
            fed,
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
            Wire(link_socket::dial(self.address, WAIT).unwrap())
        }

        /// A hub monitor named `name` pairs with `pin`; its key, and the
        /// relay it paired with.
        fn pair(&self, pin: Pin, name: &str) -> (StaticKey, PairingRun) {
            let own = key();
            let introduction = Introduction::new(*own.public().as_bytes(), name).unwrap();
            let mut hub = HubEnd::pair(Revisions::published(), pin, introduction);
            drive(&mut hub, &mut self.dial(), &mut System, |_| Ok(Next::Wait)).unwrap();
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

        /// A hub monitor with `own` links and, once the relay's discovery
        /// has started, feeds it `heard`; it closes the link when the
        /// relay's advertisement holds `count` records, and gives them.
        fn advertised(
            &self,
            own: StaticKey,
            heard: Vec<Heard>,
            count: usize,
        ) -> Vec<Advertisement> {
            let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
            let relay = self.identity.public();
            let mut hub = HubEnd::dialling(Revisions::published(), own, relay, hello);
            let mut heard = Some(heard);
            let mut advertised = Vec::new();
            let before = self.fed.started();
            let mut between = |hub: &mut HubEnd| {
                if self.fed.started() > before
                    && let Some(heard) = heard.take()
                {
                    heard.into_iter().for_each(|heard| self.fed.feed(heard));
                }
                for record in hub.records() {
                    let RelayRecord::Advertisement(advertisement) = record else {
                        panic!("only advertisement: {record:?}");
                    };
                    advertised.push(advertisement);
                }
                if advertised.len() < count || !matches!(hub.link(), Link::Established(_)) {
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
            self.established.recv_timeout(WAIT).is_ok()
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
            let hello = Hello::new("9.9.9", name, LARGEST_RECORD).unwrap();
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
            let deadline = std::time::Instant::now() + WAIT;
            loop {
                let shown = self.links.shown();
                if wanted(&shown.state) {
                    return shown;
                }
                assert!(std::time::Instant::now() < deadline, "{shown:?}");
                thread::sleep(Duration::from_millis(5));
            }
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
        assert!(open.is_empty());

        assert_eq!(
            relay.link(second.clone(), "desktop"),
            closed(RelayClose::Busy)
        );
        assert!(matches!(relay.links.shown().state, State::Linked(..)));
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
        assert_eq!(relay.links.shown().state, State::OnHold);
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
        let streamed = relay.stream(own, 0x21, true);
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
        let calls = crate::streams::tests::the_fake(0x21).calls();
        assert!(calls.contains(&"destroy".to_owned()), "{calls:?}");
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
        let deadline = std::time::Instant::now() + WAIT;
        while !fake.calls().contains(&"destroy".to_owned()) {
            assert!(std::time::Instant::now() < deadline, "{:?}", fake.calls());
            thread::sleep(Duration::from_millis(10));
        }
        assert!(fake.calls().contains(&"shutdown".to_owned()));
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
        let heard = vec![
            Heard::Found(live(1, "vim")),
            Heard::Found(live(0xee, "c2 relay")),
            Heard::Passed { complete: false },
            Heard::Found(live(2, "top")),
            Heard::Found(Found::Uncertain(id(3))),
            Heard::Passed { complete: false },
            Heard::Found(Found::Stale(id(1))),
        ];
        let advertised = relay.advertised(own, heard, 4);
        assert_eq!(session(&advertised[0]), id(1).bytes());
        assert_eq!(advertised[1], Advertisement::SnapshotComplete);
        assert_eq!(session(&advertised[2]), id(2).bytes());
        assert_eq!(advertised[3], Advertisement::Withdrawn(id(1).bytes()));
        assert_eq!(relay.fed.started(), 1, "one discovery for the link");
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
        relay.advertised(own.clone(), heard, 1);
        let deadline = std::time::Instant::now() + WAIT;
        while !relay.fed.stopped(0) {
            assert!(
                std::time::Instant::now() < deadline,
                "discovery never stopped"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let heard = vec![
            Heard::Found(live(1, "vim")),
            Heard::Passed { complete: false },
        ];
        let advertised = relay.advertised(own, heard, 2);
        assert_eq!(session(&advertised[0]), id(1).bytes(), "advertised again");
        assert_eq!(relay.fed.started(), 2);
    }

    /// P17, P20, PAIR-01: a hub monitor that pairs is remembered, under the
    /// name it suggested, before the relay sends its confirmation: by the
    /// time the hub monitor has paired, the store holds it.
    #[test]
    fn a_hub_monitor_that_pairs_is_remembered_before_it_learns_it_paired() {
        let relay = running();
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
        assert!(hub.paired_at.abs_diff(clock::wall().as_secs()) < 60);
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
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let link = relay.link(own, "laptop-2");
        assert_eq!(link, Link::Ended(Ended::Left(HubClose::Disconnected)));
        let [hub] = relay.remembered().try_into().unwrap();
        assert_eq!(hub.name, "laptop-2");
        let linked = hub.last_linked_at.expect("the link is recorded");
        assert!(linked.abs_diff(clock::wall().as_secs()) < 60);
    }

    /// ST2: the relay records the moment a link is established, not the
    /// later moments it lasts: a link held into a later second keeps the
    /// second it began.
    #[test]
    fn a_link_is_recorded_as_of_its_establishment() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let (mut first, mut past) = (None, None);
        let held = || {
            first = first.or(relay.remembered()[0].last_linked_at);
            let Some(at) = first else {
                return false;
            };
            if clock::wall().as_secs() <= at {
                return false;
            }
            let since = *past.get_or_insert_with(std::time::Instant::now);
            since.elapsed() >= Duration::from_millis(300)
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

    /// LOSS-09 (U7, U19-20): while a hub monitor's link is established, a
    /// new link from the same hub monitor takes its place: the old one is
    /// closed as "superseded by your own new connection". The screen named
    /// the linked hub monitor, and nobody is forgotten.
    #[test]
    fn loss_09_a_new_link_from_the_same_hub_monitor_supersedes_its_old_one() {
        let relay = running();
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let (linked, established) = mpsc::channel();
        let mut wire = relay.dial();
        let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
        let mut hub = HubEnd::dialling(
            Revisions::published(),
            own.clone(),
            relay.identity.public(),
            hello,
        );
        let old = thread::spawn(move || {
            let between = |hub: &mut HubEnd| {
                if matches!(hub.link(), Link::Established(_)) {
                    let _ = linked.send(());
                }
                Ok(Next::Wait)
            };
            drive(&mut hub, &mut wire, &mut System, between).unwrap();
            hub.link().clone()
        });
        established.recv_timeout(WAIT).unwrap();
        relay.shows(|state| matches!(state, State::Linked(linked, _) if linked.name == "laptop"));

        let new = relay.link(own, "laptop");
        assert_eq!(new, Link::Ended(Ended::Left(HubClose::Disconnected)));
        let old = old.join().unwrap();
        assert_eq!(old, Link::Ended(Ended::Closed(RelayClose::Superseded)));
        assert_eq!(relay.remembered().len(), 1, "nobody is forgotten");
    }

    /// STO-03 and SEC-09 (ST8, W11, T10-11): the relay's user forgets the
    /// linked hub monitor: its link closes at once with "not paired", its
    /// entry leaves the store, and its key then gets only "not paired".
    /// Another hub monitor stays remembered.
    #[test]
    fn sto_03_forgetting_the_linked_hub_monitor_closes_its_link_and_its_key() {
        let relay = running();
        // The relay is reserved for the hub monitor paired last (PAIR-08).
        let (other, _) = relay.pair(relay.mint(), "desktop");
        let (own, _) = relay.pair(relay.mint(), "laptop");
        let holding = relay.hold(own.clone(), "laptop");
        assert!(holding.linked());
        relay.links.forget(&own.public());
        assert_eq!(holding.ended(), closed(RelayClose::NotPaired));
        let [kept] = relay.remembered().try_into().unwrap();
        assert_eq!(kept.public_key.as_bytes(), other.public().as_bytes());
        assert_eq!(relay.links.hub_monitors(), [kept]);
        let line = format!(
            " forgot laptop {}; it needs a new PIN to pair again",
            own.public().fingerprint()
        );
        assert_eq!(relay.link(own, "laptop"), closed(RelayClose::NotPaired));
        let shown = relay.shows(|state| *state == State::Listening);
        assert!(
            shown.events.iter().any(|event| event.ends_with(&line)),
            "{shown:?}"
        );
        let linked = relay.link(other, "desktop");
        assert_eq!(linked, Link::Ended(Ended::Left(HubClose::Disconnected)));
    }

    /// STO-04 (ST9, P18): a hub monitor that forgot this relay closes its
    /// link with "forgotten by the hub monitor", and the relay deletes its
    /// entry for it; another stays.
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
        let deadline = std::time::Instant::now() + WAIT;
        while !relay
            .links
            .shown()
            .events
            .iter()
            .any(|event| event.ends_with(&line))
        {
            assert!(
                std::time::Instant::now() < deadline,
                "{:?}",
                relay.links.shown()
            );
            thread::sleep(Duration::from_millis(5));
        }
        let [kept] = relay.remembered().try_into().unwrap();
        assert_eq!(kept.public_key.as_bytes(), other.public().as_bytes());
        assert_eq!(relay.links.hub_monitors(), [kept]);
        assert_eq!(relay.link(own, "laptop"), closed(RelayClose::NotPaired));
    }

    /// A hub monitor forgotten after its connection began, before its Hello
    /// arrived, is answered "not paired"; a remembered one is admitted.
    #[test]
    fn a_hub_monitor_forgotten_before_its_hello_is_not_paired() {
        let folder = tempfile::tempdir().unwrap();
        let files = KeyStore::open(&folder.path().join("links")).unwrap();
        let hub = PublicKey::from_bytes([1; 32]);
        let mut pairings = RelayPairings::default();
        let record = HubMonitor {
            public_key: StoredKey::new([1; 32]),
            name: "laptop".into(),
            paired_at: 1,
            last_linked_at: None,
        };
        pairings.hub_monitors.insert(record).unwrap();
        let remembered = Remembered::new(files, pairings);
        let authority = Consent(Arc::new(Mutex::new(Authority::starting(false))));
        assert_eq!(admission(&remembered, &authority, 1, &hub), None);
        let stranger = PublicKey::from_bytes([2; 32]);
        let refused = admission(&remembered, &authority, 2, &stranger);
        assert_eq!(refused, Some(RelayClose::NotPaired));
        remembered.forget(&hub).unwrap();
        let refused = admission(&remembered, &authority, 3, &hub);
        assert_eq!(refused, Some(RelayClose::NotPaired));
    }

    /// X8: a stopped relay listens no more.
    #[test]
    fn dropping_the_links_closes_the_listener() {
        let relay = running();
        let address = relay.address;
        drop(relay.links);
        assert!(link_socket::dial(address, WAIT).is_err());
    }

    /// A hub monitor with `own` links, opens a stream on session `session`
    /// once it is advertised, says so on `opened` once the stream is, and
    /// drives the link until the relay ends it; how the link ended.
    fn held_open(relay: &Running, own: StaticKey, session: u8, opened: Sender<()>) -> HubDriver {
        let hello = Hello::new("9.9.9", "laptop", LARGEST_RECORD).unwrap();
        let mut hub = HubEnd::dialling(Revisions::published(), own, relay.identity.public(), hello);
        let mut wire = relay.dial();
        let fed = relay.fed.clone();
        thread::spawn(move || {
            let mut feeding = true;
            let between = |hub: &mut HubEnd| {
                if feeding && fed.started() > 0 {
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
        let hub = held_open(&relay, own, 0x23, opened);
        stream_opened.recv_timeout(WAIT).unwrap();
        let fake = crate::streams::tests::the_fake(0x23);
        assert!(!fake.calls().contains(&"destroy".to_owned()));

        let listener = relay.links.restart().unwrap();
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
    /// left waiting.
    #[test]
    fn a_restart_ends_a_connection_with_no_link() {
        let relay = running();
        let pin = relay.mint();
        let introduction = Introduction::new([9; 32], "laptop").unwrap();
        let mut hub = HubEnd::pair(Revisions::published(), pin, introduction);
        let mut wire = relay.dial();
        let opening =
            climon2_link::End::step(&mut hub, now(), climon2_link::Input::Tick, &mut System);
        wire.send(&opening.bytes).unwrap();
        let mut buffer = [0; 64];
        assert_ne!(
            wire.receive(&mut buffer, Some(WAIT)).unwrap(),
            0,
            "accepted"
        );

        let restarting = std::time::Instant::now();
        drop(relay.links.restart().unwrap());
        assert!(
            restarting.elapsed() < Duration::from_secs(10),
            "the pairing run ended at once, not at its 30-second deadline"
        );
        let mut rest = Vec::new();
        loop {
            match wire.receive(&mut buffer, Some(WAIT)) {
                Ok(0) => break,
                Ok(received) => rest.extend_from_slice(&buffer[..received]),
                Err(error) => {
                    assert_ne!(error.kind(), io::ErrorKind::TimedOut);
                    break;
                }
            }
        }
        assert!(
            rest.len() < 20,
            "nothing more than the opening's reply: {rest:?}"
        );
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
        assert_eq!(relay.links.shown().state, crate::authority::State::OnHold);
        assert_eq!(relay.link(own, "laptop"), closed(RelayClose::OnHold));
    }

    #[test]
    fn the_acceptor_rests_only_after_the_listener_fails() {
        assert_eq!(rest(&io::ErrorKind::TimedOut.into()), None);
        assert_eq!(rest(&io::Error::from_raw_os_error(24)), Some(ACCEPT_REST));
    }
}
