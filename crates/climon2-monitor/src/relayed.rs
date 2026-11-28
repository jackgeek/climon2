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
mod record;

use crate::registry::ClientEvent;
use climon2_core::{SessionId, native};
use climon2_embed::{
    instance::{self, Cleanup, Drain, Instance, KILL_ID, OPEN_ID, Reader, Retry, Stop},
    owner::{OPTIONAL, REQUIRED},
    request::Request,
};
use climon2_link::{
    Cause, HubRecord, HubStream, OpenStream, PublicKey, RelayStream, StreamEnded, StreamRefused,
    client::{self, Arguments, Event},
};
use climon2_platform::notifier::Notifier;
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// Why a stream with no Stream ended is over: its link ended first.
const LOST: &str = "the link to the relay ended";
/// Why a stream cannot open.
const UNLINKED: &str = "the relay is not linked";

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
pub(crate) struct Relays(BTreeMap<PublicKey, Arc<Relayed>>);

impl Relays {
    pub(crate) fn new(relays: BTreeMap<PublicKey, Arc<Relayed>>) -> Self {
        Self(relays)
    }

    /// How many links are held.
    pub(crate) fn len(&self) -> u64 {
        self.0.len() as u64
    }

    /// Opens a stream to one of `relay`'s sessions, as `opening` says; or
    /// why it cannot open now.
    /// Its owner: what the supervisor releases, or abandons unanswered.
    pub(crate) fn open(&self, relay: &PublicKey, opening: Opening) -> Result<Owner, String> {
        let relayed = self.0.get(relay).ok_or_else(|| UNLINKED.to_owned())?;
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
    /// The next stream number on this connection.
    next: u32,
    /// Records for the link thread to send on this connection.
    outbox: VecDeque<HubRecord>,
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

    /// Its link connection has ended: one that has ended already keeps its
    /// report, one not yet answered never started and is gone, and any
    /// other ends as a lost connection. What its owner is told goes into
    /// `told`; whether it stays to be drained.
    fn lose(&mut self, told: &mut Vec<(Tell, Said)>) -> bool {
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
        self.end = End::Ended(Ended::Lost);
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
    Event(Event, u32),
    /// A request the relay's library did not accept: its ID and why.
    Refused(u64, String),
}

enum Ended {
    Report(StreamEnded),
    Lost,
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
            end: End::Running,
        };
        state.streams.insert((connection, number), stream);
        Ok((connection, number))
    }

    /// The link thread's link connection is established: streams number
    /// from 1 on it. Its number.
    pub(crate) fn linked(&self) -> u64 {
        let mut state = self.state();
        state.connections += 1;
        let connection = state.connections;
        state.connection = Some(connection);
        state.next = 1;
        state.outbox.clear();
        connection
    }

    /// What the link thread sends next on the established connection.
    pub(crate) fn outgoing(&self) -> Vec<HubRecord> {
        self.state().outbox.drain(..).collect()
    }

    /// The relay sent `record` on `stream` of `connection`.
    pub(crate) fn heard(self: &Arc<Self>, connection: u64, stream: u32, record: RelayStream) {
        let key = (connection, stream);
        let state = self.state();
        if !state.streams.contains_key(&key) {
            return;
        }
        match record {
            RelayStream::Opened(_) | RelayStream::Refused(_) => self.answered(state, key, record),
            RelayStream::Ended(ended) => self.ended(state, key, ended),
            queued => self.queue(state, key, queued),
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
        let RelayStream::Refused(refused) = record else {
            return self.opened(state, key);
        };
        let live = state.streams.remove(&key).expect("a live stream");
        drop(state);
        (live.tell)(Said::Stopped(Err(unstarted(&refused)), Ok(())));
        (live.tell)(Said::Done);
    }

    /// The relay answered `key`'s stream Stream opened: its first request
    /// goes out, and its client is published.
    fn opened(self: &Arc<Self>, mut state: MutexGuard<'_, State>, key: (u64, u32)) {
        let live = state.streams.get_mut(&key).expect("a live stream");
        live.opened = true;
        let request = first(live.kill_only);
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
            read,
        }));
    }

    /// `key`'s stream has ended with its client's run report.
    fn ended(&self, mut state: MutexGuard<'_, State>, key: (u64, u32), ended: StreamEnded) {
        let live = state.streams.get_mut(&key).expect("a live stream");
        let workers = Cleanup::of(ended.workers_cleanup).result();
        live.end = End::Ended(Ended::Report(ended));
        let tell = Arc::clone(&live.tell);
        self.notifier.set(true);
        drop(state);
        tell(Said::Stopped(Ok(()), workers));
    }

    /// An Event, or a Request refused, waits on `key`'s stream to be
    /// drained.
    fn queue(&self, mut state: MutexGuard<'_, State>, key: (u64, u32), record: RelayStream) {
        let item = match record {
            RelayStream::Event(event) => {
                let length = client_length(&event);
                Item::Event(event, length)
            }
            RelayStream::RequestRefused(refused) => {
                Item::Refused(refused.request_id, refused_why(&refused.error))
            }
            other => unreachable!("{other:?} is not drained"),
        };
        let live = state.streams.get_mut(&key).expect("a live stream");
        live.items.push_back(item);
        self.notifier.set(true);
    }

    /// The link connection `connection` has ended, and every stream with
    /// it, as a lost connection.
    pub(crate) fn lost(&self, connection: u64) {
        let mut state = self.state();
        if state.connection == Some(connection) {
            state.connection = None;
            state.outbox.clear();
        }
        let mut told = Vec::new();
        state
            .streams
            .retain(|(on, _), live| *on != connection || live.lose(&mut told));
        self.notifier.set(true);
        drop(state);
        for (tell, said) in told {
            tell(said);
        }
    }

    /// Clears the notifier once no stream has anything to drain.
    fn settle(&self, state: &State) {
        if !state.streams.values().any(Stream::waiting) {
            self.notifier.set(false);
        }
    }
}

/// The first request a stream's client submits once it is opened:
/// monitor Open, as for a local session, or a Kill-only client's Kill.
fn first(kill_only: bool) -> client::Request {
    if kill_only {
        return client::Request {
            id: KILL_ID,
            arguments: Arguments::Kill(Vec::new()),
        };
    }
    let tokens = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    client::Request {
        id: OPEN_ID,
        arguments: Arguments::Open(client::Open {
            mode: native::MONITOR,
            geometry: client::Geometry {
                columns: 0,
                rows: 0,
            },
            required: tokens(&REQUIRED),
            optional: tokens(&OPTIONAL),
        }),
    }
}

/// Why a refused stream's client never started, and whether that is
/// retried: an unsupported revision never is, anything else passively.
fn unstarted(refused: &StreamRefused) -> (String, Retry) {
    let (_, cause) = CAUSES
        .iter()
        .find(|(cause, _)| *cause == refused.cause)
        .expect("every cause is named");
    let retry = [Retry::Passive, Retry::Permanent]
        [usize::from(refused.cause == Cause::UnsupportedRevision)];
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
    (Cause::OutOfResources, "relay out of resources"),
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

/// The credit an Event uses: its length as a record, tag included.
fn client_length(event: &Event) -> u32 {
    let length = RelayStream::Event(event.clone()).length();
    u32::try_from(length).unwrap_or(u32::MAX)
}

/// A remote session's client: one stream of its relay's link.
#[derive(Clone)]
pub(crate) struct Remote {
    relayed: Arc<Relayed>,
    key: (u64, u32),
    generation: u64,
    read: Reader<ClientEvent>,
}

impl Remote {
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

    fn submit(&self, request_id: u64, request: &Request) -> Result<(), String> {
        self.send(record::request(request_id, request, self.generation))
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
            Item::Event(event, _) => record::read(&event, |record| (self.read)(id, record)),
            Item::Refused(request_id, why) => vec![refusal(request_id, why)],
        }
    }

    /// What the stream's end proves: its run report, or a lost connection.
    fn stop(&self, ended: &Ended) -> Stop {
        match ended {
            Ended::Report(report) => reported(report),
            Ended::Lost => lost(self.generation),
        }
    }
}

/// What a request the relay's library refused reports: monitor Open's
/// refusal makes the client unavailable, as a local Open's would; any
/// other request is answered refused without effect.
fn refusal(request_id: u64, why: String) -> ClientEvent {
    if request_id == OPEN_ID {
        return ClientEvent::Unavailable(why);
    }
    ClientEvent::Answer(
        request_id,
        crate::registry::Answer {
            verdict: crate::registry::Verdict::Rejected(why),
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

/// A stream whose link ended before its Stream ended: a lost connection,
/// which proves nothing of its Leave. Its relay's next advertisement, not
/// a retry, opens the next stream.
fn lost(generation: u64) -> Stop {
    let terminal = instance::Terminal {
        failed: Some(LOST.to_owned()),
        leave: instance::Leave::Indeterminate,
        detached: false,
        closed: false,
        generation,
        error: instance::Error {
            origin: native::ORIGIN_TRANSPORT,
            code: String::new(),
            message: LOST.to_owned(),
        },
    };
    Stop::Terminal(LOST.to_owned(), Retry::None, terminal)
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
mod tests;
