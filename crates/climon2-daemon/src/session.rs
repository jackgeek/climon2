//! The session loop: one continuous PTY pump feeding the VT, delivery to the
//! controller, and the control state machine's effects (plan section 3.3).

mod command;
mod delivery;
mod paste;
mod pending;
mod wire;
mod writes;

use crate::{
    args::Options,
    clipboard::{self, Written},
    connection::{Connection, Failure, Received},
    control::{Authority, CommandEnd, ConnectionId, Control, Effect, Lifecycle, SessionEnd},
    pty::Pty,
    status::{
        self, Assembler, Clock, Detector, Interpreted, Now, Sample, Screen, SystemRandom, Tracker,
    },
};
use climon2_core::{
    hello::{SessionState, advertise_revision1},
    protocol::{Frame, HANGUP_GRACE, HelloReply, PROTOCOL_VERSION, PTY_DRAIN_CAP, TerminalSize},
    title::default_title,
    wire::{
        Annotations, CommandResult, Counter, GrantReason, Notification, Progress, RevocationReason,
        Status,
    },
};
use climon2_platform::{
    peer,
    runtime::{SocketFreshness, SocketListener, SocketStream},
    terminal::Signals,
    waiting::{Interest, Watch},
};
use climon2_vt::{Geometry, Signal, Vt, VtConfig};
use command::{Command, Read, classify};
use delivery::{DISPLAY_CHUNK, Delivery, Out};
use paste::PasteTracker;
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    time::{Duration, Instant},
};
use writes::PtyWrites;

const OUTPUT_CHUNK: usize = 32 * 1024;
const MAX_CONNECTIONS: usize = 64;
const ACCEPTS_PER_TICK: usize = 8;
/// How long an ordinary session waits for its first client.
const INITIAL_TIMEOUT: Duration = Duration::from_secs(5);
/// The kill requester standing for a termination signal; never a connection.
const SIGNAL: ConnectionId = ConnectionId(u64::MAX);

struct Session<'a, C> {
    options: &'a Options,
    listener: &'a SocketListener,
    pty: &'a mut Pty,
    signals: &'a Signals,
    cleanup: C,
    connections: BTreeMap<u64, Connection>,
    deliveries: BTreeMap<u64, Delivery>,
    /// Revision-1 connections after their Open: passive monitor connections
    /// and interactive attachments.
    opened: BTreeMap<u64, wire::Opened>,
    /// Revision-1 connections whose standalone Kill awaits its answer: the
    /// Kill's request ID.
    kills: BTreeMap<u64, Counter>,
    /// The command's result, once published as final.
    command_result: Option<CommandResult>,
    control: Control,
    vt: Vt,
    next_id: u64,
    controller: Option<u64>,
    /// Restorations, of grants and replacements, awaiting their snapshot.
    pending_restorations: BTreeMap<u64, (Authority, TerminalSize)>,
    /// The effects of losses marked inside output routing, which the
    /// control state already applied: performed before any later effect.
    marked: Vec<Effect>,
    pty_writes: PtyWrites,
    paste: PasteTracker,
    command: Command,
    /// The initial attach window's end, on the turn clock (`moment`), so a
    /// `test-hooks` controllable clock moves it.
    initial_deadline: Duration,
    finish_deadline: Option<Instant>,
    socket_freshness: SocketFreshness,
    /// The turn clock, read once at the start of each turn: the status
    /// detector and the initial attach window go by it.
    clock: Box<dyn Clock>,
    /// This turn's clock reading.
    moment: Now,
    /// Activity, attention and the effective status they report.
    status: Detector<SystemRandom>,
    /// Incomplete OSC 99 notifications, under the session's fixed limits.
    assembler: Assembler,
    /// The retained normalized progress.
    progress: Tracker,
    /// The session's name, colour and note, held for its life (#607).
    annotations: Annotations,
    /// The last clipboard copy the command made, held for the session's
    /// life (ADR 0023).
    copies: wire::Copies,
}

/// The turn clock and its first reading, which opens the session's initial
/// attach window, and when that window closes, on its own clock (`limits`).
pub(crate) struct Opening {
    clock: Box<dyn Clock>,
    moment: Now,
    initial_deadline: Duration,
}

impl Opening {
    /// Read before the daemon reports itself ready, so the attach window is
    /// open by the time a CLI can attach, and a clock moved once the CLI has
    /// heard of the session moves it (#1577).
    pub(crate) fn now() -> Self {
        let mut clock = status::daemon_clock();
        let moment = clock.now();
        let initial_deadline = crate::limits::attach_now(moment.monotonic) + INITIAL_TIMEOUT;
        Self {
            clock,
            moment,
            initial_deadline,
        }
    }
}

pub(crate) fn serve(
    options: &Options,
    listener: &SocketListener,
    pty: &mut Pty,
    signals: &Signals,
    Opening {
        clock,
        moment,
        initial_deadline,
    }: Opening,
    cleanup: impl FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let vt = session_vt(options)?;
    let status = Detector::new(&moment, sample(&vt), status::first_episode(), SystemRandom);
    let result = Session {
        options,
        listener,
        pty: &mut *pty,
        signals,
        cleanup,
        connections: BTreeMap::new(),
        deliveries: BTreeMap::new(),
        opened: BTreeMap::new(),
        kills: BTreeMap::new(),
        command_result: None,
        control: issued(Control::new(options.size, options.lifetime)),
        vt,
        next_id: Default::default(),
        controller: None,
        pending_restorations: BTreeMap::new(),
        marked: Vec::new(),
        pty_writes: PtyWrites::default(),
        paste: PasteTracker::default(),
        command: Command::Running,
        initial_deadline,
        finish_deadline: None,
        socket_freshness: SocketFreshness::new(&options.socket, crate::timers::now()),
        clock,
        moment,
        status,
        assembler: Assembler::new(options.assembly),
        progress: Tracker::default(),
        annotations: options.annotations.clone(),
        copies: wire::Copies::default(),
    }
    .run();
    end_pty(pty, result)
}

/// The `CLIMON2_DAEMON_ISSUED` test hook brings the counters near exhaustion.
fn issued(control: Control) -> Control {
    #[cfg(feature = "test-hooks")]
    let control = crate::startup::issued(control);
    control
}

fn session_vt(options: &Options) -> io::Result<Vt> {
    let geometry = Geometry::for_host(options.size.cols, options.size.rows)
        .ok_or_else(|| super::io_error("invalid session geometry"))?;
    let config = VtConfig {
        max_history_rows: options.max_history_rows,
        default_title: default_title(&options.command, &options.arguments),
        clipboard_bytes: copy_bytes(options),
    };
    Ok(Vt::new(geometry, config))
}

/// The largest clipboard copy the session holds, in bytes.
fn copy_bytes(options: &Options) -> usize {
    usize::try_from(options.clipboard.bytes()).expect("at most 64 MiB")
}

/// How long the loop waits before its next turn starts anyway while work is
/// under way that nothing it waits on announces.
const TICK: Duration = Duration::from_millis(2);

/// How long a polled loop ([`crate::startup::polled`]) waits for output,
/// while the terminal is open, before its next turn starts anyway: a
/// [`TICK`], or an hour while the test hook holds ticks. A closed terminal
/// waits a [`TICK`] all the same, so a hang-up reaches its grace with ticks
/// held (#1837).
#[cfg(feature = "test-hooks")]
fn open_tick() -> Duration {
    if crate::startup::ticks_held() {
        return Duration::from_secs(3_600);
    }
    TICK
}

/// How far from `now` the turn clock's earliest deadline in `due` is:
/// nothing once it passed, and for ever when there is none.
fn earliest(due: [Option<Duration>; 2], now: Duration) -> Duration {
    due.into_iter()
        .flatten()
        .min()
        .map_or(Duration::MAX, |due| due.saturating_sub(now))
}

/// What a status sample reads: the active viewport's characters and size,
/// and the application's title.
fn sample(vt: &Vt) -> Sample {
    let geometry = vt.geometry();
    Sample {
        screen: Screen {
            cols: geometry.cols(),
            rows: geometry.rows(),
            characters: vt.viewport_characters(),
        },
        title: vt.application_title().map(str::to_owned),
    }
}

/// A metadata change the command's output made.
enum Change {
    Status(Status),
    Notification(Notification),
    Progress(Progress),
    Clipboard(Written),
}

/// What the command's output drives, and the changes it made, in stream
/// order.
struct Observer<'a> {
    detector: &'a mut Detector<SystemRandom>,
    assembler: &'a mut Assembler,
    progress: &'a mut Tracker,
    now: &'a Now,
    /// The largest clipboard copy the session holds, in bytes.
    copy_bytes: usize,
    changes: Vec<Change>,
}

impl Observer<'_> {
    /// What a sequence observed in the command's output does: a
    /// program-status capability query is answered locally, in order with
    /// the terminal's other replies; a terminal signal drives detection,
    /// sampling the terminal as of its place in the output; a progress
    /// report changes the retained progress; notification data may
    /// complete a notification; a clipboard write is a copy to hold, or
    /// one too large to (#476, ADR 0023).
    fn observe(&mut self, vt: &Vt, observed: Signal<'_>, replies: &mut Vec<u8>) {
        if let Some(interpreted) = status::interpret(observed) {
            self.apply(interpreted, vt, replies);
        }
        self.changes
            .extend(clipboard::copy(observed, self.copy_bytes).map(Change::Clipboard));
    }

    fn apply(&mut self, interpreted: Interpreted<'_>, vt: &Vt, replies: &mut Vec<u8>) {
        match interpreted {
            Interpreted::Query => replies.extend_from_slice(status::QUERY_REPLY),
            Interpreted::Detect(signal) => {
                let changed = self.detector.signal(self.now, signal, || sample(vt));
                self.changes.extend(changed.map(Change::Status));
            }
            Interpreted::Progress(report) => {
                let changed = self.progress.report(report);
                self.changes.extend(changed.map(Change::Progress));
            }
            Interpreted::Notify(parsed) => self.notify(parsed),
        }
    }

    /// A completed notification requests attention, and its record
    /// carries the episode then pending: the status change, if any, comes
    /// first.
    fn notify(&mut self, parsed: status::Parsed<'_>) {
        let Some(notified) = self.assembler.notification(self.now.monotonic, parsed) else {
            return;
        };
        let changed = self.detector.notify(self.now);
        self.changes.extend(changed.map(Change::Status));
        let record = notified.record(self.detector.pending_episode());
        self.changes.push(Change::Notification(record));
    }
}

fn end_pty(pty: &mut Pty, result: io::Result<()>) -> io::Result<()> {
    if result.is_err() {
        pty.abandon();
        return result;
    }
    pty.finish()
}

impl<C: FnMut() -> io::Result<()>> Session<'_, C> {
    fn run(&mut self) -> io::Result<()> {
        loop {
            let now = crate::timers::now();
            if self.tick(now)? {
                return Ok(());
            }
            self.wait(now);
        }
    }

    /// Sleeps until the next turn has work (#1461): the command has output,
    /// a client connects, a connection has a frame or room for queued
    /// output, a termination signal or the command's exit was heard since
    /// the turn began, or the session's next deadline came. A session whose
    /// command prints nothing so sleeps until its next job look or status
    /// sample, not a tick at a time.
    fn wait(&mut self, now: Instant) {
        #[cfg(feature = "test-hooks")]
        if crate::startup::polled() {
            return self.pty.wait_readable(open_tick(), TICK);
        }
        let rest = self.rest(now);
        let mut watches = vec![
            Watch::new(self.listener, Interest::Read),
            self.signals.watch(),
        ];
        watches.extend(self.clock.wake());
        watches.extend(self.connections.values().filter_map(Connection::watch));
        self.pty.wait(watches, rest);
    }

    /// How long the loop may sleep after the turn at `now`: a tick while
    /// work is under way, otherwise until the earliest deadline of a
    /// session at rest, never less than a tick: the status detector's next
    /// work, the end of the wait for a first client, and the next job look.
    fn rest(&mut self, now: Instant) -> Duration {
        if self.busy(now) {
            return TICK;
        }
        let first_client = self.unattached().then_some(self.initial_deadline);
        let due = [self.status.next_due(), first_client];
        let rest = self.clock.rest(earliest(due, self.moment.monotonic));
        let look = crate::timers::left(self.pty.next_look());
        rest.min(look).max(TICK)
    }

    /// Work the loop looks at every tick: the command's end and the
    /// session's, a synchronized update, what is on its way to the command
    /// or a connection, and a wait for a first client on a clock of its
    /// own.
    fn busy(&self, now: Instant) -> bool {
        self.ending()
            || self.vt.sync_pending(now)
            || self.delivering()
            || (self.unattached() && crate::limits::attach_watched())
    }

    /// The command is no longer running, or the session is finishing.
    fn ending(&self) -> bool {
        !self.running() || self.finish_deadline.is_some()
    }

    /// Input on its way to the command; a restoration, a resize or a
    /// clipboard copy on its way to a connection; or a connection with
    /// output queued, still without its hello, or closing.
    fn delivering(&self) -> bool {
        !self.pty_writes.idle()
            || !self.pending_restorations.is_empty()
            || self.deliveries.values().any(Delivery::timed)
            || self.opened.values().any(wire::Opened::pulling)
            || self.connections.values().any(Connection::timed)
    }

    /// Whether the session still waits for its first client.
    fn unattached(&self) -> bool {
        self.control.snapshot().lifecycle == Lifecycle::Starting
    }

    /// One turn: the status clock is read once at its start, so the turn's
    /// input comes before its timer and sample work.
    fn tick(&mut self, now: Instant) -> io::Result<bool> {
        self.start_turn()?;
        self.turn(now)?;
        self.clock.turn_ended()?;
        Ok(self.finished(now))
    }

    /// Waits while a test-hooks turn barrier holds the daemon, then reads
    /// the status clock for the whole turn. The signals' wakes are taken
    /// before the turn looks at what they announce, so one heard after its
    /// look ends the wait that follows, whenever that begins (#1461).
    fn start_turn(&mut self) -> io::Result<()> {
        self.signals.take_wakes();
        self.clock.turn_starting()?;
        self.moment = self.clock.now();
        Ok(())
    }

    /// The turn's work: input first, then the command's output, timers and
    /// samples, then delivery.
    fn turn(&mut self, now: Instant) -> io::Result<()> {
        self.socket_freshness.refresh(now)?;
        self.incoming()?;
        self.pump(now)?;
        self.outgoing()
    }

    fn pump(&mut self, now: Instant) -> io::Result<()> {
        self.lifecycle(now)?;
        self.output(now)?;
        self.write_input()
    }

    // Incoming connections and frames.

    fn incoming(&mut self) -> io::Result<()> {
        #[cfg(feature = "test-hooks")]
        if crate::startup::held() {
            return Ok(());
        }
        self.accept()?;
        for id in self.connection_ids() {
            self.service(id)?;
        }
        Ok(())
    }

    fn connection_ids(&self) -> Vec<u64> {
        self.connections.keys().copied().collect()
    }

    fn accept(&mut self) -> io::Result<()> {
        let listener = self.listener;
        let pending = std::iter::from_fn(|| accepted(peer::accept(listener)).transpose());
        for stream in pending.take(ACCEPTS_PER_TICK) {
            self.add_connection(stream?)?;
        }
        Ok(())
    }

    /// Beyond the connection cap, a new connection is closed unanswered.
    fn add_connection(&mut self, stream: SocketStream) -> io::Result<()> {
        if self.connections.len() >= MAX_CONNECTIONS {
            return Ok(());
        }
        self.connections.insert(
            self.next_id,
            Connection::new(stream, self.moment.monotonic)?,
        );
        self.next_id += 1;
        Ok(())
    }

    fn service(&mut self, id: u64) -> io::Result<()> {
        let Some(connection) = self.connections.get_mut(&id) else {
            return Ok(());
        };
        if connection.flush().is_err() {
            return self.lost(id);
        }
        let received = connection.receive_available();
        self.received(id, received)?;
        self.close_if_done(id);
        Ok(())
    }

    fn received(
        &mut self,
        id: u64,
        (messages, failure): (Vec<Received>, Option<Failure>),
    ) -> io::Result<()> {
        self.messages(id, messages)?;
        match failure {
            Some(failure) => self.protocol_failure(id, failure),
            None => Ok(()),
        }
    }

    fn messages(&mut self, id: u64, messages: Vec<Received>) -> io::Result<()> {
        for message in messages {
            if !self.connections.contains_key(&id) {
                break;
            }
            self.dispatch(id, message)?;
        }
        Ok(())
    }

    /// A message meets the effects of every loss marked before it.
    fn dispatch(&mut self, id: u64, received: Received) -> io::Result<()> {
        self.lose_marked()?;
        match received {
            Received::Hello => self.hello(id),
            Received::Request(request) => self.request(id, request),
        }
    }

    fn hello(&mut self, id: u64) -> io::Result<()> {
        let state = self.control.snapshot();
        let attachments = u32::try_from(state.attachments).unwrap_or(u32::MAX);
        let state = SessionState::new(state.lifecycle, attachments, state.controlled)
            .ok_or_else(|| super::io_error("invalid session state"))?;
        let reply = HelloReply {
            session_id: self.options.id.clone(),
            climon2_version: self.options.version.clone(),
            protocol: PROTOCOL_VERSION,
        };
        self.queue_frame(
            id,
            advertise_revision1(&reply, state, &wire::advertisement(), &self.annotations)?,
        );
        Ok(())
    }

    fn protocol_failure(&mut self, id: u64, failure: Failure) -> io::Result<()> {
        if let Some(connection) = self.connections.get_mut(&id) {
            connection.fail(failure);
        }
        self.remove_delivery(id);
        self.react(|control| control.lost(ConnectionId(id)))
    }

    fn close_if_done(&mut self, id: u64) {
        if self
            .connections
            .get(&id)
            .is_some_and(Connection::should_close)
        {
            self.remove_connection(id);
        }
    }

    // Lifecycle.

    /// The command is observed before the termination signal is, which does
    /// not hang up a command that already exited.
    fn lifecycle(&mut self, now: Instant) -> io::Result<()> {
        self.observe_command(now)?;
        self.terminate_on_signal()?;
        self.react(|control| control.apply_pending())?;
        self.end_hangup(now)?;
        self.initial_deadline()
    }

    /// A hang-up the daemon cannot confirm keeps only what it already knew.
    fn end_hangup(&mut self, now: Instant) -> io::Result<()> {
        if !self.command.hung_up(now) {
            if matches!(self.command, Command::HangingUp { .. }) {
                crate::timers::kept("hang-up grace", now);
            }
            return Ok(());
        }
        let end = match self.pty.end_hangup() {
            Ok(result) => CommandEnd::Confirmed(result),
            Err(_) => self.unconfirmed(),
        };
        self.end_command(end)
    }

    /// The command's end, unconfirmed, with any result already reaped.
    fn unconfirmed(&self) -> CommandEnd {
        CommandEnd::Unconfirmed(self.pty.result())
    }

    /// Nothing more of the command's output is read once it ended, so a
    /// known result is final. A result held while the session went on
    /// reaches, as the session ends, the connections that opened after it.
    fn end_command(&mut self, command: CommandEnd) -> io::Result<()> {
        if let Some(result) = command.known() {
            self.publish(result);
        }
        self.publish_held();
        self.command = Command::Ended;
        self.react(|control| control.command_exited(command))
    }

    /// A termination signal hangs up a running command. Once the command
    /// exited the session ends by itself, and the signal only ends its hold
    /// for a first client ([`Self::starting`]).
    fn terminate_on_signal(&mut self) -> io::Result<()> {
        if self.signals.termination_signal().is_some() && self.running() {
            return self.react(|control| control.kill(SIGNAL));
        }
        Ok(())
    }

    fn running(&self) -> bool {
        matches!(self.command, Command::Running)
    }

    fn observe_command(&mut self, now: Instant) -> io::Result<()> {
        if !self.running() {
            return Ok(());
        }
        let observed = self.pty.observe_jobs().and_then(|()| self.pty.try_wait());
        let Ok(status) = observed else {
            return self.fail("cannot observe the command");
        };
        if let Some(result) = status {
            self.command = Command::draining(result, now);
        }
        Ok(())
    }

    /// A running command's session that still waits for its first client
    /// ends once that wait is over, on its clock (`limits`).
    fn initial_deadline(&mut self) -> io::Result<()> {
        if self.running() && self.unattached() && self.first_client_overdue() {
            return self.react(|control| control.initial_deadline());
        }
        Ok(())
    }

    fn fail(&mut self, reason: &'static str) -> io::Result<()> {
        tracing::error!(reason, "session failed");
        self.react(|control| control.authoritative_failure())
    }

    // Command output.

    fn output(&mut self, now: Instant) -> io::Result<()> {
        self.read_pty(now)?;
        self.observe_status();
        self.end_sync(now);
        self.redraw()?;
        self.start_restorations(now);
        self.deliver(now);
        self.deliver_copies();
        self.lose_marked()?;
        self.report_exit(now)
    }

    fn read_pty(&mut self, now: Instant) -> io::Result<()> {
        if !self.command.reads(now) {
            return Ok(());
        }
        let mut bytes = vec![u8::default(); OUTPUT_CHUNK];
        let read = classify(self.pty.read_output(&mut bytes));
        self.command.observe(&read, now);
        self.after_read(read, &bytes, now)
    }

    fn after_read(&mut self, read: Read, bytes: &[u8], now: Instant) -> io::Result<()> {
        match read {
            Read::Bytes(count) => {
                self.fed(&bytes[..count], now);
                Ok(())
            }
            Read::Failed => self.fail("cannot read the command terminal"),
            Read::End | Read::Idle => Ok(()),
        }
    }

    /// Feeds the command's output to the VT; the terminal signals in it
    /// change the status, notify and change progress in order, reported
    /// after its live output.
    fn fed(&mut self, bytes: &[u8], now: Instant) {
        let mut observer = Observer {
            detector: &mut self.status,
            assembler: &mut self.assembler,
            progress: &mut self.progress,
            now: &self.moment,
            copy_bytes: copy_bytes(self.options),
            changes: Vec::new(),
        };
        let fed = self.vt.feed_observed(bytes, now, |vt, observed, replies| {
            observer.observe(vt, observed, replies);
        });
        let changes = observer.changes;
        self.pty_writes.daemon(&fed.replies);
        if fed.focus_enabled {
            self.focus_enabled();
        }
        self.route(fed.live);
        changes.into_iter().for_each(|change| self.report(change));
        self.titles(fed.titles);
    }

    fn report(&mut self, change: Change) {
        match change {
            Change::Status(status) => self.report_status(Some(status)),
            Change::Notification(notification) => self.report_notification(notification),
            Change::Progress(progress) => self.report_progress(progress),
            Change::Clipboard(clipboard) => self.report_clipboard(clipboard),
        }
    }

    fn route(&mut self, live: Vec<u8>) {
        let Some(id) = self.controller else {
            return;
        };
        let queued = self.queued(id);
        let Some(delivery) = self.deliveries.get_mut(&id) else {
            return;
        };
        let bytes = delivery.live(&self.vt, live, queued);
        self.send_output(id, &bytes);
    }

    /// A controller that fell behind the command's output and has caught
    /// up is restored again within its control period (ADR 0027).
    fn redraw(&mut self) -> io::Result<()> {
        let caught_up = self.controller.filter(|id| {
            let delivery = self.deliveries.get(id);
            delivery.is_some_and(|delivery| delivery.caught_up(self.queued(*id)))
        });
        caught_up.map_or(Ok(()), |id| {
            self.react(|control| control.redraw(ConnectionId(id)))
        })
    }

    fn end_sync(&mut self, now: Instant) {
        if !self.vt.tick(now) {
            if self.vt.sync_pending(now) {
                crate::timers::kept("synchronized update", now);
            }
            return;
        }
        let Some(id) = self.controller else {
            return;
        };
        if let Some(delivery) = self.deliveries.get_mut(&id) {
            let bytes = delivery.end_sync();
            self.send_output(id, &bytes);
        }
    }

    fn start_restorations(&mut self, now: Instant) {
        if self.vt.sync_pending(now) {
            return;
        }
        for (id, (authority, host)) in std::mem::take(&mut self.pending_restorations) {
            self.snapshot(id, authority, host);
        }
    }

    /// The snapshot for a restoration, of a grant or a replacement; its
    /// deadline runs on the turn clock.
    fn snapshot(&mut self, id: u64, authority: Authority, host: TerminalSize) {
        let Some(delivery) = self.deliveries.get_mut(&id) else {
            return;
        };
        let lead = delivery.restore(&mut self.vt, authority, host, self.moment.monotonic);
        self.controller = Some(id);
        self.send_output(id, &lead);
    }

    fn deliver(&mut self, now: Instant) {
        let ids: Vec<_> = self.deliveries.keys().copied().collect();
        for id in ids {
            self.deliver_to(id, now);
        }
    }

    fn deliver_to(&mut self, id: u64, now: Instant) {
        let queued = self.queued(id);
        let sync_pending = self.vt.sync_pending(now);
        let Some(delivery) = self.deliveries.get_mut(&id) else {
            return;
        };
        for out in delivery.produce(&mut self.vt, queued, sync_pending) {
            self.commit(id, out);
        }
    }

    fn commit(&mut self, id: u64, out: Out) {
        match out {
            Out::Prefix(bytes) | Out::Live(bytes) => self.send_output(id, &bytes),
            Out::RestoreEnd(authority) => self.restored(id, authority),
        }
    }

    fn restored(&mut self, id: u64, authority: Authority) {
        self.report_restored(id, authority);
        self.control.restored(ConnectionId(id), authority);
    }

    /// Queued output; a connection lost earlier in this tick has none and accepts nothing,
    /// so the value then is immaterial.
    fn queued(&self, id: u64) -> usize {
        self.connections
            .get(&id)
            .map(Connection::queued_bytes)
            .unwrap_or_default()
    }

    // PTY input.

    fn write_input(&mut self) -> io::Result<()> {
        if self.write_pty().is_err() {
            return self.fail("cannot write to the command terminal");
        }
        Ok(())
    }

    /// One ordered queue: replies and paste cleanup before later input, and
    /// a partly written sequence always completes first.
    fn write_pty(&mut self) -> io::Result<()> {
        let pty = &mut *self.pty;
        let written = self.pty_writes.write_with(|bytes| pty.write(bytes))?;
        self.paste.written(&written);
        Ok(())
    }

    // Outgoing frames and deadlines.

    fn outgoing(&mut self) -> io::Result<()> {
        self.flush_connections()?;
        self.lose_marked()?;
        self.deadlines()
    }

    fn flush_connections(&mut self) -> io::Result<()> {
        for id in self.connection_ids() {
            self.flush(id)?;
        }
        Ok(())
    }

    fn flush(&mut self, id: u64) -> io::Result<()> {
        let Some(connection) = self.connections.get_mut(&id) else {
            return Ok(());
        };
        if connection.flush().is_err() {
            return self.lost(id);
        }
        self.close_if_done(id);
        Ok(())
    }

    /// Performs the effects of every loss marked so far.
    fn lose_marked(&mut self) -> io::Result<()> {
        self.effects(Vec::new())
    }

    fn deadlines(&mut self) -> io::Result<()> {
        self.stalled()?;
        self.restore_deadlines()
    }

    /// A reader that took no queued bytes for the no-progress period, on
    /// the turn clock, is lost.
    fn stalled(&mut self) -> io::Result<()> {
        let now = self.moment.monotonic;
        let stalled: Vec<_> = self
            .connections
            .iter_mut()
            .filter_map(|(id, connection)| connection.stalled(now).then_some(*id))
            .collect();
        for id in stalled {
            self.lost(id)?;
        }
        Ok(())
    }

    /// A grant whose restoration deadline passed on the turn clock without
    /// `Ready` is lost.
    fn restore_deadlines(&mut self) -> io::Result<()> {
        let now = self.moment.monotonic;
        let expired: Vec<_> = self
            .deliveries
            .iter()
            .filter_map(|(id, delivery)| Some((*id, delivery.expired(now)?)))
            .collect();
        for (id, authority) in expired {
            self.react(|control| control.restore_deadline(ConnectionId(id), authority))?;
        }
        Ok(())
    }

    /// The result is final once the command's output drained to the
    /// connections and nothing that output produced is still held back
    /// from them. A termination that waited for the drain then hangs up;
    /// otherwise the exit is reported once, in addition, the initial
    /// attachment had its chance and no grant awaits `Ready`.
    fn report_exit(&mut self, now: Instant) -> io::Result<()> {
        let Some(result) = self.delivered(now) else {
            return Ok(());
        };
        self.publish(&result);
        if self.command.hangs_up_when_drained() {
            return self.hang_up(now);
        }
        if self.awaiting() {
            return Ok(());
        }
        self.end_command(CommandEnd::Confirmed(result))
    }

    /// The command's result, once its output drained and nothing it
    /// produced is still held back from a connection: no restoration is in
    /// progress, with the live output behind it, no connection that fell
    /// behind is still to be restored, and no synchronized update
    /// holds a derived update or a grant's snapshot. Run after this pass's
    /// restorations started, so a grant still waiting is held by an update.
    /// Each hold ends within its own bounds: a restoration completes or its
    /// stalled reader is lost, and the update's latch expires.
    fn delivered(&self, now: Instant) -> Option<CommandResult> {
        if self.vt.sync_pending(now) || self.withheld() {
            return None;
        }
        let drained = self.command.drained(now);
        if drained.is_none() && matches!(self.command, Command::Draining { .. }) {
            crate::timers::kept("final drain", now);
        }
        drained
    }

    /// Whether output is still held back from a connection. Once the
    /// session's termination is committed nothing restores one that fell
    /// behind.
    fn withheld(&self) -> bool {
        let redraws = !self.control.terminating();
        self.deliveries
            .values()
            .any(|delivery| delivery.restoring() || (redraws && delivery.behind()))
    }

    fn awaiting(&self) -> bool {
        self.starting() || self.awaiting_ready()
    }

    /// Whether the session holds its exit for a first client, which a
    /// termination signal ends (#1253).
    fn starting(&self) -> bool {
        self.signals.termination_signal().is_none()
            && holds_exit(self.control.snapshot().lifecycle, || {
                self.first_client_overdue()
            })
    }

    /// Whether the session's wait for its first client is over, read on
    /// that wait's clock (`limits`).
    fn first_client_overdue(&self) -> bool {
        crate::limits::attach_over(self.initial_deadline, self.moment.monotonic)
    }

    fn awaiting_ready(&self) -> bool {
        self.controller
            .is_some_and(|id| !self.control.admits_input(ConnectionId(id)))
    }

    fn finished(&self, now: Instant) -> bool {
        finished_at(self.finish_deadline, now, || {
            self.connections.values().all(Connection::available)
        })
    }

    // Effects of the control state machine, dispatched a few at a time.

    fn react(&mut self, event: impl FnOnce(&mut Control) -> Vec<Effect>) -> io::Result<()> {
        let effects = event(&mut self.control);
        self.effects(effects)
    }

    /// Effects in the order of the transitions that returned them: those
    /// of losses marked earlier come first, and those of a loss marked while
    /// performing one follow the rest of its batch.
    fn effects(&mut self, effects: Vec<Effect>) -> io::Result<()> {
        let mut queue = VecDeque::from(std::mem::take(&mut self.marked));
        queue.extend(effects);
        while let Some(effect) = queue.pop_front() {
            self.effect(effect)?;
            queue.extend(std::mem::take(&mut self.marked));
        }
        Ok(())
    }

    fn effect(&mut self, effect: Effect) -> io::Result<()> {
        match effect {
            Effect::ResizeSession { size } => self.resize_session(size),
            other => self.shutdown_effect(other),
        }
    }

    fn shutdown_effect(&mut self, effect: Effect) -> io::Result<()> {
        match effect {
            Effect::BeginShutdown => self.begin_shutdown(),
            Effect::Cleanup => self.run_cleanup(),
            other => {
                self.attachment_effect(other);
                Ok(())
            }
        }
    }

    fn attachment_effect(&mut self, effect: Effect) {
        match effect {
            Effect::Admit { conn } => self.admit(conn.0),
            Effect::Convert { conn } => self.convert(conn.0),
            other => self.input_effect(other),
        }
    }

    fn input_effect(&mut self, effect: Effect) {
        match effect {
            Effect::EnableInput { conn } => self.enable_input(conn.0),
            Effect::DiscardPendingInput { conn } => self.discard_input(conn.0),
            other => self.presentation_effect(other),
        }
    }

    fn presentation_effect(&mut self, effect: Effect) {
        match effect {
            Effect::ClosePaste => self.close_paste(),
            Effect::ResizeHost { conn, host } => self.resize_host(conn.0, host),
            other => self.period_effect(other),
        }
    }

    fn period_effect(&mut self, effect: Effect) {
        match effect {
            Effect::Release { conn } => self.release(conn.0),
            Effect::Revoke { conn } => self.revoke(conn.0),
            other => self.departure_effect(other),
        }
    }

    fn departure_effect(&mut self, effect: Effect) {
        match effect {
            Effect::Disconnect { conn } => self.remove_connection(conn.0),
            Effect::EndAttachment { conn } => {
                self.report_revocation(conn.0, RevocationReason::SessionEnding);
            }
            other => self.result_effect(other),
        }
    }

    fn result_effect(&mut self, effect: Effect) {
        match effect {
            Effect::ConfirmKill { conn, end } => self.confirm_kill(conn.0, &end),
            Effect::Finish => self.finish(),
            other => self.grant_effect(other),
        }
    }

    fn grant_effect(&mut self, effect: Effect) {
        match effect {
            Effect::Grant {
                conn,
                authority,
                host,
                reason,
            } => self.granted(conn.0, authority, host, reason),
            Effect::Restore {
                conn,
                authority,
                host,
            } => self.replaced(conn.0, authority, host),
            // Every other effect was dispatched earlier in the chain.
            _ => {}
        }
    }

    /// Control is granted at once; the snapshot waits for the pending size
    /// to apply and for any synchronized update to end.
    fn granted(&mut self, id: u64, authority: Authority, host: TerminalSize, reason: GrantReason) {
        self.report_grant(id, authority, host, reason);
        self.pending_restorations.insert(id, (authority, host));
    }

    /// A replaced restoration's output ends at once.
    fn replaced(&mut self, id: u64, authority: Authority, host: TerminalSize) {
        if let Some(delivery) = self.deliveries.get_mut(&id) {
            delivery.retire();
        }
        self.report_restoration(id, authority, host);
        self.pending_restorations.insert(id, (authority, host));
    }

    fn resize_session(&mut self, size: TerminalSize) -> io::Result<()> {
        if self.pty.resize(size).is_err() {
            return self.fail("cannot resize the command terminal");
        }
        if let Some(geometry) = Geometry::for_host(size.cols, size.rows) {
            self.vt.resize(geometry);
        }
        Ok(())
    }

    /// A command that already exited drains its output first, so a
    /// termination never cuts that output short.
    fn begin_shutdown(&mut self) -> io::Result<()> {
        let now = crate::timers::now();
        self.observe_command(now)?;
        if self.command.hang_up_when_drained() {
            return Ok(());
        }
        self.hang_up(now)
    }

    /// The grace is a loop deadline, so probes, refusals and joining kills
    /// are served while the command session hangs up. A failed hang-up
    /// confirms nothing.
    fn hang_up(&mut self, now: Instant) -> io::Result<()> {
        if self.pty.hang_up().is_err() {
            return self.end_command(self.unconfirmed());
        }
        self.command = Command::HangingUp {
            until: now + HANGUP_GRACE,
        };
        Ok(())
    }

    fn run_cleanup(&mut self) -> io::Result<()> {
        let effects = match self.clean_up() {
            Ok(()) => self.control.cleanup_finished(),
            Err(_) => self.control.authoritative_failure(),
        };
        self.effects(effects)
    }

    /// Removes the session metadata and socket.
    fn clean_up(&mut self) -> io::Result<()> {
        #[cfg(feature = "test-hooks")]
        if crate::startup::selected_fault("cleanup") {
            return Err(super::io_error("controlled cleanup fault"));
        }
        (self.cleanup)()
    }

    fn finish(&mut self) {
        self.finish_deadline
            .get_or_insert_with(|| flush_deadline(crate::timers::now()));
    }

    fn admit(&mut self, id: u64) {
        let delivery = Delivery::new(self.control.session_size());
        self.deliveries.insert(id, delivery);
        self.admitted(id);
    }

    fn enable_input(&mut self, id: u64) {
        if let Some(delivery) = self.deliveries.get_mut(&id) {
            delivery.ready();
        }
    }

    fn discard_input(&mut self, id: u64) {
        self.pty_writes.discard(id);
    }

    fn close_paste(&mut self) {
        let bytes = self.paste.cleanup(self.vt.bracketed_paste());
        self.pty_writes.daemon(&bytes);
    }

    fn resize_host(&mut self, id: u64, host: TerminalSize) {
        if let Some(delivery) = self.deliveries.get_mut(&id) {
            delivery.resize(host);
        }
        self.report_geometry(id);
    }

    fn release(&mut self, id: u64) {
        self.pending_restorations.remove(&id);
        if let Some(delivery) = self.deliveries.get_mut(&id) {
            let bytes = delivery.release();
            self.send_output(id, &bytes);
        }
    }

    fn revoke(&mut self, id: u64) {
        self.pending_restorations.remove(&id);
        if let Some(delivery) = self.deliveries.get_mut(&id) {
            let bytes = delivery.end_sync();
            delivery.retire();
            self.send_output(id, &bytes);
        }
        self.forget_controller(id);
        self.report_revocation(id, RevocationReason::Takeover);
    }

    /// A kill requester's answer: a standalone Kill's Response. A
    /// termination signal, the other kill requester, needs none.
    fn confirm_kill(&mut self, id: u64, end: &SessionEnd) {
        if let Some(request_id) = self.kill_request(id) {
            self.answer_kill(id, request_id, end);
        }
    }

    // Connection bookkeeping.

    /// Session output in order, as Display under the attachment's
    /// authority. Nothing is sent for no bytes, or without an authority.
    fn send_output(&mut self, id: u64, bytes: &[u8]) {
        let Some(authority) = self.display_authority(id) else {
            return;
        };
        for chunk in bytes.chunks(DISPLAY_CHUNK) {
            self.display(id, authority, chunk);
        }
    }

    fn queue_frame(&mut self, id: u64, frame: Frame) {
        let Some(connection) = self.connections.get_mut(&id) else {
            return;
        };
        let queued = connection.queue_frame(frame);
        self.queued_or_lost(id, queued);
    }

    fn queued_or_lost(&mut self, id: u64, queued: io::Result<()>) {
        if let Err(error) = queued {
            tracing::debug!(connection_id = id, %error, "session output dropped");
            self.mark_lost(id);
        }
    }

    fn lost(&mut self, id: u64) -> io::Result<()> {
        self.react(|control| control.lost(ConnectionId(id)))?;
        self.remove_connection(id);
        Ok(())
    }

    /// Loses a connection from inside output routing: the control state
    /// applies the loss at once, so no later departure hands control to it
    /// or promotes it, and only the loss's effects wait for the next
    /// effects performed.
    fn mark_lost(&mut self, id: u64) {
        let effects = self.control.lost(ConnectionId(id));
        self.marked.extend(effects);
        self.remove_connection(id);
    }

    fn remove_connection(&mut self, id: u64) {
        self.connections.remove(&id);
        self.remove_delivery(id);
    }

    /// Stops all session output to a connection, including a passive
    /// monitor connection's core metadata.
    fn remove_delivery(&mut self, id: u64) {
        self.deliveries.remove(&id);
        self.opened.remove(&id);
        self.kills.remove(&id);
        self.pty_writes.discard(id);
        self.pending_restorations.remove(&id);
        self.forget_controller(id);
    }

    fn forget_controller(&mut self, id: u64) {
        if self.controller == Some(id) {
            self.controller = None;
        }
    }
}

/// `WouldBlock` ends this iteration's accepting, as does a peer of another
/// user, refused by authentication.
fn accepted(result: io::Result<SocketStream>) -> io::Result<Option<SocketStream>> {
    result.map(Some).or_else(|error| {
        let refused = matches!(
            error.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::PermissionDenied
        );
        if refused { Ok(None) } else { Err(error) }
    })
}

/// An ending session finishes at its drain deadline, with output still queued for a client
/// that stopped reading, or sooner once every connection has drained.
fn finished_at(deadline: Option<Instant>, now: Instant, drained: impl FnOnce() -> bool) -> bool {
    deadline.is_some_and(|deadline| super::passed(deadline, now) || drained())
}

/// Final flushing after the session finishes at `finishing` is bounded to one
/// further second.
fn flush_deadline(finishing: Instant) -> Instant {
    finishing + PTY_DRAIN_CAP
}

/// Only a session still awaiting its initial attachment keeps an early command exit for
/// that attachment, and only until its initial deadline, which `overdue` tells has
/// passed: asked only of a session still `Starting`. A kept session is never
/// `Starting`, so it never holds one.
fn holds_exit(lifecycle: Lifecycle, overdue: impl FnOnce() -> bool) -> bool {
    lifecycle == Lifecycle::Starting && !overdue()
}

#[cfg(test)]
mod tests {
    use super::{earliest, finished_at, flush_deadline, holds_exit};
    use crate::control::Control;
    use climon2_core::{lifetime::Lifetime, protocol::TerminalSize};
    use std::time::Duration;

    /// HDL-01 (pure decision): an ordinary session keeps an
    /// early command exit for its first attachment until its initial attach
    /// window closes; a kept session, `detached` from startup, never holds it.
    #[test]
    fn only_an_unattached_ordinary_session_holds_an_early_exit_until_its_initial_deadline() {
        let unattached = |lifetime| {
            Control::new(TerminalSize { cols: 80, rows: 24 }, lifetime)
                .snapshot()
                .lifecycle
        };
        assert!(holds_exit(unattached(Lifetime::Ordinary), || false));
        assert!(
            !holds_exit(unattached(Lifetime::Ordinary), || true),
            "window closed"
        );
        let asked = std::cell::Cell::new(false);
        let overdue = || {
            asked.set(true);
            false
        };
        assert!(!holds_exit(unattached(Lifetime::Kept), overdue), "kept");
        assert!(!asked.get(), "a kept session's deadline was read");
    }

    /// A session at rest sleeps until its earliest deadline, not at all past
    /// one, and without a limit when it has none.
    #[test]
    fn a_resting_session_sleeps_until_its_earliest_deadline() {
        let seconds = Duration::from_secs;
        assert_eq!(earliest([None, None], seconds(5)), Duration::MAX);
        assert_eq!(earliest([Some(seconds(7)), None], seconds(5)), seconds(2));
        let both = [Some(seconds(9)), Some(seconds(6))];
        assert_eq!(earliest(both, seconds(5)), seconds(1));
        assert_eq!(earliest(both, seconds(8)), Duration::ZERO, "past");
    }

    #[test]
    fn an_ending_session_finishes_at_its_deadline_or_once_drained() {
        let now = climon2_platform::clock::epoch();
        let later = now + Duration::from_secs(1);
        assert!(!finished_at(None, now, || true), "not ending");
        assert!(!finished_at(Some(later), now, || false), "draining");
        assert!(finished_at(Some(later), now, || true), "drained early");
        assert!(finished_at(Some(now), now, || false), "deadline reached");
    }

    /// Final flushing is bounded to one further second after the session
    /// finishes: a connection that has not drained keeps it up until then,
    /// and no longer.
    #[test]
    fn final_flushing_lasts_one_further_second() {
        let finishing = climon2_platform::clock::epoch();
        let deadline = Some(flush_deadline(finishing));
        let almost = finishing + Duration::from_millis(999);
        assert!(!finished_at(deadline, almost, || false), "still flushing");
        let second = finishing + Duration::from_secs(1);
        assert!(finished_at(deadline, second, || false), "bound reached");
    }
}
