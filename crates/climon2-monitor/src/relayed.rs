//! A remote session's client (#503; ADR 0011): a session stream of its
//! relay's link, which the client supervisor drives through the
//! client-instance interface as it drives a local instance. Its owner is
//! the relay's link thread: Stream opened publishes it, Stream refused is
//! a create that failed, and Stream ended, or the link's end, its run
//! report.
//!
//! A stream that ends with its link is not retried: when the relay links
//! again it advertises its sessions afresh, and each one advertised gets a
//! new stream (ADV-04, STR-02). Each remembered relay has one [`Relayed`],
//! shared by its link thread and the supervisor. The link thread numbers the streams of each link
//! connection from 1 and carries their records; the supervisor opens
//! streams and drains them. Its one notifier is raised while any of its
//! streams has something to drain, so a relay's streams cost the monitor
//! no descriptor of their own (resolution #412, item 2).
mod checked;
mod inert;
mod loss;
mod record;

use crate::registry::ClientEvent;
use climon2_core::{SessionId, native};
use climon2_embed::{
    instance::{self, Cleanup, Declined, Drain, Instance, KILL_ID, OPEN_ID, Reader, Retry, Stop},
    owner::{OPTIONAL, REQUIRED, YIELD},
    request::Request,
};
use climon2_link::{
    Advertisement, Cause, EndReason, HubRecord, HubStream, OpenStream, PublicKey, RelayStream,
    StreamEnded, StreamOpened, StreamRefused,
    client::{self, Arguments, Event},
};
use climon2_platform::notifier::Notifier;
#[cfg(test)]
pub(crate) use loss::ENDED_BY_RELAY;
use loss::lost;
pub(crate) use loss::{Loss, ended_by_relay};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
    num::NonZeroU32,
    sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock},
};

/// Why a stream with no Stream ended is over: its link ended first.
const LOST: &str = "the link to the relay ended";
/// Why a stream is over that the relay had not ended by the shutdown
/// deadline.
const UNANSWERED: &str = "the relay did not end the session's stream";
/// Why a stream cannot open.
const UNLINKED: &str = "the relay is not linked";
/// Why Yield or Retake is not submitted (ADR 0019): the link to the relay
/// does not have the `yield-v1` link capability in use (#1312).
const UNCARRIED: &str = "the link to the relay does not carry Yield or Retake";

/// What a remote client's owner, its relay's link, tells the supervisor:
/// as a local instance's owner thread does.
pub(crate) enum Said {
    Published(Remote),
    /// Its run is over, or it never started: why if it failed and whether
    /// that is retried, and what its report says of its workers.
    Stopped(Result<(), (String, Retry)>, Result<(), String>),
    Done,
}

/// Where a remote client's owner tells the supervisor what happened.
pub(crate) type Tell = Arc<dyn Fn(Said) + Send + Sync>;

/// Every remembered relay's streams, by its key.
#[derive(Clone, Default)]
pub(crate) struct Relays(Arc<RwLock<BTreeMap<PublicKey, Arc<Relayed>>>>);

impl Relays {
    #[cfg(test)]
    pub(crate) fn new(relays: BTreeMap<PublicKey, Arc<Relayed>>) -> Self {
        Self(Arc::new(RwLock::new(relays)))
    }

    /// `relay`'s streams, held from now on, for every holder of these
    /// relays: a relay paired with while the monitor runs (#512).
    pub(crate) fn insert(&self, relay: PublicKey, relayed: Arc<Relayed>) {
        let mut relays = self.0.write().unwrap_or_else(PoisonError::into_inner);
        relays.insert(relay, relayed);
    }

    /// The bytes of every relay's advertised sessions' listings, which
    /// count in the memory total (resolution #412, item 3).
    pub(crate) fn listings(&self) -> u64 {
        let relays = self.0.read().unwrap_or_else(PoisonError::into_inner);
        let listed = relays.values().map(|relayed| relayed.state().listed());
        listed.fold(0, u64::saturating_add)
    }

    /// Opens a stream to one of `relay`'s sessions, as `opening` says; or
    /// why it cannot open now.
    /// Its owner: what the supervisor releases, or abandons unanswered.
    pub(crate) fn open(&self, relay: &PublicKey, opening: Opening) -> Result<Owner, String> {
        let relays = self.0.read().unwrap_or_else(PoisonError::into_inner);
        let relayed = relays.get(relay).ok_or_else(|| UNLINKED.to_owned())?;
        let tell = Arc::clone(&opening.tell);
        let key = relayed.open(opening)?;
        Ok(Owner {
            tell,
            relayed: Arc::clone(relayed),
            key,
        })
    }
}

/// What the supervisor opens a stream with.
pub(crate) struct Opening {
    pub(crate) session: [u8; 16],
    pub(crate) generation: u64,
    /// The free space of the session's event queue: its first credit.
    pub(crate) credit: u32,
    /// A Kill-only client submits its Kill, any other monitor Open.
    pub(crate) kill_only: bool,
    pub(crate) read: Reader<ClientEvent>,
    pub(crate) tell: Tell,
}

/// One relay's streams, shared by its link thread and the supervisor.
pub(crate) struct Relayed {
    state: Mutex<State>,
    /// Raised while a stream has something to drain.
    notifier: Notifier,
}

#[derive(Default)]
struct State {
    /// The link connection established now, by its number.
    connection: Option<u64>,
    connections: u64,
    /// Whether that connection has the `yield-v1` link capability in use:
    /// its streams then ask for the `yield-v1` family and carry Yield and
    /// Retake (#1312).
    yields: bool,
    /// The next stream number on this connection.
    next: u32,
    /// Records for the link thread to send on this connection.
    outbox: VecDeque<HubRecord>,
    /// The streams on this connection whose relay broke a rule the hub
    /// monitor checks itself, for the link thread to end (#862).
    violations: Vec<u32>,
    /// The length of each advertised session's Session record, by its ID.
    listings: BTreeMap<[u8; 16], usize>,
    streams: BTreeMap<(u64, u32), Stream>,
}

/// One stream from Open stream until its client is released.
struct Stream {
    generation: u64,
    kill_only: bool,
    read: Reader<ClientEvent>,
    tell: Tell,
    /// The relay answered Stream opened.
    opened: bool,
    /// Close stream has been sent: nothing more is.
    closed: bool,
    /// What there is to drain, in order.
    items: VecDeque<Item>,
    /// What its records so far allow of its Annotations records (#862).
    checked: checked::Checked,
    /// Whether it has ended, and whether its end has been drained.
    end: End,
}

/// Where a stream stands with its end.
enum End {
    Running,
    /// It has ended; the drain has not given its end yet.
    Ended(Ended),
    /// The drain has given its end.
    Drained,
}

impl Stream {
    /// Whether it still carries requests and credit: Close stream has not
    /// been sent and the relay has not ended it.
    fn live(&self) -> bool {
        !self.closed && matches!(self.end, End::Running)
    }

    /// Its link connection has ended as `loss` says: one that has ended
    /// already keeps its report, one not yet answered never started and is
    /// gone, and any other ends with its link. What its owner is told goes
    /// into `told`; whether it stays to be drained.
    fn lose(&mut self, loss: Loss, told: &mut Vec<(Tell, Said)>) -> bool {
        if !matches!(self.end, End::Running) {
            return true;
        }
        let tell = || Arc::clone(&self.tell);
        if !self.opened {
            told.push((
                tell(),
                Said::Stopped(Err((LOST.into(), Retry::None)), Ok(())),
            ));
            told.push((tell(), Said::Done));
            return false;
        }
        told.push((tell(), Said::Stopped(Ok(()), Ok(()))));
        self.end = End::Ended(Ended::Lost(loss));
        true
    }

    /// Its end, once, after everything before it is drained.
    fn ended(&mut self) -> Option<Result<Item, Ended>> {
        match std::mem::replace(&mut self.end, End::Drained) {
            End::Ended(ended) => Some(Err(ended)),
            other => {
                self.end = other;
                None
            }
        }
    }

    /// Whether the drain has something to give.
    fn waiting(&self) -> bool {
        !self.items.is_empty() || matches!(self.end, End::Ended(_))
    }
}

/// One thing to drain.
enum Item {
    /// What Stream opened said: the relay found the session with a
    /// controller, or not (#505).
    Controlled(bool),
    /// What Stream ended said: the stream fell behind (#2139).
    FellBehind,
    Event(Event, u32),
    /// A request the relay's library did not accept: its ID and why.
    Refused(u64, Declined),
}

enum Ended {
    Report(StreamEnded),
    /// Its link ended first, as this says.
    Lost(Loss),
    /// Given up at the shutdown deadline with no Stream ended (#516).
    Unanswered,
}

impl Relayed {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self {
            state: Mutex::default(),
            notifier: Notifier::new()?,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open(&self, opening: Opening) -> Result<(u64, u32), String> {
        let mut state = self.state();
        let connection = state.connection.ok_or_else(|| UNLINKED.to_owned())?;
        let number = state.next;
        state.next = number
            .checked_add(1)
            .ok_or("the link's streams are exhausted")?;
        state.outbox.push_back(HubRecord {
            stream: number,
            record: HubStream::Open(OpenStream {
                session: opening.session,
                generation: opening.generation,
                credit: opening.credit,
            }),
        });
        let stream = Stream {
            generation: opening.generation,
            kill_only: opening.kill_only,
            read: opening.read,
            tell: opening.tell,
            opened: false,
            closed: false,
            items: VecDeque::new(),
            checked: checked::Checked::default(),
            end: End::Running,
        };
        state.streams.insert((connection, number), stream);
        Ok((connection, number))
    }

    /// A link connection with no link capability in use is established.
    #[cfg(test)]
    pub(crate) fn linked(&self) -> u64 {
        self.established(&BTreeSet::new())
    }

    /// The link thread's link connection is established with the link
    /// capabilities `shared` in use: streams number from 1 on it. Its
    /// number.
    pub(crate) fn established(&self, shared: &BTreeSet<String>) -> u64 {
        let mut state = self.state();
        state.connections += 1;
        let connection = state.connections;
        state.connection = Some(connection);
        state.yields = shared.contains(client::YIELD);
        state.next = 1;
        state.outbox.clear();
        state.violations.clear();
        state.listings.clear();
        connection
    }

    /// The relay advertised `advertisement`: a session's listing is held
    /// until it is withdrawn or the next link's snapshot replaces it.
    pub(crate) fn advertised(&self, advertisement: &Advertisement) {
        let listings = &mut self.state().listings;
        match advertisement {
            Advertisement::Session(session) => {
                listings.insert(session.id, advertisement.length());
            }
            Advertisement::Withdrawn(id) => {
                listings.remove(id);
            }
            Advertisement::SnapshotComplete => {}
        }
    }

    /// What the link thread sends next on the established connection.
    pub(crate) fn outgoing(&self) -> Vec<HubRecord> {
        self.state().outbox.drain(..).collect()
    }

    /// The streams of the established connection whose relay broke a rule
    /// the hub monitor checks itself, since the last call: the link
    /// thread ends each as a stream violation (#862).
    pub(crate) fn violations(&self) -> Vec<u32> {
        std::mem::take(&mut self.state().violations)
    }

    /// The relay sent `record` on `stream` of `connection`. Its error
    /// texts are made inert here, where they enter (#516); an Event uses
    /// the credit of the record as it was sent.
    pub(crate) fn heard(self: &Arc<Self>, connection: u64, stream: u32, record: RelayStream) {
        let key = (connection, stream);
        let state = self.state();
        if !state.streams.contains_key(&key) {
            return;
        }
        let length = client_length(&record);
        self.received(state, key, (inert::record(record), length));
    }

    /// `record`, made inert, on `key`'s live stream; an Event uses the
    /// credit `length`.
    fn received(
        self: &Arc<Self>,
        state: MutexGuard<'_, State>,
        key: (u64, u32),
        (record, length): (RelayStream, u32),
    ) {
        match record {
            record @ (RelayStream::Opened(_) | RelayStream::Refused(_)) => {
                self.answered(state, key, record);
            }
            RelayStream::Ended(ended) => self.ended(state, key, ended),
            RelayStream::Event(event) => self.queue(state, key, Item::Event(event, length)),
            RelayStream::RequestRefused(refused) => {
                let why = refused_why(&refused.error);
                let declined = Declined::of(refused.code, why);
                self.queue(state, key, Item::Refused(refused.request_id, declined));
            }
        }
    }

    /// The relay answered `key`'s stream: Stream opened publishes its
    /// client, and Stream refused is a client that never started.
    fn answered(
        self: &Arc<Self>,
        mut state: MutexGuard<'_, State>,
        key: (u64, u32),
        record: RelayStream,
    ) {
        let refused = match record {
            RelayStream::Opened(opened) => return self.opened(state, key, &opened),
            RelayStream::Refused(refused) => refused,
            other => unreachable!("{other:?} does not answer a stream"),
        };
        let live = state.streams.remove(&key).expect("a live stream");
        drop(state);
        (live.tell)(Said::Stopped(Err(unstarted(&refused)), Ok(())));
        (live.tell)(Said::Done);
    }

    /// The relay answered `key`'s stream Stream opened, saying whether it
    /// found the session with a controller: that is the first thing
    /// drained, its first request goes out, and its client is published.
    fn opened(
        self: &Arc<Self>,
        mut state: MutexGuard<'_, State>,
        key: (u64, u32),
        opened: &StreamOpened,
    ) {
        let yields = state.yields;
        let live = state.streams.get_mut(&key).expect("a live stream");
        live.opened = true;
        live.items.push_back(Item::Controlled(opened.controlled));
        live.checked.asking(yields);
        self.notifier.set(true);
        let request = first(live.kill_only, yields);
        let (generation, read) = (live.generation, live.read);
        let tell = Arc::clone(&live.tell);
        state.outbox.push_back(HubRecord {
            stream: key.1,
            record: HubStream::Request(request),
        });
        drop(state);
        tell(Said::Published(Remote {
            relayed: Arc::clone(self),
            key,
            generation,
            largest_input: opened.largest_input,
            read,
        }));
    }

    /// `key`'s stream has ended with its client's run report. Its owner is
    /// told before the lock is released ([`Relayed::lost`]). That it fell
    /// behind, where the relay gives that reason, is the last thing
    /// drained before its end (#2139).
    fn ended(&self, mut state: MutexGuard<'_, State>, key: (u64, u32), ended: StreamEnded) {
        let live = state.streams.get_mut(&key).expect("a live stream");
        let workers = Cleanup::of(ended.workers_cleanup).result();
        if ended.reason == EndReason::FellBehind {
            live.items.push_back(Item::FellBehind);
        }
        live.end = End::Ended(Ended::Report(ended));
        (live.tell)(Said::Stopped(Ok(()), workers));
        self.notifier.set(true);
    }

    /// `item`, an Event or a Request refused, waits on `key`'s stream to
    /// be drained.
    fn queue(&self, mut state: MutexGuard<'_, State>, key: (u64, u32), item: Item) {
        if !state.admitted(key, &item) {
            return;
        }
        let live = state.streams.get_mut(&key).expect("a live stream");
        live.items.push_back(item);
        self.notifier.set(true);
    }

    /// The link connection `connection` has ended, as `loss` says, and
    /// every stream with it. Each owner is told before the lock is
    /// released: the supervisor hears that a run is over before any drain
    /// can give its end, as a local owner's Stopped comes before its Done.
    /// Otherwise the release that drain leads to could tell it the owner
    /// is done first, and a shutdown would lose the run's report.
    pub(crate) fn lost(&self, connection: u64, loss: Loss) {
        let mut state = self.state();
        if state.connection == Some(connection) {
            state.connection = None;
            state.outbox.clear();
        }
        let mut told = Vec::new();
        state
            .streams
            .retain(|(on, _), live| *on != connection || live.lose(loss, &mut told));
        for (tell, said) in told {
            tell(said);
        }
        self.notifier.set(true);
    }

    /// Clears the notifier once no stream has anything to drain.
    fn settle(&self, state: &State) {
        if !state.streams.values().any(Stream::waiting) {
            self.notifier.set(false);
        }
    }
}

/// The first request a stream's client submits once it is opened:
/// monitor Open, with the families a local monitor asks for (a
/// clipboard copy's notices and pulled bytes and annotations cross a link
/// as ordinary records, #517, #862, ADR 0023),
/// or a Kill-only client's Kill. On a link that `yields`, Open asks for
/// `yield-v1` too, as a local monitor Open does (#1312); on any other it
/// does not, so the session is never yielded.
fn first(kill_only: bool, yields: bool) -> client::Request {
    if kill_only {
        return client::Request {
            id: KILL_ID,
            arguments: Arguments::Kill(Vec::new()),
        };
    }
    let tokens =
        |names: &[&str]| -> Vec<String> { names.iter().map(|name| (*name).to_owned()).collect() };
    let mut optional = tokens(&OPTIONAL);
    optional.extend(yields.then(|| YIELD.to_owned()));
    client::Request {
        id: OPEN_ID,
        arguments: Arguments::Open(client::Open {
            mode: native::MONITOR,
            geometry: client::Geometry {
                columns: 0,
                rows: 0,
            },
            required: tokens(&REQUIRED),
            optional,
        }),
    }
}

/// Why a refused stream's client never started, and whether that is
/// retried: an unsupported revision never is, a relay out of resources at
/// the admission rate (#514), anything else passively.
fn unstarted(refused: &StreamRefused) -> (String, Retry) {
    let (_, cause) = CAUSES
        .iter()
        .find(|(cause, _)| *cause == refused.cause)
        .expect("every cause is named");
    let retry = match refused.cause {
        Cause::UnsupportedRevision => Retry::Permanent,
        Cause::OutOfResources => Retry::Admission,
        _ => Retry::Passive,
    };
    let message = &refused.error.message;
    let why = [format!("{cause}: {message}"), (*cause).to_owned()];
    (why[usize::from(message.is_empty())].clone(), retry)
}

/// What each cause of a refusal says.
const CAUSES: [(Cause, &str); 6] = [
    (
        Cause::NotAdvertised,
        "the relay does not advertise the session",
    ),
    (
        Cause::VersionMissing,
        "the session's release is not installed on the relay",
    ),
    (
        Cause::LibraryFailed,
        "the relay cannot load the session's client library",
    ),
    (
        Cause::UnsupportedRevision,
        "the relay does not support its client interface",
    ),
    (
        Cause::OutOfResources,
        "relay out of resources (see c2 monitor list)",
    ),
    (
        Cause::ClientFailed,
        "the relay cannot start the session's client",
    ),
];

/// A refused request's why, as a local refusal is worded: its code, then
/// its message.
fn refused_why(error: &client::Error) -> String {
    format!("{}: {}", error.code, error.message)
}

/// The credit `record` uses if it is an Event: its length as a record,
/// tag included.
fn client_length(record: &RelayStream) -> u32 {
    u32::try_from(record.length()).unwrap_or(u32::MAX)
}

/// A remote session's client: one stream of its relay's link.
#[derive(Clone)]
pub(crate) struct Remote {
    relayed: Arc<Relayed>,
    key: (u64, u32),
    generation: u64,
    /// What Stream opened said the client accepts in one Input.
    largest_input: NonZeroU32,
    read: Reader<ClientEvent>,
}

impl Remote {
    /// The most bytes the relay says its client accepts in one Input
    /// (#1281).
    pub(crate) fn largest_input(&self) -> NonZeroU32 {
        self.largest_input
    }

    /// Queues `request` on the stream while it is live on the established
    /// connection.
    fn send(&self, request: client::Request) -> Result<(), String> {
        let mut state = self.relayed.state();
        let current = state.connection == Some(self.key.0);
        let open = state.streams.get(&self.key).is_some_and(Stream::live);
        if !(current && open) {
            return Err("the session's client is not connected".to_owned());
        }
        state.outbox.push_back(HubRecord {
            stream: self.key.1,
            record: HubStream::Request(request),
        });
        Ok(())
    }

    /// Takes the next thing to drain, granting the credit an Event used
    /// back while the stream lives.
    fn take(&self) -> Option<Result<Item, Ended>> {
        let mut state = self.relayed.state();
        let taken = state.take(self.key);
        self.relayed.settle(&state);
        taken
    }
}

impl State {
    /// The bytes of the sessions' listings this relay has advertised.
    fn listed(&self) -> u64 {
        self.listings.values().map(|length| *length as u64).sum()
    }

    /// The next thing to drain on `key`'s stream, granting the credit an
    /// Event used back while the stream lives on the established
    /// connection.
    fn take(&mut self, key: (u64, u32)) -> Option<Result<Item, Ended>> {
        let current = self.connection == Some(key.0);
        let live = self.streams.get_mut(&key)?;
        let Some(item) = live.items.pop_front() else {
            return live.ended();
        };
        if let (Item::Event(_, amount), true) = (&item, current && live.live()) {
            self.outbox.push_back(HubRecord {
                stream: key.1,
                record: HubStream::Credit(*amount),
            });
        }
        Some(Ok(item))
    }
}

impl Instance for Remote {
    type Event = ClientEvent;

    fn notification(&self) -> Result<i32, String> {
        Ok(self.relayed.notifier.descriptor())
    }

    /// Close stream, once, while the stream lives on the established
    /// connection.
    fn shutdown(&self) {
        let mut state = self.relayed.state();
        let current = state.connection == Some(self.key.0);
        let Some(live) = state.streams.get_mut(&self.key).filter(|live| live.live()) else {
            return;
        };
        if !current {
            return;
        }
        live.closed = true;
        state.outbox.push_back(HubRecord {
            stream: self.key.1,
            record: HubStream::Close,
        });
    }

    /// A request its link does not carry is declined, and nothing is
    /// sent: Yield and Retake without the `yield-v1` link capability in
    /// use.
    fn submit(&self, request_id: u64, request: &Request) -> Result<(), Declined> {
        let request = record::request(request_id, request, self.generation);
        if request.capability().is_some() && !self.relayed.state().yields {
            return Err(UNCARRIED.into());
        }
        self.send(request)?;
        Ok(())
    }

    fn kill(&self, request_id: u64) -> Result<(), String> {
        self.send(client::Request {
            id: request_id,
            arguments: Arguments::Kill(Vec::new()),
        })
    }

    fn drain(&self, id: &SessionId) -> Drain<ClientEvent> {
        match self.take() {
            Some(Ok(item)) => Drain::Events(self.events(id, item)),
            Some(Err(ended)) => Drain::Stop(self.stop(&ended)),
            None => Drain::Stop(Stop::Empty),
        }
    }

    /// Forgets the stream, which has ended.
    fn release(self, _: &SessionId) -> Result<(), String> {
        self.relayed.state().streams.remove(&self.key);
        Ok(())
    }
}

impl Remote {
    /// What one thing drained reports: an Event, read as the record it
    /// carries, or a refused request's answer.
    fn events(&self, id: &SessionId, item: Item) -> Vec<ClientEvent> {
        match item {
            Item::Controlled(controlled) => vec![ClientEvent::Controlled(controlled)],
            Item::FellBehind => vec![ClientEvent::FellBehind],
            Item::Event(event, _) => record::read(&event, |record| (self.read)(id, record)),
            Item::Refused(request_id, declined) => vec![refusal(request_id, declined)],
        }
    }

    /// What the stream's end proves: its run report, or a lost connection.
    fn stop(&self, ended: &Ended) -> Stop {
        match ended {
            Ended::Report(report) => reported(report),
            Ended::Lost(loss) => lost(self.generation, *loss),
            Ended::Unanswered => unanswered(self.generation),
        }
    }
}

/// What a request the relay's library refused reports: monitor Open's
/// refusal makes the client unavailable, as a local Open's would; any
/// other request is answered refused without effect.
fn refusal(request_id: u64, declined: Declined) -> ClientEvent {
    if request_id == OPEN_ID {
        return ClientEvent::Unavailable(declined.why);
    }
    ClientEvent::Answer(
        request_id,
        crate::registry::Answer {
            verdict: crate::registry::Verdict::Rejected(declined),
            ended: None,
        },
    )
}

/// The run report Stream ended carries, read as a local client's terminal
/// evidence is.
fn reported(ended: &StreamEnded) -> Stop {
    let error = |text: &str| native::Bytes {
        data: text.as_ptr(),
        length: text.len() as u64,
    };
    let terminal = native::Terminal {
        generation: ended.generation,
        client_outcome: ended.client_outcome,
        retry: ended.retry,
        leave: ended.leave,
        attachment_detached: ended.attachment_detached,
        connection_closed: ended.connection_closed,
        reserved: Default::default(),
        error: native::Error {
            origin: ended.error.origin,
            reserved: Default::default(),
            code: error(&ended.error.code),
            message: error(&ended.error.message),
        },
    };
    // SAFETY: the error texts point into `ended`, which outlives the read.
    unsafe { instance::terminal(&terminal) }
}

/// A stream given up at the shutdown deadline because its relay never
/// answered Close stream with Stream ended. The hub monitor closed the
/// stream itself and holds nothing of the session's, so only its Leave is
/// unknown (owner decision on #516).
fn unanswered(generation: u64) -> Stop {
    let terminal = instance::Terminal {
        failed: None,
        leave: instance::Leave::Indeterminate,
        detached: false,
        closed: true,
        generation,
        error: instance::Error {
            origin: native::ORIGIN_TRANSPORT,
            code: String::new(),
            message: UNANSWERED.to_owned(),
        },
    };
    Stop::Terminal(UNANSWERED.to_owned(), Retry::None, terminal)
}

/// The owner of a remote client: releasing it tells the supervisor it is
/// done, as a local owner's destroy does.
pub(crate) struct Owner {
    tell: Tell,
    relayed: Arc<Relayed>,
    key: (u64, u32),
}

impl Owner {
    pub(crate) fn release(&self) {
        (self.tell)(Said::Done);
    }

    /// Gives up, at the shutdown deadline, a stream the relay answered but
    /// has not ended: its run is over, unanswered, and its owner is told
    /// so, as a lost link's streams are. Nothing changes for a stream the
    /// relay has ended or not yet answered ([`Owner::abandon`]).
    pub(crate) fn give_up(&self) {
        let mut state = self.relayed.state();
        let running = |live: &&mut Stream| live.opened && matches!(live.end, End::Running);
        let Some(live) = state.streams.get_mut(&self.key).filter(running) else {
            return;
        };
        live.end = End::Ended(Ended::Unanswered);
        (live.tell)(Said::Stopped(Ok(()), Ok(())));
        self.relayed.notifier.set(true);
    }

    /// Gives up a stream the relay has not answered: Close stream goes out
    /// while its connection lasts, and its client never started, with
    /// `why`, retried as `retry`. Nothing changes once the relay has
    /// answered. However slowly a relay answers, it never holds a start
    /// slot or the monitor's exit (#503).
    pub(crate) fn abandon(&self, why: &str, retry: Retry) {
        let mut state = self.relayed.state();
        let unanswered = state
            .streams
            .get(&self.key)
            .is_some_and(|live| !live.opened);
        if !unanswered {
            return;
        }
        state.streams.remove(&self.key);
        if state.connection == Some(self.key.0) {
            state.outbox.push_back(HubRecord {
                stream: self.key.1,
                record: HubStream::Close,
            });
        }
        drop(state);
        (self.tell)(Said::Stopped(Err((why.to_owned(), retry)), Ok(())));
        (self.tell)(Said::Done);
    }
}

#[cfg(test)]
mod tests {
    //! One relay's session streams as its link thread and the client
    //! supervisor see them (#503): what goes out on the link, what the
    //! supervisor is told and what each drain gives. Expected records come
    //! from the protocol's record pages.
    use super::*;
    use climon2_link::{
        EndReason, RequestRefused,
        client::{Barrier, Data, Display, Error},
    };
    use std::{sync::mpsc, time::Duration};

    /// What a stream's owner said, as the supervisor would hear it.
    #[derive(Debug, PartialEq, Eq)]
    enum Heard {
        Published,
        Stopped(Result<(), (String, Retry)>, Result<(), String>),
        Done,
    }

    struct Told {
        heard: mpsc::Receiver<(Heard, Option<Remote>)>,
        tell: Tell,
    }

    fn told() -> Told {
        let (send, heard) = mpsc::channel();
        let send = Mutex::new(send);
        let tell: Tell = Arc::new(move |said| {
            let heard = match said {
                Said::Published(remote) => (Heard::Published, Some(remote)),
                Said::Stopped(ran, workers) => (Heard::Stopped(ran, workers), None),
                Said::Done => (Heard::Done, None),
            };
            send.lock().unwrap().send(heard).unwrap();
        });
        Told { heard, tell }
    }

    impl Told {
        fn next(&self) -> Heard {
            self.heard.try_recv().expect("something was said").0
        }

        fn published(&self) -> Remote {
            let (heard, remote) = self.heard.try_recv().expect("published");
            assert_eq!(heard, Heard::Published);
            remote.unwrap()
        }

        fn quiet(&self) -> bool {
            self.heard.try_recv().is_err()
        }
    }

    /// What the supervisor's reader makes of a record, here: its tag.
    fn tags(_: &SessionId, record: &native::Record) -> Vec<ClientEvent> {
        vec![ClientEvent::Unavailable(record.tag.to_string())]
    }

    /// What the supervisor's reader makes of a diagnostic, here: its code
    /// and message.
    fn words(_: &SessionId, record: &native::Record) -> Vec<ClientEvent> {
        // SAFETY: the test sends only diagnostics on its stream, and their
        // texts live while the record is read.
        let error = unsafe { record.data.diagnostic };
        let text = |bytes| unsafe { instance::text(bytes) };
        let words = format!("{} {}", text(error.code), text(error.message));
        vec![ClientEvent::Unavailable(words)]
    }

    const SESSION: [u8; 16] = [9; 16];

    fn opening(told: &Told, kill_only: bool) -> Opening {
        Opening {
            session: SESSION,
            generation: 3,
            credit: 4096,
            kill_only,
            read: tags,
            tell: Arc::clone(&told.tell),
        }
    }

    fn relayed() -> Arc<Relayed> {
        Arc::new(Relayed::new().unwrap())
    }

    fn listing(id: u8, command: &str) -> Advertisement {
        Advertisement::Session(climon2_link::Session {
            id: [id; 16],
            encoding: 1,
            command: command.as_bytes().to_vec(),
            arguments: Vec::new(),
            working_directory: b"/".to_vec(),
            depth: 1,
            created_at: *b"2026-11-27T09:30:00.000Z",
            release: "9.9.9".to_owned(),
        })
    }

    /// ADV-06 (LM3): each advertised session's listing is held, by the
    /// length of its Session record, until it is withdrawn or replaced, and
    /// a new link's snapshot starts afresh; every relay's count together.
    #[test]
    fn adv_06_listings_are_held_until_withdrawn_or_a_new_link() {
        // Tag, ID, encoding, command, no arguments, "/", depth, creation
        // time and "9.9.9": 71 bytes and the command's.
        let first = relayed();
        let second = relayed();
        let relays = Relays::new(BTreeMap::from([
            (PublicKey::from_bytes([1; 32]), Arc::clone(&first)),
            (PublicKey::from_bytes([2; 32]), Arc::clone(&second)),
        ]));
        assert_eq!(relays.listings(), 0);
        first.advertised(&listing(1, "vim"));
        first.advertised(&listing(2, "top"));
        first.advertised(&listing(1, "nvim"));
        second.advertised(&listing(1, "sh"));
        first.advertised(&Advertisement::SnapshotComplete);
        assert_eq!(relays.listings(), (71 + 4) + (71 + 3) + (71 + 2));
        first.advertised(&Advertisement::Withdrawn([2; 16]));
        assert_eq!(relays.listings(), (71 + 4) + (71 + 2));
        first.linked();
        assert_eq!(relays.listings(), 71 + 2);
    }

    fn id() -> SessionId {
        SessionId::from_bytes(SESSION)
    }

    fn display(bytes: &[u8]) -> Event {
        Event {
            generation: 3,
            data: Data::Display(Display {
                authority: Barrier {
                    period: 1,
                    restoration_id: 1,
                },
                bytes: bytes.to_vec(),
            }),
        }
    }

    fn no_error() -> Error {
        Error {
            origin: 0,
            code: String::new(),
            message: String::new(),
        }
    }

    fn ended(retry: u32, cleanup: u32) -> StreamEnded {
        StreamEnded {
            reason: EndReason::ClientEnded,
            workers_cleanup: cleanup,
            generation: 3,
            client_outcome: native::CLIENT_FAILED,
            retry,
            leave: native::LEAVE_CONFIRMED,
            attachment_detached: 1,
            connection_closed: 1,
            error: Error {
                origin: native::ORIGIN_DAEMON,
                code: "io_error".into(),
                message: "reset".into(),
            },
        }
    }

    fn record(stream: u32, record: HubStream) -> HubRecord {
        HubRecord { stream, record }
    }

    fn opened() -> RelayStream {
        opened_found(false)
    }

    fn opened_found(controlled: bool) -> RelayStream {
        RelayStream::Opened(StreamOpened {
            capabilities: vec!["status-v1".into()],
            controlled,
            largest_input: NonZeroU32::MAX,
        })
    }

    /// LOSS-06 (#505): what Stream opened says of the session's controller
    /// is the first thing its client drains, before any event.
    #[test]
    fn stream_opened_says_first_whether_the_session_had_a_controller() {
        for controlled in [false, true] {
            let relayed = relayed();
            let told = told();
            let connection = relayed.linked();
            relayed.open(opening(&told, false)).unwrap();
            relayed.heard(connection, 1, opened_found(controlled));
            assert!(raised(&relayed), "its word waits to be drained");
            let remote = told.published();
            relayed.heard(connection, 1, RelayStream::Event(display(b"x")));
            let Drain::Events(first) = remote.drain(&id()) else {
                panic!("drained");
            };
            assert_eq!(first, [ClientEvent::Controlled(controlled)]);
            let Drain::Events(next) = remote.drain(&id()) else {
                panic!("drained");
            };
            assert_eq!(
                next,
                [ClientEvent::Unavailable(native::DISPLAY.to_string())]
            );
        }
    }

    /// The client `told` publishes, once it has drained Stream opened's
    /// word that the session had no controller.
    fn answered(told: &Told) -> Remote {
        let remote = told.published();
        let Drain::Events(first) = remote.drain(&id()) else {
            panic!("Stream opened's word");
        };
        assert_eq!(first, [ClientEvent::Controlled(false)]);
        remote
    }

    const NOT_CONNECTED: &str = "the session's client is not connected";

    /// Whether the relay's notifier is raised now.
    fn raised(relayed: &Relayed) -> bool {
        let descriptor = relayed.notifier.descriptor();
        // SAFETY: the notifier outlives the wait.
        let mut table = [unsafe { climon2_platform::notifier::watch_raised(descriptor) }];
        climon2_platform::waiting::wait(&mut table, Duration::ZERO).unwrap() > 0
    }

    /// STR-02: no stream opens while the relay is not linked; once it is,
    /// streams number from 1 on each connection, Open stream carries the
    /// session, the generation and the first credit, and Stream opened
    /// publishes the client and sends monitor Open as request 1, with the
    /// families a local monitor asks for, or a Kill-only client's Kill.
    #[test]
    fn str_02_streams_open_on_a_link_and_number_from_one_on_each_connection() {
        let relayed = relayed();
        let relay = PublicKey::from_bytes([1; 32]);
        let relays = Relays::new(BTreeMap::from([(relay, Arc::clone(&relayed))]));
        let told = told();
        let unknown = PublicKey::from_bytes([2; 32]);
        let unlinked = Some(UNLINKED.to_owned());
        assert_eq!(relays.open(&unknown, opening(&told, false)).err(), unlinked);
        assert_eq!(relays.open(&relay, opening(&told, false)).err(), unlinked);
        let first = relayed.linked();
        relays.open(&relay, opening(&told, false)).unwrap();
        relays.open(&relay, opening(&told, true)).unwrap();
        let open = |number| {
            record(
                number,
                HubStream::Open(OpenStream {
                    session: SESSION,
                    generation: 3,
                    credit: 4096,
                }),
            )
        };
        assert_eq!(relayed.outgoing(), [open(1), open(2)]);
        relayed.heard(first, 1, opened());
        let remote = told.published();
        relayed.heard(first, 2, opened());
        told.published();
        let monitor_open = client::Request {
            id: OPEN_ID,
            arguments: Arguments::Open(client::Open {
                mode: native::MONITOR,
                geometry: client::Geometry {
                    columns: 0,
                    rows: 0,
                },
                required: vec!["daemon-wire-v1".into(), "monitor-v1".into()],
                optional: [
                    "title-v1",
                    "status-v1",
                    "notification-v1",
                    "progress-v1",
                    "focus-v1",
                    "clipboard-v1",
                    "annotations-v1",
                    "break-v1",
                ]
                .map(String::from)
                .to_vec(),
            }),
        };
        let kill = client::Request {
            id: KILL_ID,
            arguments: Arguments::Kill(Vec::new()),
        };
        assert_eq!(
            relayed.outgoing(),
            [
                record(1, HubStream::Request(monitor_open)),
                record(2, HubStream::Request(kill)),
            ]
        );
        assert_eq!(remote.notification(), Ok(relayed.notifier.descriptor()));

        relayed.lost(first, Loss::Lost);
        let second = relayed.linked();
        assert_ne!(first, second);
        relays.open(&relay, opening(&told, false)).unwrap();
        assert_eq!(relayed.outgoing(), [open(1)]);
        assert_eq!(
            remote.submit(5, &Request::Acquire),
            Err(NOT_CONNECTED.into())
        );
    }

    /// STR-04: a refused stream is a create that failed, with its cause and
    /// the relay's words, retried passively unless its revision is not
    /// supported; then its owner is done. A record on a stream nobody opened
    /// is ignored.
    #[test]
    fn str_04_a_refused_stream_is_a_failed_start() {
        let cases = [
            (
                Cause::NotAdvertised,
                "",
                "the relay does not advertise the session",
                Retry::Passive,
            ),
            (
                Cause::VersionMissing,
                "gone",
                "the session's release is not installed on the relay: gone",
                Retry::Passive,
            ),
            (
                Cause::LibraryFailed,
                "bad",
                "the relay cannot load the session's client library: bad",
                Retry::Passive,
            ),
            (
                Cause::UnsupportedRevision,
                "",
                "the relay does not support its client interface",
                Retry::Permanent,
            ),
            (
                Cause::OutOfResources,
                "",
                "relay out of resources (see c2 monitor list)",
                Retry::Admission,
            ),
            (
                Cause::ClientFailed,
                "no room",
                "the relay cannot start the session's client: no room",
                Retry::Passive,
            ),
        ];
        for (cause, message, why, retry) in cases {
            let relayed = relayed();
            let connection = relayed.linked();
            let told = told();
            relayed.open(opening(&told, false)).unwrap();
            relayed.heard(connection, 9, opened());
            assert!(told.quiet());
            let refused = StreamRefused {
                cause,
                error: Error {
                    message: message.into(),
                    ..no_error()
                },
            };
            relayed.heard(connection, 1, RelayStream::Refused(refused));
            let stopped = Heard::Stopped(Err((why.into(), retry)), Ok(()));
            assert_eq!(told.next(), stopped);
            assert_eq!(told.next(), Heard::Done);
            assert!(relayed.state().streams.is_empty());
        }
    }

    /// HOS-01 (#516): a relay's words in a refusal reach the supervisor
    /// inert, and so do an Event's: a diagnostic whose code is an escape
    /// and whose message a line break is read escaped, and grants back the
    /// 23 bytes of credit the relay's record used: its tag, generation,
    /// origin and two lengths, and one byte of each text.
    #[test]
    fn hos_01_a_relays_words_are_drained_inert_and_credited_as_sent() {
        let relayed = relayed();
        let connection = relayed.linked();
        let told = told();
        relayed.open(opening(&told, false)).unwrap();
        let refused = StreamRefused {
            cause: Cause::ClientFailed,
            error: Error {
                message: "\x1b]2;x\x07".into(),
                ..no_error()
            },
        };
        relayed.heard(connection, 1, RelayStream::Refused(refused));
        let why = "the relay cannot start the session's client: \\u{1b}]2;x\\u{7}";
        let stopped = Heard::Stopped(Err((why.into(), Retry::Passive)), Ok(()));
        assert_eq!(told.next(), stopped);
        assert_eq!(told.next(), Heard::Done);

        relayed
            .open(Opening {
                read: words,
                ..opening(&told, false)
            })
            .unwrap();
        relayed.heard(connection, 2, opened());
        let remote = answered(&told);
        relayed.outgoing();
        let diagnostic = Data::Diagnostic(Error {
            origin: 1,
            code: "\x1b".into(),
            message: "\n".into(),
        });
        let event = Event {
            generation: 3,
            data: diagnostic,
        };
        relayed.heard(connection, 2, RelayStream::Event(event));
        let Drain::Events(events) = remote.drain(&id()) else {
            panic!("a diagnostic");
        };
        assert_eq!(events, [ClientEvent::Unavailable("\\u{1b} \\n".into())]);
        assert_eq!(relayed.outgoing(), [record(2, HubStream::Credit(23))]);
    }

    /// LIM-10 (#412, item 10): each Event drained is read as its record and
    /// grants back the credit it used, its record's length; a request the
    /// relay refused is answered refused, and monitor Open's makes the client
    /// unavailable. The notifier is raised while anything waits and cleared
    /// once nothing does.
    #[test]
    fn lim_10_each_event_drained_grants_its_credit_back() {
        let relayed = relayed();
        let connection = relayed.linked();
        let told = told();
        relayed.open(opening(&told, false)).unwrap();
        relayed.heard(connection, 1, opened());
        let remote = answered(&told);
        relayed.outgoing();
        assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
        assert!(!raised(&relayed));
        relayed.heard(connection, 1, RelayStream::Event(display(b"hi")));
        let refused = |id| {
            RelayStream::RequestRefused(RequestRefused {
                request_id: id,
                code: native::FULL,
                error: Error {
                    code: "full".into(),
                    message: "queue full".into(),
                    ..no_error()
                },
            })
        };
        relayed.heard(connection, 1, refused(7));
        relayed.heard(connection, 1, refused(OPEN_ID));
        assert!(raised(&relayed));
        let Drain::Events(events) = remote.drain(&id()) else {
            panic!("an event");
        };
        let display_tag = native::DISPLAY.to_string();
        assert_eq!(events, [ClientEvent::Unavailable(display_tag)]);
        assert_eq!(relayed.outgoing(), [record(1, HubStream::Credit(31))]);
        let Drain::Events(events) = remote.drain(&id()) else {
            panic!("a refusal");
        };
        let rejected = crate::registry::Answer {
            verdict: crate::registry::Verdict::Rejected(Declined::full("full: queue full".into())),
            ended: None,
        };
        assert_eq!(events, [ClientEvent::Answer(7, rejected)]);
        assert!(raised(&relayed), "one more waits");
        let Drain::Events(events) = remote.drain(&id()) else {
            panic!("a refusal");
        };
        let unavailable = ClientEvent::Unavailable("full: queue full".into());
        assert_eq!(events, [unavailable]);
        assert!(relayed.outgoing().is_empty(), "a refusal used no credit");
        assert!(!raised(&relayed));
    }

    /// STR-02 and STR-01: requests and Kills go out on the stream; shutdown
    /// sends Close stream once, after which nothing more is sent and no
    /// credit is granted. Stream ended is the client's run report, read as a
    /// local client's terminal evidence is, and its workers' cleanup; then
    /// the drain is empty and releasing forgets the stream.
    #[test]
    fn str_02_close_stream_then_stream_ended_is_the_run_report() {
        let relayed = relayed();
        let connection = relayed.linked();
        let told = told();
        relayed.open(opening(&told, false)).unwrap();
        relayed.heard(connection, 1, opened());
        let remote = answered(&told);
        relayed.outgoing();
        remote.submit(5, &Request::Acquire).unwrap();
        // Set annotations crosses as any request does (#862).
        let change = climon2_core::wire::Change::new(None, Some(None), None).unwrap();
        remote.submit(9, &Request::Annotate(change)).unwrap();
        remote.kill(6).unwrap();
        let take = client::Request {
            id: 5,
            arguments: Arguments::TakeControl(3),
        };
        let annotate = client::Request {
            id: 9,
            arguments: Arguments::SetAnnotations(client::SetAnnotations {
                fields: native::ANNOTATION_COLOR,
                color: native::COLOR_NONE,
                name: Vec::new(),
                note: Vec::new(),
            }),
        };
        let kill = client::Request {
            id: 6,
            arguments: Arguments::Kill(Vec::new()),
        };
        assert_eq!(
            relayed.outgoing(),
            [
                record(1, HubStream::Request(take)),
                record(1, HubStream::Request(annotate)),
                record(1, HubStream::Request(kill))
            ]
        );
        relayed.heard(connection, 1, RelayStream::Event(display(b"late")));
        remote.shutdown();
        remote.shutdown();
        assert_eq!(relayed.outgoing(), [record(1, HubStream::Close)]);
        let refused = Err(NOT_CONNECTED.into());
        assert_eq!(remote.submit(7, &Request::Acquire), refused);
        assert!(matches!(remote.drain(&id()), Drain::Events(_)));
        assert!(
            relayed.outgoing().is_empty(),
            "no credit after Close stream"
        );

        let report = ended(native::RETRY_PASSIVE, native::CLEANUP_INCOMPLETE);
        relayed.heard(connection, 1, RelayStream::Ended(report));
        let incomplete = Err("worker cleanup incomplete".to_owned());
        assert_eq!(told.next(), Heard::Stopped(Ok(()), incomplete));
        assert!(raised(&relayed));
        let Drain::Stop(Stop::Terminal(message, retry, terminal)) = remote.drain(&id()) else {
            panic!("the run report");
        };
        assert_eq!((message.as_str(), retry), ("reset", Retry::Passive));
        assert_eq!(terminal.failed.as_deref(), Some("io_error: reset"));
        assert_eq!(terminal.leave, instance::Leave::Confirmed);
        assert!(terminal.detached && terminal.closed);
        assert_eq!(terminal.generation, 3);
        assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
        assert!(!raised(&relayed));
        remote.shutdown();
        assert!(relayed.outgoing().is_empty(), "a drained end is not closed");
        assert_eq!(
            remote.submit(8, &Request::Acquire),
            Err(NOT_CONNECTED.into())
        );
        relayed.lost(connection, Loss::Lost);
        assert!(told.quiet(), "a drained end is not lost again");
        remote.clone().release(&id()).unwrap();
        assert!(relayed.state().streams.is_empty());
        assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
        remote.shutdown();
        assert!(relayed.outgoing().is_empty());
    }

    /// #2139: a stream the relay ended because it fell behind says so, once,
    /// after everything else it carried and before its run report. One
    /// that ended for any other reason says nothing of the kind.
    #[test]
    fn a_stream_that_fell_behind_says_so_before_its_end() {
        let reasons = [
            EndReason::FellBehind,
            EndReason::ClientEnded,
            EndReason::StreamViolation,
        ];
        for reason in reasons {
            let relayed = relayed();
            let told = told();
            let connection = relayed.linked();
            relayed.open(opening(&told, false)).unwrap();
            relayed.heard(connection, 1, opened());
            let remote = answered(&told);
            relayed.heard(connection, 1, RelayStream::Event(display(b"last")));
            let report = StreamEnded {
                reason,
                ..ended(native::RETRY_PASSIVE, native::CLEANUP_COMPLETE)
            };
            relayed.heard(connection, 1, RelayStream::Ended(report));
            assert!(
                matches!(remote.drain(&id()), Drain::Events(_)),
                "its output"
            );
            if reason == EndReason::FellBehind {
                let Drain::Events(said) = remote.drain(&id()) else {
                    panic!("that it fell behind");
                };
                assert_eq!(said, [ClientEvent::FellBehind]);
            }
            let stop = remote.drain(&id());
            assert!(
                matches!(stop, Drain::Stop(Stop::Terminal(..))),
                "{reason:?}"
            );
            assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
        }
    }

    /// The link capabilities of a link with `yield-v1` in use, among
    /// others.
    fn yielding() -> BTreeSet<String> {
        ["other-v1".to_owned(), client::YIELD.to_owned()].into()
    }

    /// The optional families of the monitor Open among `sent`.
    fn asked_for(sent: &[HubRecord]) -> Vec<String> {
        let mut opens = sent.iter().filter_map(|record| match &record.record {
            HubStream::Request(client::Request {
                arguments: Arguments::Open(open),
                ..
            }) => Some(open.optional.clone()),
            _ => None,
        });
        opens.next_back().expect("a monitor Open")
    }

    /// ADR 0019 (#1312): on a link with the `yield-v1` link capability in
    /// use, monitor Open asks for the `yield-v1` family after the others,
    /// and Yield and Retake go out as their records in the stream's
    /// generation. The next connection of the same relay, without the
    /// capability, carries neither again.
    #[test]
    fn a_link_with_the_capability_carries_yield_and_retake() {
        let relayed = relayed();
        let connection = relayed.established(&yielding());
        let told = told();
        relayed.open(opening(&told, false)).unwrap();
        relayed.heard(connection, 1, opened());
        let remote = answered(&told);
        let mut optional: Vec<String> = OPTIONAL.iter().map(|name| (*name).to_owned()).collect();
        optional.push("yield-v1".to_owned());
        assert_eq!(asked_for(&relayed.outgoing()), optional);
        assert_eq!(remote.submit(5, &Request::Yield), Ok(()));
        assert_eq!(remote.submit(6, &Request::Retake(4)), Ok(()));
        let sent = |id, arguments| HubRecord {
            stream: 1,
            record: HubStream::Request(client::Request { id, arguments }),
        };
        let retake = Arguments::Retake(client::Retake {
            generation: 3,
            period: 4,
        });
        assert_eq!(
            relayed.outgoing(),
            [sent(5, Arguments::Yield(3)), sent(6, retake)]
        );

        relayed.lost(connection, Loss::Lost);
        let connection = relayed.linked();
        relayed.open(opening(&told, false)).unwrap();
        relayed.heard(connection, 1, opened());
        assert_eq!(asked_for(&relayed.outgoing()).len(), OPTIONAL.len());
    }

    /// ADR 0019: on a link without the `yield-v1` link capability in use,
    /// monitor Open does not ask for the `yield-v1` family, and a remote
    /// instance declines Yield and Retake: nothing is sent, the refusal is
    /// not a want of room, and the stream goes on.
    #[test]
    fn a_link_without_the_capability_carries_neither() {
        let relayed = relayed();
        let connection = relayed.established(&["other-v1".to_owned()].into());
        let told = told();
        relayed.open(opening(&told, false)).unwrap();
        relayed.heard(connection, 1, opened());
        let remote = answered(&told);
        let optional: Vec<String> = OPTIONAL.iter().map(|name| (*name).to_owned()).collect();
        assert_eq!(asked_for(&relayed.outgoing()), optional);
        for request in [Request::Yield, Request::Retake(4)] {
            assert_eq!(remote.submit(5, &request), Err(UNCARRIED.into()));
        }
        assert!(relayed.outgoing().is_empty());
        assert_eq!(remote.submit(5, &Request::Acquire), Ok(()));
        assert_eq!(relayed.outgoing().len(), 1);
    }

    /// An ended stream is not closed, and an event drained after its end
    /// grants no credit.
    #[test]
    fn an_ended_stream_is_not_closed_and_grants_no_credit() {
        let relayed = relayed();
        let connection = relayed.linked();
        let told = told();
        relayed.open(opening(&told, false)).unwrap();
        relayed.heard(connection, 1, opened());
        let remote = told.published();
        relayed.outgoing();
        relayed.heard(connection, 1, RelayStream::Event(display(b"x")));
        let report = ended(native::RETRY_NONE, native::CLEANUP_COMPLETE);
        relayed.heard(connection, 1, RelayStream::Ended(report));
        remote.shutdown();
        assert!(matches!(remote.drain(&id()), Drain::Events(_)));
        assert!(relayed.outgoing().is_empty());
    }

    /// LOSS-02 (#198): when the link ends every stream ends with it: one not
    /// yet answered never started; an open one's drain ends as a lost
    /// connection that proves nothing of its Leave. Neither is retried: the
    /// relay's next advertisement opens the next stream. A stream already ended keeps its report, and
    /// another connection's end changes nothing. Nothing is sent once the
    /// link is gone.
    /// At the shutdown deadline (#516) a stream the relay answered and
    /// never ended is given up once: its owner hears its run is over, and
    /// its drain proves a closed stream whose Leave is unconfirmed and
    /// nothing failed. A stream the relay ended, and one it never answered,
    /// are left as they were.
    #[test]
    fn a_stream_never_ended_is_given_up_with_its_leave_unconfirmed() {
        let relayed = relayed();
        let relay = PublicKey::from_bytes([1; 32]);
        let relays = Relays::new(BTreeMap::from([(relay, Arc::clone(&relayed))]));
        let connection = relayed.linked();
        let (open, over, waiting) = (told(), told(), told());
        let owners =
            [&open, &over, &waiting].map(|told| relays.open(&relay, opening(told, false)).unwrap());
        relayed.heard(connection, 1, opened());
        relayed.heard(connection, 2, opened());
        let remote = answered(&open);
        let ended_first = answered(&over);
        let report = ended(native::RETRY_NONE, native::CLEANUP_COMPLETE);
        relayed.heard(connection, 2, RelayStream::Ended(report));
        assert_eq!(over.next(), Heard::Stopped(Ok(()), Ok(())));
        relayed.outgoing();
        let drained = ended_first.drain(&id());
        assert!(matches!(drained, Drain::Stop(Stop::Terminal(..))));
        assert!(matches!(remote.drain(&id()), Drain::Stop(Stop::Empty)));
        assert!(!raised(&relayed));

        owners.iter().for_each(Owner::give_up);
        owners[0].give_up();
        assert_eq!(open.next(), Heard::Stopped(Ok(()), Ok(())));
        assert!(open.quiet() && over.quiet() && waiting.quiet());
        assert!(raised(&relayed));
        let Drain::Stop(Stop::Terminal(message, retry, terminal)) = remote.drain(&id()) else {
            panic!("a stream given up");
        };
        assert_eq!((message.as_str(), retry), (UNANSWERED, Retry::None));
        assert_eq!(terminal.failed, None);
        assert_eq!(terminal.leave, instance::Leave::Indeterminate);
        assert!(terminal.closed && !terminal.detached);
        assert_eq!(terminal.generation, 3);
        assert_eq!(terminal.error.origin, native::ORIGIN_TRANSPORT);
        assert_eq!(terminal.error.message, UNANSWERED);
        assert_eq!(
            relayed.state().streams.len(),
            3,
            "each waits for its release"
        );
        assert!(relayed.outgoing().is_empty());
    }

    #[test]
    fn every_stream_ends_with_its_link() {
        let relayed = relayed();
        let connection = relayed.linked();
        let (waiting, open, over) = (told(), told(), told());
        relayed.open(opening(&waiting, false)).unwrap();
        relayed.open(opening(&open, false)).unwrap();
        relayed.open(opening(&over, false)).unwrap();
        relayed.heard(connection, 2, opened());
        relayed.heard(connection, 3, opened());
        let remote = answered(&open);
        let ended_first = answered(&over);
        let report = ended(native::RETRY_NONE, native::CLEANUP_COMPLETE);
        relayed.heard(connection, 3, RelayStream::Ended(report));
        assert_eq!(over.next(), Heard::Stopped(Ok(()), Ok(())));
        relayed.lost(connection + 1, Loss::Lost);
        assert!(waiting.quiet());
        assert!(!relayed.outgoing().is_empty(), "still linked");
        relayed.lost(connection, Loss::Lost);
        assert!(raised(&relayed), "a lost stream's end waits to be drained");
        assert_eq!(
            relayed.state().streams.len(),
            2,
            "the unanswered one is gone"
        );
        let lost = Heard::Stopped(Err((LOST.into(), Retry::None)), Ok(()));
        assert_eq!(waiting.next(), lost);
        assert_eq!(waiting.next(), Heard::Done);
        assert_eq!(open.next(), Heard::Stopped(Ok(()), Ok(())));
        assert!(over.quiet());
        assert!(relayed.outgoing().is_empty());
        let refused = Err(NOT_CONNECTED.into());
        assert_eq!(remote.submit(5, &Request::Acquire), refused);
        let Drain::Stop(Stop::Terminal(message, retry, terminal)) = remote.drain(&id()) else {
            panic!("a lost connection");
        };
        assert_eq!((message.as_str(), retry), (LOST, Retry::None));
        assert_eq!(terminal.failed.as_deref(), Some(LOST));
        assert_eq!(terminal.leave, instance::Leave::Indeterminate);
        assert!(!terminal.closed && !terminal.detached);
        assert_eq!(terminal.error.origin, native::ORIGIN_TRANSPORT);
        let Drain::Stop(Stop::Terminal(_, retry, _)) = ended_first.drain(&id()) else {
            panic!("its own report");
        };
        assert_eq!(retry, Retry::None);
    }

    /// #503: a stream's owner is told its run is over, for Stream ended and
    /// for a lost link alike, while no drain can give the stream's end yet.
    /// A drain first would let the supervisor release the client and hear
    /// its owner done before the run's report, which a shutdown then lacks.
    #[test]
    fn the_run_is_over_before_its_end_can_be_drained() {
        let ends: [fn(&Arc<Relayed>, u64); 2] = [
            |relayed, connection| {
                let report = ended(native::RETRY_NONE, native::CLEANUP_COMPLETE);
                relayed.heard(connection, 1, RelayStream::Ended(report));
            },
            |relayed, connection| relayed.lost(connection, Loss::Lost),
        ];
        for end in ends {
            let relayed = relayed();
            let connection = relayed.linked();
            let (send, drainable) = mpsc::channel();
            let watched = Arc::downgrade(&relayed);
            let send = Mutex::new(send);
            let tell: Tell = Arc::new(move |said| {
                if let Said::Stopped(..) = said {
                    let relayed = watched.upgrade().unwrap();
                    let state = relayed.state.try_lock();
                    let waiting =
                        state.is_ok_and(|state| state.streams.values().any(Stream::waiting));
                    send.lock().unwrap().send(waiting).unwrap();
                }
            });
            let opening = Opening {
                tell,
                ..opening(&told(), false)
            };
            relayed.open(opening).unwrap();
            relayed.heard(connection, 1, opened());
            end(&relayed, connection);
            assert_eq!(drainable.try_recv(), Ok(false), "told while drainable");
        }
    }

    /// EXT-01 and EXT-02 (#118; owner decision on #947), pure: shutdown
    /// has begun, Close stream is on its way, and only then does the hub
    /// monitor hear that its link ended. A link the relay ended on purpose
    /// (a cut, a forget, a replacing pairing) leaves the session's Leave
    /// needing no confirmation, so the exit is clean. A link that ended any
    /// other way in the same window still fails the exit, naming the lost
    /// Leave, the failed client and the unconfirmed closure.
    #[test]
    fn a_link_the_relay_ends_on_purpose_just_after_shutdown_begins_leaves_cleanly() {
        use crate::shutdown::{Evidence, Report, Verdict};
        use climon2_core::monitor_status::Cause;
        let at = crate::machine::SessionAt::local(id());
        let verdict = |cause: Cause| {
            let relayed = relayed();
            let connection = relayed.linked();
            let told = told();
            relayed.open(opening(&told, false)).unwrap();
            relayed.heard(connection, 1, opened());
            let remote = answered(&told);
            relayed.outgoing();
            remote.shutdown();
            assert_eq!(relayed.outgoing(), [record(1, HubStream::Close)]);
            relayed.lost(connection, Loss::of(cause));
            assert_eq!(told.next(), Heard::Stopped(Ok(()), Ok(())));
            let Drain::Stop(Stop::Terminal(message, retry, terminal)) = remote.drain(&id()) else {
                panic!("{cause:?}: the link's end");
            };
            assert_eq!((message.as_str(), retry), (LOST, Retry::None), "{cause:?}");
            let evidence = Evidence {
                current: true,
                published: true,
                terminal: Some(terminal),
                workers: Some(Ok(())),
                released: true,
                destroyed: Some(Ok(())),
                joined: true,
            };
            let report = Report {
                instances: vec![(at.clone(), evidence)],
                unfinished: Vec::new(),
            };
            report.verdict()
        };
        for cause in [Cause::Cut, Cause::NotPaired, Cause::Replaced] {
            assert_eq!(verdict(cause), Verdict::Clean, "{cause:?}");
        }
        let lost = Verdict::Failed(format!(
            "monitor shutdown unconfirmed: session {at}: Leave unconfirmed, \
             client failed: {LOST}, connection closure unconfirmed"
        ));
        for cause in [
            Cause::LinkLost,
            Cause::RelayStopping,
            Cause::RelayRestarting,
            Cause::OnHold,
            Cause::Busy,
            Cause::ProtocolViolation,
            Cause::RelayFull,
            Cause::Incompatible,
            Cause::Disconnected,
            Cause::Forgotten,
            Cause::Stopped,
            Cause::Unknown,
        ] {
            assert_eq!(verdict(cause), lost, "{cause:?}");
        }
    }

    /// A remote client's owner is done once its handles are released.
    /// Abandoning a stream the relay has not answered sends Close stream on
    /// its connection and ends it as a start that failed, with why and its
    /// retry; once answered, or on a connection that has ended, nothing more
    /// is sent, and an answer that comes after is ignored.
    #[test]
    fn an_unanswered_stream_can_be_abandoned_and_a_released_one_is_done() {
        let relayed = relayed();
        let relay = PublicKey::from_bytes([1; 32]);
        let relays = Relays::new(BTreeMap::from([(relay, Arc::clone(&relayed))]));
        let connection = relayed.linked();
        let told = told();
        let owner = relays.open(&relay, opening(&told, false)).unwrap();
        relayed.outgoing();
        owner.abandon("too slow", Retry::Passive);
        assert_eq!(relayed.outgoing(), [record(1, HubStream::Close)]);
        let gave_up = Heard::Stopped(Err(("too slow".into(), Retry::Passive)), Ok(()));
        assert_eq!(told.next(), gave_up);
        assert_eq!(told.next(), Heard::Done);
        owner.abandon("again", Retry::None);
        relayed.heard(connection, 1, opened());
        assert!(told.quiet());
        assert!(relayed.outgoing().is_empty());

        let answered = relays.open(&relay, opening(&told, false)).unwrap();
        relayed.heard(connection, 2, opened());
        told.published();
        answered.abandon("too late", Retry::None);
        assert!(told.quiet());
        answered.release();
        assert_eq!(told.next(), Heard::Done);

        let stranded = relays.open(&relay, opening(&told, false)).unwrap();
        relayed.lost(connection + 1, Loss::Lost);
        let _ = relayed.linked();
        relayed.outgoing();
        stranded.abandon("stopping", Retry::None);
        assert!(relayed.outgoing().is_empty(), "its connection is gone");
        assert_eq!(
            told.next(),
            Heard::Stopped(Err(("stopping".into(), Retry::None)), Ok(()))
        );
    }
}
