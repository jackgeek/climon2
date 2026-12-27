use climon2_core::{
    protocol::{
        self, HELLO, HelloRequest, PROTOCOL_VERSION, hello_time_remaining, read_frame, write_frame,
    },
    wire::{self, ControlRecord, Counter, FatalCode, FrameLimit, Request},
};
use climon2_platform::runtime::SocketStream;
use climon2_platform::waiting::{Interest, Watch};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::Shutdown,
    time::{Duration, Instant},
};

/// What the records queued for a connection may hold: all but its screen
/// output, which the session keeps within a limit of its own.
const WRITE_WINDOW: usize = 16 * 1024 * 1024;
/// How long a reader with queued output may take none of it before it is
/// lost, on the turn clock; and how long a closing connection may wait, once
/// all its output is written, for its client to end its side.
pub(crate) const NO_PROGRESS: Duration = Duration::from_secs(5);

/// Diagnostic text of every Fatal error; its code says what failed.
const FATAL_MESSAGE: &str = "connection-fatal revision-1 failure";

/// The release-constant revision-1 request and server frame limit, counting
/// type and body: the operational limits' `payload.wire_frame_bytes` default.
pub(crate) fn frame_limit() -> FrameLimit {
    FrameLimit::new(1_048_576).expect("a nonzero limit")
}

struct PendingFrame {
    bytes: Box<[u8]>,
    written: usize,
    kind: Kind,
}

/// What a queued frame counts as against the output queue's bounds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    /// The session's screen output, whose sender bounds it: late output is
    /// skipped (ADR 0027).
    Output,
    /// Any other record: none is ever skipped, so they have a bound of
    /// their own.
    Record,
}

impl PendingFrame {
    fn new(bytes: Vec<u8>, kind: Kind) -> Self {
        Self {
            bytes: bytes.into_boxed_slice(),
            written: 0,
            kind,
        }
    }

    fn unsent(&self) -> usize {
        self.bytes.len() - self.written
    }

    /// What a queued frame holds against the output queue's bound until it
    /// is written whole or discarded: its allocation and its place in the
    /// queue, not only its bytes.
    fn charge(&self) -> usize {
        self.bytes.len() + std::mem::size_of::<Self>()
    }

    /// What it holds against the records' bound: nothing if it is output.
    fn record_charge(&self) -> usize {
        match self.kind {
            Kind::Output => 0,
            Kind::Record => self.charge(),
        }
    }
}

/// What a connection speaks: the frozen hello, then daemon wire revision 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Protocol {
    AwaitingHello,
    /// Daemon wire revision 1, with the last request ID received, if any.
    Revision1(Option<Counter>),
}

impl Protocol {
    /// A well-formed request consumes its ID even when it is then rejected;
    /// an ID that does not increase is connection-fatal.
    fn receive_request(&mut self, id: Counter) -> Result<(), FatalCode> {
        if let Self::Revision1(Some(last)) = *self
            && id <= last
        {
            return Err(FatalCode::InvalidRequestId);
        }
        *self = Self::Revision1(Some(id));
        Ok(())
    }
}

/// A received frame: the hello, or a revision-1 request.
pub(crate) enum Received {
    Hello,
    Request(Request),
}

/// Why a connection stopped receiving.
#[derive(Debug)]
pub(crate) enum Failure {
    /// A revision-1 validation failure, reported with a best-effort Fatal error.
    Fatal(FatalCode),
    /// Traffic that never completed a valid hello in time, or a revision-1
    /// stream that ended between frames or whose transport failed: nothing
    /// to report.
    Closed,
}

pub(crate) struct Connection {
    stream: SocketStream,
    protocol: Protocol,
    accepted: Instant,
    incoming: Vec<u8>,
    outgoing: VecDeque<PendingFrame>,
    queued_bytes: usize,
    /// What the records among them hold.
    queued_records: usize,
    /// The turn clock's reading when the reader last took queued output or
    /// had none queued.
    last_progress: Duration,
    /// Output was written since the last [`Connection::stalled`].
    progressed: bool,
    close_when_empty: bool,
    /// The session is over ([`Connection::may_close`]).
    over: bool,
}

impl Connection {
    /// A connection accepted at `now` on the turn clock.
    pub fn new(stream: SocketStream, now: Duration) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        Ok(Self {
            stream,
            protocol: Protocol::AwaitingHello,
            accepted: crate::timers::now(),
            incoming: Vec::new(),
            outgoing: VecDeque::new(),
            queued_bytes: Default::default(),
            queued_records: Default::default(),
            last_progress: now,
            progressed: false,
            close_when_empty: false,
            over: false,
        })
    }

    pub fn available(&self) -> bool {
        self.outgoing.is_empty()
    }

    /// What the queued frames hold, output and records: each one's
    /// allocation and its place in the queue.
    pub fn queued_bytes(&self) -> usize {
        self.queued_bytes
    }

    /// The bytes of the queued frames not written yet: they shrink with
    /// each write, also within a frame.
    pub fn unsent(&self) -> usize {
        self.outgoing.iter().map(PendingFrame::unsent).sum()
    }

    /// Whether the reader took none of its queued output for five seconds
    /// by the turn clock `now`. Asked once a turn: output written since the
    /// last turn, or an empty queue, starts the five seconds again at `now`,
    /// so a test's controllable clock decides when a stalled reader is lost.
    /// A closing connection with an empty queue only waits for its client to
    /// end its side ([`Connection::should_close`]): its five seconds go on
    /// from what was last written, whatever the client sends (#2229).
    pub fn stalled(&mut self, now: Duration) -> bool {
        let waits_for_nothing = self.available() && !self.close_when_empty;
        if std::mem::take(&mut self.progressed) || waits_for_nothing {
            self.last_progress = now;
            return false;
        }
        now.saturating_sub(self.last_progress) >= NO_PROGRESS
    }

    /// Whether a closing connection can be closed now: everything queued was
    /// written, and the close loses nothing of it
    /// ([`SocketStream::may_close`]). Until then it serves no request, and
    /// what its client still sends is discarded (#2229).
    pub fn should_close(&mut self) -> bool {
        self.close_when_empty && self.available() && self.stream.may_close()
    }

    pub fn close_after_flush(&mut self) {
        self.close_when_empty = true;
    }

    /// Whether the connection can be closed with nothing it wrote lost
    /// ([`SocketStream::may_close`]), once everything queued was written and
    /// the session is over. It serves no request from the first call on.
    pub fn may_close(&mut self) -> bool {
        self.over = true;
        self.stream.may_close()
    }

    /// Queues the hello reply.
    pub fn queue_frame(&mut self, frame: protocol::Frame) -> io::Result<()> {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &frame)?;
        self.queue_bytes(bytes)
    }

    /// Queues a revision-1 record that the server frame limit admits.
    pub fn queue_wire(&mut self, frame: &wire::Frame) -> io::Result<()> {
        self.queue_bytes(encoded(frame)?)
    }

    /// Queues a Display of the session's output, which the session keeps
    /// within the live queue limit: it takes no room from the records.
    pub fn queue_output(&mut self, frame: &wire::Frame) -> io::Result<()> {
        let frame = PendingFrame::new(encoded(frame)?, Kind::Output);
        self.enqueue(frame);
        Ok(())
    }

    /// Queues a record, unless the records queued would pass their bound.
    fn queue_bytes(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        let frame = PendingFrame::new(bytes, Kind::Record);
        let records = self.queued_records.saturating_add(frame.charge());
        if WRITE_WINDOW.checked_sub(records).is_none() {
            return Err(super::io_error("connection output queue is full"));
        }
        self.enqueue(frame);
        Ok(())
    }

    fn enqueue(&mut self, frame: PendingFrame) {
        self.queued_bytes += frame.charge();
        self.queued_records += frame.record_charge();
        self.outgoing.push_back(frame);
    }

    /// `frame` was written whole or discarded.
    fn uncharge(&mut self, frame: &PendingFrame) {
        self.queued_bytes -= frame.charge();
        self.queued_records -= frame.record_charge();
    }

    /// Reports why receiving failed, best effort, and closes once flushed.
    pub fn fail(&mut self, failure: Failure) {
        if let Failure::Fatal(code) = failure {
            self.fatal(code);
        }
        self.close_after_flush();
    }

    fn fatal(&mut self, code: FatalCode) {
        let error = wire::FatalError(wire::Error {
            code: code.into(),
            message: FATAL_MESSAGE.into(),
        });
        self.last(|connection| connection.queue_wire(&error.to_frame()));
    }

    /// Queues a connection's last frame. It replaces output not yet started,
    /// but never splices a partially written frame.
    fn last(&mut self, queue: impl FnOnce(&mut Self) -> io::Result<()>) {
        if self.outgoing.front().is_none_or(|frame| frame.written == 0) {
            for unsent in std::mem::take(&mut self.outgoing) {
                self.uncharge(&unsent);
            }
        }
        let _ = queue(self);
        let _ = self.flush();
    }

    pub fn flush(&mut self) -> io::Result<()> {
        while let Some(frame) = self.outgoing.front_mut() {
            // A stream write of a non-empty buffer never returns 0; it makes progress or fails.
            let Some(count) =
                super::unless_would_block(self.stream.write(&frame.bytes[frame.written..]))?
            else {
                break;
            };
            frame.written += count;
            self.progressed = true;
            if frame.written == frame.bytes.len() {
                self.written_whole();
            }
        }
        Ok(())
    }

    fn written_whole(&mut self) {
        if let Some(frame) = self.outgoing.pop_front() {
            self.uncharge(&frame);
        }
    }

    /// Every frame already readable, so a burst sent in one write is handled
    /// in one iteration, then the failure that ended receiving, if any. The
    /// frames read before a failure are still served.
    pub fn receive_available(&mut self) -> (Vec<Received>, Option<Failure>) {
        let mut messages = Vec::new();
        if !self.receiving() {
            return (messages, None);
        }
        let failure = self.receive_into(&mut messages).err();
        (messages, failure)
    }

    fn receive_into(&mut self, messages: &mut Vec<Received>) -> Result<(), Failure> {
        while let Some(message) = self.receive()? {
            messages.extend(message);
        }
        Ok(())
    }

    /// False once the connection failed, is closing, or its session is over.
    pub fn receiving(&self) -> bool {
        !self.close_when_empty && !self.over
    }

    /// Work the session loop looks at every tick: output queued, a hello
    /// still due, or a close it has yet to make.
    pub fn timed(&self) -> bool {
        !self.available() || !self.receiving() || self.protocol == Protocol::AwaitingHello
    }

    /// What the session loop's wait watches the connection for: frames
    /// while it receives, and room while output is queued.
    pub fn watch(&self) -> Option<Watch<'_>> {
        let interest = match (self.receiving(), self.available()) {
            (true, true) => Interest::Read,
            (true, false) => Interest::ReadWrite,
            (false, false) => Interest::Write,
            (false, true) => return None,
        };
        Some(Watch::new(&self.stream, interest))
    }

    /// `None` once nothing is readable; `Some(None)` after part of a frame.
    /// A connection still without its hello two seconds after accept is
    /// closed.
    fn receive(&mut self) -> Result<Option<Option<Received>>, Failure> {
        if self.hello_overdue() {
            return Err(Failure::Closed);
        }
        self.read_message()
    }

    fn hello_overdue(&self) -> bool {
        if self.protocol != Protocol::AwaitingHello {
            return false;
        }
        let now = crate::timers::now();
        let overdue = hello_time_remaining(now.saturating_duration_since(self.accepted)).is_none();
        if !overdue {
            crate::timers::kept("hello", now);
        }
        overdue
    }

    fn read_message(&mut self) -> Result<Option<Option<Received>>, Failure> {
        let mut bytes = self.read_buffer()?;
        let read = super::unless_would_block(self.stream.read(&mut bytes));
        let Some(count) = read.map_err(|_| self.ended())? else {
            return Ok(None);
        };
        self.received(&bytes[..count]).map(Some)
    }

    /// Never reads past the current frame, so each read holds at most one
    /// frame, and the hello is read under the frozen layout.
    fn read_buffer(&self) -> Result<Vec<u8>, Failure> {
        Ok(vec![
            u8::default();
            (self.target()? - self.incoming.len()).min(8192)
        ])
    }

    fn received(&mut self, bytes: &[u8]) -> Result<Option<Received>, Failure> {
        if bytes.is_empty() {
            return Err(self.ended());
        }
        self.incoming.extend_from_slice(bytes);
        self.complete()
    }

    /// The stream ended or failed: a revision-1 stream that ended inside a
    /// frame is truncated; otherwise the connection just closed.
    fn ended(&self) -> Failure {
        if self.protocol != Protocol::AwaitingHello && !self.incoming.is_empty() {
            return Failure::Fatal(FatalCode::TruncatedFrame);
        }
        Failure::Closed
    }

    /// Bytes needed for the frame being decoded: the prefix; then the whole
    /// revision-1 frame, or first the type of the hello.
    fn target(&self) -> Result<usize, Failure> {
        if self.incoming.len() < 4 {
            return Ok(4);
        }
        match self.protocol {
            Protocol::AwaitingHello => self.hello_target().ok_or(Failure::Closed),
            Protocol::Revision1(_) => self.wire_target(),
        }
    }

    /// The hello's type once its length is valid, then the whole hello; a
    /// frame of another type is no hello.
    fn hello_target(&self) -> Option<usize> {
        let length = protocol::frame_length(self.prefix()).ok()?;
        match self.incoming.get(4) {
            None => Some(5),
            Some(&HELLO) => Some(4 + length),
            Some(_) => None,
        }
    }

    /// A revision-1 frame's whole length, which the codec decides from its prefix.
    fn wire_target(&self) -> Result<usize, Failure> {
        let length = frame_limit()
            .frame_length(self.prefix())
            .map_err(Failure::Fatal)?;
        Ok(4 + length)
    }

    fn prefix(&self) -> [u8; 4] {
        self.incoming[..4].try_into().expect("frame prefix")
    }

    fn complete(&mut self) -> Result<Option<Received>, Failure> {
        if !self.frame_complete()? {
            return Ok(None);
        }
        let bytes = std::mem::take(&mut self.incoming);
        self.decode(&bytes).map(Some)
    }

    fn frame_complete(&self) -> Result<bool, Failure> {
        Ok(self.incoming.len() >= 5 && self.incoming.len() == self.target()?)
    }

    fn decode(&mut self, bytes: &[u8]) -> Result<Received, Failure> {
        match self.protocol {
            Protocol::AwaitingHello => self.hello(bytes).ok_or(Failure::Closed),
            Protocol::Revision1(_) => self.request(bytes).map_err(Failure::Fatal),
        }
    }

    /// A valid hello of protocol 1; every later frame is revision 1.
    fn hello(&mut self, bytes: &[u8]) -> Option<Received> {
        let frame = read_frame(&mut &bytes[..]).ok()?;
        HelloRequest::from_frame(&frame)
            .ok()
            .filter(|hello| hello.protocol == PROTOCOL_VERSION)?;
        self.protocol = Protocol::Revision1(None);
        Some(Received::Hello)
    }

    /// Each request keeps the connection's request ID sequence.
    fn request(&mut self, bytes: &[u8]) -> Result<Received, FatalCode> {
        let request = decoded_request(bytes)?;
        self.protocol.receive_request(request.request_id())?;
        Ok(Received::Request(request))
    }
}

/// `frame` as written, if the server frame limit admits it.
fn encoded(frame: &wire::Frame) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    wire::write_frame(&mut bytes, frame, frame_limit())
        .map_err(|_| super::io_error("revision-1 frame exceeds the server frame limit"))?;
    Ok(bytes)
}

/// A whole frame the codec already admitted by its prefix.
fn decoded_request(bytes: &[u8]) -> Result<Request, FatalCode> {
    let frame = wire::read_frame(&mut &bytes[..], frame_limit())
        .ok()
        .flatten()
        .ok_or(FatalCode::InternalError)?;
    Request::from_frame(&frame)
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    const SIXTEEN_MIB: usize = 16 * 1024 * 1024;
    /// A queued frame's place in the queue: its bytes' pointer and length,
    /// its written count and its kind, 8 bytes each on 64-bit targets.
    const SLOT: usize = 32;

    /// A connection and the stream at its other end, over a socket bound
    /// in a directory of the test's own.
    fn connection() -> (Connection, SocketStream) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("s");
        let listener = climon2_platform::runtime::bind(&path).unwrap();
        let peer = SocketStream::connect(&path).unwrap();
        let (ours, _) = listener.accept().unwrap();
        (Connection::new(ours, Duration::ZERO).unwrap(), peer)
    }

    /// LIM-01 (queue bound, at the limit and one past): the output queue
    /// holds 16 MiB of what its frames hold, each frame's allocation and
    /// its 32-byte place in the queue. A frame that would take it one byte
    /// past is refused and queues nothing, so even empty frames are
    /// bounded: 524,288 fill it.
    #[test]
    fn the_output_queue_holds_sixteen_mebibytes_of_frames_and_their_overhead() {
        let (mut full, _peer) = connection();
        full.queue_bytes(vec![0; SIXTEEN_MIB - 2 * SLOT - 1])
            .unwrap();
        full.queue_bytes(vec![0; 1]).unwrap();
        assert_eq!(full.queued_bytes(), SIXTEEN_MIB);
        assert!(full.queue_bytes(Vec::new()).is_err());
        assert_eq!(full.queued_bytes(), SIXTEEN_MIB);
        let (mut empty, _peer) = connection();
        assert!(empty.queue_bytes(vec![0; SIXTEEN_MIB - SLOT + 1]).is_err());
        assert_eq!(empty.queued_bytes(), 0);
        assert!(empty.available());
        let (mut records, _peer) = connection();
        for _ in 0..524_288 {
            records.queue_bytes(Vec::new()).unwrap();
        }
        assert_eq!(records.queued_bytes(), SIXTEEN_MIB);
        assert!(records.queue_bytes(Vec::new()).is_err());
    }

    /// #2136: what is unsent shrinks with each write, also one that takes
    /// part of a frame. Nothing is written here, so no platform's socket
    /// buffer decides how much a write takes.
    #[test]
    fn what_is_unsent_shrinks_within_a_frame() {
        let (mut connection, _peer) = connection();
        assert_eq!(connection.unsent(), 0);
        connection.queue_bytes(vec![1; 10]).unwrap();
        connection.queue_bytes(vec![1; 5]).unwrap();
        assert_eq!(connection.unsent(), 15);
        connection.outgoing[0].written = 4;
        assert_eq!(connection.unsent(), 11);
    }

    /// LIM-01 (no-progress bound, on the turn clock): a reader with queued
    /// output it takes none of is stalled five seconds after it last took
    /// some, or since it was accepted, not a millisecond sooner; taking
    /// more starts the five seconds again; a reader with nothing queued is
    /// never stalled. Frames are queued without being written, so no
    /// platform's socket buffer decides when output waits.
    #[test]
    fn a_reader_taking_none_of_its_queued_output_for_five_seconds_is_stalled() {
        let ms = Duration::from_millis;
        let (mut idle, _peer) = connection();
        assert!(!idle.stalled(ms(3_600_000)));
        let (mut connection, _peer) = connection();
        connection.queue_bytes(vec![1; 10]).unwrap();
        assert!(!connection.stalled(ms(4_999)));
        assert!(connection.stalled(ms(5_000)));
        connection.flush().unwrap();
        connection.queue_bytes(vec![2; 10]).unwrap();
        assert!(!connection.stalled(ms(7_000)));
        assert!(!connection.stalled(ms(11_999)));
        assert!(connection.stalled(ms(12_000)));
    }

    /// #2114, ADR 0027: screen output takes no room from the records, so a
    /// reader behind on 16 MiB of it still gets every record, and a full
    /// 16 MiB of records still ends it. What both hold is released as they
    /// are written or replaced.
    #[test]
    fn output_queued_leaves_the_records_their_own_bound() {
        let (mut connection, mut peer) = connection();
        let output = wire::Frame::new(0x42, vec![7; 10]);
        connection.queue_output(&output).unwrap();
        let held = connection.queued_bytes();
        assert_eq!(held, 4 + 11 + SLOT);
        connection.queue_bytes(vec![0; SIXTEEN_MIB - SLOT]).unwrap();
        assert_eq!(connection.queued_bytes(), held + SIXTEEN_MIB);
        assert!(connection.queue_bytes(Vec::new()).is_err());
        connection.queue_output(&output).unwrap();
        assert_eq!(connection.queued_bytes(), 2 * held + SIXTEEN_MIB);
        connection.fail(Failure::Fatal(FatalCode::InvalidFrameLength));
        assert_eq!(
            (connection.queued_bytes(), connection.queued_records),
            (0, 0)
        );
        let fatal = wire::read_frame(&mut peer, frame_limit()).unwrap().unwrap();
        assert_eq!(fatal.code(), 0x4d);
        connection.queue_bytes(vec![0; SIXTEEN_MIB - SLOT]).unwrap();
    }

    /// A frame written whole releases its charge, and a Fatal error that
    /// replaces a backlog not yet started releases the backlog's.
    #[test]
    fn written_and_replaced_frames_release_their_charge() {
        let (mut connection, mut peer) = connection();
        connection.queue_bytes(vec![7; 10]).unwrap();
        assert_eq!(connection.queued_bytes(), 10 + SLOT);
        connection.flush().unwrap();
        assert_eq!(connection.queued_bytes(), 0);
        let mut received = [0; 10];
        peer.read_exact(&mut received).unwrap();
        assert_eq!(received, [7; 10]);
        connection.queue_bytes(vec![1; 100]).unwrap();
        connection.queue_bytes(vec![2; 100]).unwrap();
        connection.fail(Failure::Fatal(FatalCode::InvalidFrameLength));
        assert_eq!(connection.queued_bytes(), 0);
        let fatal = wire::read_frame(&mut peer, frame_limit()).unwrap().unwrap();
        assert_eq!(fatal.code(), 0x4d);
    }

    /// LIM-01 (frame bound, at the limit and one past): a revision-1 frame
    /// of 1,048,576 bytes, its type byte and body, is queued whole after
    /// its four-byte prefix; one byte more is never sent.
    #[test]
    fn a_server_frame_over_the_limit_is_never_queued() {
        let (mut connection, _peer) = connection();
        let largest = wire::Frame::new(0x41, vec![b' '; 1_048_575]);
        connection.queue_wire(&largest).unwrap();
        assert_eq!(connection.queued_bytes(), 4 + 1_048_576 + SLOT);
        let oversized = wire::Frame::new(0x41, vec![b' '; 1_048_576]);
        assert!(connection.queue_wire(&oversized).is_err());
        assert_eq!(connection.queued_bytes(), 4 + 1_048_576 + SLOT);
    }

    /// #2224: once its session is over, a connection serves no request, and
    /// is closed only when that loses nothing it wrote: a peer whose
    /// requests nobody will read, sent before that and after it, still
    /// reads all it was sent.
    #[test]
    fn a_connection_whose_session_is_over_closes_with_nothing_lost() {
        use std::io::Write;
        let (mut connection, mut peer) = connection();
        connection.queue_bytes(vec![7; 100]).unwrap();
        connection.flush().unwrap();
        peer.write_all(&[1; 10]).unwrap();
        let closable = connection.may_close();
        assert!(!connection.receiving());
        let waiting = (!closable).then_some(connection);
        // Refused where the connection is closed by now.
        let _ = peer.write(&[2; 10]);
        let mut received = [0; 100];
        peer.read_exact(&mut received).unwrap();
        assert_eq!(received, [7; 100]);
        drop(peer);
        if let Some(mut connection) = waiting {
            climon2_test_term::give_up::wait_for("the peer's end", || {
                connection.may_close().then_some(())
            });
        }
    }

    /// #2229: a connection that failed closes once that loses nothing it
    /// wrote: a client with requests in flight, before the failure and after
    /// it, still reads the Fatal error.
    #[test]
    fn a_failed_connection_closes_with_its_fatal_error_kept() {
        use std::io::Write;
        let (mut connection, mut peer) = connection();
        assert!(!connection.should_close(), "not closing");
        peer.write_all(&[1; 10]).unwrap();
        connection.fail(Failure::Fatal(FatalCode::InvalidRequestId));
        let waiting = (!connection.should_close()).then_some(connection);
        // Refused where the connection is closed by now.
        let _ = peer.write(&[2; 10]);
        let fatal = wire::read_frame(&mut peer, frame_limit()).unwrap().unwrap();
        assert_eq!(fatal.code(), 0x4d);
        drop(peer);
        if let Some(mut connection) = waiting {
            climon2_test_term::give_up::wait_for("the peer's end", || {
                connection.should_close().then_some(())
            });
        }
    }

    /// #2229: a closing connection has written everything before it closes,
    /// though its client is gone or sends nothing more.
    #[test]
    fn a_closing_connection_writes_what_is_queued_before_it_closes() {
        let (mut connection, peer) = connection();
        connection.queue_bytes(vec![1; 10]).unwrap();
        connection.close_after_flush();
        assert!(!connection.should_close(), "output is queued");
        connection.flush().unwrap();
        drop(peer);
        climon2_test_term::give_up::wait_for("the close", || {
            connection.should_close().then_some(())
        });
    }

    /// #2229 (bound, on the turn clock): a client that never ends its side,
    /// and keeps sending, holds a closing connection for five seconds after
    /// it was last written to, not a millisecond longer.
    #[test]
    fn a_closing_connection_is_held_for_five_seconds_at_most() {
        use std::io::Write;
        let ms = Duration::from_millis;
        let (mut connection, mut peer) = connection();
        assert!(!connection.stalled(ms(60_000)));
        connection.fail(Failure::Fatal(FatalCode::InvalidRequestId));
        assert!(!connection.stalled(ms(70_000)));
        for now in [70_001, 74_999] {
            peer.write_all(&[1; 10]).unwrap();
            assert!(!connection.stalled(ms(now)), "{now}");
        }
        peer.write_all(&[1; 10]).unwrap();
        assert!(connection.stalled(ms(75_000)));
    }

    /// Whether the session loop's wait would end at once for `connection`,
    /// and whether it saw input; `None` when it is not watched.
    fn woken(connection: &Connection) -> Option<(bool, bool)> {
        use climon2_platform::waiting;
        let mut watches = [connection.watch()?];
        let ready = waiting::wait(&mut watches, Duration::ZERO).unwrap() == 1;
        Some((ready, watches[0].readable()))
    }

    /// #1461: the session loop looks every tick at a connection still
    /// without its hello, with output queued, or closing; otherwise it
    /// sleeps until its frames arrive. A connection that receives is watched for
    /// frames, and also for room while output is queued; one closing is
    /// watched only for room, and not at all once its output is written.
    #[test]
    fn the_loop_watches_a_connection_for_frames_and_room_and_times_its_hello_and_output() {
        use std::io::Write;
        let (mut connection, mut peer) = connection();
        assert!(connection.timed());
        assert_eq!(woken(&connection), Some((false, false)));
        connection.protocol = Protocol::Revision1(None);
        assert!(!connection.timed());
        connection.queue_bytes(vec![1]).unwrap();
        assert!(connection.timed());
        assert_eq!(woken(&connection), Some((true, false)));
        peer.write_all(b"x").unwrap();
        assert_eq!(woken(&connection), Some((true, true)));
        connection.close_after_flush();
        assert_eq!(woken(&connection), Some((true, false)));
        connection.flush().unwrap();
        assert!(connection.timed());
        assert_eq!(woken(&connection), None);
    }
}
