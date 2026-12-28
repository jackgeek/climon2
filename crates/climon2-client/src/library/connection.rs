//! An instance's daemon connection, run on its owner thread by `run`: its
//! one Open (session metadata, the frozen hello, then daemon wire revision
//! 1), the commands on its role (#94), the records the daemon sends, Leave,
//! shutdown, and a Kill on its own auxiliary connection (#96). One poll
//! loop waits on both sockets and the instance's waker; submitted work arrives
//! through the instance's request queue and records leave through its event
//! queue, so `submit`, `drain` and `release_delivery` never touch the
//! connection.

use super::{
    clock,
    failure::{CANCELLED, Failed, Fault, require},
    families::Role,
    handshake::{self, Expected, Peer},
    instance::{Descriptor, Next, Shared, Taken},
    kill::{Errand, Settled},
    link::{self, Link, TIMEOUT},
    records::{Answer, Event, Response, Restoring},
    request::{Act, Command, Open, Operation, Submitted},
    stream::{Departure, Effect, Stream},
};
use climon2_core::{
    protocol::HELLO_TIMEOUT,
    wire::{self, Families, Frame},
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const INVALID_STATE: Fault = Fault::library(
    "invalid_state",
    "the instance's connection is not in a state that allows this request",
);
const STALE_GENERATION: Fault = Fault::library(
    "stale_generation",
    "the request names another connection generation",
);
const OVERSIZED: Fault = Fault::library(
    "resource_limit",
    "a record from the session daemon exceeds metadata_record_bytes or drain_payload_bytes",
);
const RESTORATION_STALLED: Fault = Fault::library(
    "timeout",
    "no Display of the restoration was queued within restoration_stall_ms",
);
const RESTORATION_LATE: Fault = Fault::library(
    "timeout",
    "the restoration did not complete within restoration_total_ms",
);

/// The delivery stall, stating how many records were still undelivered:
/// those that waited for event room (#99).
fn stalled(undelivered: usize) -> Fault {
    Fault::composed(
        "delivery_stalled",
        format!(
            "no record waiting for event room was queued within delivery_stall_ms; \
             undelivered records: {undelivered}"
        ),
    )
}

/// Whether `deadline` has passed.
fn expired(deadline: Instant) -> bool {
    link::remaining(deadline).is_none()
}

/// A restoration under way, from its beginning until its complete (#99):
/// it fails at `stall` unless a Display of it is queued first, which
/// restarts that deadline, and at `total` regardless.
#[derive(Clone, Copy)]
struct Window {
    stall: Instant,
    total: Instant,
}

impl Window {
    fn deadline(self) -> Instant {
        self.stall.min(self.total)
    }

    /// Why the restoration failed once its deadline passed.
    fn fault(self) -> Fault {
        if expired(self.total) {
            RESTORATION_LATE
        } else {
            RESTORATION_STALLED
        }
    }
}
const UNSELECTED: Fault = Fault::library(
    "unsupported_capability",
    "the family this request needs is not selected on this connection",
);

/// Runs the connection until its stream ends and no Kill is under way,
/// and returns the Leave evidence. Whatever ends it, the requests it took
/// and the sockets it held are no longer counted once it returns or
/// unwinds.
pub(super) fn run(shared: &Shared) -> Departure {
    let mut driver = Driver::new(shared);
    while !driver.ended {
        driver.turn();
    }
    driver.await_kill();
    driver.departure
}

/// The open role's socket, counted while it lives, and its frame ceilings.
struct Connection<'a> {
    link: Link,
    peer: Peer,
    _counted: Descriptor<'a>,
}

/// The instance's connection as its owner thread drives it: the protocol
/// state, the open role, deadlines and what waits for room.
struct Driver<'a> {
    shared: &'a Shared,
    /// The requests taken from the queue and not answered yet.
    taken: Taken<'a>,
    stream: Stream,
    connection: Option<Connection<'a>>,
    /// The Open's start deadline, until its Initial metadata arrives.
    start: Option<Instant>,
    /// Records waiting, in order, for room in the event allowance: one
    /// daemon record's, split to `chunk_bytes`, and the oldest cut to what
    /// the allowance can hold (#1267). Nothing is read meanwhile.
    parked: VecDeque<Event>,
    /// While records wait: when the connection fails unless one of them
    /// is queued first.
    stall: Option<Instant>,
    /// The restoration under way, once its beginning is queued.
    restoration: Option<Window>,
    /// The Kill under way on its auxiliary connection: at most one.
    errand: Option<Errand<'a>>,
    shutdown: bool,
    departure: Departure,
    ended: bool,
}

impl<'a> Driver<'a> {
    fn new(shared: &'a Shared) -> Self {
        Self {
            shared,
            taken: Taken::new(shared),
            stream: Stream::new(shared.limits().into()),
            connection: None,
            start: None,
            parked: VecDeque::new(),
            stall: None,
            restoration: None,
            errand: None,
            shutdown: false,
            departure: Departure::NOT_REQUIRED,
            ended: false,
        }
    }

    fn turn(&mut self) {
        match self.taken.next(self.shutdown, self.ready()) {
            Next::Stop => self.ended = true,
            Next::Shutdown => self.shut_down(),
            Next::Request(request) => self.execute(request),
            Next::Wait => self.wait(),
        }
    }

    /// A Leave or a command executes unless the Open is still under way.
    fn ready(&self) -> bool {
        self.connection.is_none() || self.stream.synchronized()
    }

    /// Ends the stream with a failure.
    fn end(&mut self, failed: Failed) {
        self.shared.fail(failed);
        self.ended = true;
    }

    /// The connection broke: a Leave under way is unconfirmed.
    fn broken(&mut self, fault: Fault) {
        self.lost(self.stream.leaving(), fault);
    }

    fn lost(&mut self, leaving: bool, fault: Fault) {
        if leaving {
            self.departure = Departure::lost(fault.clone());
        }
        self.end(Failed::passive(fault));
    }

    fn shut_down(&mut self) {
        self.shutdown = true;
        self.ended = self.connection.is_none();
        self.depart();
    }

    /// Shutdown's own Leave, once the role is open and no Leave is under way.
    fn depart(&mut self) {
        if self.shutdown && self.stream.synchronized() && !self.stream.leaving() {
            self.send_leave(None);
        }
    }

    fn execute(&mut self, request: Submitted) {
        match request.operation {
            Operation::Open(open) => self.first(request.id, &open),
            Operation::Leave(generation) => self.leave(request.id, generation),
            Operation::Command(Command { generation, act }) => {
                self.command(request.id, generation, act);
            }
            Operation::Kill(required) => self.kill(request.id, required),
        }
    }

    /// Validates the session and hello on a connection of the Kill's own,
    /// within `kill_ms`, and sends it there; at most one is pending.
    fn kill(&mut self, id: u64, required: Families) {
        if self.errand.is_some() {
            return self.reject(id, INVALID_STATE);
        }
        let started = clock::now();
        let deadline = started + Duration::from_millis(self.shared.limits().kill_ms.into());
        let hello = (started + HELLO_TIMEOUT).min(deadline);
        let connected = handshake::connect(&self.expected(), Role::Kill(&required), hello);
        match connected {
            Ok(_) if self.shared.shutting_down() => self.reject(id, CANCELLED),
            Ok(connected) => {
                let counted = self.shared.connected();
                let sent = Errand::send(id, required, connected, deadline, counted);
                self.sent(id, sent.map_err(Failed::permanent));
            }
            Err(failed) => self.sent(id, Err(failed)),
        }
    }

    /// A Kill under way, or one refused before it was sent.
    fn sent(&mut self, id: u64, sent: Result<Errand<'a>, Failed>) {
        match sent {
            Ok(errand) => self.errand = Some(errand),
            Err(Failed { fault, retry }) => self.settle(Settled {
                response: Response::rejected(id, fault),
                retry,
            }),
        }
    }

    /// Once the stream has ended, waits for the outcome of a Kill still
    /// under way, bounded by its `kill_ms`.
    fn await_kill(&mut self) {
        if let Some(errand) = self.errand.take() {
            tracing::info!("client instance ends once its Kill has an outcome");
            self.settle(errand.outcome());
        }
    }

    /// A Kill's outcome. An instance that never opened a role ends after
    /// it: cleanly once termination is confirmed, failed with the Kill's
    /// error otherwise.
    fn settle(&mut self, settled: Settled) {
        let Settled { response, retry } = settled;
        let fault = response.outcome.fault().cloned();
        let concludes =
            matches!(&response.answer, Some(Answer::Ending(ending)) if ending.concludes());
        self.shared.conclude(concludes);
        self.taken.answer(response);
        if self.start.is_none() {
            match fault {
                Some(fault) => self.end(Failed::new(fault, retry)),
                None => self.ended = true,
            }
        }
    }

    /// Why a request naming `generation`, if it names one, cannot go on
    /// this role, if it cannot: another generation, no role, or a Leave
    /// under way.
    fn refusal(&self, generation: Option<u64>) -> Option<Fault> {
        let stale = generation.is_some_and(|generation| generation != self.shared.generation());
        let refused = [
            (stale, STALE_GENERATION),
            (
                self.connection.is_none() || self.stream.leaving(),
                INVALID_STATE,
            ),
        ];
        refused
            .into_iter()
            .find_map(|(refused, fault)| refused.then_some(fault))
    }

    /// A command goes on the role unless refused; Focus needs `focus-v1`,
    /// Set viewing and Acknowledge `status-v1` (#95), Set annotations,
    /// which names no generation, `annotations-v1` (#607).
    fn command(&mut self, id: u64, generation: Option<u64>, act: Act) {
        let unselected = !self.stream.supports(&act);
        let refusal = self
            .refusal(generation)
            .or(unselected.then_some(UNSELECTED));
        match refusal {
            Some(fault) => self.reject(id, fault),
            None => self.send_command(id, act),
        }
    }

    /// Sends a command, answered within `operation_ms`; one that cannot fit
    /// the frame ceilings is never sent.
    fn send_command(&mut self, id: u64, act: Act) {
        let operation_ms = Duration::from_millis(self.shared.limits().operation_ms.into());
        let deadline = clock::now() + operation_ms;
        let connection = self.connection.as_mut().expect("a command needs a role");
        match self.stream.command(id, act, connection.peer.send, deadline) {
            Ok(frame) => connection.link.send(&frame),
            Err(fault) => self.reject(id, fault),
        }
    }

    fn reject(&mut self, id: u64, fault: Fault) {
        self.taken.answer(Response::rejected(id, fault));
    }

    fn leave(&mut self, id: u64, generation: u64) {
        match self.refusal(Some(generation)) {
            Some(fault) => self.reject(id, fault),
            None => self.send_leave(Some(id)),
        }
    }

    /// Sends a Leave, the caller's or shutdown's: nothing calls for a retry
    /// after it, whatever its fate. One that cannot be sent is
    /// [`unsent`](Self::unsent).
    fn send_leave(&mut self, id: Option<u64>) {
        let leave_ms = Duration::from_millis(self.shared.limits().leave_ms.into());
        let deadline = clock::now() + leave_ms;
        let sent = self.connection.as_mut().map(|connection| {
            let frame = self.stream.leave(id, connection.peer.send, deadline);
            frame.map(|frame| connection.link.send(&frame))
        });
        match sent {
            Some(Err(fault)) => self.unsent(id, fault),
            _ => self.shared.conclude(true),
        }
    }

    /// A Leave refused before it was sent: the caller's is rejected and the
    /// role goes on; shutdown's ends the stream with that Leave failed.
    fn unsent(&mut self, id: Option<u64>, fault: Fault) {
        match id {
            Some(id) => self.reject(id, fault),
            None => {
                self.departure = Departure::unsent(fault);
                self.ended = true;
            }
        }
    }

    /// The instance's one Open; another is `invalid_state`.
    fn first(&mut self, id: u64, open: &Open) {
        match self.connection {
            None => self.open(id, open),
            Some(_) => self.reject(id, INVALID_STATE),
        }
    }

    fn open(&mut self, id: u64, open: &Open) {
        #[cfg(feature = "test-hooks")]
        super::hooks::hold_open();
        let started = clock::now();
        let start_ms = Duration::from_millis(self.shared.limits().start_ms.into());
        self.start = Some(started + start_ms);
        let deadline = (started + HELLO_TIMEOUT).min(started + start_ms);
        let role = Role::Open(open.mode, &open.requested);
        match handshake::connect(&self.expected(), role, deadline) {
            Ok(_) if self.shared.shutting_down() => self.reject(id, CANCELLED),
            Ok((link, peer)) => self.request(id, open, link, peer),
            Err(failed) => self.refuse(id, failed),
        }
    }

    fn expected(&self) -> Expected<'_> {
        let limits = self.shared.limits();
        Expected {
            session: self.shared.session(),
            metadata: self.shared.metadata_path(),
            bytes: limits.client_bytes,
            wire_frame_bytes: limits.wire_frame_bytes,
        }
    }

    /// The Open never reached the daemon: rejected, and the stream ends.
    fn refuse(&mut self, id: u64, failed: Failed) {
        self.reject(id, failed.fault.clone());
        self.end(failed);
    }

    fn request(&mut self, id: u64, open: &Open, mut link: Link, peer: Peer) {
        let offered = super::families::offered(&peer.advertisement, &open.requested);
        match self.stream.open(id, (open.mode, offered), peer.send) {
            Ok(frame) => {
                link.send(&frame);
                self.connection = Some(Connection {
                    link,
                    peer,
                    _counted: self.shared.connected(),
                });
            }
            Err(fault) => self.refuse(id, Failed::permanent(fault)),
        }
    }

    /// Waits for the waker, the open role's socket and a Kill's.
    fn wait(&mut self) {
        self.unpark();
        let reading = self.parked.is_empty();
        let link = self
            .connection
            .as_ref()
            .map(|connection| &connection.link)
            .filter(|link| reading || link.writing());
        let links: Vec<&Link> = link
            .into_iter()
            .chain(self.errand.as_ref().map(Errand::link))
            .collect();
        link::wait(Some(self.shared.waker()), &links, self.deadline());
        self.service();
        self.errand();
    }

    /// Serves the Kill under way, until its outcome.
    fn errand(&mut self) {
        if let Some(settled) = self.errand.as_mut().and_then(Errand::service) {
            self.errand = None;
            self.settle(settled);
        }
    }

    /// Queues the waiting records, oldest first, while they fit. Each one
    /// queued is progress: `delivery_stall_ms` then bounds the wait for
    /// the next one afresh.
    fn unpark(&mut self) {
        while let Some(event) = self.oldest() {
            let step = event.restoring();
            let Some(event) = self.shared.offer(event) else {
                self.stall = None;
                self.restored(step);
                continue;
            };
            self.parked.push_front(event);
            break;
        }
        if !self.parked.is_empty() {
            let stall_ms = Duration::from_millis(self.shared.limits().delivery_stall_ms.into());
            self.stall.get_or_insert_with(|| clock::now() + stall_ms);
        }
    }

    /// Takes the oldest waiting record, cut to the largest the event
    /// allowance can hold beside the requests now outstanding: no answer to
    /// them is read before it is queued, so a larger one would wait for good
    /// (#1267). What is cut off waits in its place.
    fn oldest(&mut self) -> Option<Event> {
        let event = self.parked.pop_front()?;
        let parts = event.fitted(self.shared.largest_record());
        for part in parts.into_iter().rev() {
            self.parked.push_front(part);
        }
        self.parked.pop_front()
    }

    /// A queued record's `step` in the restoration under way: a beginning
    /// opens its window, a Display restarts its stall deadline, and its
    /// complete or a revocation closes it.
    fn restored(&mut self, step: Restoring) {
        let limits = self.shared.limits();
        let now = clock::now();
        let stall = now + Duration::from_millis(limits.restoration_stall_ms.into());
        match step {
            Restoring::Begins => {
                let total = now + Duration::from_millis(limits.restoration_total_ms.into());
                self.restoration = Some(Window { stall, total });
            }
            Restoring::Progresses => self.progressed(stall),
            Restoring::Ends => self.restoration = None,
            Restoring::Neither => {}
        }
    }

    /// A Display was queued: during a restoration, its stall deadline is
    /// now `stall`.
    fn progressed(&mut self, stall: Instant) {
        if let Some(window) = &mut self.restoration {
            window.stall = stall;
        }
    }

    /// The stream's deadline that applies: while records wait for room,
    /// nothing is read, so only the stall's; otherwise the earliest of an
    /// unanswered request's and the Open's until its Initial metadata.
    fn stream_deadline(&self) -> Option<Instant> {
        self.stall.or_else(|| {
            let start = self.start.filter(|_| !self.stream.synchronized());
            self.stream.deadline().into_iter().chain(start).min()
        })
    }

    /// The earliest deadline to wake for: the stream's, a Kill's or the
    /// restoration's.
    fn deadline(&self) -> Option<Instant> {
        self.stream_deadline()
            .into_iter()
            .chain(self.errand.as_ref().map(Errand::deadline))
            .chain(self.restoration.map(Window::deadline))
            .min()
    }

    fn service(&mut self) {
        self.flush();
        self.read();
        self.expire();
    }

    /// A write the socket refuses means the daemon closed its end. A Leave
    /// under way is lost at once; otherwise what the daemon sent before
    /// closing (a Command final among it) is still read, and the close the
    /// reading then meets decides how the stream ends (#108, #116). What
    /// could not be written is dropped.
    fn flush(&mut self) {
        let Some(connection) = self.connection.as_mut() else {
            return;
        };
        let Err(fault) = connection.link.flush() else {
            return;
        };
        connection.link.abandon();
        if self.stream.leaving() {
            self.broken(fault);
        }
    }

    /// Handles every whole frame the socket holds, until a record waits for
    /// room or the stream ends.
    fn read(&mut self) {
        while let Some(frame) = self.frame() {
            self.handle(&frame);
        }
    }

    fn frame(&mut self) -> Option<Frame> {
        let connection = self
            .connection
            .as_mut()
            .filter(|_| !self.ended && self.parked.is_empty())?;
        connection
            .link
            .receive(connection.peer.receive)
            .unwrap_or_else(|fault| {
                self.lost_link(fault);
                None
            })
    }

    /// The daemon closing the connection between frames once the
    /// command's final result is known, from the Initial metadata or a
    /// Command final, with no Leave under way, stops the stream cleanly
    /// (owner decision on #94); any other loss breaks it.
    fn lost_link(&mut self, fault: Fault) {
        let clean = fault == link::CLOSED && self.stream.known() && !self.stream.leaving();
        if clean {
            self.ended = true;
        } else {
            self.broken(fault);
        }
    }

    fn handle(&mut self, frame: &Frame) {
        super::hook("receive");
        #[cfg(feature = "test-hooks")]
        super::hooks::hold_receive();
        match self.decode(frame) {
            Ok(effect) => {
                self.shared.conclude(effect.concludes());
                self.apply(effect);
            }
            Err(fault) => self.broken(fault),
        }
    }

    /// Every record but a Display or a Clipboard fits
    /// `metadata_record_bytes`, or the less the event allowance can hold
    /// (#1267), type byte included; none is truncated into a healthy one.
    /// A Display, and a Clipboard, whose largest carries bytes of a pulled
    /// copy (ADR 0023), is bounded by the daemon's server frames, which
    /// the hello fitted to `wire_frame_bytes`, and delivered in
    /// `chunk_bytes` records (#94).
    fn decode(&mut self, frame: &Frame) -> Result<Effect, Fault> {
        let body = frame.body().len() as u64;
        let fits = match frame.code() {
            wire::Display::CODE | wire::Clipboard::CODE => true,
            _ => body < self.shared.largest_metadata(),
        };
        require(fits, OVERSIZED)?;
        self.stream.receive(frame)
    }

    fn apply(&mut self, effect: Effect) {
        match effect {
            Effect::Record(event) => self.offer(event),
            Effect::Opened(response, opened) => self.opened(response, opened),
            Effect::Answered(response) => self.answered(response),
            Effect::Left(response, departure) => self.left(response, departure),
        }
    }

    /// A command's outcome, and what it does to the restoration under way.
    /// Nothing waits for room when a response is read, so the beginning of
    /// a restoration it ends, if any, is already queued.
    fn answered(&mut self, response: Response) {
        self.restored(response.restoring());
        self.taken.answer(response);
    }

    fn offer(&mut self, event: Event) {
        let chunk = self.shared.limits().chunk_bytes as usize;
        self.parked.extend(event.split(chunk));
        self.unpark();
        self.depart();
    }

    fn opened(&mut self, response: Response, opened: Result<(), Failed>) {
        self.taken.answer(response);
        if let Err(failed) = opened {
            self.end(failed);
        }
    }

    /// A rejected Leave keeps the registration, and the stream goes on
    /// unless shutdown awaits it; any other answer ends the stream.
    fn left(&mut self, response: Option<Response>, departure: Departure) {
        if let Some(response) = response {
            self.taken.answer(response);
        }
        if !departure.kept() || self.shutdown {
            self.departure = departure;
            self.ended = true;
        }
    }

    /// A restoration past its deadline fails the connection with library
    /// `timeout` (#99); otherwise the stream's deadline applies.
    fn expire(&mut self) {
        if self.ended {
            return;
        }
        match self.restoration.filter(|window| expired(window.deadline())) {
            Some(window) => self.broken(window.fault()),
            None => self.expire_stream(),
        }
    }

    fn expire_stream(&mut self) {
        if self.stream_deadline().is_some_and(expired) {
            self.timed_out();
        }
    }

    /// Records that waited too long fail the connection with
    /// `delivery_stalled`, the requests they hold back unanswered;
    /// otherwise the request a deadline bounded reports `timeout`.
    fn timed_out(&mut self) {
        match self.stall {
            Some(_) => self.broken(stalled(self.parked.len())),
            None => self.late(),
        }
    }

    /// The request a deadline bounded reports `timeout`, as indeterminate:
    /// it was sent. The connection then fails.
    fn late(&mut self) {
        let leaving = self.stream.leaving();
        if let Some(id) = self.stream.expire() {
            self.taken.answer(Response::uncertain(id, TIMEOUT));
        }
        self.lost(leaving, TIMEOUT);
    }
}
