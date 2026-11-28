//! The relay's side of monitor links (spec #488, ADR 0011), built on the
//! link code: it accepts every connection on its listener and runs the link
//! code's relay end over each, on a thread of its own: pairing under the
//! relay's link invitation, and links with the hub monitors it remembers
//! (#501). While a link is established, discovery runs and the relay
//! advertises its home's sessions over it (#502), and each session stream
//! its hub monitor opens runs a client instance (#503). When a link ends,
//! every stream's client is stopped, cleaned up and joined before its
//! connection's thread ends: each attempts a deliberate Leave, so no
//! session ends because a link ended (#198). A new link from the hub
//! monitor already linked supersedes its old one (#504, `current.rs`).
//! When the relay restarts for an upgrade, every link closes as
//! "restarting for an upgrade" and every connection's thread ends, its
//! clients left, before the listener is handed back (#509).
//!
//! The remembered hub monitors have one writer at a time: [`Remembered`]
//! holds them behind one lock, with the store they are written to.

use crate::{
    advertise::Advertiser,
    current::{Current, Seat},
    discover::{Discovery, Heard},
    streams::{Embedding, Outbox, Streams},
};
use climon2_core::{
    SessionId,
    pairing::{self, HubMonitor, PublicKey as StoredKey, RelayPairings},
};
use climon2_link::{
    Advertisement, Carrier, Ended, Hello, Introduction, Invitations, Link, Next, Opening,
    PairingRun, PublicKey, Randomness, RelayClose, RelayEnd, RelayRecord, Revisions, StaticKey,
    Time, display_name, drive,
};
use climon2_platform::{
    clock,
    key_storage::KeyStore,
    link_socket::{LinkListener, LinkStream},
    randomness,
};
use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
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

/// A hub monitor that could not link, sharing no link revision with this
/// relay: where it dialled from, which nothing authenticates, and the
/// link revisions it supports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Incompatible {
    pub(crate) from: SocketAddr,
    pub(crate) theirs: Revisions,
}

impl Incompatible {
    /// The machine to upgrade, as this relay, supporting `ours`, names it
    /// (V15).
    pub(crate) fn upgrade(&self, ours: &Revisions) -> &'static str {
        ["the hub monitor's machine", "this machine"][usize::from(ours.is_behind(&self.theirs))]
    }
}

/// The latest hub monitor that could not link, as the relay's status bar
/// shows it, until a link is established or a pairing made. Connections
/// write it from threads of their own, one at a time behind one lock.
#[derive(Clone, Default)]
pub(crate) struct Refused(Arc<Mutex<Option<Incompatible>>>);

impl Refused {
    fn latest_mut(&self) -> std::sync::MutexGuard<'_, Option<Incompatible>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the status bar shows now.
    pub(crate) fn latest(&self) -> Option<Incompatible> {
        self.latest_mut().clone()
    }

    /// `refused` could not link. It is logged, with both lists and the
    /// machine to upgrade, when its lists differ from those shown before:
    /// a change of state, not every dial of a hub monitor that redials.
    fn refused(&self, refused: Incompatible) {
        let mut latest = self.latest_mut();
        if latest.as_ref().map(|shown| &shown.theirs) != Some(&refused.theirs) {
            let ours = Revisions::published();
            tracing::warn!(
                from = %refused.from,
                relay = %ours,
                hub_monitor = %refused.theirs,
                "a hub monitor, unauthenticated, shares no link revision: upgrade climon2 on {}",
                refused.upgrade(&ours)
            );
        }
        *latest = Some(refused);
    }

    /// A link or a pairing succeeded: nothing is incompatible now.
    fn cleared(&self) {
        *self.latest_mut() = None;
    }
}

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
}

impl Remembered {
    /// What `files` holds, read once at the relay's start.
    pub(crate) fn new(files: KeyStore, pairings: RelayPairings) -> Self {
        Self(Arc::new(Mutex::new(Store { files, pairings })))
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
        self.change(|pairings| pairings.hub_monitors.insert(record).map_err(|_| full()))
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
    refused: Refused,
    sessions: Sessions,
    embedding: Embedding,
    current: Current,
    /// Whether the relay is restarting for an upgrade.
    restarting: Arc<AtomicBool>,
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
    current: Current,
    refused: Refused,
    stopping: Arc<AtomicBool>,
    restarting: Arc<AtomicBool>,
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
        let current = Current::default();
        let refused = Refused::default();
        let restarting = Arc::new(AtomicBool::new(false));
        let relay = Arc::new(Relay {
            identity,
            hello: Hello::new(env!("CARGO_PKG_VERSION"), name, LARGEST_RECORD)
                .expect("this release's Hello is valid"),
            invitations: invitations.clone(),
            remembered,
            refused: refused.clone(),
            sessions,
            embedding,
            current: current.clone(),
            restarting: Arc::clone(&restarting),
        });
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopping);
        let acceptor = thread::spawn(move || {
            accept(&listener, &stop, &relay);
            listener
        });
        Self {
            invitations,
            current,
            refused,
            stopping,
            restarting,
            acceptor: Some(acceptor),
        }
    }

    /// The relay restarts for an upgrade (#509): every link closes as
    /// "restarting for an upgrade", a connection with no link yet just
    /// ends, and once every connection's thread has ended, each stream's
    /// client left, the listener comes back, still bound. A dial made
    /// meanwhile waits in its queue.
    pub(crate) fn restart(mut self) -> io::Result<LinkListener> {
        self.restarting.store(true, Ordering::Relaxed);
        let acceptor = self
            .acceptor
            .take()
            .expect("the acceptor runs until stopped");
        acceptor
            .join()
            .map_err(|_| io::Error::other("the relay's acceptor failed"))
    }

    /// The latest hub monitor that could not link, for the status bar.
    pub(crate) fn refused(&self) -> &Refused {
        &self.refused
    }

    /// The relay's link invitation, which its user mints and cancels.
    pub(crate) fn invitations(&self) -> &Invitations {
        &self.invitations
    }

    /// The relay's current link, as its screen shows it.
    pub(crate) fn current(&self) -> &Current {
        &self.current
    }
}

impl Drop for Links {
    /// The listener closes once the acceptor has seen the relay stop.
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        if let Some(acceptor) = self.acceptor.take() {
            let _ = acceptor.join();
        }
    }
}

/// Accepts until the relay stops or restarts, giving each connection a
/// thread. A restart waits for every connection's thread to end.
fn accept(listener: &LinkListener, stopping: &AtomicBool, relay: &Arc<Relay>) {
    let mut connections = Vec::new();
    let restarting = || relay.restarting.load(Ordering::Relaxed);
    while !stopping.load(Ordering::Relaxed) && !restarting() {
        connections.extend(accepted(listener.accept(ACCEPT_TICK), relay));
        connections.retain(|connection: &JoinHandle<()>| !connection.is_finished());
    }
    if restarting() {
        connections.into_iter().for_each(|connection| {
            let _ = connection.join();
        });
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
    let from = stream.peer_address();
    let remembered = relay.remembered.keys();
    let end = RelayEnd::new(Revisions::published(), relay.invitations.clone());
    let mut end = end.linking(relay.identity.clone(), remembered, relay.hello.clone());
    let mut linked = false;
    let mut advertising = None;
    let mut streams = Streams::new(&relay.embedding);
    let mut seat = None;
    let between = |end: &mut RelayEnd| {
        keep(end, relay, &mut linked)?;
        seated(end, &relay.current, &mut seat);
        let next = advertise(end, &relay.sessions, &mut advertising);
        let sent = stream_sessions(end, &mut streams, advertising.as_ref());
        let next = [next, Next::Step][usize::from(sent)];
        Ok(restarting(end, &relay.restarting).unwrap_or(next))
    };
    if let Err(error) = drive(&mut end, &mut Wire(stream), &mut System, between) {
        tracing::error!(%error, "relay cannot remember a hub monitor");
    }
    over(&end, relay, seat, from);
    streams.close();
    while !streams.idle() {
        streams.serve(&mut Over);
        thread::sleep(TICK);
    }
}

/// A connection from `from` is over as `end` says: the current link, if
/// it held one as `seat`, learns whether it was lost, and a hub monitor
/// that could not link, sharing no link revision, is shown.
fn over(end: &RelayEnd, relay: &Relay, seat: Option<Seat>, from: io::Result<SocketAddr>) {
    if let Some(seat) = seat {
        seat.ended(end.link() == &Link::Ended(Ended::Lost));
    }
    if let (Opening::Incompatible { theirs }, Ok(from)) = (end.opening(), from) {
        let theirs = theirs.clone();
        relay.refused.refused(Incompatible { from, theirs });
    }
}

/// Between two steps of a connection: the moment its link is established
/// it becomes the relay's current link, and once a newer link from the
/// same hub monitor has taken its place it closes as superseded.
fn seated(end: &mut RelayEnd, current: &Current, seat: &mut Option<Seat>) {
    let Link::Established(peer) = end.link() else {
        return;
    };
    let seat = seat.get_or_insert_with(|| current.linked(peer.key, peer.hello.name()));
    if seat.superseded() {
        tracing::info!("hub monitor's link superseded by its own new connection");
        end.close(RelayClose::Superseded)
            .expect("an established link closes");
    }
}

/// Between two steps of a connection, once the relay is restarting for an
/// upgrade: an established link is closed with that reason, and the next
/// step sends the Close; a connection with no link, or whose Close has
/// gone, stops.
fn restarting(end: &mut RelayEnd, restarting: &AtomicBool) -> Option<Next> {
    if !restarting.load(Ordering::Relaxed) {
        return None;
    }
    Some(match end.close(RelayClose::Restarting) {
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
        advertising.advertiser.metadata(id).cloned()
    };
    let records = end.records();
    streams.hear(records, advertised, end);
    streams.broken(end.violations());
    streams.serve(end)
}

/// Between two steps of a connection: a hub monitor that has just paired
/// is remembered before the relay's confirmation is sent, and the first
/// moment a link is established is recorded; `linked` is whether it has
/// been. The step that pairs also closes the connection, so no later step
/// sees it paired. Either ends what the status bar showed of a hub monitor
/// that could not link.
fn keep(end: &RelayEnd, relay: &Relay, linked: &mut bool) -> io::Result<()> {
    let wall = clock::wall().as_secs();
    if let PairingRun::Paired(hub) = end.pairing() {
        relay.remembered.pin(hub, wall)?;
        relay.refused.cleared();
    }
    if let (Link::Established(peer), false) = (end.link(), *linked) {
        relay
            .remembered
            .linked(&peer.key, peer.hello.name(), wall)?;
        relay.refused.cleared();
        *linked = true;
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
    use climon2_link::{
        Ended, HubClose, HubEnd, HubRecord, HubStream, Invitation, OpenStream, Pin, RelayClose,
        RelayStream,
    };
    use climon2_platform::link_socket;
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
        let folder = tempfile::tempdir().unwrap();
        let files = KeyStore::open(&folder.path().join("links")).unwrap();
        let listener = link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap();
        let address = listener.local_address().unwrap();
        let identity = key();
        let remembered = Remembered::new(
            KeyStore::open(&folder.path().join("links")).unwrap(),
            RelayPairings::default(),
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

    /// Waits until the relay's status bar would show `wanted` of a hub
    /// monitor that could not link.
    fn refused_until(relay: &Running, wanted: impl Fn(Option<Incompatible>) -> bool) {
        let deadline = std::time::Instant::now() + WAIT;
        while !wanted(relay.links.refused().latest()) {
            assert!(std::time::Instant::now() < deadline);
            thread::sleep(TICK);
        }
    }

    /// A hub monitor of link revisions 2 and 3 dials for `purpose`, and is
    /// refused.
    fn dial_incompatible(relay: &Running, purpose: climon2_link::Purpose) {
        let mut hub = HubEnd::new(purpose, Revisions::new(&[2, 3]).unwrap());
        drive(&mut hub, &mut relay.dial(), &mut System, |_| Ok(Next::Wait)).unwrap();
        let theirs = Revisions::published();
        assert_eq!(
            hub.opening(),
            &climon2_link::Opening::Incompatible { theirs }
        );
    }

    /// REV-02 and V18 over a real link: a hub monitor that shares no link
    /// revision, come to pair or to link, is what the status bar shows,
    /// from the address it dialled from and with its list, until a pairing
    /// or a link succeeds. The refusal spends none of the invitation's
    /// attempts, so the same PIN still pairs.
    #[test]
    fn rev_02_a_hub_monitor_sharing_no_revision_shows_until_one_links() {
        let relay = running();
        let pin = relay.mint();
        assert_eq!(relay.links.refused().latest(), None);
        dial_incompatible(&relay, climon2_link::Purpose::Pair);
        refused_until(&relay, |latest| latest.is_some());
        let latest = relay.links.refused().latest().unwrap();
        assert_eq!(latest.from.ip(), std::net::Ipv4Addr::LOCALHOST);
        assert_ne!(latest.from.port(), relay.address.port());
        assert_eq!(latest.theirs, Revisions::new(&[2, 3]).unwrap());
        let Invitation::Live { attempts_left, .. } = relay.links.invitations().invitation(now())
        else {
            panic!("the invitation is untouched");
        };
        assert_eq!(attempts_left, 3);

        let (own, paired) = relay.pair(pin, "laptop");
        assert!(matches!(paired, PairingRun::Paired(_)), "{paired:?}");
        refused_until(&relay, |latest| latest.is_none());
        dial_incompatible(&relay, climon2_link::Purpose::Link);
        refused_until(&relay, |latest| latest.is_some());
        relay.link(own, "laptop");
        refused_until(&relay, |latest| latest.is_none());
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
        let shown = crate::current::Shown::Linked("laptop".into());
        let deadline = std::time::Instant::now() + WAIT;
        while relay.links.current().shown() != shown {
            assert!(std::time::Instant::now() < deadline, "never linked");
            thread::sleep(Duration::from_millis(10));
        }

        let new = relay.link(own, "laptop");
        assert_eq!(new, Link::Ended(Ended::Left(HubClose::Disconnected)));
        let old = old.join().unwrap();
        assert_eq!(old, Link::Ended(Ended::Closed(RelayClose::Superseded)));
        assert_eq!(relay.remembered().len(), 1, "nobody is forgotten");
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

    /// X8: a stopped relay listens no more.
    #[test]
    fn dropping_the_links_closes_the_listener() {
        let relay = running();
        let address = relay.address;
        drop(relay.links);
        assert!(link_socket::dial(address, WAIT).is_err());
    }

    #[test]
    fn the_acceptor_rests_only_after_the_listener_fails() {
        assert_eq!(rest(&io::ErrorKind::TimedOut.into()), None);
        assert_eq!(rest(&io::Error::from_raw_os_error(24)), Some(ACCEPT_REST));
    }
}
