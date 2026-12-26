//! One link's session streams on the relay (#503; resolutions #195 and
//! #480). The relay creates a client instance only when its hub monitor
//! opens a stream, from the session's own release's client library, and
//! never retries one by itself. Each stream is one instance: the hub
//! monitor's requests go into it as they arrive, its events go out within
//! the stream's credit, and its run report ends the stream. Close stream,
//! a stream violation and the link's end each shut the instance down,
//! which attempts a deliberate Leave. At the link's end a client that
//! controls its session yields it first (`parting.rs`; #1312).
//!
//! Everything here runs on the link connection's own thread, between two
//! steps of the link code; each instance runs on its own owner thread, and
//! a release's client library first loads on a thread of its own
//! (`loading.rs`).
mod behind;
mod fitting;
mod loading;
mod parting;
pub(crate) mod turns;

use crate::{
    admit::{Admitting, Key, Unadmitted},
    advertise::Live,
    authority::Open,
    records,
};
use climon2_core::{
    SessionId, VersionName,
    keys::ControlKey,
    layout::{ExecutableHome, HomeLayout},
    metadata::SessionMetadata,
    native,
};
use climon2_embed::{
    instance::{Cleanup, Drain, Instance as _, Local, Retry, Stop, Terminal},
    load::Loaded,
    owner::{self, Environment, Owner, Role, Signal, Startup},
};
use climon2_link::{
    Cause, EndReason, HubRecord, HubStream, MonitorInstance, OpenStream, Refused, RelayRecord,
    RelayStream, RequestRefused, StreamEnded, StreamOpened, StreamRefused,
    client::{self, Answer, Arguments, Data, Error, Event},
};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    num::NonZeroU32,
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

pub(crate) use loading::Library;
use loading::{Loads, Opening, Release};

/// What every stream's client instance is made from, shared by every
/// link.
pub(crate) struct Embedding {
    /// Loads each session's own release's client library, once per
    /// release.
    pub(crate) load: Library,
    /// Where the releases are installed, if the relay runs from one.
    pub(crate) executables: Option<ExecutableHome>,
    pub(crate) home: HomeLayout,
    pub(crate) runtime: PathBuf,
    pub(crate) escape: ControlKey,
    pub(crate) take_control: Option<climon2_core::keys::TakeControlKey>,
    pub(crate) limits: native::Limits,
    /// What admission reserves for each client, shared by every link.
    pub(crate) admitting: Arc<Admitting>,
    /// The most bytes a link connection holds that its socket has not
    /// taken: `memory.queue_bytes_total`, as they are the clients' events
    /// on their way out.
    pub(crate) unsent_bytes: u64,
    /// The library log's filter.
    pub(crate) filter: String,
}

impl Embedding {
    /// What gives `version`'s release, on the thread that calls it: loaded,
    /// once per release, with its reservation held.
    fn release(&self, version: &VersionName) -> impl FnOnce() -> Release + Send + 'static {
        let (admitting, load) = (Arc::clone(&self.admitting), Arc::clone(&self.load));
        let version = version.clone();
        move || admitting.release(&version, || load(&version))
    }
}

/// Where the relay sends what its streams say: its end of the link.
pub(crate) trait Outbox {
    fn send(&mut self, record: &RelayRecord) -> Result<(), Refused>;

    /// How many bytes of events the link takes in this pass: any, unless
    /// what it was given before still waits for its socket.
    fn room(&self) -> usize {
        usize::MAX
    }
}

impl Outbox for climon2_link::RelayEnd {
    fn send(&mut self, record: &RelayRecord) -> Result<(), Refused> {
        climon2_link::RelayEnd::send(self, record)
    }
}

/// What an owner thread said, and of which stream.
type Said = (u32, Signal<Event>);

/// One link's session streams.
pub(crate) struct Streams<'a> {
    embedding: &'a Embedding,
    /// The connection whose streams these are.
    connection: u64,
    tell: Sender<Said>,
    told: Receiver<Said>,
    live: BTreeMap<u32, Stream>,
    /// The streams opened whose release is still loading.
    loads: Loads,
    /// The stream whose turn at the link's room comes first; none, the
    /// first stream.
    next: Option<u32>,
    /// The monitor instance the connection's Hello stated, once it has.
    monitor: Arc<OnceLock<MonitorInstance>>,
    /// Whether the link has the `yield-v1` link capability in use: a
    /// client that controls its session then yields it before it leaves
    /// when the link ends (#1312) or its stream falls behind (#2127).
    yields: bool,
    /// The longest record the hub monitor accepts, as its Hello stated.
    largest: u32,
}

/// One stream's client instance, from its owner thread's start until that
/// thread is joined.
struct Stream {
    id: SessionId,
    generation: u64,
    capabilities: &'static [String],
    /// Whether the latest pass found the session with a controller when
    /// the stream was opened (#505).
    controlled: bool,
    /// The most bytes of one Input its client accepts (#1281).
    largest_input: NonZeroU32,
    owner: Option<Owner>,
    /// The handles, once published and until released.
    client: Option<Local<Event>>,
    /// Events drained and not yet sent for want of credit.
    pending: VecDeque<Event>,
    /// Since when they have waited for credit: since then the client has
    /// not been drained, so its own delivery stall deadline runs from then.
    starved: Option<Instant>,
    /// Why the stream ends, once something other than the client ended
    /// it: Close stream or a stream violation. Its unsent events are
    /// dropped.
    reason: Option<EndReason>,
    /// The client's end as its evidence proves it, once drained: its
    /// terminal evidence and the retry it says, or why there is none.
    terminal: Option<Result<(Terminal, Retry), String>>,
    /// Run returned, with what its report says of its workers.
    stopped: Option<Cleanup>,
    /// Whether the client controls its session: it was granted control
    /// and has neither had it revoked nor yielded it since.
    controls: bool,
    /// What decides how the client parts when the relay leaves its
    /// stream (#1312, #2127).
    parting: parting::Parting,
    /// The first 8 digits of the monitor instance whose stream it is, as
    /// each of its records in the log names it (spec #705, G2).
    monitor: String,
    /// What the next event wants, while its events wait.
    #[cfg(feature = "test-hooks")]
    wanting: crate::hooks::Wanting,
    /// What a test build last said as it kept the stream
    /// (`hooks::stream_kept`).
    #[cfg(feature = "test-hooks")]
    said: Option<crate::hooks::Kept>,
}

impl<'a> Streams<'a> {
    /// The streams of `connection`.
    pub(crate) fn new(embedding: &'a Embedding, connection: u64) -> Self {
        let (tell, told) = mpsc::channel();
        Self {
            embedding,
            connection,
            tell,
            told,
            live: BTreeMap::new(),
            loads: Loads::new(),
            next: None,
            monitor: Arc::default(),
            yields: false,
            largest: u32::MAX,
        }
    }

    /// The link is established with the link capabilities `shared` in
    /// use, to a hub monitor that accepts records of at most `largest`
    /// bytes.
    pub(crate) fn carrying(&mut self, shared: &BTreeSet<String>, largest: u32) {
        self.yields = shared.contains(client::YIELD);
        self.largest = largest;
    }

    /// These streams, of the connection whose Hello states `monitor`.
    pub(crate) fn of(mut self, monitor: Arc<OnceLock<MonitorInstance>>) -> Self {
        self.monitor = monitor;
        self
    }

    /// The first 8 digits of the monitor instance the connection's Hello
    /// stated, which name its streams' library logs (#746) and each
    /// session record in the relay's log (G2).
    fn monitor(&self) -> String {
        let stated = self.monitor.get();
        stated.unwrap_or(&MonitorInstance::RELAY).short()
    }

    /// Acts on what the hub monitor sent on session streams. `advertised`
    /// gives what the latest pass found of an advertised session.
    pub(crate) fn hear(
        &mut self,
        records: Vec<HubRecord>,
        advertised: impl Fn(&SessionId) -> Option<Live>,
        outbox: &mut dyn Outbox,
    ) {
        for record in records {
            self.heard(record, &advertised, outbox);
        }
    }

    /// Acts on one record the hub monitor sent on a session stream. Credit
    /// is the link code's.
    fn heard(
        &mut self,
        HubRecord { stream, record }: HubRecord,
        advertised: &impl Fn(&SessionId) -> Option<Live>,
        outbox: &mut dyn Outbox,
    ) {
        match record {
            HubStream::Open(open) => {
                let id = SessionId::from_bytes(open.session);
                self.open(stream, &open, advertised(&id), outbox);
            }
            record => self.on_stream(stream, record, outbox),
        }
    }

    /// A record on a stream that has begun: a request to submit, or Close
    /// stream.
    fn on_stream(&mut self, stream: u32, record: HubStream, outbox: &mut dyn Outbox) {
        match record {
            HubStream::Request(request) => self.request(stream, &request, outbox),
            HubStream::Close => self.end(stream, EndReason::ClientEnded),
            _ => {}
        }
    }

    /// The hub monitor broke a rule of each of `streams`: each ends as a
    /// stream violation.
    pub(crate) fn broken(&mut self, streams: Vec<u32>) {
        for stream in streams {
            self.end(stream, EndReason::StreamViolation);
        }
    }

    /// Starts a client for `stream`, from `live` when the session is
    /// advertised, or refuses the stream. One whose release this relay has
    /// not loaded yet waits for its load.
    fn open(
        &mut self,
        stream: u32,
        open: &OpenStream,
        live: Option<Live>,
        outbox: &mut dyn Outbox,
    ) {
        let Some(live) = live else {
            let refused = refusal(Cause::NotAdvertised, String::new());
            return send(outbox, stream, RelayStream::Refused(refused));
        };
        let version = &live.metadata.climon2_version;
        let loaded = self.embedding.admitting.qualified(version);
        let release = self.embedding.release(version);
        let opening = Opening {
            stream,
            live,
            generation: open.generation,
            limits: fitting::fitted(self.embedding.limits, self.largest.min(open.credit)),
            reason: None,
        };
        if loaded {
            self.begin(opening, release(), outbox);
        } else {
            self.loads.wait(opening, release);
        }
    }

    /// Starts the client of `opening`, whose release came to `release`, or
    /// refuses its stream: whether that gave the link something to send.
    fn begin(&mut self, opening: Opening, release: Release, outbox: &mut dyn Outbox) -> bool {
        let stream = opening.stream;
        match self.start(opening, release) {
            Ok(started) => {
                self.live.insert(stream, started);
                false
            }
            Err(refused) => {
                send(outbox, stream, RelayStream::Refused(refused));
                true
            }
        }
    }

    /// Admits the client of `opening` from its `release`, then starts the
    /// client's owner thread; what admission reserved for the client is
    /// freed if it cannot start.
    fn start(&self, opening: Opening, release: Release) -> Result<Stream, StreamRefused> {
        let Opening {
            stream,
            live,
            generation,
            limits,
            reason,
        } = opening;
        let metadata = &live.metadata;
        let (loaded, stack) = self.admit(stream, release, &metadata.climon2_version)?;
        let spawned = self.spawn(stream, metadata, (generation, limits), &loaded, stack);
        if spawned.is_err() {
            self.embedding.admitting.free(self.key(stream));
        }
        let owner = spawned?;
        let id = metadata.session_id.clone();
        let monitor = self.monitor();
        tracing::info!(session = %id, monitor, stream, "session stream opened");
        Ok(Stream {
            id,
            monitor,
            generation,
            capabilities: loaded.capabilities,
            controlled: live.controlled,
            largest_input: limits.largest_input(),
            owner: Some(owner),
            client: None,
            pending: VecDeque::new(),
            starved: None,
            reason,
            terminal: None,
            stopped: None,
            controls: false,
            parting: parting::Parting::default(),
            #[cfg(feature = "test-hooks")]
            wanting: crate::hooks::Wanting::Credit,
            #[cfg(feature = "test-hooks")]
            said: None,
        })
    }

    /// The client of `stream` across the relay's connections.
    fn key(&self, stream: u32) -> Key {
        (self.connection, stream)
    }

    /// The library `release` gave, of `version`, and the stack of a client
    /// admission has reserved for `stream`, or why the stream is refused:
    /// out of resources when admission is short.
    fn admit(
        &self,
        stream: u32,
        release: Release,
        version: &VersionName,
    ) -> Result<(Loaded, u64), StreamRefused> {
        let embedding = self.embedding;
        let refused = |unadmitted| self.unadmitted(version, unadmitted);
        let loaded = release.map_err(refused)?;
        let stack = embedding
            .admitting
            .client(self.key(stream), &loaded.requirements, &embedding.limits)
            .map_err(refused)?;
        Ok((loaded, stack))
    }

    /// Why a stream of a session of `version` is refused: out of resources
    /// when admission is short; a missing version, or a library that
    /// failed, when its release is refused.
    fn unadmitted(&self, version: &VersionName, unadmitted: Unadmitted) -> StreamRefused {
        let refusal = match unadmitted {
            Unadmitted::Short(why) => return refusal(Cause::OutOfResources, why),
            Unadmitted::Refused(refusal) => refusal,
        };
        let installed = self
            .embedding
            .executables
            .as_ref()
            .map(ExecutableHome::path);
        let present = installed.is_some_and(|home| home.join(version.as_str()).is_dir());
        let cause = [Cause::VersionMissing, Cause::LibraryFailed][usize::from(present)];
        refusal_of(cause, refusal.message())
    }

    /// Starts the owner thread of `stream`'s client, of a connection
    /// generation and with limits of its own, from `loaded`, on a stack of
    /// `stack` bytes.
    fn spawn(
        &self,
        stream: u32,
        metadata: &SessionMetadata,
        (generation, limits): (u64, native::Limits),
        loaded: &Loaded,
        stack: u64,
    ) -> Result<Owner, StreamRefused> {
        let embedding = self.embedding;
        let environment = Environment {
            home: &embedding.home,
            runtime: &embedding.runtime,
            escape: embedding.escape,
            take_control: embedding.take_control,
            limits,
            filter: &embedding.filter,
        };
        let failed = |error: std::io::Error| refusal_of(Cause::ClientFailed, &error.to_string());
        let monitor = self.monitor();
        let startup =
            Startup::relayed(&environment, metadata, generation, &monitor).map_err(failed)?;
        let tell = self.tell.clone();
        let told = move |signal| {
            let _ = tell.send((stream, signal));
        };
        let id = metadata.session_id.clone();
        owner::spawn(
            loaded.functions,
            stack,
            startup,
            id,
            Role::Relayed,
            records::read,
            told,
        )
        .map_err(failed)
    }

    /// Submits a request on `stream` as the hub monitor sent it; a refusal
    /// goes back as Request refused. On a stream the relay is leaving,
    /// nothing more is submitted or answered ([`Stream::submitting`]).
    fn request(
        &mut self,
        stream: u32,
        request: &climon2_link::client::Request,
        outbox: &mut dyn Outbox,
    ) {
        let Some(live) = self.live.get_mut(&stream) else {
            return;
        };
        let Some(client) = live.submitting() else {
            return;
        };
        if matches!(request.arguments, Arguments::Kill(_)) {
            let monitor = &live.monitor;
            tracing::info!(session = %live.id, monitor, stream, "hub monitor asked to kill a session");
        }
        let submitted = records::submitted(request);
        // SAFETY: the native request points into `request` and `submitted`,
        // which outlive the call.
        let Err(refused) = (unsafe { client.submit_native(submitted.request()) }) else {
            return live.parting.accepted(request);
        };
        let refused = RequestRefused {
            request_id: request.id,
            code: refused.code,
            error: Error {
                origin: refused.error.origin,
                code: refused.error.code,
                message: refused.error.message,
            },
        };
        send(outbox, stream, RelayStream::RequestRefused(refused));
    }

    /// `stream` ends for `reason`: its client is asked to stop, now or as
    /// soon as it is published. One that already waits for the answer to
    /// its own Yield leaves by that ([`Stream::leave`]).
    fn end(&mut self, stream: u32, reason: EndReason) {
        self.loads.end(stream, reason);
        if let Some(live) = self.live.get_mut(&stream) {
            live.reason.get_or_insert(reason);
            live.leave();
        }
    }

    /// The link has ended: every stream's client is asked to stop, and
    /// none starts any more. A client that yields its session first
    /// ([`Stream::part`]) is asked once its Yield is answered; every
    /// other at once.
    pub(crate) fn close(&mut self) {
        self.loads.forget();
        for (stream, live) in &mut self.live {
            live.reason.get_or_insert(EndReason::ClientEnded);
            live.part(*stream, self.yields);
        }
    }

    /// The sessions the hub monitor has a stream open to now, in stream
    /// order, and whether its client controls each.
    pub(crate) fn sessions(&self) -> Vec<Open> {
        let open = self.live.values().filter(|live| live.client.is_some());
        let shown = |live: &Stream| Open {
            id: live.id.clone(),
            controls: live.controls,
        };
        open.map(shown).collect()
    }

    /// Whether every stream's owner thread has been joined, and no library
    /// is loading.
    pub(crate) fn idle(&self) -> bool {
        self.live.is_empty() && self.loads.idle()
    }

    /// How many libraries are loading, and how many streams' clients have
    /// not been joined.
    pub(crate) fn running(&self) -> [usize; 2] {
        [self.loads.under_way(), self.live.len()]
    }

    /// Between two steps of the link: the clients whose release has loaded
    /// start, then what the owner threads said, then
    /// each client's events within its credit, and each stream that is
    /// over ended. Whether that gave the link something to send.
    /// A stream whose events have waited for credit for three quarters of
    /// `deadlines.delivery_stall_ms` by `now` falls behind (#514; L4, LM11),
    /// and its client yields its session first if it owes that (#2127).
    pub(crate) fn serve(&mut self, outbox: &mut dyn Outbox, now: Instant) -> bool {
        let mut sent = self.loaded(outbox);
        while let Ok((stream, signal)) = self.told.try_recv() {
            sent |= self.signalled(stream, signal, outbox);
        }
        let behind = behind::behind(self.embedding.limits.delivery_stall_ms);
        let answer = Duration::from_millis(self.embedding.limits.operation_ms.into());
        let mut room = outbox.room();
        // A link with no room to begin with gives no stream a turn.
        let mut ran_out = room == 0;
        for stream in turns::order(self.live.keys().copied(), self.next) {
            let live = self.live.get_mut(&stream).expect("a live stream");
            sent |= live.serve(stream, outbox, now, &mut room);
            live.fall_behind(stream, now, behind, self.yields);
            live.parted(stream, now, answer);
            if room == 0 && !ran_out {
                ran_out = true;
                self.next = Some(turns::after(stream));
            }
        }
        self.live.retain(|_, live| live.owner.is_some());
        sent
    }

    /// Starts the client of each stream whose release's load has returned,
    /// or refuses the stream: whether that gave the link something to send.
    fn loaded(&mut self, outbox: &mut dyn Outbox) -> bool {
        let mut sent = false;
        for (opening, release) in self.loads.done() {
            sent |= self.begin(opening, release, outbox);
        }
        sent
    }

    /// What `stream`'s owner thread said.
    fn signalled(&mut self, stream: u32, signal: Signal<Event>, outbox: &mut dyn Outbox) -> bool {
        // An owner thread signals nothing after Done, and a stream goes
        // only once Done has joined its owner.
        let live = self.live.get_mut(&stream).expect("a live stream's owner");
        match signal {
            Signal::Published(client, _) => live.published(stream, client, outbox),
            Signal::Stopped(ran, cleanup) => live.ran(stream, ran, cleanup, outbox),
            Signal::Done(_) => {
                live.joined();
                self.embedding.admitting.free(self.key(stream));
                false
            }
        }
    }
}

impl Stream {
    /// Run returned, or create failed: a client that never started refuses
    /// the stream, and any other's cleanup is kept for its run report.
    /// Whether that gave the link something to send.
    fn ran(
        &mut self,
        stream: u32,
        ran: Result<(), (String, Retry)>,
        cleanup: Cleanup,
        outbox: &mut dyn Outbox,
    ) -> bool {
        let (Err((why, _)), None) = (ran, self.client) else {
            self.stopped = Some(cleanup);
            return false;
        };
        let refused = refusal_of(Cause::ClientFailed, &why);
        send(outbox, stream, RelayStream::Refused(refused));
        true
    }

    /// The client's handles exist: Stream opened goes out with the
    /// library's capabilities, whether the session had a controller and the
    /// largest Input the client accepts, and a stream already ended stops
    /// it.
    fn published(&mut self, stream: u32, client: Local<Event>, outbox: &mut dyn Outbox) -> bool {
        self.client = Some(client);
        let opened = StreamOpened {
            capabilities: self.capabilities.to_vec(),
            controlled: self.controlled,
            largest_input: self.largest_input,
        };
        send(outbox, stream, RelayStream::Opened(opened));
        if self.reason.is_some() {
            client.shutdown();
        }
        true
    }

    /// Asks the client to stop, once it is published; idempotent.
    fn shut_down(&self) {
        if let Some(client) = self.client {
            client.shutdown();
        }
    }

    /// Asks the client to stop, unless it waits for the answer to the
    /// relay's own Yield: then it leaves by that answer, or once it is
    /// overdue ([`Stream::parted`]).
    fn leave(&self) {
        if !self.parting.waits() {
            self.shut_down();
        }
    }

    /// The client to submit the hub monitor's next request to: none once
    /// the relay is leaving the stream. A request that arrives while the
    /// relay's own Yield is on its way could otherwise take control back,
    /// or use the Yield's ID (#2127).
    fn submitting(&self) -> Option<Local<Event>> {
        self.client.filter(|_| self.reason.is_none())
    }

    /// The relay leaves the stream, because its link has ended or it fell
    /// behind (#2127): the client yields its session if it owes that
    /// ([`parting::Parting::owed`]) and leaves once the Yield is answered
    /// ([`Stream::drain`]) or overdue ([`Stream::parted`]). Any other
    /// client, and one whose Yield the library does not accept, is asked
    /// to stop at once. One that already waits for its Yield's answer
    /// goes on waiting: no second Yield is asked.
    fn part(&mut self, stream: u32, carries: bool) {
        if self.parting.waits() {
            return;
        }
        let owed = self.parting.owed(carries, self.controls);
        let (Some(client), Some(id)) = (self.client, owed) else {
            return self.shut_down();
        };
        let request = client::Request {
            id,
            arguments: Arguments::Yield(self.generation),
        };
        let submitted = records::submitted(&request);
        // SAFETY: the native request points at nothing.
        if unsafe { client.submit_native(submitted.request()) }.is_err() {
            return self.shut_down();
        }
        let monitor = &self.monitor;
        let said = behind::said(self.reason);
        tracing::info!(session = %self.id, monitor, stream, "{said}");
        self.parting.asked(id);
    }

    /// Asks a client to stop whose Yield, as the relay leaves its stream,
    /// has waited `limit` for its answer by `now`.
    fn parted(&mut self, stream: u32, now: Instant, limit: Duration) {
        if self.parting.overdue(now, limit) {
            let monitor = &self.monitor;
            tracing::warn!(session = %self.id, monitor, stream, "yield unanswered; leaving the session");
            self.shut_down();
        }
    }

    /// The owner thread has finished: it is joined, and a stream whose
    /// client never started is over.
    fn joined(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.join();
        }
    }

    /// Drains the client while nothing waits to be sent, sends what room
    /// and credit allow, and ends the stream once its client is
    /// over: from then on it holds no client to serve.
    fn serve(
        &mut self,
        stream: u32,
        outbox: &mut dyn Outbox,
        now: Instant,
        room: &mut usize,
    ) -> bool {
        let Some(client) = self.client else {
            return false;
        };
        if self.pending.is_empty() && self.terminal.is_none() {
            self.drain(client);
        }
        let sent = self.flush(stream, outbox, now, room);
        sent | self.finish(stream, client, outbox)
    }

    /// Leaves a stream whose events have waited, for credit or room, for
    /// `behind` by `now`: its client parts as at a link's end
    /// ([`Stream::part`]), yielding its session first on a link that
    /// `carries` Yield if it controls it (#2127). It is then shut down,
    /// which attempts a deliberate Leave, and the stream ends as fallen
    /// behind, its session running. A stream it keeps is logged as kept in
    /// a test build (`hooks::stream_kept`).
    fn fall_behind(&mut self, stream: u32, now: Instant, behind: Duration, carries: bool) {
        let waited = self
            .starved
            .map(|since| now.saturating_duration_since(since));
        if self.reason.is_some() {
            return;
        }
        if waited.is_some_and(|waited| waited >= behind) {
            let monitor = &self.monitor;
            tracing::warn!(session = %self.id, monitor, stream, "session stream fell behind");
            self.reason = Some(EndReason::FellBehind);
            self.part(stream, carries);
            return;
        }
        #[cfg(feature = "test-hooks")]
        self.kept(stream, waited);
    }

    /// Logs that the stream, its events having `waited`, was kept at the
    /// reading of a clock standing still its link last stepped at.
    #[cfg(feature = "test-hooks")]
    fn kept(&mut self, stream: u32, waited: Option<Duration>) {
        if let Some(line) = crate::hooks::stream_kept(&mut self.said, waited, self.wanting) {
            let monitor = &self.monitor;
            tracing::info!(session = %self.id, monitor, stream, "{line}");
        }
    }

    /// Takes one delivery, or the client's end.
    fn drain(&mut self, client: Local<Event>) {
        match client.drain(&self.id) {
            Drain::Events(events) => {
                for event in &events {
                    self.heard(event);
                    if self.parting.heard(event) {
                        client.shutdown();
                    }
                }
                self.pending.extend(events);
            }
            Drain::Stop(stop) => self.stop(stop, client),
        }
    }

    /// Control granted, revoked or yielded changes whether the client
    /// controls its session: no revocation follows a Yield (ADR 0019).
    /// Each change is recorded by session ID (R7).
    fn heard(&mut self, event: &Event) {
        let controls = match &event.data {
            Data::Granted(_) => true,
            Data::Revoked(_) => false,
            Data::Response(response) if self.gives_up(&response.answer) => false,
            _ => return,
        };
        let what = [
            "hub monitor lost control of a session",
            "hub monitor gained control of a session",
        ];
        let monitor = &self.monitor;
        tracing::info!(session = %self.id, monitor, "{}", what[usize::from(controls)]);
        self.controls = controls;
    }

    /// Whether `answer` ends the control this client has: a Yield that took
    /// effect does.
    fn gives_up(&self, answer: &Answer) -> bool {
        self.controls && yielded(answer)
    }

    /// A drain found nothing more: the client's end, a failed drain, which
    /// stops the client, or nothing for now, which once run has returned is
    /// an end without evidence.
    fn stop(&mut self, stop: Stop, client: Local<Event>) {
        match stop {
            Stop::Terminal(_, retry, terminal) => self.terminal = Some(Ok((terminal, retry))),
            Stop::Failed(error) => {
                self.terminal = Some(Err(format!("cannot drain the client: {error}")));
                client.shutdown();
            }
            Stop::Empty => self.empty(),
        }
    }

    /// A drain found nothing for now: once run has returned, that is an
    /// end without evidence.
    fn empty(&mut self) {
        if self.stopped.is_some() {
            let why = "the client ended without terminal evidence".to_owned();
            self.terminal = Some(Err(why));
        }
    }

    /// Sends the events waiting, in order, while the link has `room` and
    /// the stream's credit covers each; one longer than the hub monitor
    /// accepts, which can only be a record the client cannot split
    /// ([`fitting`]), is dropped. A stream ended for another reason than its
    /// client drops them all. The first event that cannot go, for want of
    /// room or of credit, marks, at `now`, since when the stream has
    /// waited; the wait ends only once every event drained has gone, as
    /// the client is drained again only then.
    fn flush(
        &mut self,
        stream: u32,
        outbox: &mut dyn Outbox,
        now: Instant,
        room: &mut usize,
    ) -> bool {
        if self.reason.is_some() {
            self.pending.clear();
        }
        let mut sent = false;
        while let Some(event) = self.pending.front() {
            let record = RelayStream::Event(event.clone());
            let length = record.length();
            let record = RelayRecord::Stream { stream, record };
            let taken = (*room > 0)
                .then(|| self.taken(outbox.send(&record), stream))
                .flatten();
            let Some(taken) = taken else {
                self.starved.get_or_insert(now);
                #[cfg(feature = "test-hooks")]
                {
                    self.wanting = crate::hooks::Wanting::with(*room);
                }
                return sent;
            };
            if taken {
                *room = room.saturating_sub(length);
            }
            sent |= taken;
            self.pending.pop_front();
        }
        self.starved = None;
        sent
    }

    /// What became of the next event: sent (true), dropped as longer than
    /// the hub monitor accepts (false), or kept for credit (none).
    fn taken(&self, sent: Result<(), Refused>, stream: u32) -> Option<bool> {
        match sent {
            Ok(()) => Some(true),
            Err(Refused::TooLong) => {
                tracing::warn!(session = %self.id, stream, "event too long to relay");
                Some(false)
            }
            Err(_) => None,
        }
    }

    /// Ends the stream once its client is over and run has returned: its
    /// handles are released, its owner may destroy it, and Stream ended
    /// carries its run report. Its events are out by then, as the client
    /// is drained to its end only once none waits.
    fn finish(&mut self, stream: u32, client: Local<Event>, outbox: &mut dyn Outbox) -> bool {
        let (Some(terminal), Some(cleanup)) = (&self.terminal, self.stopped) else {
            return false;
        };
        let ended = ended(
            self.reason.unwrap_or(EndReason::ClientEnded),
            cleanup,
            self.generation,
            terminal,
        );
        self.client = None;
        if let Err(error) = client.release(&self.id) {
            tracing::warn!(session = %self.id, %error, "client handles not released");
        }
        if let Some(owner) = &self.owner {
            owner.release();
        }
        let monitor = &self.monitor;
        tracing::info!(session = %self.id, monitor, stream, reason = ?ended.reason, "session stream ended");
        send(outbox, stream, RelayStream::Ended(ended));
        true
    }
}

/// Whether `answer` says a Yield took effect.
fn yielded(answer: &Answer) -> bool {
    matches!(answer, Answer::Yielded(_))
}

/// Stream ended for a client that ended for `reason`, with its run report:
/// its terminal evidence, or what proves nothing when there was none.
fn ended(
    reason: EndReason,
    cleanup: Cleanup,
    generation: u64,
    terminal: &Result<(Terminal, Retry), String>,
) -> StreamEnded {
    let unproven = |why: &String| Terminal {
        failed: Some(why.clone()),
        leave: climon2_embed::instance::Leave::Indeterminate,
        detached: false,
        closed: false,
        generation,
        error: climon2_embed::instance::Error {
            origin: native::ORIGIN_LIBRARY,
            code: String::new(),
            message: why.clone(),
        },
    };
    let (terminal, retry) = match terminal {
        Ok((terminal, retry)) => (terminal.clone(), behind::retried(reason, *retry)),
        Err(why) => (unproven(why), Retry::Passive),
    };
    let outcome = [native::CLIENT_STOPPED, native::CLIENT_FAILED];
    StreamEnded {
        reason,
        workers_cleanup: cleanup.code(),
        generation: terminal.generation,
        client_outcome: outcome[usize::from(terminal.failed.is_some())],
        retry: retry.code(),
        leave: terminal.leave.code(),
        attachment_detached: u8::from(terminal.detached),
        connection_closed: u8::from(terminal.closed),
        error: Error {
            origin: terminal.error.origin,
            code: terminal.error.code,
            message: terminal.error.message,
        },
    }
}

fn refusal(cause: Cause, message: String) -> StreamRefused {
    let origin = [native::ORIGIN_LIBRARY, native::ORIGIN_NONE][usize::from(message.is_empty())];
    StreamRefused {
        cause,
        error: Error {
            origin,
            code: String::new(),
            message,
        },
    }
}

fn refusal_of(cause: Cause, message: &str) -> StreamRefused {
    refusal(cause, message.to_owned())
}

/// Sends `record` on `stream`; a record the link will not take is
/// dropped, as the link is ending.
fn send(outbox: &mut dyn Outbox, stream: u32, record: RelayStream) {
    let record = RelayRecord::Stream { stream, record };
    if let Err(refused) = outbox.send(&record) {
        tracing::warn!(stream, ?refused, "session stream record not sent");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    //! A link's session streams over a fake client library (#503): what the
    //! relay sends for each thing its hub monitor and its client instances do.
    //! Expected records are written from the protocol's record pages and the
    //! native header, not from the code.
    use super::*;
    use crate::advertise::tests::metadata;
    use crate::tests::logged;
    use climon2_core::metadata::SessionMetadata;
    use climon2_core::native::{
        Bytes, Call, Communication, Control, Created, Delivery, Drained, Instance, Metrics, Record,
        RunReport,
    };
    use climon2_embed::load::{Loaded, Refusal};
    use climon2_link::client::{Arguments, Data, Display as Shown, Request};
    use climon2_platform::library::{Failure, Functions};
    use climon2_test_term::give_up::wait_for;
    use std::{
        collections::BTreeMap,
        ptr,
        sync::{Condvar, Mutex, MutexGuard, PoisonError},
        thread,
        time::{Duration, Instant},
    };

    pub(crate) mod parting {
        //! A link's end over the fake client library (#1312; ADR 0019): on a link
        //! with the `yield-v1` link capability in use, a client that controls its
        //! session, or awaits control of it, yields the session before it leaves,
        //! and leaves once the Yield is answered or has waited the relay's own
        //! `deadlines.operation_ms`. Every other client leaves at once, as every
        //! client did before the capability.
        use super::*;
        use climon2_link::client;

        /// The link capabilities of a link with `yield-v1` in use.
        fn carried() -> BTreeSet<String> {
            [client::YIELD.to_owned()].into()
        }

        /// A successful Response to request `id` whose result `tag` selects.
        fn answered(id: u64, tag: u32, result: native::ResponseResult) -> Record {
            let mut record = plain(native::RESPONSE);
            record.data.response = native::Response {
                request_id: id,
                outcome: native::OK,
                result_tag: tag,
                error: native::Error {
                    origin: native::ORIGIN_NONE,
                    reserved: 0,
                    code: NONE,
                    message: NONE,
                },
                result,
            };
            record
        }

        /// The answer to monitor Open, request 1, that selected `tokens`.
        pub(crate) fn opened_with(tokens: &'static [&'static [u8]]) -> Record {
            let selected: Vec<Bytes> = tokens.iter().map(|token| counted(token)).collect();
            let selected: &'static [Bytes] = Box::leak(selected.into_boxed_slice());
            let opened = native::Opened {
                connection_id: native::Guid { bytes: [7; 16] },
                selected: native::Tokens {
                    data: selected.as_ptr(),
                    count: selected.len() as u64,
                },
            };
            answered(1, native::OPENED, native::ResponseResult { opened })
        }

        /// A Yielded answer to request `id`.
        pub(crate) fn yielded(id: u64) -> Record {
            answered(id, native::YIELDED, native::ResponseResult { changed: 1 })
        }

        /// Streams of a link with `yield-v1` in use or not, with stream 1 open
        /// to session `last`, whose monitor Open, request 1, went in and was
        /// answered selecting `tokens`.
        pub(super) fn streaming<'a>(
            relay: &'a Relay,
            link: &mut Link,
            last: u8,
            carries: bool,
            tokens: &'static [&'static [u8]],
        ) -> Streams<'a> {
            let mut streams = Streams::new(&relay.embedding, 0);
            if carries {
                streams.carrying(&carried(), 1 << 20);
            }
            streams.hear(vec![open(1, last)], advertised, link);
            served(&mut streams, link, |_, link| has(link, 1));
            streams.hear(vec![on(1, monitor_open())], advertised, link);
            deliver(&mut streams, link, last, vec![opened_with(tokens)]);
            streams
        }

        /// The client of session `last` delivers `records`, and the streams take
        /// them.
        pub(super) fn deliver(
            streams: &mut Streams<'_>,
            link: &mut Link,
            last: u8,
            records: Vec<Record>,
        ) {
            let fake = the_fake(last);
            fake.deliver(records);
            served(streams, link, |_, _| fake.state().queue.is_empty());
        }

        pub(crate) const YIELD: &[&[u8]] = &[b"status-v1", b"yield-v1"];

        /// The Yield the relay submits itself as request `id`.
        pub(super) fn relays_yield(id: u64) -> String {
            format!("submit tag {} id {id}", native::YIELD)
        }

        /// A client that controls its session when its link ends yields it, as
        /// the request after the hub monitor's last, and is not asked to leave
        /// until the Yield is answered. Then it leaves, and its stream ends.
        #[test]
        fn a_client_that_controls_its_session_yields_it_before_it_leaves() {
            let relay = Relay::new(&["2.4.0"]);
            let mut link = Link::default();
            let mut streams = streaming(&relay, &mut link, 0x90, true, YIELD);
            deliver(&mut streams, &mut link, 0x90, vec![plain(native::GRANTED)]);
            let fake = the_fake(0x90);
            link.linked_off = true;
            let log = logged(|| streams.close());
            assert_eq!(submits(fake).last(), Some(&relays_yield(2)));
            let said = format!(
                "session yielded as its link ended session={}",
                crate::advertise::tests::id(0x90)
            );
            assert!(log.contains(&said), "{log}");
            for _ in 0..5 {
                serve(&mut streams, &mut link, climon2_platform::clock::epoch());
            }
            assert!(!shut_down(fake), "left before its Yield was answered");
            assert!(!streams.idle());

            // Another request's answer is not the Yield's.
            deliver(&mut streams, &mut link, 0x90, vec![yielded(1)]);
            assert!(!shut_down(fake), "left on another request's answer");
            deliver(&mut streams, &mut link, 0x90, vec![yielded(2)]);
            assert!(shut_down(fake));
            served(&mut streams, &mut link, |streams, _| streams.idle());
            assert_eq!(submits(fake).len(), 2, "one Yield, never repeated");
        }

        /// A client that awaits the answer to a Take control when its link ends
        /// may come to control its session, so it yields too, after that request.
        #[test]
        fn a_client_awaiting_control_yields_before_it_leaves() {
            let relay = Relay::new(&["2.4.0"]);
            let mut link = Link::default();
            let mut streams = streaming(&relay, &mut link, 0x91, true, YIELD);
            let take = HubStream::Request(Request {
                id: 5,
                arguments: Arguments::TakeControl(GENERATION),
            });
            streams.hear(vec![on(1, take)], advertised, &mut link);
            let fake = the_fake(0x91);
            link.linked_off = true;
            streams.close();
            assert_eq!(submits(fake).last(), Some(&relays_yield(6)));
            assert!(!shut_down(fake));
            deliver(&mut streams, &mut link, 0x91, vec![yielded(6)]);
            served(&mut streams, &mut link, |streams, _| streams.idle());
        }

        /// Today's behaviour stays wherever the Yield is not owed: on a link
        /// without the capability in use, for a client whose Open did not select
        /// `yield-v1`, and for one that does not control its session. Each is
        /// asked to leave at once and submits no Yield.
        #[test]
        fn every_other_client_leaves_at_once() {
            let cases: [(u8, bool, &'static [&'static [u8]], bool); 3] = [
                (0x92, false, YIELD, true),
                (0x93, true, &[b"status-v1"], true),
                (0x94, true, YIELD, false),
            ];
            for (last, carries, tokens, controls) in cases {
                let relay = Relay::new(&["2.4.0"]);
                let mut link = Link::default();
                let mut streams = streaming(&relay, &mut link, last, carries, tokens);
                if controls {
                    deliver(&mut streams, &mut link, last, vec![plain(native::GRANTED)]);
                }
                let fake = the_fake(last);
                link.linked_off = true;
                streams.close();
                assert!(shut_down(fake), "session {last:#04x} waits");
                assert_eq!(submits(fake).len(), 1, "session {last:#04x} yields");
                served(&mut streams, &mut link, |streams, _| streams.idle());
            }
        }

        /// A client whose hub monitor yielded the session no longer controls it,
        /// though no revocation follows a Yield: the relay shows it so, records
        /// the loss, and the client leaves at once when the link ends.
        #[test]
        fn a_session_the_hub_monitor_yielded_is_not_yielded_again() {
            let relay = Relay::new(&["2.4.0"]);
            let mut link = Link::default();
            let mut streams = streaming(&relay, &mut link, 0x95, true, YIELD);
            deliver(&mut streams, &mut link, 0x95, vec![plain(native::GRANTED)]);
            let controls = |streams: &Streams<'_>| streams.sessions()[0].controls;
            assert!(controls(&streams));
            let log = logged(|| deliver(&mut streams, &mut link, 0x95, vec![yielded(4)]));
            assert!(!controls(&streams));
            assert!(
                log.contains("hub monitor lost control of a session"),
                "{log}"
            );
            // A Yield that found nothing to give up is no loss.
            let log = logged(|| deliver(&mut streams, &mut link, 0x95, vec![yielded(5)]));
            assert!(!log.contains("lost control"), "{log}");
            let fake = the_fake(0x95);
            link.linked_off = true;
            streams.close();
            assert!(shut_down(fake));
            assert_eq!(submits(fake).len(), 1);
            served(&mut streams, &mut link, |streams, _| streams.idle());
        }

        /// A Yield the library does not accept is not waited for: the client is
        /// asked to leave at once.
        #[test]
        fn a_yield_the_library_refuses_is_not_waited_for() {
            let relay = Relay::new(&["2.4.0"]);
            let mut link = Link::default();
            script(
                0x96,
                Script {
                    submit_fails: true,
                    ..Script::default()
                },
            );
            let mut streams = streaming(&relay, &mut link, 0x96, true, YIELD);
            deliver(&mut streams, &mut link, 0x96, vec![plain(native::GRANTED)]);
            let fake = the_fake(0x96);
            link.linked_off = true;
            streams.close();
            // The library accepted no request, so the Yield was request 1.
            assert_eq!(submits(fake).last(), Some(&relays_yield(1)));
            assert!(shut_down(fake));
            served(&mut streams, &mut link, |streams, _| streams.idle());
        }

        /// A Yield that is not answered is waited for no longer than the relay's
        /// own `deadlines.operation_ms`, on the clock the relay serves its streams
        /// by: not a moment before, the client is asked to leave without it.
        #[test]
        fn an_unanswered_yield_is_waited_for_no_longer_than_a_command_may_take() {
            let mut relay = Relay::new(&["2.4.0"]);
            relay.embedding.limits.operation_ms = 5000;
            let mut link = Link::default();
            let mut streams = streaming(&relay, &mut link, 0x97, true, YIELD);
            deliver(&mut streams, &mut link, 0x97, vec![plain(native::GRANTED)]);
            let fake = the_fake(0x97);
            link.linked_off = true;
            streams.close();
            let start = climon2_platform::clock::epoch();
            let at = |millis| start + Duration::from_millis(millis);
            serve(&mut streams, &mut link, at(1000));
            serve(&mut streams, &mut link, at(5999));
            assert!(!shut_down(fake), "left early");
            let log = logged(|| serve(&mut streams, &mut link, at(6000)));
            assert!(shut_down(fake), "the wait has no end");
            assert!(
                log.contains("yield unanswered; leaving the session"),
                "{log}"
            );
            served_at(&mut streams, &mut link, at(6000), |streams, _| {
                streams.idle()
            });
        }
    }

    mod falling {
        //! A stream that falls behind over the fake client library (LIM-15, #2127;
        //! ADR 0019): on a link with the `yield-v1` link capability in use, a
        //! client that controls its session yields it before the relay leaves the
        //! stream, as at a link's end (`parting`), and leaves once the Yield is
        //! answered or has waited the relay's own `deadlines.operation_ms`. Every
        //! other client leaves at once, as every client did before (LIM-11).
        //! Time is the moment each pass is served at.
        use super::parting::{YIELD, deliver, relays_yield, streaming, yielded};
        use super::*;

        /// The relay's `deadlines.delivery_stall_ms` here; a stream falls behind
        /// once its events have waited three quarters of it, [`BEHIND`].
        const STALL: u32 = 4000;
        const BEHIND: u64 = 3000;
        /// The relay's `deadlines.operation_ms` here: how long a Yield may go
        /// unanswered.
        const ANSWER: u64 = 5000;

        /// Whether a link carries Yield, the families a stream's Open selected,
        /// and whether its client controls its session.
        type Case = (bool, &'static [&'static [u8]], bool);

        fn at(millis: u64) -> Instant {
            climon2_platform::clock::epoch() + Duration::from_millis(millis)
        }

        fn relay() -> Relay {
            let mut relay = Relay::new(&["2.4.0"]);
            relay.embedding.limits.delivery_stall_ms = STALL;
            relay.embedding.limits.operation_ms = u32::try_from(ANSWER).unwrap();
            relay
        }

        /// Streams with stream 1 open to session `last` ([`streaming`]), whose
        /// client `controls` its session or not, and whose one event has waited
        /// for credit since the clock's origin: the pass at [`BEHIND`] finds it
        /// fallen behind, and none before does.
        fn waiting<'a>(
            relay: &'a Relay,
            link: &mut Link,
            last: u8,
            (carries, tokens, controls): Case,
        ) -> Streams<'a> {
            let mut streams = streaming(relay, link, last, carries, tokens);
            if controls {
                deliver(&mut streams, link, last, vec![plain(native::GRANTED)]);
            }
            link.sent.clear();
            link.credit.insert(1, 0);
            let fake = the_fake(last);
            fake.deliver(vec![display(b"one")]);
            served_at(&mut streams, link, at(0), |_, _| {
                fake.state().queue.is_empty()
            });
            serve(&mut streams, link, at(BEHIND - 1));
            assert!(!shut_down(fake), "left early");
            assert_eq!(submits(fake).len(), 1, "yielded early");
            streams
        }

        /// The client of session `last` delivers `records`, and the streams,
        /// served at `now`, take them.
        fn deliver_at(
            streams: &mut Streams<'_>,
            link: &mut Link,
            (last, now): (u8, Instant),
            records: Vec<Record>,
        ) {
            let fake = the_fake(last);
            fake.deliver(records);
            served_at(streams, link, now, |_, _| fake.state().queue.is_empty());
        }

        /// Serves until stream 1 has ended, and holds that it ended as fallen
        /// behind, asking for the passive retry of LIM-11, and that nothing else
        /// was sent on it since it began to wait.
        fn ends_fallen_behind(streams: &mut Streams<'_>, link: &mut Link, now: Instant) {
            served_at(streams, link, now, |_, link| has(link, 1));
            assert_eq!(link.on(1), [stopped(EndReason::FellBehind)]);
        }

        /// LIM-15: a client that controls its session when its stream falls
        /// behind yields the session, as the request after the hub monitor's
        /// last, and is not asked to leave until the Yield is answered. What it
        /// delivers meanwhile is dropped, and another stream of the link carries
        /// on. Then it leaves, and its stream ends as fallen behind, asking for a
        /// passive retry.
        #[test]
        fn lim_15_a_controlled_stream_that_falls_behind_yields_before_it_leaves() {
            let relay = relay();
            let mut link = Link::default();
            let mut streams = waiting(&relay, &mut link, 0xa0, (true, YIELD, true));
            streams.hear(vec![open(2, 0xa1)], advertised, &mut link);
            served_at(&mut streams, &mut link, at(BEHIND - 1), |_, link| {
                has(link, 1)
            });
            assert_eq!(link.on(2), [opened()]);
            let fake = the_fake(0xa0);

            let log = logged(|| serve(&mut streams, &mut link, at(BEHIND)));
            assert_eq!(submits(fake).last(), Some(&relays_yield(2)));
            let session = crate::advertise::tests::id(0xa0);
            for said in [
                "session stream fell behind",
                "session yielded as its stream fell behind",
            ] {
                assert!(log.contains(&format!("{said} session={session}")), "{log}");
            }
            assert!(!shut_down(fake), "left before its Yield was answered");

            // Another stream is served in the same passes, and what the client
            // that is being left delivers goes nowhere.
            the_fake(0xa1).deliver(vec![display(b"other")]);
            let later = at(BEHIND + ANSWER - 1);
            deliver_at(
                &mut streams,
                &mut link,
                (0xa0, later),
                vec![display(b"late")],
            );
            assert_eq!(link.on(2), [shown(b"other")]);
            deliver_at(&mut streams, &mut link, (0xa0, later), vec![yielded(1)]);
            assert!(!shut_down(fake), "left on another request's answer");
            assert_eq!(link.on(1), []);

            deliver_at(&mut streams, &mut link, (0xa0, later), vec![yielded(2)]);
            assert!(shut_down(fake));
            ends_fallen_behind(&mut streams, &mut link, later);
            assert_eq!(submits(fake).len(), 2, "one Yield, never repeated");
            assert!(!shut_down(the_fake(0xa1)), "the other stream carries on");
            streams.close();
            served(&mut streams, &mut link, |streams, _| streams.idle());
        }

        /// LIM-15: a Yield that is not answered holds the leaving up no longer
        /// than the relay's own `deadlines.operation_ms` from the moment the
        /// stream fell behind: not a moment before, the client is asked to leave
        /// without it.
        #[test]
        fn lim_15_an_unanswered_yield_does_not_hold_up_the_leaving() {
            let relay = relay();
            let mut link = Link::default();
            let mut streams = waiting(&relay, &mut link, 0xa2, (true, YIELD, true));
            let fake = the_fake(0xa2);
            serve(&mut streams, &mut link, at(BEHIND));
            assert_eq!(submits(fake).last(), Some(&relays_yield(2)));
            serve(&mut streams, &mut link, at(BEHIND + ANSWER - 1));
            assert!(!shut_down(fake), "left early");
            let log = logged(|| serve(&mut streams, &mut link, at(BEHIND + ANSWER)));
            assert!(shut_down(fake), "the wait has no end");
            assert!(
                log.contains("yield unanswered; leaving the session"),
                "{log}"
            );
            ends_fallen_behind(&mut streams, &mut link, at(BEHIND + ANSWER));
            streams.close();
            served(&mut streams, &mut link, |streams, _| streams.idle());
        }

        /// LIM-15: today's behaviour stays wherever no Yield is owed: on a link
        /// without the capability in use, for a client whose Open did not select
        /// `yield-v1`, and for one that does not control its session. Each is
        /// asked to leave at the moment its stream falls behind and submits no
        /// Yield.
        #[test]
        fn lim_15_every_other_stream_that_falls_behind_is_left_at_once() {
            let cases: [(u8, Case); 3] = [
                (0xa3, (false, YIELD, true)),
                (0xa4, (true, &[b"status-v1"], true)),
                (0xa5, (true, YIELD, false)),
            ];
            for (last, case) in cases {
                let relay = relay();
                let mut link = Link::default();
                let mut streams = waiting(&relay, &mut link, last, case);
                let fake = the_fake(last);
                serve(&mut streams, &mut link, at(BEHIND));
                assert!(shut_down(fake), "session {last:#04x} waits");
                assert_eq!(submits(fake).len(), 1, "session {last:#04x} yields");
                ends_fallen_behind(&mut streams, &mut link, at(BEHIND));
                streams.close();
                served(&mut streams, &mut link, |streams, _| streams.idle());
            }
        }

        /// LIM-15: a Yield the library does not accept is not waited for.
        #[test]
        fn lim_15_a_yield_the_library_refuses_is_not_waited_for() {
            let relay = relay();
            let mut link = Link::default();
            script(
                0xa6,
                Script {
                    submit_fails: true,
                    ..Script::default()
                },
            );
            let mut streams = waiting(&relay, &mut link, 0xa6, (true, YIELD, true));
            let fake = the_fake(0xa6);
            serve(&mut streams, &mut link, at(BEHIND));
            // The library accepted no request, so the Yield was request 1.
            assert_eq!(submits(fake).last(), Some(&relays_yield(1)));
            assert!(shut_down(fake));
            ends_fallen_behind(&mut streams, &mut link, at(BEHIND));
            streams.close();
            served(&mut streams, &mut link, |streams, _| streams.idle());
        }

        /// LIM-15: while the relay waits for the answer to its Yield, the stream
        /// is already being left. Nothing more the hub monitor asks on it is
        /// submitted or answered, so no later request can take control back or
        /// use the Yield's ID, and a Close stream does not cut the wait short.
        #[test]
        fn lim_15_nothing_more_is_submitted_on_a_stream_being_left() {
            let relay = relay();
            let mut link = Link::default();
            let mut streams = waiting(&relay, &mut link, 0xa7, (true, YIELD, true));
            let fake = the_fake(0xa7);
            serve(&mut streams, &mut link, at(BEHIND));
            let take = |id| {
                on(
                    1,
                    HubStream::Request(Request {
                        id,
                        arguments: Arguments::TakeControl(GENERATION),
                    }),
                )
            };
            streams.hear(vec![take(2), take(3)], advertised, &mut link);
            streams.hear(vec![on(1, HubStream::Close)], advertised, &mut link);
            serve(&mut streams, &mut link, at(BEHIND));
            assert_eq!(submits(fake).len(), 2, "{:?}", submits(fake));
            assert_eq!(link.on(1), [], "nothing is refused either");
            assert!(!shut_down(fake), "a Close cut the wait short");
            deliver_at(
                &mut streams,
                &mut link,
                (0xa7, at(BEHIND)),
                vec![yielded(2)],
            );
            assert!(shut_down(fake));
            ends_fallen_behind(&mut streams, &mut link, at(BEHIND));
            streams.close();
            served(&mut streams, &mut link, |streams, _| streams.idle());
        }

        /// LIM-15: the link ends while the relay waits for the answer to the
        /// Yield of a stream that fell behind. The client is not asked to yield a
        /// second time, and still leaves once the one Yield is answered, or has
        /// waited its limit from when the stream fell behind.
        #[test]
        fn lim_15_a_link_that_ends_meanwhile_asks_for_no_second_yield() {
            for answered in [true, false] {
                let last = [0xa8, 0xa9][usize::from(answered)];
                let relay = relay();
                let mut link = Link::default();
                let mut streams = waiting(&relay, &mut link, last, (true, YIELD, true));
                let fake = the_fake(last);
                serve(&mut streams, &mut link, at(BEHIND));
                link.linked_off = true;
                streams.close();
                serve(&mut streams, &mut link, at(BEHIND + ANSWER - 1));
                assert_eq!(submits(fake).len(), 2, "{:?}", submits(fake));
                assert!(!shut_down(fake), "left before its Yield was answered");
                if answered {
                    let now = (last, at(BEHIND + ANSWER - 1));
                    deliver_at(&mut streams, &mut link, now, vec![yielded(2)]);
                } else {
                    serve(&mut streams, &mut link, at(BEHIND + ANSWER));
                }
                assert!(shut_down(fake));
                served(&mut streams, &mut link, |streams, _| streams.idle());
            }
        }
    }

    mod several {
        //! The session streams of several linked monitors of one hub home (#708;
        //! spec #705): one relay's embedding and admission, and a connection's
        //! streams for each linked monitor, over the fake client library.
        //! Expectations come from the relay admission resolution (#684, A5, A10
        //! and A11).

        use super::*;

        /// One client of the defaults, as admission reserves it.
        const CLIENT: u64 = 262_144 + 3 * 1_048_576 + 2 * 2_097_152;
        /// A release's configured reservation.
        const RELEASE: u64 = 64 * 1_048_576;

        /// A relay whose admission has room for one release and `clients` clients.
        fn relay(clients: u64) -> Relay {
            let mut relay = Relay::new(&["2.4.0"]);
            let settings = climon2_core::config::Admission {
                total_bytes: RELEASE + clients * CLIENT,
                ..climon2_core::config::RelayLimits::default().admission()
            };
            relay.embedding.admitting = Arc::new(Admitting::counting(settings, 1 << 20, || 4096));
            relay
        }

        /// HOME-05 and LIM-09 as amended (A5): `relay.limits` is one budget shared
        /// by every linked monitor, first come first served. Once one monitor's
        /// stream has taken the room, another monitor's stream is refused as
        /// "relay out of resources", on its own connection only: the first
        /// monitor's link and stream carry on and hear nothing of it. Once the
        /// first monitor's client is joined, its room admits the other's.
        #[test]
        fn home_05_one_budget_is_shared_and_a_refusal_reaches_its_monitor_only() {
            let relay = relay(1);
            let mut first = (Streams::new(&relay.embedding, 0), Link::default());
            let mut second = (Streams::new(&relay.embedding, 1), Link::default());
            first.0.hear(vec![open(1, 0x70)], advertised, &mut first.1);
            served(&mut first.0, &mut first.1, |_, link| has(link, 1));
            assert_eq!(first.1.on(1), [opened()]);

            second
                .0
                .hear(vec![open(1, 0x71)], advertised, &mut second.1);
            let short = format!("not enough memory: {CLIENT} bytes needed, 0 bytes available");
            assert_eq!(
                second.1.on(1),
                [RelayStream::Refused(StreamRefused {
                    cause: Cause::OutOfResources,
                    error: Error {
                        origin: native::ORIGIN_LIBRARY,
                        code: String::new(),
                        message: short,
                    },
                })]
            );
            the_fake(0x70).deliver(vec![display(b"still")]);
            served(&mut first.0, &mut first.1, |_, link| has(link, 1));
            assert_eq!(first.1.sent.len(), 1, "only its own stream's record");
            assert_eq!(first.1.on(1), [shown(b"still")]);

            first
                .0
                .hear(vec![on(1, HubStream::Close)], advertised, &mut first.1);
            served(&mut first.0, &mut first.1, |streams, link| {
                streams.idle() && has(link, 1)
            });
            assert_eq!(first.1.on(1), [closed(EndReason::ClientEnded)]);
            second
                .0
                .hear(vec![open(2, 0x71)], advertised, &mut second.1);
            served(&mut second.0, &mut second.1, |_, link| has(link, 1));
            assert_eq!(second.1.on(2), [opened()]);
            second.0.close();
            served(&mut second.0, &mut second.1, |streams, _| streams.idle());
        }

        /// #746 (A11): two linked monitors of one hub home open the same
        /// session on connections of the same generation, within one
        /// second. The library creates its log as a new file, as the fake
        /// here does, so each client's log has a name of its own, which
        /// carries its monitor instance, and both streams open.
        #[test]
        fn two_monitors_opening_one_session_at_once_each_log_to_their_own_file() {
            let relay = relay(2);
            script(
                0x74,
                Script {
                    log_is_new: true,
                    ..Script::default()
                },
            );
            let instance =
                |byte: u8| Arc::new(OnceLock::from(MonitorInstance::from_bytes([byte; 16])));
            let mut first = (
                Streams::new(&relay.embedding, 0).of(instance(0xaa)),
                Link::default(),
            );
            let mut second = (
                Streams::new(&relay.embedding, 1).of(instance(0xbb)),
                Link::default(),
            );
            first.0.hear(vec![open(1, 0x74)], advertised, &mut first.1);
            second
                .0
                .hear(vec![open(1, 0x74)], advertised, &mut second.1);
            served(&mut first.0, &mut first.1, |_, link| has(link, 1));
            served(&mut second.0, &mut second.1, |_, link| has(link, 1));
            assert_eq!(first.1.on(1), [opened()]);
            assert_eq!(second.1.on(1), [opened()], "the second monitor's stream");
            let logs = logs_of(0x74);
            let named = |monitor: &str| {
                let tail = format!("-{monitor}-{GENERATION}.log");
                logs.iter().filter(|log| log.ends_with(&tail)).count()
            };
            assert_eq!((named("aaaaaaaa"), named("bbbbbbbb")), (1, 1), "{logs:?}");
            for mut streams in [first, second] {
                streams.0.close();
                served(&mut streams.0, &mut streams.1, |streams, _| streams.idle());
            }
        }

        /// HOME-11 (G2): each session record in the relay's log names the
        /// monitor whose stream it is, by the first 8 digits of the monitor
        /// instance its connection's Hello stated: a stream opened, control
        /// gained and lost, a Kill request, a stream that fell behind and a
        /// stream ended.
        #[test]
        fn home_11_each_session_record_names_the_monitor_whose_stream_it_is() {
            let mut relay = Relay::new(&["2.4.0"]);
            relay.embedding.limits.delivery_stall_ms = 4000;
            let stated = Arc::new(OnceLock::from(MonitorInstance::from_bytes([0xaa; 16])));
            let mut streams = Streams::new(&relay.embedding, 0).of(stated);
            let mut link = Link::default();
            let start = climon2_platform::clock::epoch();
            let at = |millis| start + Duration::from_millis(millis);
            let kill = Request {
                id: 7,
                arguments: Arguments::Kill(Vec::new()),
            };
            let log = logged(|| {
                streams.hear(vec![open(1, 0x75)], advertised, &mut link);
                served(&mut streams, &mut link, |_, link| has(link, 1));
                let fake = the_fake(0x75);
                fake.deliver(vec![plain(native::GRANTED), plain(native::REVOKED)]);
                served(&mut streams, &mut link, |_, link| has(link, 3));
                let asked = vec![on(1, HubStream::Request(kill))];
                streams.hear(asked, advertised, &mut link);
                link.room = Some(0);
                fake.deliver(vec![display(b"one")]);
                served_at(&mut streams, &mut link, start, |_, _| {
                    fake.state().queue.is_empty()
                });
                streams.serve(&mut link, at(3000));
                streams.close();
                served_at(&mut streams, &mut link, at(3000), |streams, _| {
                    streams.idle()
                });
            });
            let session = crate::advertise::tests::id(0x75);
            let said: Vec<_> = log
                .lines()
                .filter_map(|line| line.split_once("climon2_relay::streams: "))
                .map(|(_, said)| said)
                .collect();
            let named = format!("session={session} monitor=\"aaaaaaaa\"");
            let expected = [
                format!("session stream opened {named} stream=1"),
                format!("hub monitor gained control of a session {named}"),
                format!("hub monitor lost control of a session {named}"),
                format!("hub monitor asked to kill a session {named} stream=1"),
                format!("session stream fell behind {named} stream=1"),
                format!("session stream ended {named} stream=1 reason=FellBehind"),
            ];
            assert_eq!(said, expected, "{log}");
        }

        /// HOME-01 and HOME-02 at the relay (A10, A11): two linked monitors that
        /// open the same session each get a client instance of their own, each
        /// counted against `relay.limits`, with nothing shared: what one client
        /// shows reaches its own monitor only. When one monitor's connection ends
        /// the relay leaves that connection's client and no other.
        #[test]
        fn two_linked_monitors_on_one_session_each_have_their_own_client() {
            let relay = relay(2);
            let mut first = (Streams::new(&relay.embedding, 0), Link::default());
            let mut second = (Streams::new(&relay.embedding, 1), Link::default());
            first.0.hear(vec![open(1, 0x72)], advertised, &mut first.1);
            served(&mut first.0, &mut first.1, |_, link| has(link, 1));
            assert_eq!(first.1.on(1), [opened()]);
            let ones = the_fake(0x72);
            second
                .0
                .hear(vec![open(1, 0x72)], advertised, &mut second.1);
            served(&mut second.0, &mut second.1, |_, link| has(link, 1));
            assert_eq!(second.1.on(1), [opened()]);
            let others = the_fake(0x72);
            assert!(!ptr::eq(ones, others), "one client for both monitors");

            let mut third = (Streams::new(&relay.embedding, 2), Link::default());
            third.0.hear(vec![open(1, 0x72)], advertised, &mut third.1);
            let [RelayStream::Refused(refused)] = &third.1.on(1)[..] else {
                panic!("a third client was admitted");
            };
            assert_eq!(
                refused.cause,
                Cause::OutOfResources,
                "each client is counted"
            );

            others.deliver(vec![display(b"second")]);
            served(&mut second.0, &mut second.1, |_, link| has(link, 1));
            assert_eq!(second.1.on(1), [shown(b"second")]);
            assert!(first.1.sent.is_empty(), "{:?}", first.1.sent);

            first.0.close();
            served(&mut first.0, &mut first.1, |streams, _| streams.idle());
            assert!(ones.calls().contains(&"destroy".to_owned()));
            assert!(!others.calls().contains(&"destroy".to_owned()));
            others.deliver(vec![display(b"still")]);
            served(&mut second.0, &mut second.1, |_, link| has(link, 1));
            assert_eq!(second.1.on(1), [shown(b"still")]);
            second.0.close();
            served(&mut second.0, &mut second.1, |streams, _| streams.idle());
        }
    }
    mod loading {
        //! Streams opened while their release's client library loads (#740).

        use super::*;
        use std::sync::atomic::{AtomicBool, Ordering};

        /// What a load of the library was called on, and what lets it go.
        struct Held {
            begun: Receiver<thread::ThreadId>,
            go: Sender<()>,
        }

        /// A relay whose loads each say on which thread they began, and
        /// return once the test lets them go.
        fn relay() -> (Relay, Held) {
            let mut relay = Relay::new(&["2.4.0"]);
            let (begins, begun) = mpsc::channel();
            let (go, gone) = mpsc::channel::<()>();
            let gone = Mutex::new(gone);
            let load = load();
            relay.embedding.load = Arc::new(move |version| {
                begins.send(thread::current().id()).unwrap();
                let _ = gone.lock().unwrap().recv();
                load(version)
            });
            (relay, Held { begun, go })
        }

        /// Serves `streams` once.
        fn served_once(streams: &mut Streams<'_>, link: &mut Link) {
            let mut once = false;
            served(streams, link, |_, _| std::mem::replace(&mut once, true));
        }

        /// STR-02 (#740): the first stream of a release does not hold up the
        /// link's thread while its library loads, and neither does one that
        /// is closed or breaks a rule meanwhile: each is answered once the
        /// library is loaded. From then on the library is only shared, at
        /// once and on the link's thread.
        #[test]
        fn streams_opened_while_the_library_loads_are_answered_once_it_has() {
            let (relay, held) = relay();
            let mut streams = Streams::new(&relay.embedding, 0);
            let mut link = Link::default();
            let opened_three = vec![open(1, 0x80), open(2, 0x81), open(3, 0x82)];
            streams.hear(opened_three, advertised, &mut link);
            let begun = wait_for("the load", || held.begun.try_recv().ok());
            assert_ne!(begun, thread::current().id());
            streams.hear(vec![on(2, HubStream::Close)], advertised, &mut link);
            streams.broken(vec![3]);
            served_once(&mut streams, &mut link);
            assert!(link.sent.is_empty(), "{:?}", link.sent);
            assert!(!streams.idle());

            held.go.send(()).unwrap();
            served(&mut streams, &mut link, |_, link| has(link, 5));
            assert_eq!(link.on(1), [opened()]);
            assert_eq!(link.on(2), [opened(), closed(EndReason::ClientEnded)]);
            assert_eq!(link.on(3), [opened(), closed(EndReason::StreamViolation)]);

            held.go.send(()).unwrap();
            streams.hear(vec![open(4, 0x83)], advertised, &mut link);
            let shared: Vec<_> = held.begun.try_iter().collect();
            assert_eq!(shared, [thread::current().id()]);
            streams.close();
            served(&mut streams, &mut link, |streams, _| streams.idle());
        }

        /// LOSS-02 (#740): a link that ends while a library loads starts no
        /// client of it, and is over only once the load has returned.
        #[test]
        fn a_link_that_ends_while_the_library_loads_starts_no_client() {
            let (relay, held) = relay();
            let mut streams = Streams::new(&relay.embedding, 0);
            let mut link = Link::default();
            streams.hear(vec![open(1, 0x84)], advertised, &mut link);
            wait_for("the load", || held.begun.try_recv().ok());
            streams.close();
            served_once(&mut streams, &mut link);
            assert!(!streams.idle(), "the load is under way");
            held.go.send(()).unwrap();
            served(&mut streams, &mut link, |streams, _| streams.idle());
            assert!(link.sent.is_empty(), "{:?}", link.sent);
            assert!(logs_of(0x84).is_empty(), "a client was created");
        }

        /// STR-04 (#740): a load that panics refuses its stream and leaves
        /// nothing loading. The link goes on, and its next stream of that
        /// release loads it again.
        #[test]
        fn a_load_that_panics_refuses_its_stream_and_the_link_goes_on() {
            let mut relay = Relay::new(&["2.4.0"]);
            let (load, panicked) = (load(), AtomicBool::new(false));
            relay.embedding.load = Arc::new(move |version| {
                assert!(panicked.swap(true, Ordering::Relaxed), "the first load");
                load(version)
            });
            let mut streams = Streams::new(&relay.embedding, 0);
            let mut link = Link::default();
            streams.hear(vec![open(1, 0x85)], advertised, &mut link);
            served(&mut streams, &mut link, |_, link| has(link, 1));
            let failed = refusal(Cause::LibraryFailed, "loading it panicked".into());
            assert_eq!(link.on(1), [RelayStream::Refused(failed)]);
            assert!(streams.idle());

            streams.hear(vec![open(2, 0x86)], advertised, &mut link);
            served(&mut streams, &mut link, |_, link| has(link, 1));
            assert_eq!(link.on(2), [opened()]);
            streams.close();
            served(&mut streams, &mut link, |streams, _| streams.idle());
        }
    }
    const GENERATION: u64 = 3;

    /// How one fake instance behaves.
    #[derive(Clone, Copy, Default)]
    struct Script {
        create_fails: bool,
        submit_fails: bool,
        drain_fails: bool,
        /// Run returns leaving no terminal evidence.
        no_terminal: bool,
        /// Run returns after shutdown only once the test lets it go
        /// ([`Fake::let_go`]): a daemon slow to accept the Leave, which the
        /// library waits for up to `deadlines.leave_ms`.
        leave_waits: bool,
        /// Create fails when another instance was given the same log, as
        /// the library fails to create a log that exists (#746).
        log_is_new: bool,
    }

    enum Item {
        Delivery(Vec<Record>),
        Terminal,
    }

    #[derive(Default)]
    struct State {
        /// The `chunk_bytes` it was created with.
        chunk: u32,
        calls: Vec<String>,
        queue: VecDeque<Item>,
        /// Each delivery's records, kept until the process exits.
        delivered: Vec<Vec<Record>>,
        shutdown: bool,
        /// The test let a run that waits to leave go.
        let_go: bool,
    }

    pub(crate) struct Fake {
        script: Script,
        state: Mutex<State>,
        changed: Condvar,
        /// The terminal evidence of a client that ended by itself.
        terminal: native::Terminal,
        /// That of a client shut down, as the client library reports it:
        /// a shutdown calls for no retry.
        left: native::Terminal,
    }

    // SAFETY: its records point only at static bytes, and its state is locked.
    unsafe impl Send for Fake {}
    // SAFETY: as above.
    unsafe impl Sync for Fake {}

    impl Fake {
        fn state(&self) -> MutexGuard<'_, State> {
            self.state.lock().unwrap_or_else(PoisonError::into_inner)
        }

        pub(crate) fn calls(&self) -> Vec<String> {
            self.state().calls.clone()
        }

        /// Lets a run that waits to leave return.
        fn let_go(&self) {
            self.state().let_go = true;
            self.changed.notify_all();
        }

        pub(crate) fn deliver(&self, records: Vec<Record>) {
            self.state().queue.push_back(Item::Delivery(records));
        }

        /// The client ends by itself, as when its session ends.
        fn end(&self) {
            self.state().shutdown = true;
            self.changed.notify_all();
        }
    }

    #[derive(Default)]
    struct World {
        scripts: BTreeMap<[u8; 16], Script>,
        fakes: BTreeMap<[u8; 16], &'static Fake>,
        /// The log each instance of a session was created with.
        logs: BTreeMap<[u8; 16], Vec<String>>,
    }

    static WORLD: Mutex<World> = Mutex::new(World {
        scripts: BTreeMap::new(),
        fakes: BTreeMap::new(),
        logs: BTreeMap::new(),
    });

    fn world() -> MutexGuard<'static, World> {
        WORLD.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn fake<'a, T>(handle: *mut T) -> &'a Fake {
        // SAFETY: every handle the fake hands out is its leaked `Fake`.
        unsafe { &*handle.cast::<Fake>() }
    }

    const fn counted(text: &'static [u8]) -> Bytes {
        Bytes {
            data: text.as_ptr(),
            length: text.len() as u64,
        }
    }

    const NONE: Bytes = Bytes {
        data: ptr::null(),
        length: 0,
    };

    fn call(code: u32, name: &'static [u8], message: &'static [u8]) -> Call {
        let origin = [native::ORIGIN_LIBRARY, native::ORIGIN_NONE][usize::from(code == 0)];
        Call {
            code,
            reserved: 0,
            error: native::Error {
                origin,
                reserved: 0,
                code: counted(name),
                message: counted(message),
            },
        }
    }

    fn success() -> Call {
        call(native::SUCCESS, b"", b"")
    }

    extern "C" fn create(startup: *const native::Startup, out: *mut Created) -> Call {
        // SAFETY: the owner passes a complete startup.
        let startup = unsafe { &*startup };
        let id = startup.session_id.bytes;
        let script = world().scripts.get(&id).copied().unwrap_or_default();
        if script.create_fails {
            return call(native::RESOURCE_LIMIT, b"resource_limit", b"no room");
        }
        let log = startup.diagnostics.log_path.value.bytes;
        // SAFETY: the owner passes a log path that lives through the call.
        let log = unsafe { std::slice::from_raw_parts(log.data, log.length as usize) };
        let log = climon2_platform::native_path::decode(log).unwrap();
        let log = log.file_name().unwrap().to_string_lossy().into_owned();
        let mut all = world();
        let logs = all.logs.entry(id).or_default();
        if script.log_is_new && logs.contains(&log) {
            let exists = b"log_path cannot be created as a new file";
            return call(native::RESOURCE_LIMIT, b"resource_limit", exists);
        }
        logs.push(log);
        drop(all);
        let terminal = native::Terminal {
            generation: startup.generation,
            client_outcome: native::CLIENT_STOPPED,
            retry: native::RETRY_PASSIVE,
            leave: native::LEAVE_CONFIRMED,
            attachment_detached: 1,
            connection_closed: 1,
            reserved: [0; 2],
            error: native::Error {
                origin: native::ORIGIN_NONE,
                reserved: 0,
                code: NONE,
                message: NONE,
            },
        };
        let fake: &'static Fake = Box::leak(Box::new(Fake {
            script,
            state: Mutex::default(),
            changed: Condvar::new(),
            terminal,
            left: native::Terminal {
                retry: native::RETRY_NONE,
                ..terminal
            },
        }));
        fake.state().chunk = startup.limits.chunk_bytes;
        fake.state()
            .calls
            .push(format!("create generation {}", startup.generation));
        world().fakes.insert(id, fake);
        let handle = ptr::from_ref(fake).cast_mut();
        // SAFETY: the owner passes an output struct.
        unsafe {
            (*out).instance = handle.cast();
            (*out).communication = handle.cast();
            (*out).control = handle.cast();
        }
        success()
    }

    /// Runs until its client is shut down or ends, then leaves its terminal
    /// evidence to drain.
    extern "C" fn run(instance: *mut Instance, _: *mut RunReport) -> Call {
        let fake = fake(instance);
        let mut state = fake.state();
        while !state.shutdown {
            state = fake.changed.wait(state).unwrap();
        }
        while fake.script.leave_waits && !state.let_go {
            state = fake.changed.wait(state).unwrap();
        }
        if !fake.script.no_terminal {
            state.queue.push_back(Item::Terminal);
        }
        success()
    }

    extern "C" fn destroy(instance: *mut Instance) -> Call {
        fake(instance).state().calls.push("destroy".into());
        success()
    }

    extern "C" fn submit(
        communication: *mut Communication,
        request: *const native::Request,
    ) -> Call {
        let fake = fake(communication);
        // SAFETY: the caller passes a complete request for this call.
        let request = unsafe { &*request };
        fake.state().calls.push(format!(
            "submit tag {} id {}",
            request.tag, request.request_id
        ));
        if fake.script.submit_fails {
            return call(native::FULL, b"full", b"the request queue is full");
        }
        success()
    }

    extern "C" fn drain(communication: *mut Communication, out: *mut Drained) -> Call {
        let fake = fake(communication);
        let mut state = fake.state();
        state.calls.push("drain".into());
        if fake.script.drain_fails {
            return call(native::INTERNAL_ERROR, b"internal_error", b"drain failed");
        }
        // SAFETY: the caller passes an output struct.
        let out = unsafe { &mut *out };
        match state.queue.pop_front() {
            Some(Item::Delivery(records)) => {
                state.delivered.push(records);
                let records = state.delivered.last().unwrap();
                out.kind = native::DELIVERY;
                out.delivery = ptr::from_ref(fake).cast_mut().cast();
                out.records = records.as_ptr();
                out.count = records.len() as u64;
            }
            Some(Item::Terminal) => {
                let shut_down = state.calls.iter().any(|call| call == "shutdown");
                out.kind = native::TERMINAL;
                out.terminal = [&fake.terminal, &fake.left][usize::from(shut_down)];
            }
            None => out.kind = native::EMPTY,
        }
        success()
    }

    extern "C" fn release_delivery(_: *mut Delivery) -> Call {
        success()
    }

    extern "C" fn shutdown(control: *mut Control) -> Call {
        let fake = fake(control);
        fake.state().calls.push("shutdown".into());
        fake.end();
        success()
    }

    extern "C" fn release_communication(communication: *mut Communication) -> Call {
        fake(communication)
            .state()
            .calls
            .push("release_communication".into());
        success()
    }

    extern "C" fn release_control(control: *mut Control) -> Call {
        fake(control).state().calls.push("release_control".into());
        success()
    }

    extern "C" fn notification(_: *mut Communication, out: *mut i32) -> Call {
        // SAFETY: the caller passes an output integer.
        unsafe { *out = 41 };
        success()
    }

    extern "C" fn snapshot(_: *mut Communication, _: *mut Metrics) -> Call {
        success()
    }

    /// The fake library's calls.
    pub(crate) fn functions() -> &'static Functions {
        &FAKE
    }

    static FAKE: Functions = Functions {
        create,
        run,
        destroy,
        submit,
        drain,
        release_delivery,
        shutdown,
        release_communication,
        release_control,
        notification,
        snapshot,
    };

    /// A capability list that lives as long as a loaded library's.
    fn capabilities() -> &'static [String] {
        Box::leak(Box::new(["monitor-v1".to_owned(), "status-v1".to_owned()]))
    }

    /// The fake library for release 2.4.0, the one the test sessions run;
    /// any other release is refused as missing.
    fn load() -> Library {
        let capabilities = capabilities();
        Arc::new(move |version| {
            if version.as_str() != "2.4.0" {
                let message = format!("no library for {version}");
                return Err(Refusal::Library(Failure::MissingLibrary, message));
            }
            Ok(Loaded {
                functions: &FAKE,
                requirements: native::Requirements {
                    release_bytes: 1,
                    instance_bytes: 1,
                    owner_stack_bytes: 1 << 20,
                    worker_stack_bytes: 1,
                    workers: 1,
                    instance_descriptors: 1,
                    load_descriptors: 1,
                    reserved: 0,
                },
                capabilities,
            })
        })
    }

    /// What a relay's streams are made from, in a climon2 home of its own
    /// whose executable home installs only `installed`.
    pub(crate) struct Relay {
        pub(crate) folder: tempfile::TempDir,
        pub(crate) embedding: Embedding,
    }

    impl Relay {
        pub(crate) fn new(installed: &[&str]) -> Self {
            let (folder, embedding) = embedding(installed);
            Self { folder, embedding }
        }
    }

    /// What a relay's streams are made from over the fake library, in a
    /// climon2 home of its own whose executable home installs only
    /// `installed`, and the folder that holds both.
    pub(crate) fn embedding(installed: &[&str]) -> (tempfile::TempDir, Embedding) {
        let folder = tempfile::tempdir().unwrap();
        let executables = folder.path().join("executables");
        for version in installed {
            std::fs::create_dir_all(executables.join(version)).unwrap();
        }
        let home = HomeLayout::at(folder.path()).unwrap();
        let limits = climon2_core::config::RelayLimits::default();
        let library = limits.library();
        let embedding = Embedding {
            load: load(),
            executables: Some(ExecutableHome::new(&executables).unwrap()),
            home,
            runtime: folder.path().join("run"),
            escape: ControlKey::from_byte(0x1d).unwrap(),
            take_control: None,
            limits: library,
            admitting: Arc::new(Admitting::new(limits.admission(), library.wire_frame_bytes)),
            unsent_bytes: limits.queue_bytes_total(),
            filter: "info".to_owned(),
        };
        (folder, embedding)
    }

    /// The relay's end of the link as the streams see it: what they sent, and
    /// the credit each stream holds for Events.
    #[derive(Default)]
    struct Link {
        sent: Vec<RelayRecord>,
        credit: BTreeMap<u32, usize>,
        /// The longest record the hub monitor accepts.
        largest: Option<usize>,
        linked_off: bool,
        /// The bytes of events the link takes in each pass; any when none.
        room: Option<usize>,
    }

    impl Outbox for Link {
        fn room(&self) -> usize {
            self.room.unwrap_or(usize::MAX)
        }

        fn send(&mut self, record: &RelayRecord) -> Result<(), Refused> {
            if self.linked_off {
                return Err(Refused::NotLinked);
            }
            if let RelayRecord::Stream {
                stream,
                record: RelayStream::Event(event),
            } = record
            {
                let length = event_length(event);
                if self.largest.is_some_and(|largest| length > largest) {
                    return Err(Refused::TooLong);
                }
                let credit = self.credit.entry(*stream).or_insert(usize::MAX);
                *credit = credit.checked_sub(length).ok_or(Refused::Credit)?;
            }
            self.sent.push(record.clone());
            Ok(())
        }
    }

    /// A display event's length as a record: its tag, generation, barrier and
    /// counted bytes.
    fn event_length(event: &Event) -> usize {
        match &event.data {
            Data::Display(display) => 1 + 8 + 16 + 4 + display.bytes.len(),
            _ => 64,
        }
    }

    impl Link {
        /// What was sent on `stream` since the last call.
        fn on(&mut self, stream: u32) -> Vec<RelayStream> {
            let (on, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.sent).into_iter().partition(
                |record| matches!(record, RelayRecord::Stream { stream: on, .. } if *on == stream),
            );
            self.sent = rest;
            on.into_iter()
                .map(|record| match record {
                    RelayRecord::Stream { record, .. } => record,
                    RelayRecord::Advertisement(_) => unreachable!(),
                })
                .collect()
        }
    }

    fn open(stream: u32, last: u8) -> HubRecord {
        HubRecord {
            stream,
            record: HubStream::Open(OpenStream {
                session: crate::advertise::tests::id(last).bytes(),
                generation: GENERATION,
                credit: 1 << 20,
            }),
        }
    }

    fn on(stream: u32, record: HubStream) -> HubRecord {
        HubRecord { stream, record }
    }

    pub(crate) fn monitor_open() -> HubStream {
        HubStream::Request(Request {
            id: 1,
            arguments: Arguments::TakeControl(GENERATION),
        })
    }

    /// A session the latest pass found with no controller.
    fn uncontrolled(metadata: SessionMetadata) -> Live {
        Live {
            metadata,
            controlled: false,
        }
    }

    /// Every session is advertised but session 0x0f; the latest pass
    /// found session 0x41 with a controller.
    fn advertised(id: &SessionId) -> Option<Live> {
        let last = id.bytes()[15];
        (last != 0x0f).then(|| Live {
            controlled: last == 0x41,
            ..uncontrolled(metadata(last, "vim"))
        })
    }

    /// The fake instance of the session `last` names, once one is created.
    pub(crate) fn the_fake(last: u8) -> &'static Fake {
        let id = crate::advertise::tests::id(last).bytes();
        let what = format!("an instance of session {last:#04x} to be created");
        wait_for(&what, || world().fakes.get(&id).copied())
    }

    /// The name of the log each instance of the session `last` names was
    /// created with.
    fn logs_of(last: u8) -> Vec<String> {
        let id = crate::advertise::tests::id(last).bytes();
        world().logs.get(&id).cloned().unwrap_or_default()
    }

    /// The client of the session `last` names never leaves.
    pub(crate) fn never_leaves(last: u8) {
        let leave_waits = true;
        script(
            last,
            Script {
                leave_waits,
                ..Script::default()
            },
        );
    }

    fn script(last: u8, script: Script) {
        let id = crate::advertise::tests::id(last).bytes();
        world().scripts.insert(id, script);
    }

    /// Serves `streams` once at `now`, checking that it says whether it
    /// gave the link something to send: the link steps again at once to
    /// send it, and otherwise waits.
    fn serve(streams: &mut Streams<'_>, link: &mut Link, now: Instant) {
        let before = link.sent.len();
        let sent = streams.serve(link, now);
        if !link.linked_off {
            let grew = link.sent.len() > before;
            assert_eq!(
                sent,
                grew,
                "serve said {sent} after {:?}",
                &link.sent[before..]
            );
        }
    }

    /// Serves `streams` until `done` says the link has what it waits for.
    fn served(
        streams: &mut Streams<'_>,
        link: &mut Link,
        mut done: impl FnMut(&mut Streams<'_>, &Link) -> bool,
    ) {
        wait_for("what the streams send", || {
            if done(streams, link) {
                return Some(());
            }
            serve(streams, link, climon2_platform::clock::epoch());
            None
        });
    }

    /// The requests submitted to `fake`, in order.
    pub(crate) fn submits(fake: &Fake) -> Vec<String> {
        let calls = fake.calls();
        let submits = calls.into_iter().filter(|call| call.starts_with("submit"));
        submits.collect()
    }

    fn has(link: &Link, count: usize) -> bool {
        link.sent.len() >= count
    }

    pub(crate) fn display(bytes: &'static [u8]) -> Record {
        // SAFETY: an all-zero record is a valid plain value.
        let mut record: Record = unsafe { std::mem::zeroed() };
        record.tag = native::DISPLAY;
        record.generation = GENERATION;
        record.data.display = native::Display {
            authority: native::Barrier {
                period: 1,
                restoration_id: 2,
            },
            bytes: counted(bytes),
        };
        record
    }

    fn shown(bytes: &[u8]) -> RelayStream {
        RelayStream::Event(Event {
            generation: GENERATION,
            data: Data::Display(Shown {
                authority: climon2_link::client::Barrier {
                    period: 1,
                    restoration_id: 2,
                },
                bytes: bytes.to_vec(),
            }),
        })
    }

    /// The Stream ended of a client that stopped, for `reason`, asking
    /// for a passive retry.
    fn stopped(reason: EndReason) -> RelayStream {
        ended_retried(reason, native::RETRY_PASSIVE)
    }

    /// The Stream ended of a client the relay shut down, for `reason`: its
    /// run report asks for no retry.
    fn closed(reason: EndReason) -> RelayStream {
        ended_retried(reason, native::RETRY_NONE)
    }

    fn ended_retried(reason: EndReason, retry: u32) -> RelayStream {
        RelayStream::Ended(StreamEnded {
            reason,
            workers_cleanup: native::CLEANUP_COMPLETE,
            generation: GENERATION,
            client_outcome: native::CLIENT_STOPPED,
            retry,
            leave: native::LEAVE_CONFIRMED,
            attachment_detached: 1,
            connection_closed: 1,
            error: Error {
                origin: native::ORIGIN_NONE,
                code: String::new(),
                message: String::new(),
            },
        })
    }

    fn opened() -> RelayStream {
        opened_found(false)
    }

    fn opened_found(controlled: bool) -> RelayStream {
        RelayStream::Opened(StreamOpened {
            capabilities: vec!["monitor-v1".into(), "status-v1".into()],
            controlled,
            largest_input: NonZeroU32::new(65_536).unwrap(),
        })
    }

    /// #1281: Stream opened says how many bytes of one Input fit the
    /// client's own limits with what a request costs.
    #[test]
    fn stream_opened_says_the_largest_input_the_relays_limits_allow() {
        let mut relay = Relay::new(&["2.4.0"]);
        relay.embedding.limits.chunk_bytes = 1024;
        relay.embedding.limits.request_bytes = 1024;
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 0x43)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        let [RelayStream::Opened(opened)] = &link.on(1)[..] else {
            panic!("{:?}", link.on(1));
        };
        assert_eq!(opened.largest_input.get(), 960);
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }

    /// #2203: a stream's client splits its output into records that the
    /// hub monitor accepts and that the stream's whole credit covers,
    /// whichever is less, and Stream opened says the Input that client
    /// takes.
    #[test]
    fn a_streams_client_delivers_only_what_the_hub_monitor_can_be_sent() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        let cases = [
            (0x44, 16_384, 1 << 20, 16_351),
            (0x45, 1 << 20, 16_384, 16_351),
            (0x46, 1 << 20, 1 << 20, 65_536),
        ];
        for (stream, (last, largest, credit, chunk)) in (1..).zip(cases) {
            streams.carrying(&BTreeSet::new(), largest);
            let mut opening = open(stream, last);
            let HubStream::Open(asked) = &mut opening.record else {
                unreachable!()
            };
            asked.credit = credit;
            streams.hear(vec![opening], advertised, &mut link);
            served(&mut streams, &mut link, |_, link| has(link, 1));
            assert_eq!(the_fake(last).state().chunk, chunk, "{largest} {credit}");
            let [RelayStream::Opened(opened)] = &link.on(stream)[..] else {
                panic!("stream {stream} did not open");
            };
            assert_eq!(opened.largest_input.get(), chunk, "{largest} {credit}");
        }
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }

    /// LOSS-06 (#505): Stream opened says whether the relay's latest pass
    /// found the session with a controller when the stream was opened.
    #[test]
    fn stream_opened_says_whether_the_session_had_a_controller() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 0x40), open(2, 0x41)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 2));
        assert_eq!(link.on(1), [opened_found(false)]);
        assert_eq!(link.on(2), [opened_found(true)]);
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }

    /// STR-02: opening a stream creates one client instance in the hub
    /// monitor's generation, which submits nothing until the hub monitor's
    /// requests arrive; Stream opened passes the library's capabilities on.
    /// Its events go out in order, and Close stream shuts it down, releases its
    /// handles and ends the stream with its run report as the stream's last
    /// record. Nothing is retried.
    #[test]
    fn str_02_a_stream_is_one_client_from_open_to_its_run_report() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 1)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        assert_eq!(link.on(1), [opened()]);
        let fake = the_fake(1);
        assert_eq!(fake.calls()[0], format!("create generation {GENERATION}"));
        assert_eq!(submits(fake), Vec::<String>::new());

        let log = logged(|| streams.hear(vec![on(1, monitor_open())], advertised, &mut link));
        assert_eq!(submits(fake), ["submit tag 4 id 1"]);
        assert!(!log.contains("kill"), "only a Kill is recorded: {log}");
        fake.deliver(vec![display(b"one"), display(b"two")]);
        fake.deliver(vec![display(b"three")]);
        served(&mut streams, &mut link, |_, link| has(link, 3));
        assert_eq!(link.on(1), [shown(b"one"), shown(b"two"), shown(b"three")]);

        streams.hear(vec![on(1, HubStream::Close)], advertised, &mut link);
        let log = logged(|| {
            served(&mut streams, &mut link, |streams, link| {
                streams.idle() && has(link, 1)
            });
        });
        assert_eq!(link.on(1), [closed(EndReason::ClientEnded)]);
        // LOG-03 (R7): a stream closed, with the reason it ended.
        assert!(log.contains("session stream ended"), "{log}");
        assert!(log.contains("stream=1 reason=ClientEnded"), "{log}");
        let calls = fake.calls();
        let tail = &calls[calls.len() - 3..];
        assert_eq!(
            tail,
            ["release_communication", "release_control", "destroy"]
        );
        serve(&mut streams, &mut link, climon2_platform::clock::epoch());
        assert!(link.sent.is_empty(), "{:?}", link.sent);
        drop(relay.folder);
    }

    /// STR-04 and REV-06: a session that is not advertised, one whose
    /// release has no version folder, one whose library fails to load and one
    /// whose client cannot be created each refuse the stream with that cause
    /// and the loader's or library's words, and the link carries on.
    #[test]
    fn str_04_a_stream_that_cannot_start_is_refused_with_its_cause() {
        let refused = |cause, origin, message: &str| {
            RelayStream::Refused(StreamRefused {
                cause,
                error: Error {
                    origin,
                    code: String::new(),
                    message: message.to_owned(),
                },
            })
        };
        let relay = Relay::new(&["2.5.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        let other = |version: &'static str| {
            move |id: &SessionId| {
                let mut metadata = metadata(id.bytes()[15], "vim");
                metadata.climon2_version = version.parse().unwrap();
                Some(uncontrolled(metadata))
            }
        };
        streams.hear(vec![open(1, 0x0f)], advertised, &mut link);
        streams.hear(vec![open(2, 2)], other("2.6.0"), &mut link);
        streams.hear(vec![open(3, 3)], other("2.5.0"), &mut link);
        // Stream 3's refusal goes out before stream 4 opens: served in the
        // same step, it would say there was something to send whatever
        // stream 4's refusal said.
        served(&mut streams, &mut link, |streams, link| {
            streams.idle() && has(link, 3)
        });
        script(
            4,
            Script {
                create_fails: true,
                ..Script::default()
            },
        );
        streams.hear(vec![open(4, 4)], advertised, &mut link);
        served(&mut streams, &mut link, |streams, link| {
            streams.idle() && has(link, 4)
        });
        assert_eq!(
            link.on(1),
            [refused(Cause::NotAdvertised, native::ORIGIN_NONE, "")]
        );
        assert_eq!(
            link.on(2),
            [refused(
                Cause::VersionMissing,
                native::ORIGIN_LIBRARY,
                "no library for 2.6.0"
            )]
        );
        assert_eq!(
            link.on(3),
            [refused(
                Cause::LibraryFailed,
                native::ORIGIN_LIBRARY,
                "no library for 2.5.0"
            )]
        );
        assert_eq!(
            link.on(4),
            [refused(
                Cause::ClientFailed,
                native::ORIGIN_LIBRARY,
                "resource_limit: no room"
            )]
        );
    }

    /// LIM-09 (LM7): once the relay's admission is exhausted, a stream it
    /// cannot admit is refused as "relay out of resources", saying what is
    /// short, while the link and the stream already open carry on; once
    /// that stream's client is joined, its room admits the next.
    #[test]
    fn lim_09_a_stream_past_the_relays_admission_is_refused_out_of_resources() {
        const CLIENT: u64 = 262_144 + 3 * 1_048_576 + 2 * 2_097_152;
        let mut relay = Relay::new(&["2.4.0"]);
        let settings = climon2_core::config::Admission {
            total_bytes: 64 * 1_048_576 + CLIENT,
            ..climon2_core::config::RelayLimits::default().admission()
        };
        relay.embedding.admitting = Arc::new(Admitting::counting(settings, 1 << 20, || 4096));
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 0x50)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        assert_eq!(link.on(1), [opened()]);
        streams.hear(vec![open(2, 0x51)], advertised, &mut link);
        let short = format!("not enough memory: {CLIENT} bytes needed, 0 bytes available");
        assert_eq!(
            link.on(2),
            [RelayStream::Refused(StreamRefused {
                cause: Cause::OutOfResources,
                error: Error {
                    origin: native::ORIGIN_LIBRARY,
                    code: String::new(),
                    message: short,
                },
            })]
        );
        let fake = the_fake(0x50);
        fake.deliver(vec![display(b"still")]);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        assert_eq!(link.on(1), [shown(b"still")]);

        streams.hear(vec![on(1, HubStream::Close)], advertised, &mut link);
        served(&mut streams, &mut link, |streams, link| {
            streams.idle() && has(link, 1)
        });
        assert_eq!(link.on(1), [closed(EndReason::ClientEnded)]);
        streams.hear(vec![open(3, 0x51)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        assert_eq!(link.on(3), [opened()]);
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }

    /// Serves `streams` at the moment `now` until `done` says the link has
    /// what it waits for.
    fn served_at(
        streams: &mut Streams<'_>,
        link: &mut Link,
        now: Instant,
        mut done: impl FnMut(&mut Streams<'_>, &Link) -> bool,
    ) {
        wait_for("what the streams send at one moment", || {
            if done(streams, link) {
                return Some(());
            }
            serve(streams, link, now);
            None
        });
    }

    fn shut_down(fake: &Fake) -> bool {
        fake.calls().iter().any(|call| call == "shutdown")
    }

    /// LIM-11 (L4, LM11): a busy stream whose drained events have waited
    /// for credit for three quarters of `deadlines.delivery_stall_ms`, so
    /// that its client has not been drained for that long, is left
    /// deliberately, its client shut down, and ends as fallen behind with
    /// its run report; not a moment before. Credit that lets every event
    /// go times it afresh, credit for only some of them does not, and
    /// another stream carries on throughout.
    #[test]
    fn lim_11_a_stream_without_credit_for_most_of_the_stall_deadline_is_left() {
        const EVENT: usize = 1 + 8 + 16 + 4 + 3;
        let mut relay = Relay::new(&["2.4.0"]);
        relay.embedding.limits.delivery_stall_ms = 4000;
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 0x31), open(2, 0x32)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 2));
        link.sent.clear();
        link.credit.insert(1, EVENT);
        let busy = the_fake(0x31);
        busy.deliver(vec![display(b"one"), display(b"two"), display(b"six")]);
        let start = climon2_platform::clock::epoch();
        let at = |millis| start + Duration::from_millis(millis);
        serve(&mut streams, &mut link, start);
        assert_eq!(link.on(1), [shown(b"one")]);
        serve(&mut streams, &mut link, at(2000));
        assert!(!shut_down(busy), "left early");
        *link.credit.get_mut(&1).unwrap() += 2 * EVENT;
        serve(&mut streams, &mut link, at(2000));
        assert_eq!(link.on(1), [shown(b"two"), shown(b"six")]);
        busy.deliver(vec![display(b"ten"), display(b"won")]);
        serve(&mut streams, &mut link, at(2001));
        assert_eq!(link.on(1), [], "the credit is spent");
        serve(&mut streams, &mut link, at(5000));
        assert!(!shut_down(busy), "the wait began again once all had gone");
        *link.credit.get_mut(&1).unwrap() += EVENT;
        serve(&mut streams, &mut link, at(5000));
        assert_eq!(link.on(1), [shown(b"ten")]);

        the_fake(0x32).deliver(vec![display(b"other")]);
        serve(&mut streams, &mut link, at(5000));
        assert_eq!(link.on(2), [shown(b"other")]);
        serve(&mut streams, &mut link, at(5001));
        assert!(shut_down(busy), "one event out ends no wait");
        served_at(&mut streams, &mut link, at(5001), |_, link| has(link, 1));
        assert_eq!(link.on(1), [stopped(EndReason::FellBehind)]);
        assert!(!shut_down(the_fake(0x32)), "the other stream carries on");
        streams.close();
        served_at(&mut streams, &mut link, at(6000), |streams, _| {
            streams.idle()
        });
    }

    /// A relay that runs from no version folder refuses every stream as a
    /// missing version.
    #[test]
    fn a_relay_outside_an_installation_refuses_streams_as_missing_versions() {
        let mut relay = Relay::new(&[]);
        relay.embedding.executables = None;
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        let older = |id: &SessionId| {
            let mut metadata = metadata(id.bytes()[15], "vim");
            metadata.climon2_version = "1.0.0".parse().unwrap();
            Some(uncontrolled(metadata))
        };
        streams.hear(vec![open(1, 5)], older, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        let [RelayStream::Refused(refused)] = &link.on(1)[..] else {
            panic!("refused");
        };
        assert_eq!(refused.cause, Cause::VersionMissing);
    }

    /// A request the library does not accept goes back as Request refused,
    /// with its ID, the library's result code and its error; the stream
    /// carries on.
    #[test]
    fn a_request_the_library_refuses_is_answered_request_refused() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        script(
            6,
            Script {
                submit_fails: true,
                ..Script::default()
            },
        );
        streams.hear(vec![open(1, 6)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        link.on(1);
        let request = Request {
            id: 7,
            arguments: Arguments::Kill(Vec::new()),
        };
        let log = logged(|| {
            streams.hear(
                vec![on(1, HubStream::Request(request))],
                advertised,
                &mut link,
            );
        });
        // LOG-03 (R7): a Kill request, by session ID only.
        let killed = format!(
            "hub monitor asked to kill a session session={} monitor=\"00000000\" stream=1",
            crate::advertise::tests::id(6)
        );
        assert!(log.contains(&killed), "{log}");
        assert_eq!(
            link.on(1),
            [RelayStream::RequestRefused(RequestRefused {
                request_id: 7,
                code: native::FULL,
                error: Error {
                    origin: native::ORIGIN_LIBRARY,
                    code: "full".into(),
                    message: "the request queue is full".into(),
                },
            })]
        );
        assert_eq!(submits(the_fake(6)), ["submit tag 9 id 7"]);
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }

    /// LIM-10 (#412 item 10): an Event goes out only when its stream's
    /// credit covers all of it, and the relay drains no more of that client
    /// while one waits; once credit arrives the rest follow in order. A
    /// request on a stream that has not opened, or another session's
    /// requests, never reach it.
    #[test]
    fn lim_10_events_wait_for_credit_and_the_client_is_not_drained_meanwhile() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        link.credit.insert(1, event_length(&event(b"one")));
        streams.hear(vec![open(1, 7)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        link.on(1);
        let fake = the_fake(7);
        fake.deliver(vec![display(b"one"), display(b"two")]);
        fake.deliver(vec![display(b"three")]);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        assert_eq!(link.on(1), [shown(b"one")]);
        let drains = |fake: &Fake| fake.calls().iter().filter(|call| *call == "drain").count();
        let before = drains(fake);
        for _ in 0..20 {
            serve(&mut streams, &mut link, climon2_platform::clock::epoch());
        }
        assert_eq!(drains(fake), before, "drained while an event waited");
        assert!(link.sent.is_empty());
        link.credit.insert(1, usize::MAX);
        served(&mut streams, &mut link, |_, link| has(link, 2));
        assert_eq!(link.on(1), [shown(b"two"), shown(b"three")]);
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }

    /// The link takes only as many bytes of events in a pass as it has
    /// room for, and the streams take turns: the one that ran out of room
    /// goes after the others in the next pass. With no room, events wait,
    /// while Stream opened, a control record, still goes.
    ///
    /// How many passes the wait for stream 3's Stream opened takes depends
    /// on its owner thread. A pass with no room moves no turn, so that count
    /// changes nothing here; and the three passes with room after it each
    /// need the turn to have moved in the pass before, so a turn moved by a
    /// pass with no room shows in one of them whatever the count was (#1779).
    #[test]
    fn events_go_as_far_as_the_link_has_room_and_streams_take_turns() {
        const EVENT: usize = 1 + 8 + 16 + 4 + 3;
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 0x61), open(2, 0x62)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 2));
        link.sent.clear();
        link.room = Some(0);
        the_fake(0x61).deliver(vec![display(b"one"), display(b"two"), display(b"six")]);
        the_fake(0x62).deliver(vec![display(b"ten"), display(b"won"), display(b"too")]);
        for _ in 0..20 {
            streams.serve(&mut link, climon2_platform::clock::epoch());
        }
        assert!(link.sent.is_empty(), "{:?}", link.sent);
        streams.hear(vec![open(3, 0x63)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        assert_eq!(link.on(3), [opened()]);

        link.room = Some(2 * EVENT);
        streams.serve(&mut link, climon2_platform::clock::epoch());
        assert_eq!(link.on(1), [shown(b"one"), shown(b"two")]);
        assert_eq!(link.on(2), []);
        link.room = Some(0);
        streams.serve(&mut link, climon2_platform::clock::epoch());
        assert!(link.sent.is_empty(), "a pass with no room is no turn");
        link.room = Some(2 * EVENT);
        streams.serve(&mut link, climon2_platform::clock::epoch());
        assert_eq!(link.on(2), [shown(b"ten"), shown(b"won")]);
        assert_eq!(link.on(1), []);
        link.room = Some(1);
        streams.serve(&mut link, climon2_platform::clock::epoch());
        assert_eq!(link.on(1), [shown(b"six")], "any room takes one event");
        assert_eq!(link.on(2), [], "stream 2 used the last room before");
        streams.serve(&mut link, climon2_platform::clock::epoch());
        assert_eq!(link.on(2), [shown(b"too")], "stream 2's turn again");
        streams.close();
        link.room = None;
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }

    /// A pass that begins with room and runs out of it hands the first turn
    /// of the next pass to the stream after the one that used the last of
    /// the room. Every pass here has room, so no pass without room moves the
    /// turn, and the time stays fixed.
    #[test]
    fn the_stream_after_the_one_that_used_the_last_room_goes_first_next_pass() {
        const EVENT: usize = 1 + 8 + 16 + 4 + 3;
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 0x65), open(2, 0x66)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 2));
        link.sent.clear();
        the_fake(0x65).deliver(vec![display(b"one"), display(b"two"), display(b"six")]);
        the_fake(0x66).deliver(vec![display(b"ten"), display(b"won")]);
        let now = climon2_platform::clock::epoch();

        link.room = Some(2 * EVENT);
        serve(&mut streams, &mut link, now);
        assert_eq!(link.on(1), [shown(b"one"), shown(b"two")]);
        assert_eq!(link.on(2), []);
        serve(&mut streams, &mut link, now);
        assert_eq!(
            link.on(2),
            [shown(b"ten"), shown(b"won")],
            "stream 2's turn"
        );
        assert_eq!(link.on(1), [], "stream 1 used the last room before");
        streams.close();
        link.room = None;
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }

    /// LIM-11 in a test build: a stream whose events wait is logged as kept
    /// at each reading of a clock standing still its link stepped at, with
    /// the reading its wait began at, once for each, until it falls behind;
    /// then it is logged as fallen behind, and as kept no more.
    #[test]
    fn lim_11_a_waiting_stream_is_logged_as_kept_until_it_falls_behind() {
        use climon2_platform::hook_clock::step;
        let mut relay = Relay::new(&["2.4.0"]);
        relay.embedding.limits.delivery_stall_ms = 4000;
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 0x65)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        link.room = Some(0);
        let busy = the_fake(0x65);
        busy.deliver(vec![display(b"one")]);
        let start = climon2_platform::clock::epoch();
        let at = |millis| start + Duration::from_millis(millis);
        let log = crate::tests::logged(|| {
            step(Some(Duration::ZERO));
            served_at(&mut streams, &mut link, start, |_, _| {
                busy.state().queue.is_empty()
            });
            streams.serve(&mut link, start);
            step(Some(Duration::from_millis(2999)));
            streams.serve(&mut link, at(2999));
            step(Some(Duration::from_millis(3000)));
            streams.serve(&mut link, at(3000));
            streams.serve(&mut link, at(3001));
        });
        step(None);
        let said: Vec<_> = log
            .lines()
            .filter_map(|line| line.split_once("session stream "))
            .map(|(_, said)| said)
            .collect();
        let named = format!(" session={} monitor=", crate::advertise::tests::id(0x65));
        for line in &said {
            assert!(
                line.contains(&named) && line.ends_with(" stream=1"),
                "{log}"
            );
        }
        let said: Vec<_> = said
            .iter()
            .filter_map(|line| line.split(&named).next())
            .collect();
        assert_eq!(
            said,
            [
                "kept at 0 ms, waiting for room since 0 ms, on a clock standing still",
                "kept at 2999 ms, waiting for room since 0 ms, on a clock standing still",
                "fell behind",
            ],
            "{log}"
        );
        streams.close();
        link.room = None;
        served_at(&mut streams, &mut link, at(4000), |streams, _| {
            streams.idle()
        });
    }

    /// LIM-11 in a test build (#2180): while a flood moves, each wait for
    /// room ends once the link has taken every event drained, and the next
    /// begins afresh at the clock's reading then. What such a stream is
    /// logged as waiting for turns to credit once the credit is spent; that
    /// wait goes on, and the stream falls behind at its end.
    #[test]
    fn lim_11_a_moving_streams_waits_begin_afresh_until_its_credit_is_spent() {
        use climon2_platform::hook_clock::step;
        const EVENT: usize = 1 + 8 + 16 + 4 + 3;
        let mut relay = Relay::new(&["2.4.0"]);
        relay.embedding.limits.delivery_stall_ms = 4000;
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 0x66)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        link.sent.clear();
        link.credit.insert(1, 2 * EVENT);
        let busy = the_fake(0x66);
        let start = climon2_platform::clock::epoch();
        let mut pass = |link: &mut Link, millis, room| {
            link.room = room;
            step(Some(Duration::from_millis(millis)));
            serve(&mut streams, link, start + Duration::from_millis(millis));
        };
        let log = crate::tests::logged(|| {
            for (from, bytes) in [(0, b"one"), (2999, b"two")] {
                busy.deliver(vec![display(bytes)]);
                pass(&mut link, from, Some(0));
                pass(&mut link, from + 2999, Some(0));
                pass(&mut link, from + 2999, None);
                assert_eq!(link.on(1), [shown(bytes)]);
            }
            busy.deliver(vec![display(b"six")]);
            pass(&mut link, 5998, Some(0));
            pass(&mut link, 5998, None);
            pass(&mut link, 8997, None);
            assert!(!shut_down(busy), "left early");
            pass(&mut link, 8998, None);
        });
        step(None);
        assert!(shut_down(busy), "the wait for credit went on");
        let said: Vec<_> = log
            .lines()
            .filter_map(|line| line.split_once("session stream "))
            .filter_map(|(_, said)| said.split(" session=").next())
            .map(|said| said.trim_end_matches(", on a clock standing still"))
            .collect();
        assert_eq!(
            said,
            [
                "kept at 0 ms, waiting for room since 0 ms",
                "kept at 2999 ms, waiting for room since 0 ms",
                "kept at 2999 ms, waiting for room since 2999 ms",
                "kept at 5998 ms, waiting for room since 2999 ms",
                "kept at 5998 ms, waiting for room since 5998 ms",
                "kept at 5998 ms, waiting for credit since 5998 ms",
                "kept at 8997 ms, waiting for credit since 5998 ms",
                "fell behind",
            ],
            "{log}"
        );
        streams.close();
        link.room = None;
        let later = start + Duration::from_millis(9000);
        served_at(&mut streams, &mut link, later, |streams, _| streams.idle());
    }

    /// LIM-11 (L4, LM11): events that wait for room on the link start the
    /// fall-behind clock as events waiting for credit do. Once they have
    /// waited three quarters of `deadlines.delivery_stall_ms`, the stream
    /// is left, its waiting events are dropped and its Stream ended goes
    /// though the link still has no room for events.
    #[test]
    fn lim_11_a_stream_whose_events_wait_for_the_link_falls_behind_and_drops_them() {
        let mut relay = Relay::new(&["2.4.0"]);
        relay.embedding.limits.delivery_stall_ms = 4000;
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 0x64)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        link.sent.clear();
        link.room = Some(0);
        let busy = the_fake(0x64);
        busy.deliver(vec![display(b"one"), display(b"two")]);
        let start = climon2_platform::clock::epoch();
        let at = |millis| start + Duration::from_millis(millis);
        served_at(&mut streams, &mut link, start, |_, _| {
            busy.state().queue.is_empty()
        });
        streams.serve(&mut link, at(2999));
        assert!(!shut_down(busy), "left early");
        streams.serve(&mut link, at(3000));
        assert!(shut_down(busy), "the wait for the link is a wait");
        served_at(&mut streams, &mut link, at(3000), |_, link| has(link, 1));
        assert_eq!(link.on(1), [stopped(EndReason::FellBehind)]);
        streams.close();
        served_at(&mut streams, &mut link, at(4000), |streams, _| {
            streams.idle()
        });
    }

    fn event(bytes: &'static [u8]) -> Event {
        let RelayStream::Event(event) = shown(bytes) else {
            unreachable!()
        };
        event
    }

    /// An event longer than the hub monitor accepts is dropped and the next
    /// one goes out. The pass that drops it sent nothing, so it does not
    /// say it did ([`serve`] checks).
    #[test]
    fn an_event_too_long_for_the_hub_monitor_is_dropped() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link {
            largest: Some(event_length(&event(b"ok"))),
            ..Link::default()
        };
        streams.hear(vec![open(1, 8)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        link.on(1);
        the_fake(8).deliver(vec![display(b"far too long")]);
        the_fake(8).deliver(vec![display(b"ok")]);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        assert_eq!(link.on(1), [shown(b"ok")]);
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
    }

    /// LIM-12: a stream the hub monitor broke ends as a stream violation,
    /// dropping its unsent events; a Close for a stream whose client is not
    /// published yet stops it once it is, after Stream opened.
    #[test]
    fn a_broken_or_early_closed_stream_ends_with_its_reason() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        link.credit.insert(1, 0);
        streams.hear(vec![open(1, 9)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        link.on(1);
        the_fake(9).deliver(vec![display(b"unsent")]);
        for _ in 0..5 {
            serve(&mut streams, &mut link, climon2_platform::clock::epoch());
        }
        streams.broken(vec![1]);
        served(&mut streams, &mut link, |streams, link| {
            streams.idle() && has(link, 1)
        });
        assert_eq!(link.on(1), [closed(EndReason::StreamViolation)]);

        streams.hear(
            vec![open(2, 10), on(2, HubStream::Close)],
            advertised,
            &mut link,
        );
        served(&mut streams, &mut link, |streams, link| {
            streams.idle() && has(link, 2)
        });
        assert_eq!(link.on(2), [opened(), closed(EndReason::ClientEnded)]);
    }

    /// A client that ends by itself, as when its session ends, has its
    /// events out before Stream ended: while they wait for credit, its run
    /// returning gives the link nothing to send.
    #[test]
    fn a_client_that_ends_by_itself_sends_its_events_then_its_end() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        link.credit.insert(1, 0);
        streams.hear(vec![open(1, 11)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        link.on(1);
        let fake = the_fake(11);
        fake.deliver(vec![display(b"last words")]);
        fake.end();
        served(&mut streams, &mut link, |streams, _| {
            streams.live[&1].stopped.is_some()
        });
        for _ in 0..5 {
            serve(&mut streams, &mut link, climon2_platform::clock::epoch());
        }
        assert!(link.sent.is_empty(), "{:?}", link.sent);
        assert!(!streams.idle());
        link.credit.insert(1, usize::MAX);
        served(&mut streams, &mut link, |streams, link| {
            streams.idle() && has(link, 2)
        });
        assert_eq!(
            link.on(1),
            [shown(b"last words"), stopped(EndReason::ClientEnded)]
        );
    }

    /// A client whose drain fails is stopped, and its stream ends with a run
    /// report that proves nothing of its Leave and asks for a passive retry.
    #[test]
    fn a_client_whose_drain_fails_ends_unproven() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        script(
            12,
            Script {
                drain_fails: true,
                ..Script::default()
            },
        );
        streams.hear(vec![open(1, 12)], advertised, &mut link);
        served(&mut streams, &mut link, |streams, link| {
            streams.idle() && has(link, 2)
        });
        let why = "cannot drain the client: internal_error: drain failed";
        assert_eq!(
            link.on(1),
            [
                opened(),
                RelayStream::Ended(StreamEnded {
                    reason: EndReason::ClientEnded,
                    workers_cleanup: native::CLEANUP_COMPLETE,
                    generation: GENERATION,
                    client_outcome: native::CLIENT_FAILED,
                    retry: native::RETRY_PASSIVE,
                    leave: native::LEAVE_INDETERMINATE,
                    attachment_detached: 0,
                    connection_closed: 0,
                    error: Error {
                        origin: native::ORIGIN_LIBRARY,
                        code: String::new(),
                        message: why.into(),
                    },
                })
            ]
        );
    }

    /// A client whose run returns without terminal evidence ends its stream
    /// with a run report that proves nothing of its Leave.
    #[test]
    fn a_client_that_ends_without_evidence_ends_unproven() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        script(
            16,
            Script {
                no_terminal: true,
                ..Script::default()
            },
        );
        streams.hear(vec![open(1, 16)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 1));
        link.on(1);
        streams.hear(vec![on(1, HubStream::Close)], advertised, &mut link);
        served(&mut streams, &mut link, |streams, link| {
            streams.idle() && has(link, 1)
        });
        let [RelayStream::Ended(ended)] = &link.on(1)[..] else {
            panic!("Stream ended");
        };
        assert_eq!(ended.client_outcome, native::CLIENT_FAILED);
        assert_eq!(ended.leave, native::LEAVE_INDETERMINATE);
        assert_eq!(
            ended.error.message,
            "the client ended without terminal evidence"
        );
    }

    /// LOSS-02 (#198, item 1): when the link ends, every client is asked to
    /// stop at once and each is cleaned up and joined; what cannot be sent
    /// any more is dropped.
    #[test]
    fn every_client_stops_when_the_link_ends() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        streams.hear(vec![open(1, 13), open(2, 14)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 2));
        link.sent.clear();
        the_fake(13).deliver(vec![display(b"lost")]);
        link.linked_off = true;
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
        for last in [13, 14] {
            assert!(the_fake(last).calls().contains(&"destroy".to_owned()));
        }
        assert!(link.sent.is_empty());
    }

    /// A record of `tag` in the hub monitor's generation, its data all zero.
    pub(crate) fn plain(tag: u32) -> Record {
        // SAFETY: an all-zero record is a valid plain value.
        let mut record: Record = unsafe { std::mem::zeroed() };
        record.tag = tag;
        record.generation = GENERATION;
        record
    }

    /// U13, AUTH-06: the relay knows which sessions its hub monitor has a
    /// stream open to, and which of them its client controls, from the
    /// control its client is granted and has revoked; a stream that has ended
    /// is open no more.
    #[test]
    fn auth_06_the_streams_say_which_sessions_are_open_and_controlled() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        assert_eq!(streams.sessions(), []);
        streams.hear(vec![open(1, 19), open(2, 20)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 2));
        let id = |last| crate::advertise::tests::id(last);
        let open = |last, controls| crate::authority::Open {
            id: id(last),
            controls,
        };
        assert_eq!(streams.sessions(), [open(19, false), open(20, false)]);

        the_fake(19).deliver(vec![plain(native::GRANTED)]);
        let log = logged(|| served(&mut streams, &mut link, |_, link| has(link, 3)));
        assert_eq!(streams.sessions(), [open(19, true), open(20, false)]);
        // LOG-03 (R7): control gained and lost, by session ID only.
        let gained = format!("hub monitor gained control of a session session={}", id(19));
        assert!(log.contains(&gained), "{log}");
        the_fake(19).deliver(vec![plain(native::REVOKED), display(b"after")]);
        let log = logged(|| served(&mut streams, &mut link, |_, link| has(link, 5)));
        assert_eq!(streams.sessions(), [open(19, false), open(20, false)]);
        let lost = format!("hub monitor lost control of a session session={}", id(19));
        assert!(log.contains(&lost), "{log}");
        assert!(!log.contains("gained"), "{log}");

        streams.hear(vec![on(2, HubStream::Close)], advertised, &mut link);
        served(&mut streams, &mut link, |streams, _| {
            streams.sessions().len() == 1
        });
        assert_eq!(streams.sessions(), [open(19, false)]);
        streams.close();
        served(&mut streams, &mut link, |streams, _| streams.idle());
        assert_eq!(streams.sessions(), []);
    }

    /// LOSS-03 (#198, item 5): when the link ends every client is asked to
    /// leave at once, so a daemon slow to accept its Leave delays no other:
    /// the other client is cleaned up and destroyed while the slow one still
    /// waits.
    #[test]
    fn loss_03_a_slow_leave_delays_no_other() {
        let relay = Relay::new(&["2.4.0"]);
        let mut streams = Streams::new(&relay.embedding, 0);
        let mut link = Link::default();
        script(
            17,
            Script {
                leave_waits: true,
                ..Script::default()
            },
        );
        streams.hear(vec![open(1, 17), open(2, 18)], advertised, &mut link);
        served(&mut streams, &mut link, |_, link| has(link, 2));
        link.linked_off = true;
        streams.close();
        let destroyed = |last| the_fake(last).calls().contains(&"destroy".to_owned());
        // The slow one leaves only when let go, below: the other is destroyed
        // while it still waits.
        served(&mut streams, &mut link, |_, _| destroyed(18));
        assert!(!destroyed(17), "the slow one is still leaving");
        let calls = the_fake(17).calls();
        assert!(calls.contains(&"shutdown".to_owned()), "{calls:?}");
        the_fake(17).let_go();
        served(&mut streams, &mut link, |streams, _| streams.idle());
        assert!(destroyed(17));
    }
}
