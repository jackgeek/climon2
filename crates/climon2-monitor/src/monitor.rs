//! The stepped monitor (ADR 0011): a whole monitor with no interface of its
//! own. One consumer thread owns it and steps it: a step takes the time and
//! returns the events since the last one, an [`Action`] asks something of
//! it, and its consumer reads rows, toasts and the selected session
//! straight from it. It discovers sessions off that thread, keeps one
//! passive client per live session, and once its first discovery pass's
//! clients are ready selects and acquires the first eligible row (#266).
use crate::{
    Greeting,
    action::{Action, Choice, Drive, Look, Paste as Part, Toasting},
    annotations::{self, Annotated},
    attention::{HostReport, Notice},
    cadence,
    clipboard::Clipboard,
    consumer::{self, Consumer},
    delete,
    discovery::{Discovery, Found},
    initial::Initial,
    machine::SessionAt,
    pressure,
    redial::Ending,
    registry::{self, ClientEvent, Kind, Offer, Recovery, Registry, Report, View},
    relayed::Relays,
    relays::{Paired, RelayView},
    remote::{Dialling, Heard, LinkClock, LinkState, Links, Remote, Standing},
    session::{Session, control, retained, selected, shown},
    shutdown::{self, Verdict},
    snapshot,
    subject::Subject,
    supervisor::{self, Context, Supervisor},
    terminal::{Authority, Control, Presentation, Request, Terminal},
    toast::{Timings, Toasts},
    unconfirmed,
};
use climon2_core::{
    SessionId,
    config::{MemoryLimits, MonitorConfig},
    layout::HomeLayout,
};
use climon2_discovery::{Batch, Incomplete, Outcome, Progress};
use climon2_embed::{admission, load::Load};
use climon2_link::{Advertisement, PublicKey};
use climon2_platform::runtime::RuntimeDirectory;
use climon2_vt::{
    Limits, Parser,
    view::{self as vt, Modes},
};
use std::{
    collections::BTreeMap,
    io, mem,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

/// The time, as the monitor's consumer gives it: the library never reads a
/// clock of its own while it is stepped.
pub trait Clock {
    /// Now, on the monotonic clock.
    fn now(&self) -> Instant;

    /// Now, as a date and time.
    fn wall(&self) -> SystemTime;

    /// A wait for `what` was looked at, at `now`, a reading of this clock,
    /// and its moment had not come. The system's clock lets it pass; a
    /// test's clock may keep a record, so that the test knows the wait was
    /// looked at, and kept, at the time it set.
    fn kept(&self, what: &'static str, now: Instant) {
        let _ = (what, now);
    }

    /// How long a wait with `left` to go on this clock waits before it
    /// reads the clock again: all of it on a clock that runs. A test's
    /// clock that stands still looks sooner, so the wait sees the test move
    /// it.
    fn look(&self, left: Duration) -> Duration {
        left
    }
}

/// The system's clocks.
pub struct System;

impl Clock for System {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
}

impl System {
    /// Waits `period` on the system's clock: the pause a consumer takes
    /// between two rounds when it has nothing else to wait on, such as the
    /// terminal interface's exit screen once its host has failed.
    pub fn pause(&self, period: Duration) {
        std::thread::sleep(period);
    }
}

/// What a monitor starts from. Nothing here is read from the process: a
/// test gives a monitor a home, a loader and a configuration of its own.
pub struct Inputs {
    /// The canonical climon2 home, whose sessions the monitor discovers.
    pub home: HomeLayout,
    /// Loads each session's exact-release client library.
    pub load: Load,
    pub config: MonitorConfig,
    /// The monitor's own enclosing session, which gets no row.
    pub own: Option<SessionId>,
    /// The log filter every client library is given.
    pub filter: String,
    /// Where the monitor's threads log.
    pub dispatch: tracing::Dispatch,
    /// The clock the relays' links run on: their keepalives, their silence
    /// and the waits before each redial (#504). A consumer gives the
    /// system's clock; a test can give one it moves itself.
    pub link_clock: Arc<dyn Clock + Send + Sync>,
    /// The clock the monitor's looks at its home's pairing store run on:
    /// one every quarter second, so that it follows a change within one
    /// second (#788). A consumer gives the system's clock; a test can give
    /// one it moves itself, to hold that second on it.
    pub look_clock: Arc<dyn Clock + Send + Sync>,
    /// The clock the client supervisor schedules by: admission intervals,
    /// retry backoffs, slow loads, unanswered starts and congestion. A
    /// consumer gives the system's clock; a test can give one it moves
    /// itself.
    pub schedule_clock: Arc<dyn Clock + Send + Sync>,
    /// The clock the shutdown deadline runs on, which the consumer steps
    /// its exit by ([`Monitor::waiting`]). A consumer gives
    /// [`crate::Shutdown`]; a test can give one it moves itself.
    pub shutdown_clock: Arc<dyn Clock + Send + Sync>,
    /// How long each toast's border draws and erases, holds and fades: the
    /// terminal interface gives its `tui.animation_ms` values (#859).
    pub toasts: Timings,
}

/// An effect on its consumer's device, or on the consumer's own state,
/// which the consumer delivers its own way.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    /// The host is to hear whether any connected session needs attention:
    /// the initial state, then each change.
    Attention(bool),
    /// How many connected sessions, local and remote, need attention: the
    /// initial count, then each change. It is more than none exactly while
    /// [`Event::Attention`] says so (#1504).
    AttentionCount(usize),
    /// The shown toast rings its one bell.
    Bell,
    /// An action selected a session: a consumer closes what it had open
    /// over the selection.
    Selected,
    /// `holder` was refused `id`: another holder shows that session, which
    /// is connected, and `holder` came to it by no choice of its user's
    /// (a choice takes it, #1368), or `holder` has parted. It changed
    /// nothing for either of them, and the session was sent
    /// nothing. A selection that fell to `id` because its row went away is
    /// left with none. A consumer with one holder never hears this.
    Refused { holder: HolderId, id: SessionAt },
    /// A confirmed Delete removed this row: the rows before and after it
    /// went, for a consumer to move its own highlight.
    Removed {
        id: SessionAt,
        before: Vec<View>,
        after: Vec<View>,
    },
    /// What a link action its consumer asked for came to (#512).
    Link(LinkNews),
    /// Bytes for the user's clipboard, exactly as a session copied them
    /// (#476): one whole copy the copy command pulled (ADR 0023), sent by
    /// nothing else. The monitor keeps none of it.
    Clipboard(Box<[u8]>),
    /// What a save of this session's annotations came to, or that another
    /// monitor changed them (#861).
    Annotations(SessionAt, Annotated),
    /// Canonical presentation bytes this session's model took after a
    /// restoration its consumer asked for ([`Monitor::restoration`]), in
    /// order (#1317): a fresh terminal fed the restoration and then these
    /// holds what the model holds, with nothing lost or repeated at the
    /// join.
    Presentation(SessionAt, Vec<u8>),
    /// Keys typed into this session, or text pasted, may not have arrived
    /// (#2114): its client ended, or failed them, before it said. The
    /// monitor never sends them again, since they may have arrived; the
    /// user is to be told.
    Unconfirmed(SessionAt),
    /// This session's model changed other than by taking bytes: a new
    /// restoration from its daemon replaced it whole, or it refused output
    /// part-way. The presentation since its last restoration stops, and a
    /// consumer that keeps a copy asks for a new one (#1317).
    Superseded(SessionAt),
    /// This session was not sent some of what the user typed, pasted or did
    /// with the mouse: its client had no room for it, or a paste was cut
    /// short. It is lost, and never sent later. [`Session::error`] says why,
    /// which a consumer that shows it always needs nothing else for.
    Unsent(SessionAt),
}

/// What a link action came to, as the links dialog tells its user.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LinkNews {
    /// A pairing succeeded.
    Paired(Paired),
    /// A pairing did not happen, and why: the relay was unreachable, had
    /// no invitation open, or the pairing failed (#474, item 7).
    Unpaired(String),
    /// A change to a remembered relay was made.
    Changed,
    /// A change to a remembered relay was refused, and why.
    Refused(String),
}

/// One wait during shutdown, and how long shutdown waits past its deadline
/// for the discovery pass to end.
pub const TICK: Duration = Duration::from_millis(20);

/// How long shutdown waits past its deadline for the supervisor's report
/// (owner decision on #455). The supervisor's last round ends at the
/// deadline, but its thread must still be scheduled to hand the report
/// over, which a loaded host can delay well past one tick; without the
/// report, every session's evidence is lost to "client supervisor
/// unfinished". The supervisor may also have read the shutdown command up
/// to one of its own ticks late, which only shortens its shutdown, never
/// moves its end. The grace costs time only while the report is late.
const HANDOVER: Duration = Duration::from_millis(200);

mod annotating;
mod attending;
mod choosing;
mod commands;
mod copying;
mod heard;
mod holder;
mod input;
mod leaving;
mod linking;
mod listing;
mod presenting;
mod reading;
mod recalling;
mod reserving;
mod sharing;
mod showing;
mod snapshotting;
mod succession;
mod toasting;

use holder::Holders;
pub use holder::{HolderId, Returning};
pub use reserving::Short;

/// The monitor: the rows it tracks, each session's terminal, the selection
/// and the toasts.
pub struct Monitor {
    registry: Registry,
    discovery: Discovery,
    /// The links to the relays this hub monitor remembers (#502).
    remote: Remote,
    supervisor: Supervisor,
    /// Who shows which session, and what is under way for each of them. A
    /// consumer with one view is one holder ([`HolderId::SOLE`]).
    holders: Holders,
    /// Initial selection, until a selection exists.
    initial: Initial,
    /// One terminal per session ID, kept for the whole run.
    terminals: BTreeMap<SessionAt, Terminal>,
    /// What bounds each terminal's model.
    model: Limits,
    /// The one vte parser every terminal's model is fed through (#166),
    /// counted once beside their footprints at startup.
    parser: Parser,
    /// The attention jump's notice that no session needs attention.
    notice: Notice,
    /// The attention state the host last heard.
    host_report: HostReport,
    toasts: Toasts,
    /// Each session's held clipboard copy and what copies do (#476).
    clipboard: Clipboard,
    /// The memory one pulled copy may take (`payload.clipboard_kib`),
    /// which `memory.total_bytes` always keeps room for.
    copy_allowance: usize,
    /// Each session's annotations (#861).
    annotations: annotations::Store,
    /// Client reports waiting to be applied, in fair turns within the work
    /// quanta (#119).
    work: cadence::Work<SessionAt, ClientEvent>,
    /// The memory budgets history is kept within (#119).
    memory: MemoryLimits,
    /// What the snapshots its consumer holds take of `memory.total_bytes`
    /// (#1318).
    snapshots: snapshot::Held,
    /// When each session was last inspected: painted selected.
    inspected: BTreeMap<SessionAt, Instant>,
    /// What its consumer has yet to deliver.
    events: Vec<Event>,
    /// The shutdown under way.
    leaving: Option<Leaving>,
}

/// A session under the authority it takes input with.
pub type Target = (SessionAt, Authority);

/// The target taking application input now, its modes, whether its
/// alternate screen is active and the columns and rows of its canvas that
/// its consumer shows.
pub struct Taking {
    pub target: Target,
    pub modes: Modes,
    pub alternate: bool,
    pub cols: u16,
    pub rows: u16,
}

/// A shutdown under way.
struct Leaving {
    /// The one deadline nothing restarts.
    deadline: Instant,
    /// The sessions the supervisor last said it waits for.
    waiting: Vec<SessionAt>,
    report: Option<shutdown::Report>,
}

impl Monitor {
    /// Starts discovery and the client supervisor.
    pub fn start(inputs: Inputs) -> io::Result<Self> {
        let Inputs {
            home,
            load,
            config,
            own,
            filter,
            dispatch,
            link_clock,
            look_clock,
            schedule_clock,
            shutdown_clock,
            toasts,
        } = inputs;
        let limits = &config.settings().limits;
        let links = Links::new(admission::link(&limits.library()));
        let clocks = (link_clock, look_clock);
        let remote = remote(&home, limits, clocks, &dispatch, links.clone())?;
        let relayed = (remote.streams(), links);
        let supervising = (load, filter, (schedule_clock, shutdown_clock));
        let supervisor = supervised(&home, supervising, &config, relayed, dispatch)?;
        let registry = registry(own, &remote);
        let discovery = Discovery::start(home, limits.discovery())?;
        let model = limits.model();
        let start = Duration::from_millis(limits.library().start_ms.into());
        Ok(Self {
            registry,
            discovery,
            remote,
            supervisor,
            holders: Holders::new(),
            initial: Initial::new(start),
            terminals: BTreeMap::new(),
            model: Limits {
                bytes: usize::try_from(model.bytes).unwrap_or(usize::MAX),
                history_rows: model.history_rows as usize,
                history_bytes: within(limits.memory().history_bytes_per_session),
            },
            parser: Parser::new(),
            notice: Notice::default(),
            host_report: HostReport::default(),
            toasts: Toasts::new(toasts),
            clipboard: Clipboard::new(limits.clipboard().bytes()),
            copy_allowance: within(limits.clipboard().pull_bytes()),
            annotations: annotations::Store::default(),
            work: work(limits.cadence()),
            memory: limits.memory(),
            snapshots: snapshot::Held::default(),
            inspected: BTreeMap::new(),
            events: Vec::new(),
            leaving: None,
        })
    }

    /// One step: applies what discovery and the supervisor reported since
    /// the last one, keeps history within its budgets, and cuts a paste
    /// whose target changed (spec #73, "Target changes"). Returns the
    /// events since the last step.
    pub fn step(&mut self, clock: &dyn Clock, consumer: &dyn Consumer) -> Vec<Event> {
        self.collect(clock, consumer);
        self.relieve();
        for holder in self.holders.ids() {
            let taking = self.taking_for(holder, consumer);
            self.cut(holder, taking.map(|taking| taking.target).as_ref());
        }
        self.events()
    }

    /// Does what its consumer asks at `now`, and returns the events that
    /// brought.
    pub fn act(&mut self, action: Action, now: Instant, consumer: &dyn Consumer) -> Vec<Event> {
        self.act_for(HolderId::SOLE, action, now, consumer)
    }

    /// [`Monitor::act`] for `holder`, whose session the action is about.
    pub fn act_for(
        &mut self,
        holder: HolderId,
        action: Action,
        now: Instant,
        consumer: &dyn Consumer,
    ) -> Vec<Event> {
        match action {
            Action::Choose(choice) => self.choose_row(holder, choice, now, consumer),
            Action::Drive(drive) => self.drive(holder, drive, consumer),
            Action::Look(look) => self.look(holder, look, now),
            changing => self.alter(changing),
        }
        self.events()
    }

    /// Changes a link, or a session's annotations.
    fn alter(&mut self, action: Action) {
        match action {
            Action::Link(linking) => self.link(linking),
            Action::Annotate(id, change) => self.annotate(id, change),
            _ => {}
        }
    }

    /// Selects a row, jumps to attention, or deletes a row.
    fn choose_row(
        &mut self,
        holder: HolderId,
        choice: Choice,
        now: Instant,
        consumer: &dyn Consumer,
    ) {
        match choice {
            Choice::Select(id) => self.enter(holder, id, now, consumer),
            Choice::Return(id) => self.come_back(holder, &id, consumer),
            Choice::Reopen(id) => self.reopen(holder, &id, consumer),
            other => self.choose_otherwise(holder, other, now, consumer),
        }
    }

    /// Jumps to attention, deletes a row, or copies.
    fn choose_otherwise(
        &mut self,
        holder: HolderId,
        choice: Choice,
        now: Instant,
        consumer: &dyn Consumer,
    ) {
        match choice {
            Choice::Jump => self.jump(holder, now, consumer),
            Choice::Delete(id) => self.delete(&id),
            _ => self.copy(holder, now, consumer),
        }
    }

    /// Takes control of the selected session, keeps its size, or gives it
    /// what the user typed or did over it.
    fn drive(&mut self, holder: HolderId, drive: Drive, consumer: &dyn Consumer) {
        match drive {
            Drive::TakeControl => self.take_control(holder, consumer),
            Drive::Resize => self.resize(consumer),
            typed => self.give(holder, typed, consumer),
        }
    }

    /// Scrolls the selected session's history, asks the toast queue at
    /// `now`, or defers the selected session's acknowledgement.
    fn look(&mut self, holder: HolderId, look: Look, now: Instant) {
        match look {
            Look::Scroll(rows) => self.scroll(holder, rows),
            Look::Toast(toasting) => self.toast(holder, toasting, now),
            Look::Acknowledge => self.defer_acknowledgement(holder),
        }
    }

    /// Dismisses the shown toast, or hands it back to the queue, at `now`
    /// (#859), for `holder`'s view (#1319), or queues another.
    fn toast(&mut self, holder: HolderId, toasting: Toasting, now: Instant) {
        self.withdraw(holder, &toasting, now);
        self.raise(holder, toasting);
    }

    /// Takes the shown toast from `holder`'s view when `toasting` asks for
    /// that: dismissed, or back in the queue.
    fn withdraw(&mut self, holder: HolderId, toasting: &Toasting, now: Instant) {
        match toasting {
            Toasting::Dismiss => self.toasts.dismiss_in(holder, now),
            Toasting::Requeue => self.toasts.requeue_in(holder, now),
            _ => {}
        }
    }

    /// Queues the toast that says input typed into `id` may not have
    /// arrived, for `holder`'s view, while `id` has a row to name it by.
    fn doubt(&mut self, holder: HolderId, id: SessionAt) {
        if let Some(label) = self.registry.label(&id) {
            self.toasts.unconfirmed_in(holder, id, label);
        }
    }

    /// Queues the toast `toasting` asks for, if any: a link toast for every
    /// view, an announcement for those it names, or one for `holder`'s own.
    fn raise(&mut self, holder: HolderId, toasting: Toasting) {
        match toasting {
            Toasting::Link(machine, state) => self.toasts.link(machine, state),
            Toasting::Announce(views, text) => self.toasts.announcement(&views, text),
            own => self.raise_in(holder, own),
        }
    }

    /// Queues the toast `toasting` asks for in `holder`'s view alone, if any:
    /// a notice, or one about input that may not have arrived.
    fn raise_in(&mut self, holder: HolderId, toasting: Toasting) {
        match toasting {
            Toasting::Notice(kind, text) => self.toasts.notice_in(holder, kind, text),
            Toasting::Unconfirmed(id) => self.doubt(holder, id),
            _ => {}
        }
    }

    /// A barrier for tests (#1704): how many commands this monitor has given
    /// its client supervisor, once every request an open client accepted
    /// has been answered and every report a step took in has been
    /// processed; none while any is in flight. Two readings with a round
    /// between that give the same count mean that round gave nothing new
    /// and took in every answer to what came before: nothing it caused is
    /// still to be written, heard or answered. The monitor never reads it
    /// itself; it waits for the supervisor thread's reply.
    pub fn answered(&self) -> Option<u64> {
        let answered = self.work.idle() && self.supervisor.answered();
        answered.then(|| self.supervisor.given())
    }

    /// The runtime directory this monitor uses: the one `runtime.directory`
    /// names, else climon2's own for its home (#134).
    pub fn runtime(&self) -> &std::path::Path {
        self.supervisor.runtime()
    }

    /// Every remembered relay, as the links dialog lists it (#512).
    pub fn relays(&self) -> Vec<RelayView> {
        self.remote.listed()
    }

    /// While this monitor cannot read its pairing store, what the links
    /// dialog says of it: the file and the error (#789).
    pub fn store_notice(&self) -> Option<String> {
        self.remote.notice()
    }

    /// Where the link to the relay with `relay`'s key stands, while the
    /// monitor dials it (#504).
    pub fn link_state(&self, relay: &PublicKey) -> Option<LinkState> {
        self.remote.state(relay)
    }

    /// The selector's status strip while its consumer highlights
    /// `highlighted` (#511): none while the monitor remembers no relay.
    pub fn strip(&self, highlighted: Option<&SessionAt>) -> Option<String> {
        let relay = highlighted.and_then(|id| id.machine.relay());
        self.remote.strip(relay.as_ref())
    }

    /// What its consumer has yet to deliver, taken.
    fn events(&mut self) -> Vec<Event> {
        let terminals = self.terminals.iter_mut();
        let unsent = terminals.filter_map(|(id, terminal)| {
            let unsent = terminal.take_unsent();
            unsent.then(|| Event::Unsent(id.clone()))
        });
        self.events.extend(unsent);
        mem::take(&mut self.events)
    }

    /// Before its consumer paints a frame at `now`: the toasts advance, and
    /// each terminal learns whether this frame shows its applied
    /// restoration, so its control and input readiness are in force once
    /// this frame comes due, even when its draw waits (#419). While a
    /// consumer's modal is open, every pending attention episode that was
    /// never toasted is eligible (spec #73, "Toast eligibility").
    pub fn frame(&mut self, now: Instant, consumer: &dyn Consumer) {
        let shown = self.holders.selections().cloned();
        self.inspected.extend(shown.map(|id| (id, now)));
        self.menus(consumer);
        let fits = |view, toast: &_| consumer::view(consumer, view).fits(toast);
        self.toasts.advance_in(now, fits);
        self.mark_shown(consumer);
        self.synchronise(consumer);
    }

    /// The shown toast, by when it began, while the frame its consumer
    /// paints at `now` shows its full title for the first time: once that
    /// frame is out, its consumer says so ([`Monitor::titled`]).
    pub fn titling(&self, now: Instant, consumer: &dyn Consumer) -> Option<Instant> {
        let shown = self.toasts.shown();
        let placed = shown.is_some_and(|toast| consumer.fits(toast));
        self.toasts.titling(now, placed)
    }

    /// While a menu is open, or anything else takes the user's focus from
    /// the canvas (`Presence::attended`), every pending attention episode
    /// that was never toasted is eligible (spec #73, "Toast eligibility"):
    /// one first seen while viewed toasts as a menu opens, and the toasts'
    /// ledger keeps any from toasting twice. A session a holder shows
    /// follows that holder's view, and any other follows every view.
    fn menus(&mut self, consumer: &dyn Consumer) {
        for (id, news) in self.registry.pending() {
            if self.holders.overlooks(&id, consumer) {
                self.announce(&id, news, false);
            }
        }
    }

    /// Hands `id`'s `news` to the toasts, with its label and whether this
    /// monitor viewed it when it arrived: only its holder's view can have,
    /// and the toast is for every other one (#1319).
    fn announce(&mut self, id: &SessionAt, news: registry::News, viewed: bool) {
        let label = self.registry.label(id).unwrap_or_default();
        let viewer = self.holders.showing(id).filter(|_| viewed);
        self.toasts.announced(id, news, label, viewer);
    }

    /// Once a frame showing the full title of the toast that began at
    /// `toast` has been written to its consumer's device, at `now`, the
    /// toast's hold starts and, for an attention or final outcome toast, its
    /// one bell is reported, unless it was dismissed first (owner decision on #115, 2026-11-17;
    /// docs/for-humans/protocol/monitor-host/bell.md). Whether it rings is
    /// the consumer's saved choice (#618).
    pub fn titled(&mut self, toast: Instant, now: Instant) -> Vec<Event> {
        self.titled_for(HolderId::SOLE, toast, now)
    }

    /// Once a frame is painted (spec #73, "Viewing, focus, acknowledgement
    /// and host signals"; #114): each daemon hears whether the monitor
    /// views its session, a deferred acknowledgement is submitted once its
    /// target is viewed, after that viewing was submitted (Set viewing is
    /// coalesced, so it can lag the frame: owner decision on #114), and the
    /// host hears whether any connected session needs attention, and how
    /// many do.
    pub fn painted(&mut self, consumer: &dyn Consumer) -> Vec<Event> {
        let holders = self.holders.ids();
        for holder in &holders {
            self.reacknowledge(*holder);
        }
        let views = holders.iter().map(|holder| self.viewed(*holder, consumer));
        let viewed: Vec<Option<SessionAt>> = views.map(Option::<&_>::cloned).collect();
        self.report_viewing(&viewed);
        for (holder, viewed) in holders.into_iter().zip(viewed) {
            let reported = viewed.and_then(|id| self.terminals.get(&id));
            let viewing = reported.is_some_and(Terminal::viewing_reported);
            self.acknowledge(holder, viewing, consumer);
        }
        let needing = self.registry.needing_attention();
        self.events.extend(self.host_report.report(needing));
        self.events()
    }

    /// Tells each session's client whether it is among the ones `viewed`.
    fn report_viewing(&mut self, viewed: &[Option<SessionAt>]) {
        for (id, terminal) in &mut self.terminals {
            let views = viewed.iter().flatten().any(|viewed| viewed == id);
            if let Some(request) = terminal.viewing(views) {
                self.supervisor.request(id, request);
            }
        }
    }

    /// What each terminal owes its application before the frame: the end
    /// marker of a paste cut short ([`Terminal::paste_end`]), the keys kept
    /// for a resize's restoration ([`Terminal::kept_input`]), then
    /// application focus (spec #73, "Application focus"). The selected
    /// session is focused while it has the user's focus in its consumer
    /// (`Presence::attended`) and its consumer's window has focus; every
    /// other is not. Each ready controller with
    /// `focus-v1` is told of each change once, a newly ready one of the
    /// current desire.
    fn synchronise(&mut self, consumer: &dyn Consumer) {
        for (id, terminal) in &mut self.terminals {
            let desired = self.holders.focuses(id, consumer);
            terminal.paste_lapses();
            let owed = [
                terminal.paste_end(),
                terminal.kept_input(),
                terminal.focus(desired),
            ];
            for request in owed.into_iter().flatten() {
                self.supervisor.request(id, request);
            }
        }
    }

    /// Only a terminal whose holder's view shows its canvas is shown.
    fn mark_shown(&mut self, consumer: &dyn Consumer) {
        for (id, terminal) in &mut self.terminals {
            terminal.painted(self.holders.shows(id, consumer));
        }
    }

    /// `id`'s terminal, created the first time it is needed.
    fn terminal(&mut self, id: &SessionAt) -> &mut Terminal {
        terminal(&mut self.terminals, self.model, id)
    }

    /// Submits `request` through `id`'s client, if there is one.
    fn request(&self, id: &SessionAt, request: Option<Request>) {
        if let Some(request) = request {
            self.supervisor.request(id, request);
        }
    }

    /// Resize goes only to a selected controller, at the size its own
    /// holder's view can show it, and only while that has room for one.
    /// Control owed since the session's client opened is asked for first
    /// ([`Terminal::due`], #1963).
    fn resize(&mut self, consumer: &dyn Consumer) {
        for (id, desire) in self.holders.sizes(consumer) {
            let due = self.terminal(&id).due();
            self.request(&id, due);
            let request = self.terminal(&id).resize(desire);
            self.request(&id, request);
        }
    }

    /// The control the monitor holds over `id`.
    fn control(&self, id: &SessionAt) -> Control {
        control(self.terminals.get(id))
    }

    /// Applies a client's control and display report to its terminal,
    /// submitting the Ready that follows an applied restoration, then
    /// keeps the selected controller's size. An update the terminal's model
    /// refused drops the session's client, to be retried passively, while
    /// its last safe content stays read-only (#119). A session that is not
    /// shown is yielded at once if the report made its client an
    /// attachment, as a promotion does (ADR 0019).
    fn present(&mut self, id: &SessionAt, presentation: Presentation, consumer: &dyn Consumer) {
        if let Presentation::Answered(Request::Yield, Err(declined)) = &presentation {
            tracing::warn!(session = %id.id, why = %declined.why, waits = declined.full, "yield not accepted");
        }
        let terminal = terminal(&mut self.terminals, self.model, id);
        let ready = terminal.present(&mut self.parser, presentation);
        if let Some(why) = terminal.take_rejection() {
            self.supervisor.drop_client(id.clone(), why);
        }
        self.presented(id);
        self.request(id, ready);
        if self.holders.showing(id).is_none() {
            self.leave(id);
        }
        self.resize(consumer);
    }

    /// Keeps history within its budgets (#119): each session's within
    /// `memory.history_bytes_per_session`, shortening its own, then all
    /// histories together within `history_bytes_total` and everything the
    /// monitor tracks within `total_bytes`, shortening caches in the
    /// pressure order ([`pressure::order`]). No cache ever gives up the
    /// chunk holding its newest page.
    fn relieve(&mut self) {
        self.relieve_beside(0);
    }

    /// [`Self::relieve`], with `more` bytes taken of `total_bytes`.
    fn relieve_beside(&mut self, more: usize) {
        let budgets = pressure::Budgets {
            per_session: within(self.memory.history_bytes_per_session),
            histories: within(self.memory.history_bytes_total),
            total: within(self.memory.total_bytes),
        };
        let caches = self.caches();
        let unmodelled = self.unmodelled().saturating_add(more);
        pressure::relieve(&mut self.terminals, &caches, unmodelled, budgets);
    }

    /// What the monitor tracks of `memory.total_bytes` beside the models:
    /// the one parser, every unapplied report, every admitted reservation
    /// (#120), the room for one pulled copy (#1273), the snapshots its
    /// consumer holds (#1318) and what its consumer reserved (#1384).
    fn unmodelled(&self) -> usize {
        let reserved = within(self.supervisor.reserved());
        let backlog = self.supervisor.backlog();
        [
            Parser::BYTES,
            backlog,
            reserved,
            self.copy_allowance,
            self.snapshots.bytes(),
            within(self.supervisor.consumers()),
        ]
        .into_iter()
        .sum()
    }

    /// Every terminal's cache as the pressure policy sees it.
    fn caches(&self) -> Vec<pressure::Cache<SessionAt>> {
        let cache = |id: &SessionAt| {
            let selected = self.holders.selections().find(|each| *each == id);
            let inspected = self.inspected.get(id).copied();
            cache(id, self.registry.kind(id), selected, inspected)
        };
        self.terminals.keys().map(cache).collect()
    }

    /// The rows, in the order a selector lists them, each with its
    /// annotations.
    pub fn rows(&self) -> Vec<View> {
        let mut rows = self.registry.rows();
        for row in &mut rows {
            row.annotations = self.annotations.values(&row.id);
        }
        rows
    }

    /// The selected session.
    pub fn selected(&self) -> Option<&SessionAt> {
        self.selected_for(HolderId::SOLE)
    }

    /// The session `holder` selected, whether it holds it or only reads it
    /// (#1315).
    pub fn selected_for(&self, holder: HolderId) -> Option<&SessionAt> {
        self.holders.get(holder)?.selected()
    }

    /// The authority the selected session's control period and restoration
    /// hold, if any: a change is a target change.
    pub fn authority(&self) -> Option<Authority> {
        self.authority_for(HolderId::SOLE)
    }

    /// [`Monitor::authority`] of the session `holder` selected; none for
    /// one it only reads.
    pub fn authority_for(&self, holder: HolderId) -> Option<Authority> {
        self.holds(holder)
            .and_then(|id| self.terminals.get(id))
            .and_then(Terminal::authority)
    }

    /// The selected session as `rows` list it now, with what its canvas
    /// shows.
    pub fn session<'a>(&'a self, rows: &'a [View]) -> Option<Session<'a>> {
        self.session_for(HolderId::SOLE, rows)
    }

    /// [`Monitor::session`] of the session `holder` selected. One it only
    /// reads (#1315) is shown at its own position in its history, and as
    /// the take control screen while it is connected.
    pub fn session_for<'a>(&'a self, holder: HolderId, rows: &'a [View]) -> Option<Session<'a>> {
        let row = self
            .selected_for(holder)
            .and_then(|id| rows.iter().find(|row| &row.id == id))?;
        let shown = shown(&self.registry, &row.id)?;
        let session = selected(row, shown, self.terminals.get(&row.id));
        Some(self.as_read(holder, session))
    }

    /// The selected session's read-only history, while its consumer paints
    /// it (`Presence::painted`, #116).
    pub fn history(&self, consumer: &dyn Consumer) -> Option<vt::View<'_>> {
        self.history_for(HolderId::SOLE, consumer)
    }

    /// [`Monitor::history`] of the session `holder` selected, while its
    /// view paints it. One it only reads (#1315) is at its own position,
    /// and a finished one is offered to it too.
    pub fn history_for(&self, holder: HolderId, consumer: &dyn Consumer) -> Option<vt::View<'_>> {
        let view = consumer::view(consumer, holder);
        let record = self.holders.get(holder)?;
        let id = record.painted(view)?;
        if record.reads().is_some() {
            return self.read_by(holder);
        }
        let shown = shown(&self.registry, id)?;
        retained(shown.kind, shown.finished, self.terminals.get(id))
    }

    /// Whether `id` has a row.
    pub fn listed(&self, id: &SessionAt) -> bool {
        self.registry.kind(id).is_some()
    }

    /// What a Delete of `id`'s row would do now, unless one is already
    /// under way or it has no row.
    pub fn offer(&self, id: &SessionAt) -> Option<Offer> {
        self.registry.offer(id)
    }

    /// Why the latest Delete of `id`'s row ended no session, if it did not:
    /// it was refused, and is offered again, or its outcome is not known
    /// and it is still under way.
    pub fn undeleted(&self, id: &SessionAt) -> Option<&str> {
        self.registry.error(id)
    }

    /// Why the latest discovery pass was incomplete, if it was.
    pub fn incomplete(&self) -> Option<&str> {
        self.registry.incomplete()
    }

    /// The startup progress while the initial collection lasts (#266).
    pub fn progress(&self) -> Option<String> {
        let progress = self.initial.progress(&self.registry);
        progress.map(|progress| progress.to_string())
    }

    /// Whether the initial collection ended with sessions still starting.
    pub fn late(&self) -> bool {
        self.initial.late(&self.registry)
    }

    /// What the monitor says at `now`: that the copy command's pull is
    /// still arriving, once it has been for a second (ADR 0023); else the
    /// newest notice while it shows, as the attention jump's that no
    /// session needs attention or how the copy command ended.
    pub fn notice(&self, now: Instant) -> Option<&str> {
        if self.clipboard.fetching(now) {
            return Some(crate::clipboard::FETCHING);
        }
        self.notice.text(now)
    }

    /// Its consumer says `text` at `now`, as a notice: what came of an act
    /// only the consumer can finish, as writing a copy to the user's
    /// clipboard ([`Event::Clipboard`]).
    pub fn notify(&mut self, now: Instant, text: &'static str) {
        self.notice.say(now, text);
    }

    /// Its consumer shares a tip, `text`, to hold for `hold`: the one toast
    /// that gives way to every other ([`Toasts::tip`], #2082).
    pub fn tip(&mut self, text: String, hold: Duration) {
        self.toasts.tip(text, hold);
    }

    /// The toasts, for a consumer to place and draw the shown one.
    pub fn toasts(&self) -> &Toasts {
        &self.toasts
    }
}

/// A registry that names every relay `remote` remembers, and never lists
/// `own`.
fn registry(own: Option<SessionId>, remote: &Remote) -> Registry {
    let mut registry = Registry::new(own);
    for known in remote.relays() {
        registry.relay(known.key, known.name.clone());
    }
    registry
}

/// The session IDs of `rows`, in order.
fn ids(rows: &[View]) -> Vec<&SessionAt> {
    rows.iter().map(|row| &row.id).collect()
}

/// What a row event means for the session's terminal: the view freezes at
/// the command's final result, and control ends with the client.
fn ending(event: &ClientEvent) -> Option<Presentation> {
    match event {
        ClientEvent::Report(Report::Final(_)) => Some(Presentation::Final),
        ClientEvent::Ended | ClientEvent::Unavailable(_) => Some(Presentation::Ended),
        _ => None,
    }
}

/// `id`'s terminal in `terminals`, created with `model` the first time it
/// is needed.
fn terminal<'a>(
    terminals: &'a mut BTreeMap<SessionAt, Terminal>,
    model: Limits,
    id: &SessionAt,
) -> &'a mut Terminal {
    terminals
        .entry(id.clone())
        .or_insert_with(|| Terminal::new(model))
}

/// What the supervisor's instances share, from the started configuration.
/// Starts the supervisor, which runs local sessions and the relayed
/// streams in `relayed`, in the context the configuration gives it.
/// What the client supervisor runs with but the monitor's home and
/// configuration: its loader, its log filter, and the clocks it schedules
/// and keeps the shutdown deadline by.
type Supervising = (
    Load,
    String,
    (Arc<dyn Clock + Send + Sync>, Arc<dyn Clock + Send + Sync>),
);

fn supervised(
    home: &HomeLayout,
    supervising: Supervising,
    config: &MonitorConfig,
    relayed: (Relays, Links),
    dispatch: tracing::Dispatch,
) -> io::Result<Supervisor> {
    Supervisor::start(context(home, supervising, config, relayed)?, dispatch)
}

fn context(
    home: &HomeLayout,
    (load, filter, (clock, deadlines)): Supervising,
    config: &MonitorConfig,
    (relays, links): (Relays, Links),
) -> io::Result<Context> {
    let limits = &config.settings().limits;
    let runtime = RuntimeDirectory::configured(home.root(), config.runtime())?;
    let lanes = limits.lanes();
    Ok(Context {
        load,
        home: home.clone(),
        runtime: runtime.path().to_owned(),
        escape: config.escape_prefix(),
        take_control: Some(config.take_control_key()),
        limits: limits.library(),
        filter,
        lanes,
        shutdown: Duration::from_millis(lanes.shutdown_ms.into()),
        retry: limits.retry(),
        first: first_identifiers(),
        admission: limits.admission(),
        outside: crate::startup::OUTSIDE.bytes,
        consumer: Arc::default(),
        links,
        relays,
        clock,
        deadlines,
    })
}

/// Where the monitor's identifiers start: as test hooks ask (LIM-05).
#[cfg(feature = "test-hooks")]
fn first_identifiers() -> supervisor::Identifiers {
    crate::hooks::identifiers(supervisor::Identifiers::default())
}

/// Where the monitor's identifiers start: connection generations at 1,
/// request IDs after Open's.
#[cfg(not(feature = "test-hooks"))]
fn first_identifiers() -> supervisor::Identifiers {
    supervisor::Identifiers::default()
}

/// `id`'s cache as the pressure policy sees it, its session of `kind`
/// with `selected` selected: it yields to other sessions unless its session
/// is connected, and yields last if it is the selected one.
fn cache(
    id: &SessionAt,
    kind: Option<Kind>,
    selected: Option<&SessionAt>,
    inspected: Option<Instant>,
) -> pressure::Cache<SessionAt> {
    pressure::Cache {
        key: id.clone(),
        retained: kind != Some(Kind::Connected),
        selected: selected == Some(id),
        inspected,
    }
}

/// A byte budget as a `usize`, saturating.
fn within(budget: u64) -> usize {
    usize::try_from(budget).unwrap_or(usize::MAX)
}

/// Client work in fair turns within the `ui` quanta.
fn work(cadence: climon2_core::config::Cadence) -> cadence::Work<SessionAt, ClientEvent> {
    let millis = |quantum: u32| Duration::from_millis(quantum.into());
    cadence::Work::new(
        millis(cadence.client_quantum_ms),
        millis(cadence.background_quantum_ms),
    )
}

/// Why a pass was incomplete, as the monitor shows it; `None` when complete.
fn incomplete(progress: &Progress) -> Option<String> {
    match progress {
        Progress::Complete => None,
        Progress::Incomplete(Incomplete::Deadline) => {
            tracing::warn!("discovery pass incomplete at its deadline");
            Some("the pass deadline passed".into())
        }
        Progress::Incomplete(Incomplete::Inaccessible(error)) => {
            tracing::warn!(%error, "discovery pass incomplete");
            Some(format!("cannot list sessions: {error}"))
        }
    }
}

/// Records this monitor's greeting and starts the remote side, which
/// dials each paired relay with it on `clocks`, the links' and the looks'.
fn remote(
    home: &HomeLayout,
    limits: &climon2_core::config::Limits,
    clocks: (LinkClock, LinkClock),
    dispatch: &tracing::Dispatch,
    links: Links,
) -> io::Result<Remote> {
    let greeting = Greeting::starting(limits.library().wire_frame_bytes);
    tracing::dispatcher::with_default(dispatch, || greeting.record());
    let dialling = Dialling {
        greeting,
        retry: limits.retry(),
    };
    Remote::start(home, dialling, clocks, dispatch, links)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// History budgets under aggregate pressure (pure supplement, #119):
    /// a terminal's cache yields to other sessions only while its session is
    /// not connected (unconnected, retained or no longer listed), and yields
    /// last only while its session is the selected one.
    #[test]
    fn only_a_disconnected_cache_yields_and_only_the_selected_one_yields_last() {
        let id = SessionAt::local("0d5c0000-0000-4000-8000-000000000001".parse().unwrap());
        let other = SessionAt::local("0d5c0000-0000-4000-8000-000000000002".parse().unwrap());
        let inspected = Some(climon2_platform::clock::epoch());
        let kinds = [
            (Some(Kind::Connected), false),
            (Some(Kind::Unconnected), true),
            (Some(Kind::Retained), true),
            (None, true),
        ];
        for (kind, retained) in kinds {
            for (selected, last) in [(Some(&id), true), (Some(&other), false), (None, false)] {
                let seen = cache(&id, kind, selected, inspected);
                assert_eq!(seen.key, id);
                assert_eq!(seen.inspected, inspected);
                assert_eq!(
                    (seen.retained, seen.selected),
                    (retained, last),
                    "{kind:?}, selected {selected:?}"
                );
            }
        }
    }
}
