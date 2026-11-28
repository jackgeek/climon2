//! One link's session streams on the relay (#503; resolutions #195 and
//! #480). The relay creates a client instance only when its hub monitor
//! opens a stream, from the session's own release's client library, and
//! never retries one by itself. Each stream is one instance: the hub
//! monitor's requests go into it as they arrive, its events go out within
//! the stream's credit, and its run report ends the stream. Close stream,
//! a stream violation and the link's end each shut the instance down,
//! which attempts a deliberate Leave.
//!
//! Everything here runs on the link connection's own thread, between two
//! steps of the link code; each instance runs on its own owner thread.
use crate::{authority::Open, records};
use climon2_core::{
    SessionId,
    keys::ControlKey,
    layout::{ExecutableHome, HomeLayout},
    metadata::SessionMetadata,
    native,
};
use climon2_embed::{
    instance::{Cleanup, Drain, Instance as _, Local, Retry, Stop, Terminal},
    load::Load,
    owner::{self, Environment, Owner, Role, Signal, Startup},
};
use climon2_link::{
    Cause, EndReason, HubRecord, HubStream, OpenStream, Refused, RelayRecord, RelayStream,
    RequestRefused, StreamEnded, StreamOpened, StreamRefused,
    client::{Data, Error, Event},
};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
};

/// What every stream's client instance is made from, shared by every
/// link.
pub(crate) struct Embedding {
    /// Loads each session's own release's client library, once per
    /// release.
    pub(crate) load: Load,
    /// Where the releases are installed, if the relay runs from one.
    pub(crate) executables: Option<ExecutableHome>,
    pub(crate) home: HomeLayout,
    pub(crate) runtime: PathBuf,
    pub(crate) escape: ControlKey,
    pub(crate) take_control: Option<ControlKey>,
    pub(crate) limits: native::Limits,
    /// The configured thread stack, which an owner thread gets at least.
    pub(crate) stack: u64,
    /// The library log's filter.
    pub(crate) filter: String,
}

/// Where the relay sends what its streams say: its end of the link.
pub(crate) trait Outbox {
    fn send(&mut self, record: &RelayRecord) -> Result<(), Refused>;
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
    tell: Sender<Said>,
    told: Receiver<Said>,
    live: BTreeMap<u32, Stream>,
}

/// One stream's client instance, from its owner thread's start until that
/// thread is joined.
struct Stream {
    id: SessionId,
    generation: u64,
    capabilities: &'static [String],
    owner: Option<Owner>,
    /// The handles, once published and until released.
    client: Option<Local<Event>>,
    /// Events drained and not yet sent for want of credit.
    pending: VecDeque<Event>,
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
    /// and has not had it revoked since.
    controls: bool,
    /// Stream opened, Stream refused or Stream ended has been sent.
    answered: bool,
    ended: bool,
}

impl<'a> Streams<'a> {
    pub(crate) fn new(embedding: &'a Embedding) -> Self {
        let (tell, told) = mpsc::channel();
        Self {
            embedding,
            tell,
            told,
            live: BTreeMap::new(),
        }
    }

    /// Acts on what the hub monitor sent on session streams. `advertised`
    /// gives an advertised session's metadata.
    pub(crate) fn hear(
        &mut self,
        records: Vec<HubRecord>,
        advertised: impl Fn(&SessionId) -> Option<SessionMetadata>,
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
        advertised: &impl Fn(&SessionId) -> Option<SessionMetadata>,
        outbox: &mut dyn Outbox,
    ) {
        match record {
            HubStream::Open(open) => {
                let id = SessionId::from_bytes(open.session);
                self.open(stream, &open, advertised(&id), outbox);
            }
            HubStream::Request(request) => self.request(stream, &request, outbox),
            HubStream::Close => self.end(stream, EndReason::ClientEnded),
            HubStream::Credit(_) => {}
        }
    }

    /// The hub monitor broke a rule of each of `streams`: each ends as a
    /// stream violation.
    pub(crate) fn broken(&mut self, streams: Vec<u32>) {
        for stream in streams {
            self.end(stream, EndReason::StreamViolation);
        }
    }

    /// Starts a client for `stream`, from `metadata` when the session is
    /// advertised, or refuses the stream.
    fn open(
        &mut self,
        stream: u32,
        open: &OpenStream,
        metadata: Option<SessionMetadata>,
        outbox: &mut dyn Outbox,
    ) {
        let started = metadata
            .ok_or_else(|| refusal(Cause::NotAdvertised, String::new()))
            .and_then(|metadata| self.start(stream, &metadata, open.generation));
        match started {
            Ok(started) => {
                self.live.insert(stream, started);
            }
            Err(refused) => send(outbox, stream, RelayStream::Refused(refused)),
        }
    }

    /// Loads the session's release and starts its client's owner thread.
    fn start(
        &self,
        stream: u32,
        metadata: &SessionMetadata,
        generation: u64,
    ) -> Result<Stream, StreamRefused> {
        let embedding = self.embedding;
        let version = &metadata.climon2_version;
        let loaded = (embedding.load)(version).map_err(|refusal| {
            let installed = embedding.executables.as_ref().map(ExecutableHome::path);
            let present = installed.is_some_and(|home| home.join(version.as_str()).is_dir());
            let cause = [Cause::VersionMissing, Cause::LibraryFailed][usize::from(present)];
            refusal_of(cause, refusal.message())
        })?;
        let environment = Environment {
            home: &embedding.home,
            runtime: &embedding.runtime,
            escape: embedding.escape,
            take_control: embedding.take_control,
            limits: embedding.limits,
            filter: &embedding.filter,
        };
        let failed = |error: std::io::Error| refusal_of(Cause::ClientFailed, &error.to_string());
        let startup = Startup::new(&environment, metadata, generation).map_err(failed)?;
        let tell = self.tell.clone();
        let stack = embedding.stack.max(loaded.requirements.owner_stack_bytes);
        let id = metadata.session_id.clone();
        let told = move |signal| {
            let _ = tell.send((stream, signal));
        };
        let owner = owner::spawn(
            loaded.functions,
            stack,
            startup,
            id.clone(),
            Role::Relayed,
            records::read,
            told,
        )
        .map_err(failed)?;
        tracing::info!(session = %id, stream, "session stream opened");
        Ok(Stream {
            id,
            generation,
            capabilities: loaded.capabilities,
            owner: Some(owner),
            client: None,
            pending: VecDeque::new(),
            reason: None,
            terminal: None,
            stopped: None,
            controls: false,
            answered: false,
            ended: false,
        })
    }

    /// Submits a request on `stream` as the hub monitor sent it; a refusal
    /// goes back as Request refused.
    fn request(
        &mut self,
        stream: u32,
        request: &climon2_link::client::Request,
        outbox: &mut dyn Outbox,
    ) {
        let Some(client) = self.live.get(&stream).and_then(|live| live.client) else {
            return;
        };
        let submitted = records::submitted(request);
        // SAFETY: the native request points into `request` and `submitted`,
        // which outlive the call.
        if let Err(refused) = unsafe { client.submit_native(submitted.request()) } {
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
    }

    /// `stream` ends for `reason`: its client is asked to stop, now or as
    /// soon as it is published.
    fn end(&mut self, stream: u32, reason: EndReason) {
        if let Some(live) = self.live.get_mut(&stream) {
            live.reason.get_or_insert(reason);
            live.shut_down();
        }
    }

    /// The link has ended: every stream's client is asked to stop at once.
    pub(crate) fn close(&mut self) {
        for live in self.live.values_mut() {
            live.reason.get_or_insert(EndReason::ClientEnded);
            live.shut_down();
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

    /// Whether every stream's owner thread has been joined.
    pub(crate) fn idle(&self) -> bool {
        self.live.is_empty()
    }

    /// Between two steps of the link: what the owner threads said, then
    /// each client's events within its credit, and each stream that is
    /// over ended. Whether that gave the link something to send.
    pub(crate) fn serve(&mut self, outbox: &mut dyn Outbox) -> bool {
        let mut sent = false;
        while let Ok((stream, signal)) = self.told.try_recv() {
            sent |= self.signalled(stream, signal, outbox);
        }
        for (stream, live) in &mut self.live {
            sent |= live.serve(*stream, outbox);
        }
        self.live.retain(|_, live| live.owner.is_some());
        sent
    }

    /// What `stream`'s owner thread said.
    fn signalled(&mut self, stream: u32, signal: Signal<Event>, outbox: &mut dyn Outbox) -> bool {
        let Some(live) = self.live.get_mut(&stream) else {
            return false;
        };
        match signal {
            Signal::Published(client, _) => live.published(stream, client, outbox),
            Signal::Stopped(Err((why, _)), _) if live.client.is_none() => {
                live.answered = true;
                let refused = refusal_of(Cause::ClientFailed, &why);
                send(outbox, stream, RelayStream::Refused(refused));
                true
            }
            Signal::Stopped(_, cleanup) => {
                live.stopped = Some(cleanup);
                false
            }
            Signal::Done(_) => {
                live.joined();
                false
            }
        }
    }
}

impl Stream {
    /// The client's handles exist: Stream opened goes out with the
    /// library's capabilities, and a stream already ended stops it.
    fn published(&mut self, stream: u32, client: Local<Event>, outbox: &mut dyn Outbox) -> bool {
        self.client = Some(client);
        self.answered = true;
        let opened = StreamOpened {
            capabilities: self.capabilities.to_vec(),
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

    /// The owner thread has finished: it is joined, and a stream whose
    /// client never started is over.
    fn joined(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.join();
        }
    }

    /// Drains the client while nothing waits for credit, sends what
    /// credit allows, and ends the stream once its client is over.
    fn serve(&mut self, stream: u32, outbox: &mut dyn Outbox) -> bool {
        let Some(client) = self.client.filter(|_| !self.ended) else {
            return false;
        };
        if self.pending.is_empty() && self.terminal.is_none() {
            self.drain(client);
        }
        let sent = self.flush(stream, outbox);
        sent | self.finish(stream, client, outbox)
    }

    /// Takes one delivery, or the client's end.
    fn drain(&mut self, client: Local<Event>) {
        match client.drain(&self.id) {
            Drain::Events(events) => {
                events.iter().for_each(|event| self.heard(event));
                self.pending.extend(events);
            }
            Drain::Stop(stop) => self.stop(stop, client),
        }
    }

    /// Control granted or revoked changes whether the client controls its
    /// session.
    fn heard(&mut self, event: &Event) {
        match event.data {
            Data::Granted(_) => self.controls = true,
            Data::Revoked(_) => self.controls = false,
            _ => {}
        }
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
            Stop::Empty if self.stopped.is_some() => {
                let why = "the client ended without terminal evidence".to_owned();
                self.terminal = Some(Err(why));
            }
            Stop::Empty => {}
        }
    }

    /// Sends the events waiting, in order, while the stream's credit
    /// covers each; one longer than the hub monitor accepts is dropped.
    /// A stream ended for another reason than its client drops them all.
    fn flush(&mut self, stream: u32, outbox: &mut dyn Outbox) -> bool {
        if self.reason.is_some() {
            self.pending.clear();
        }
        let mut sent = false;
        while let Some(event) = self.pending.front() {
            let record = RelayRecord::Stream {
                stream,
                record: RelayStream::Event(event.clone()),
            };
            let Some(taken) = self.taken(outbox.send(&record), stream) else {
                return sent;
            };
            sent |= taken;
            self.pending.pop_front();
        }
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

    /// Ends the stream once its client is over, run has returned and its
    /// events are out: its handles are released, its owner may destroy
    /// it, and Stream ended carries its run report.
    fn finish(&mut self, stream: u32, client: Local<Event>, outbox: &mut dyn Outbox) -> bool {
        let (Some(terminal), Some(cleanup)) = (&self.terminal, self.stopped) else {
            return false;
        };
        if !self.pending.is_empty() {
            return false;
        }
        let ended = ended(
            self.reason.unwrap_or(EndReason::ClientEnded),
            cleanup,
            self.generation,
            terminal,
        );
        self.ended = true;
        self.client = None;
        if let Err(error) = client.release(&self.id) {
            tracing::warn!(session = %self.id, %error, "client handles not released");
        }
        if let Some(owner) = &self.owner {
            owner.release();
        }
        tracing::info!(session = %self.id, stream, "session stream ended");
        send(outbox, stream, RelayStream::Ended(ended));
        true
    }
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
        Ok((terminal, retry)) => (terminal.clone(), *retry),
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
pub(crate) mod tests;
