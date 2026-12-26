//! The session registry (spec #73, "Session registry"): pure, and the single
//! owner of row state. Discovery outcomes and client events are its inputs,
//! with the time the monitor observed them; it decides which sessions need a
//! client and what each row shows. Rows are keyed by machine and full
//! session ID, which is never shown. A relay's advertisement adds, replaces
//! and withdraws its remote rows (#502); each gets its client through a
//! session stream (#503), as a local row gets its client.
use crate::{
    down::Label,
    machine::{Machine, SessionAt},
    state::SessionState,
    subject::Subject,
    terminal::Presentation,
};
use climon2_core::{SessionId, metadata::SessionMetadata};
use climon2_embed::instance::Declined;
use climon2_link::{PublicKey, Session};
use std::{
    borrow::Cow,
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
    time::SystemTime,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

mod detail;
pub use detail::Detail;

/// What one discovery probe found about a session with valid metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Found {
    Live,
    /// Neither proven live nor proven ended.
    Uncertain,
    /// Definitively stale: the daemon is provably gone.
    Stale,
}

/// What a session's passive client reported.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ClientEvent {
    /// Monitor Open succeeded, selecting `status-v1` or not.
    Opened { status: bool },
    /// A remote session's relay found it with a controller, or not, when
    /// it started this client (#505): the first thing the client says.
    Controlled(bool),
    /// A remote session's relay ended this client's stream because it fell
    /// behind (#2139), its link still up: the last thing the client says
    /// before its end.
    FellBehind,
    /// The session waits for, or a passive retry started, a fresh client.
    Starting,
    /// The session is resource-blocked (#120): admission cannot reserve
    /// its client, or its release, yet; with why.
    AwaitingResources(String),
    /// Its release has been loading longer than `deadlines.load_ms`.
    LoadingSlowly,
    /// Whether the client that is over is retried.
    Recovery(Recovery),
    /// The client cannot serve this session, with why.
    Unavailable(String),
    /// The connected client's connection ended.
    Ended,
    /// What the daemon reported about its session.
    Report(Report),
    /// Control and display, for the session's terminal: never row state.
    Presentation(Presentation),
    /// A request's answer, matched to its request by the supervisor.
    Answer(u64, Answer),
    /// The client ended with typed input unanswered (#2114): never row
    /// state.
    Unanswered,
    /// A confirmed Delete's Kill was refused, or its outcome is unknown
    /// (#117).
    Termination(Termination),
    /// A confirmed Delete is done: the session is definitively terminated,
    /// known final or proven gone, and its client is cleaned up and joined,
    /// so its row is dismissed (#117).
    Removed,
    /// What the session said of its clipboard copy (#476, ADR 0023): a
    /// notice, a pull's answer or its bytes. Never row state.
    Copy(crate::clipboard::Heard),
    /// What the session reported of its annotations (#861): never row
    /// state.
    Annotations(crate::annotations::Annotating),
}

/// A request's answer, as the library reported it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Answer {
    pub(crate) verdict: Verdict,
    /// The command's final outcome the answer carries: a Kill's
    /// termination result, or a known-final rejection.
    pub(crate) ended: Option<Outcome>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Verdict {
    Accepted,
    /// Refused without effect, with why.
    Rejected(Declined),
    /// Failed or indeterminate: it may have had effects, with why.
    Uncertain(String),
}

impl Answer {
    /// Accepted, or why not: what a request other than Kill learns.
    pub(crate) fn result(self) -> Result<(), Declined> {
        match self.verdict {
            Verdict::Accepted => Ok(()),
            Verdict::Rejected(declined) => Err(declined),
            Verdict::Uncertain(why) => Err(why.into()),
        }
    }
}

/// What became of a confirmed Delete's Kill short of its session's end
/// (#117).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Termination {
    /// Refused without effect: the row stays, no longer pending.
    Refused(String),
    /// Failed or lost: the row stays pending until its outcome is learned
    /// passively; the Kill is never sent again.
    Unconfirmed(String),
}

/// What Delete offers for a row (selector document, "Delete: terminate and
/// remove").
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Offer {
    TerminateAndRemove,
    /// The session is already final, or proven gone (owner decision on
    /// #116): nothing is left to terminate.
    Remove,
}

impl Offer {
    /// What the button that confirms it says, in every monitor.
    pub fn label(self) -> &'static str {
        match self {
            Self::TerminateAndRemove => "Terminate and remove",
            Self::Remove => "Remove",
        }
    }
}

/// A confirmed Delete under way, as its row shows it: the row keeps the
/// ordering group it had then and the time it sorted by, whatever becomes
/// of its session, until it goes or the Delete fails (ST-17, ST-18; #2078).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Deleting {
    state: SessionState,
    group: Group,
    at: SystemTime,
}

impl Deleting {
    /// The Delete under way once `offer` is confirmed on a row that sorts
    /// by `at` in `group`.
    fn of(offer: Offer, group: Group, at: SystemTime) -> Self {
        let state = match offer {
            Offer::TerminateAndRemove => SessionState::Terminating,
            Offer::Remove => SessionState::Removing,
        };
        Self { state, group, at }
    }
}

/// Where recovery of a row's lost or failed client stands (spec #73,
/// Client supervisor, "Recovery").
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Recovery {
    /// A passive retry is scheduled or running, after this diagnostic.
    Retrying(String),
    /// Recovery stopped for good: rejected permanently, with why.
    Rejected(String),
    /// Discovery proved the session's daemon gone, so nothing retries it
    /// (owner decision on #116, 2026-11-16).
    Gone,
}

/// The top row's error slot for a row whose release is loading slowly
/// (owner decision on #120, 2026-11-16).
const LOADING_SLOWLY: &str = "library loading slowly";

/// What a daemon reports about its session over a connected client.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Report {
    /// The daemon title: `None` when unset or unsupported.
    Title(Option<String>),
    /// The Initial metadata knew no final outcome: the row is seen running
    /// (owner decision on #115).
    Unfinished,
    /// The effective status changed, or the Initial metadata reported it.
    Status(Status),
    /// The command's final outcome is known.
    Final(Final),
}

/// A session's effective status that is not final, as its daemon reports
/// it through `status-v1`, in ordering-group order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum State {
    NeedsAttention,
    Acknowledged,
    Running,
    Idle,
}

impl State {
    fn state(self) -> SessionState {
        match self {
            Self::NeedsAttention => SessionState::NeedsAttention,
            Self::Acknowledged => SessionState::Acknowledged,
            Self::Running => SessionState::Running,
            Self::Idle => SessionState::Idle,
        }
    }
}

/// The daemon's effective status, with the daemon's stored time of its last
/// effective change: never the time the monitor heard it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Status {
    pub(crate) state: State,
    pub(crate) changed: SystemTime,
    /// The attention episode it belongs to, if any.
    pub(crate) episode: Option<u64>,
}

impl Status {
    /// The episode of a status that needs attention.
    fn attention(self) -> Option<u64> {
        self.episode.filter(|_| self.state == State::NeedsAttention)
    }
}

/// What a report announces to toasts (#115), and the identity toasts
/// deduplicate it by within its session: an attention episode, or the one
/// final outcome.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum News {
    Attention(u64),
    /// The final outcome, which succeeded (exit zero) or failed (#859:
    /// its toast's border says which).
    Final {
        succeeded: bool,
    },
}

/// The largest exit code shown in decimal: every Unix status, and every
/// Windows one but an NTSTATUS, whose high bit is set.
const LARGEST_DECIMAL_EXIT: u32 = 0x7FFF_FFFF;

/// The command's authoritative result: exit 143 is not signal 15.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Outcome {
    Exit(u32),
    Signal(u32),
}

impl Outcome {
    /// Its ordering group and display status: Succeeded for exit zero
    /// (`completed`), otherwise Failed with the exact code or signal. An
    /// exit code with its high bit set, which only Windows gives, is an
    /// NTSTATUS such as `0xC000013A` and shows in hexadecimal, as Windows
    /// documents it (#658).
    fn shown(self) -> (Group, Labelled) {
        let failed = |state: SessionState, number: u32| Labelled {
            state,
            text: format!("{}{number})", state.text()),
        };
        match self {
            Self::Exit(0) => (Group::Completed, SessionState::Succeeded.into()),
            Self::Exit(code) if code > LARGEST_DECIMAL_EXIT => (
                Group::Failed,
                Labelled {
                    state: SessionState::FailedExit,
                    text: format!("Failed (0x{code:08X})"),
                },
            ),
            Self::Exit(code) => (Group::Failed, failed(SessionState::FailedExit, code)),
            Self::Signal(number) => (Group::Failed, failed(SessionState::FailedSignal, number)),
        }
    }
}

/// A definitive final outcome, with the daemon's terminal status change time
/// when it reported one (only with `status-v1`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Final {
    pub(crate) outcome: Outcome,
    pub(crate) changed: Option<SystemTime>,
}

/// A row's status label and the state it shows.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Labelled {
    state: SessionState,
    text: String,
}

impl From<SessionState> for Labelled {
    /// The label of a state whose text is all of it.
    fn from(state: SessionState) -> Self {
        Self {
            state,
            text: state.text().to_owned(),
        }
    }
}

/// The ordering groups, in order (spec #73, Session registry, Ordering).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Group {
    Status(State),
    Failed,
    Completed,
    /// Not connected, or connected with no current status.
    Disconnected,
}

/// Whether the row has a client, and how far it got.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Connection {
    /// No client: discovery has not proven the session live.
    None,
    Starting,
    /// Starting, its release loading slowly.
    LoadingSlowly,
    /// Resource-blocked, awaiting its client, with why (#120).
    AwaitingResources(String),
    Connected {
        status: bool,
    },
    Unavailable(String),
    Disconnected,
}

impl Connection {
    /// Whether moving to `next` enters another condition: a
    /// resource-blocked row whose reason changes stays blocked since it
    /// was first blocked.
    fn entered(&self, next: &Self) -> bool {
        match (self, next) {
            (Self::AwaitingResources(_), Self::AwaitingResources(_)) => false,
            (current, next) => current != next,
        }
    }

    /// The not-connected label of a row with no current status and no final
    /// outcome. A client opened with `status-v1` is still Starting until its
    /// Initial metadata reports the status; one without it is Unavailable.
    fn state(&self) -> SessionState {
        match self {
            Self::Starting | Self::LoadingSlowly | Self::Connected { status: true } => {
                SessionState::Starting
            }
            Self::AwaitingResources(_) => SessionState::AwaitingResources,
            Self::Disconnected => SessionState::Disconnected,
            Self::None | Self::Connected { status: false } | Self::Unavailable(_) => {
                SessionState::Unavailable
            }
        }
    }
}

/// What a row lists: a local session's metadata, or a relay's
/// advertisement of one of its sessions, whose every field is hostile
/// text (#195).
#[derive(Clone, Debug)]
enum Listing {
    Local(SessionMetadata),
    Remote(Session),
}

impl Listing {
    /// What a client of the session on `machine` is for.
    fn subject(&self, machine: Machine) -> Subject {
        match (self, machine) {
            (Self::Local(metadata), _) => Subject::Local(Box::new(metadata.clone())),
            (Self::Remote(session), Machine::Relay(relay)) => {
                Subject::Remote(relay, Box::new(session.clone()))
            }
            (Self::Remote(_), Machine::Local) => unreachable!("a remote row is a relay's"),
        }
    }

    /// The command and its arguments, as text.
    fn command(&self) -> String {
        match self {
            Self::Local(metadata) => std::iter::once(metadata.command.as_str())
                .chain(metadata.args.iter().map(String::as_str))
                .collect::<Vec<_>>()
                .join(" "),
            Self::Remote(session) => std::iter::once(&session.command)
                .chain(&session.arguments)
                .map(|bytes| String::from_utf8_lossy(bytes))
                .collect::<Vec<_>>()
                .join(" "),
        }
    }
}

#[derive(Clone, Debug)]
struct Row {
    listing: Listing,
    connection: Connection,
    /// When the monitor recorded entering `connection`.
    since: SystemTime,
    /// Whether a client was ever connected: such a row outlives its
    /// session.
    connected: bool,
    /// When its last connection was lost, unless a client connected since.
    lost: Option<SystemTime>,
    /// The latest nonempty daemon title.
    title: Option<String>,
    /// The latest daemon status: current while connected, otherwise stale
    /// detail that neither labels nor sorts the row.
    status: Option<Status>,
    /// The final outcome and the time it sorts by: the daemon's terminal
    /// status change time, otherwise when the monitor learned it. It
    /// survives disconnection.
    ended: Option<(Outcome, SystemTime)>,
    /// Whether an Initial metadata knew no final outcome.
    running: bool,
    /// Recovery of its lost or failed client, until a client opens.
    recovery: Option<Recovery>,
    /// A confirmed Delete under way.
    deleting: Option<Deleting>,
    /// Why a confirmed Delete's Kill was refused or is unconfirmed.
    kill_error: Option<String>,
}

impl Row {
    fn new(listing: Listing, connection: Connection, now: SystemTime) -> Self {
        Self {
            listing,
            connection,
            since: now,
            connected: false,
            lost: None,
            title: None,
            status: None,
            ended: None,
            running: false,
            recovery: None,
            deleting: None,
            kill_error: None,
        }
    }

    /// The row's ordering group, the time it sorts by within it, and its
    /// display status, while its relay may be down: what its rows say, and
    /// since when, if it is. A confirmed Delete under way holds all three
    /// (#117, #2078).
    fn standing_while(&self, down: Option<(Label, SystemTime)>) -> (Group, SystemTime, Labelled) {
        match self.deleting {
            Some(held) => (held.group, held.at, held.state.into()),
            None => self.undeleted(down),
        }
    }

    /// The row's ordering group, the time it sorts by within it, and its
    /// status, whatever Delete is under way: a final outcome first, then
    /// the label of its relay's link being down, since `down`, then a
    /// connected row's current status, otherwise its not-connected condition
    /// since the monitor recorded entering it. A down relay's rows sort
    /// where Disconnected rows sort (#199, item 2).
    fn undeleted(&self, down: Option<(Label, SystemTime)>) -> (Group, SystemTime, Labelled) {
        let connected = matches!(self.connection, Connection::Connected { .. });
        match (self.ended, down, self.status.filter(|_| connected)) {
            (Some((outcome, at)), ..) => {
                let (group, label) = outcome.shown();
                (group, at, label)
            }
            (None, Some((label, since)), _) => (Group::Disconnected, since, label.state().into()),
            (None, None, Some(status)) => (
                Group::Status(status.state),
                status.changed,
                status.state.state().into(),
            ),
            (None, None, None) => (
                Group::Disconnected,
                self.since,
                self.connection.state().into(),
            ),
        }
    }

    /// When its daemon's change to needing attention was, while the row is
    /// connected, not final and needs attention now. The place a Delete
    /// under way holds never counts: the attention jump, and whatever counts
    /// as it does, goes by this and not by the group the row sorts in
    /// (#2078).
    fn needing_since(&self, down: Option<(Label, SystemTime)>) -> Option<SystemTime> {
        let (group, at, _) = self.undeleted(down);
        (group == Group::Status(State::NeedsAttention)).then_some(at)
    }

    /// The latest nonempty title, otherwise command plus arguments.
    fn label(&self) -> String {
        literal(&self.title.clone().unwrap_or_else(|| self.listing.command()))
    }

    /// A new connection ends recovery and drops the old connection's stale
    /// status: only the new client's reports are current (#107's review).
    fn connect(&mut self, connection: Connection, now: SystemTime) {
        if matches!(connection, Connection::Connected { .. }) {
            self.connected = true;
            self.lost = None;
            self.status = None;
            self.recovery = None;
        }
        if self.connection.entered(&connection) {
            self.since = now;
            if connection == Connection::Disconnected {
                self.lost = Some(now);
            }
        }
        self.connection = connection;
        self.settle();
    }

    /// A row whose connection was lost and whose session is proven gone
    /// keeps Disconnected since that loss (glossary, Not-connected row
    /// labels), whatever a passive retry's client showed or shows later.
    fn settle(&mut self) {
        let gone = self.recovery == Some(Recovery::Gone);
        let connected = matches!(self.connection, Connection::Connected { .. });
        if let Some(lost) = self.lost.filter(|_| gone && !connected) {
            self.connection = Connection::Disconnected;
            self.since = lost;
        }
    }

    /// Why the row waits, for the top row's error slot: resource-blocked,
    /// or its release loading slowly (#120).
    fn condition(&self) -> Option<&str> {
        match &self.connection {
            Connection::AwaitingResources(why) => Some(why),
            Connection::LoadingSlowly => Some(LOADING_SLOWLY),
            _ => None,
        }
    }

    /// Whether the row awaits its first client: no status or outcome yet,
    /// and a client starting or opened with `status-v1`, not a retry.
    fn starting(&self) -> bool {
        let waiting = matches!(
            self.connection,
            Connection::Starting
                | Connection::LoadingSlowly
                | Connection::Connected { status: true }
        );
        waiting && self.recovery.is_none() && self.undeleted(None).0 == Group::Disconnected
    }

    /// What Enter does on this row, and what its canvas shows without a view.
    fn kind(&self) -> Kind {
        match (&self.connection, self.ended.is_some()) {
            (Connection::Disconnected, _) | (_, true) => Kind::Retained,
            (Connection::Connected { .. }, false) => Kind::Connected,
            _ => Kind::Unconnected,
        }
    }

    /// A report changes what the row shows, a connection event its
    /// connection, and recovery news its recovery, unless the session is
    /// gone; control, display and answers are never row state. Returns
    /// what a report announces.
    fn apply(&mut self, event: ClientEvent, now: SystemTime) -> Option<News> {
        match event {
            ClientEvent::Report(report) => return self.learn(report, now),
            ClientEvent::Recovery(recovery) => self.recover(recovery),
            ClientEvent::Termination(termination) => self.terminated(termination),
            event => self.reconnect(event, now),
        }
        None
    }

    /// A connection event moves the row's connection; anything else, such
    /// as control, display or an answer, changes nothing.
    fn reconnect(&mut self, event: ClientEvent, now: SystemTime) {
        if let Some(connection) = connection(event) {
            self.connect(connection, now);
        }
    }

    /// Keeps the latest nonempty title and the latest status, whose
    /// attention episode it announces; notes that the row was seen running.
    fn learn(&mut self, report: Report, now: SystemTime) -> Option<News> {
        match report {
            Report::Title(title) => self.retitle(title),
            Report::Unfinished => self.running = true,
            Report::Status(status) => {
                self.status = Some(status);
                return status.attention().map(News::Attention);
            }
            Report::Final(known) => return self.finish(known, now),
        }
        None
    }

    /// Keeps the first final outcome, sorting by its terminal status time
    /// or else `now`, when the monitor learned it. The first one is
    /// announced once the row was seen running.
    fn finish(&mut self, known: Final, now: SystemTime) -> Option<News> {
        let first = self.ended.is_none();
        let at = known.changed.unwrap_or(now);
        let (outcome, _) = *self.ended.get_or_insert((known.outcome, at));
        let succeeded = outcome == Outcome::Exit(0);
        (first && self.running).then_some(News::Final { succeeded })
    }

    /// The attention episode of a connected row that is not final and
    /// still needs attention.
    fn pending(&self) -> Option<u64> {
        let connected = self.kind() == Kind::Connected;
        self.status
            .filter(|_| connected)
            .and_then(Status::attention)
    }

    /// A refused Kill ends the Delete, keeping its row; an unconfirmed one
    /// keeps it pending. Either shows why.
    fn terminated(&mut self, termination: Termination) {
        let error = match termination {
            Termination::Refused(why) => {
                self.deleting = None;
                format!("Termination refused: {why}")
            }
            Termination::Unconfirmed(why) => format!("Termination not confirmed: {why}"),
        };
        self.kill_error = Some(error);
    }

    /// What Delete offers, unless a Delete is already under way: Remove
    /// alone once the session is final or proven gone. A remote row's Kill
    /// crosses its session stream (#503).
    fn offer(&self) -> Option<Offer> {
        let over = self.ended.is_some() || self.recovery == Some(Recovery::Gone);
        let offer = [Offer::TerminateAndRemove, Offer::Remove][usize::from(over)];
        self.deleting.is_none().then_some(offer)
    }

    /// Its relay's link connection ended at `now` or before: a client it
    /// was starting or had open went with it.
    fn unlinked(&mut self, now: SystemTime) {
        if matches!(
            self.connection,
            Connection::Starting | Connection::Connected { .. }
        ) {
            self.connect(Connection::Disconnected, now);
        }
    }

    /// A row a relay advertises again after its link came back, or after it
    /// was proven gone: it recovers again, and wants a client unless it
    /// has one.
    fn revive(&mut self, now: SystemTime) -> bool {
        if self.recovery == Some(Recovery::Gone) {
            self.recovery = None;
        }
        let wanted = !matches!(
            self.connection,
            Connection::Starting | Connection::Connected { .. }
        );
        if wanted {
            self.connect(Connection::Starting, now);
        }
        wanted
    }

    fn recover(&mut self, recovery: Recovery) {
        if self.recovery != Some(Recovery::Gone) {
            self.recovery = Some(recovery);
        }
        self.settle();
    }

    /// Discovery proved the session gone: a row not connected and not
    /// known final stops recovering.
    fn gone(&mut self) {
        let connected = matches!(self.connection, Connection::Connected { .. });
        if !connected && self.ended.is_none() {
            self.recover(Recovery::Gone);
        }
    }

    /// Keeps a nonempty title; an empty or unset one changes nothing.
    fn retitle(&mut self, title: Option<String>) {
        if let Some(title) = title.filter(|title| !title.is_empty()) {
            self.title = Some(title);
        }
    }
}

/// What Enter does on a row (spec #73, "Enter"), and what the canvas
/// shows for a selected row whose terminal has no view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    /// Connected and not known to be final: selected and acquired, and the
    /// take control screen while the monitor does not control it.
    Connected,
    /// Starting, or Unavailable with no connected client: selected
    /// but never acquired, with no terminal content to show.
    Unconnected,
    /// Disconnected or known final: selected, never acquired, showing its
    /// retained history read-only.
    Retained,
}

/// One row as the selector shows it. The machine and session ID identify
/// it and are never displayed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct View {
    pub id: SessionAt,
    pub status: String,
    /// The state its status label shows (#848): a consumer draws the label
    /// by it, and never parses the label.
    pub state: SessionState,
    /// The machine column (#199, item 1): `local`, or the relay's name, the
    /// one this hub monitor remembers it by. None while the monitor
    /// remembers no relay, so it has no machine column.
    pub machine: Option<String>,
    /// Literal: control characters escaped, never interpreted.
    pub label: String,
    /// When the monitor recorded the row's current connection status.
    pub since: SystemTime,
    /// Its name, colour and note as last reported (#861): unset for a
    /// session whose daemon never reported them.
    pub annotations: crate::annotations::Annotations,
}

/// The machine column's name for this machine's sessions.
pub const LOCAL: &str = "local";

pub(crate) struct Registry {
    own: Option<SessionId>,
    rows: BTreeMap<SessionAt, Row>,
    /// Sessions a confirmed Delete removed: run-local dismissal, never
    /// listed again in this run and never persisted (#117).
    dismissed: BTreeSet<SessionAt>,
    /// The name of each relay this monitor remembers, for the machine
    /// column.
    relays: BTreeMap<PublicKey, String>,
    /// The relays whose link is down, each with what its rows say and
    /// since when, until a link to it is established again (#511).
    down: BTreeMap<PublicKey, (Label, SystemTime)>,
    /// Why the latest discovery pass was incomplete, if it was.
    incomplete: Option<String>,
}

impl Registry {
    /// `own` is the session this monitor runs inside.
    pub(crate) fn new(own: Option<SessionId>) -> Self {
        Self {
            own,
            rows: BTreeMap::new(),
            dismissed: BTreeSet::new(),
            relays: BTreeMap::new(),
            down: BTreeMap::new(),
            incomplete: None,
        }
    }

    /// Records a probe's outcome. Returns the session's metadata when it now
    /// needs a passive client: a live session that has none. Discovery never
    /// changes a client's connection. A session proven gone drops its row
    /// unless it was ever connected, and adds none; this monitor's own
    /// session never has a row (owner decision on #110), so it can be
    /// neither listed nor selected. A dismissed session is never listed
    /// again in this run (#117).
    pub(crate) fn discovered(
        &mut self,
        metadata: SessionMetadata,
        found: Found,
        now: SystemTime,
    ) -> Option<SessionMetadata> {
        let own = self.own.as_ref() == Some(&metadata.session_id);
        let id = SessionAt::local(metadata.session_id.clone());
        if self.dismissed.contains(&id) {
            return None;
        }
        if own || matches!(found, Found::Stale) {
            self.gone(&id);
            return None;
        }
        let listing = Listing::Local(metadata.clone());
        let row = self
            .rows
            .entry(id)
            .or_insert_with(|| Row::new(listing, Connection::None, now));
        let wanted = matches!(found, Found::Live) && row.connection == Connection::None;
        wanted.then(|| {
            row.connect(Connection::Starting, now);
            metadata
        })
    }

    /// Remembers `name` as the name of the relay with `relay`'s key, which
    /// makes this a hub monitor with a machine column.
    pub(crate) fn relay(&mut self, relay: PublicKey, name: String) {
        self.relays.insert(relay, name);
    }

    /// Forgets the relay with `relay`'s key (story 98): its rows go, and
    /// its name. Returns the rows that went, by ID.
    pub(crate) fn forget(&mut self, relay: PublicKey) -> Vec<SessionAt> {
        self.relays.remove(&relay);
        self.down.remove(&relay);
        let gone = self.held(relay);
        self.rows
            .retain(|id, _| id.machine != Machine::Relay(relay));
        gone
    }

    /// Every session `relay` holds a row for, by ID.
    pub(crate) fn held(&self, relay: PublicKey) -> Vec<SessionAt> {
        let ids = self.rows.keys();
        ids.filter(|id| id.machine == Machine::Relay(relay))
            .cloned()
            .collect()
    }

    /// A new link connection to `relay` at `now` starts with nothing held:
    /// what the previous one advertised is discarded as if withdrawn,
    /// before its fresh snapshot arrives (#195). Every client the previous
    /// one held went with it, even one whose end is not heard yet, so its
    /// row is Disconnected and the snapshot starts a fresh client (#1160).
    /// Returns every session it held.
    pub(crate) fn relinked(&mut self, relay: PublicKey, now: SystemTime) -> Vec<SessionAt> {
        self.down.remove(&relay);
        let held = self.held(relay);
        for id in &held {
            if let Some(row) = self.rows.get_mut(id) {
                row.unlinked(now);
            }
            self.gone(id);
        }
        held
    }

    /// `relay`'s link is down at `now`: each of its rows recovers as
    /// `recovery` says, while the hub monitor redials or for good (#198,
    /// item 8), and every one without a final outcome says `label`, since
    /// the monitor first heard that label, keeping its history (#199,
    /// item 2; V17).
    pub(crate) fn down(
        &mut self,
        relay: PublicKey,
        recovery: &Recovery,
        label: Label,
        now: SystemTime,
    ) {
        let rows = self.rows.iter_mut();
        for (_, row) in rows.filter(|(id, _)| id.machine == Machine::Relay(relay)) {
            row.recover(recovery.clone());
        }
        let since = match self.down.get(&relay) {
            Some(&(said, since)) if said == label => since,
            _ => now,
        };
        self.down.insert(relay, (label, since));
    }

    /// `relay` advertised `session`, new or changed: its row lists what
    /// was advertised last. Returns what its client is started for when
    /// it now needs one: a new row, or one without a client (#503). A
    /// dismissed session is never listed again in this run (#117).
    pub(crate) fn advertised(
        &mut self,
        relay: PublicKey,
        session: Session,
        now: SystemTime,
    ) -> Option<Subject> {
        let id = SessionAt::remote(relay, SessionId::from_bytes(session.id));
        if self.dismissed.contains(&id) {
            return None;
        }
        let listing = Listing::Remote(session.clone());
        let wanted = match self.rows.get_mut(&id) {
            Some(row) => {
                row.listing = listing;
                row.revive(now)
            }
            None => {
                let row = Row::new(listing, Connection::Starting, now);
                self.rows.insert(id, row);
                true
            }
        };
        wanted.then(|| Subject::Remote(relay, Box::new(session)))
    }

    /// `relay` withdrew the session `id`: discovery on its machine proved it
    /// stale, and the local row rule applies.
    pub(crate) fn withdrawn(&mut self, relay: PublicKey, id: [u8; 16]) {
        self.gone(&SessionAt::remote(relay, SessionId::from_bytes(id)));
    }

    /// `id`'s session is proven gone, or is this monitor's own: a row never
    /// connected is dropped, and one that was stops recovering.
    fn gone(&mut self, id: &SessionAt) {
        self.rows.retain(|key, row| key != id || row.connected);
        if let Some(row) = self.rows.get_mut(id) {
            row.gone();
        }
    }

    /// Records what `id`'s client reported, returning what it announces
    /// to toasts (#115).
    pub(crate) fn client(
        &mut self,
        id: &SessionAt,
        event: ClientEvent,
        now: SystemTime,
    ) -> Option<News> {
        self.rows.get_mut(id)?.apply(event, now)
    }

    /// `id`'s label, if it has a row.
    pub(crate) fn label(&self, id: &SessionAt) -> Option<String> {
        self.rows.get(id).map(Row::label)
    }

    /// The attention episodes still pending: of connected rows that are not
    /// final and need attention.
    pub(crate) fn pending(&self) -> Vec<(SessionAt, News)> {
        self.rows
            .iter()
            .filter_map(|(id, row)| Some((id.clone(), News::Attention(row.pending()?))))
            .collect()
    }

    /// What Enter does on `id`'s row, if there is one.
    pub(crate) fn kind(&self, id: &SessionAt) -> Option<Kind> {
        self.rows.get(id).map(Row::kind)
    }

    /// Whether `id`'s client is connected now.
    pub(crate) fn connected(&self, id: &SessionAt) -> bool {
        self.rows
            .get(id)
            .is_some_and(|row| matches!(row.connection, Connection::Connected { .. }))
    }

    /// Whether `id`'s final outcome is known.
    pub(crate) fn finished(&self, id: &SessionAt) -> bool {
        self.rows.get(id).is_some_and(|row| row.ended.is_some())
    }

    /// Where recovery of `id`'s client stands, if it lost or failed one.
    /// [`Recovery::Gone`] is also #117's seam: Delete offers Remove alone
    /// for such a row, as for a final one (owner decision on #116).
    pub(crate) fn recovery(&self, id: &SessionAt) -> Option<&Recovery> {
        self.rows.get(id)?.recovery.as_ref()
    }

    /// Why `id`'s row waits for its client, if it is resource-blocked or
    /// its release is loading slowly (#120).
    pub(crate) fn condition(&self, id: &SessionAt) -> Option<&str> {
        self.rows.get(id)?.condition()
    }

    /// What Delete offers on `id`'s row: none without a row, or while a
    /// Delete is under way, so repeated Delete never sends another Kill.
    pub(crate) fn offer(&self, id: &SessionAt) -> Option<Offer> {
        self.rows.get(id)?.offer()
    }

    /// Confirms Delete on `id`'s row as [`Registry::offer`] offers it now,
    /// so a session that became final meanwhile is only removed: the row
    /// shows the Delete under way. Returns what its client is for and the
    /// offer confirmed, unless nothing was offered.
    pub(crate) fn confirm(&mut self, id: &SessionAt) -> Option<(Subject, Offer)> {
        let down = self.down_since(id.machine);
        let row = self.rows.get_mut(id)?;
        let offer = row.offer()?;
        let subject = row.listing.subject(id.machine);
        let (group, at, _) = row.undeleted(down);
        row.deleting = Some(Deleting::of(offer, group, at));
        row.kill_error = None;
        Some((subject, offer))
    }

    /// Why a confirmed Delete's Kill on `id` was refused or is unconfirmed.
    pub(crate) fn error(&self, id: &SessionAt) -> Option<&str> {
        self.rows.get(id)?.kill_error.as_deref()
    }

    /// Dismisses `id` for the rest of this run: its row goes, and
    /// discovery never adds it again (#117).
    pub(crate) fn dismiss(&mut self, id: &SessionAt) {
        self.rows.remove(id);
        self.dismissed.insert(id.clone());
    }

    /// Records whether the latest pass reached every entry.
    pub(crate) fn pass(&mut self, incomplete: Option<String>) {
        self.incomplete = incomplete;
    }

    pub(crate) fn incomplete(&self) -> Option<&str> {
        self.incomplete.as_deref()
    }

    /// Every row by ordering group, then newest time first, then ascending
    /// full session ID.
    pub(crate) fn rows(&self) -> Vec<View> {
        self.ordered().into_iter().map(|(_, view)| view).collect()
    }

    /// The first row in row order that initial selection may take (spec
    /// #73, "Initial selection"): connected, its status known and not
    /// final, whatever place its Delete holds. The own session has no row.
    pub(crate) fn eligible(&self) -> Option<SessionAt> {
        self.ordered()
            .into_iter()
            .find(|(group, _)| matches!(group, Group::Status(_)))
            .map(|(_, view)| view.id)
    }

    /// The attention jump target (spec #73, "Attention jump target"): the
    /// connected row needing attention whose daemon change is newest, the
    /// lower full session ID on a tie. Acknowledged, final, disconnected and
    /// not-connected rows never qualify, nor does one for the place its
    /// Delete holds ([`Row::needing_since`]).
    pub(crate) fn attention(&self) -> Option<SessionAt> {
        self.attentive().next()
    }

    /// The host attention count (#1504): how many rows qualify as that jump
    /// target. Whether any does is the host attention state.
    pub(crate) fn needing_attention(&self) -> usize {
        self.attentive().count()
    }

    /// Every row that needs attention, the newest daemon change first, then
    /// by ascending full session ID.
    fn attentive(&self) -> impl Iterator<Item = SessionAt> + use<> {
        let needing = self.rows.iter().filter_map(|(id, row)| {
            let since = row.needing_since(self.down_since(id.machine))?;
            Some((Reverse(since), id.clone()))
        });
        let mut needing: Vec<_> = needing.collect();
        needing.sort();
        needing.into_iter().map(|(_, id)| id)
    }

    /// Whether `id`'s row still awaits its client: Starting, also once
    /// opened with `status-v1` until its status arrives.
    pub(crate) fn starting(&self, id: &SessionAt) -> bool {
        self.rows.get(id).is_some_and(Row::starting)
    }

    /// Every row as shown, in row order, with the ordering group of its
    /// status now: the one it sorts in, unless a Delete holds its place.
    fn ordered(&self) -> Vec<(Group, View)> {
        let mut rows: Vec<_> = self
            .rows
            .iter()
            .map(|(id, row)| {
                let down = self.down_since(id.machine);
                let (group, at, status) = row.standing_while(down);
                let (now, changed, _) = row.undeleted(down);
                let view = View {
                    id: id.clone(),
                    status: status.text,
                    state: status.state,
                    machine: self.machine(id.machine),
                    label: row.label(),
                    // A not-connected row's status holds since it sorts by:
                    // its relay's link going down, when that names it.
                    since: [row.since, changed][usize::from(now == Group::Disconnected)],
                    annotations: crate::annotations::Annotations::default(),
                };
                ((group, Reverse(at)), now, view)
            })
            .collect();
        rows.sort_by(|(left, _, a), (right, _, b)| (left, &a.id).cmp(&(right, &b.id)));
        rows.into_iter().map(|(_, now, view)| (now, view)).collect()
    }
}

impl Registry {
    /// What `machine`'s rows say while it is a relay whose link is down,
    /// and since when, if it is.
    fn down_since(&self, machine: Machine) -> Option<(Label, SystemTime)> {
        self.down.get(&machine.relay()?).copied()
    }

    /// The machine column's text for `machine`, while there is a column.
    fn machine(&self, machine: Machine) -> Option<String> {
        if self.relays.is_empty() {
            return None;
        }
        Some(match machine {
            Machine::Local => LOCAL.to_owned(),
            Machine::Relay(relay) => literal(self.relays.get(&relay).map_or("", String::as_str)),
        })
    }
}

/// The connection a client event moves its row to, if any.
fn connection(event: ClientEvent) -> Option<Connection> {
    match event {
        ClientEvent::Opened { status } => Some(Connection::Connected { status }),
        ClientEvent::Unavailable(why) => Some(Connection::Unavailable(why)),
        ClientEvent::AwaitingResources(why) => Some(Connection::AwaitingResources(why)),
        event => {
            let plain = [
                (ClientEvent::Starting, Connection::Starting),
                (ClientEvent::LoadingSlowly, Connection::LoadingSlowly),
                (ClientEvent::Ended, Connection::Disconnected),
            ];
            let mut plain = plain.into_iter();
            plain
                .find(|(plain, _)| *plain == event)
                .map(|(_, connection)| connection)
        }
    }
}

/// Session text shown literally: control characters are escaped, so the
/// host never interprets them.
pub(crate) fn literal(text: &str) -> String {
    text.chars()
        .flat_map(|character| {
            let escaped: Vec<char> = if character.is_control() {
                character.escape_default().collect()
            } else {
                vec![character]
            };
            escaped
        })
        .collect()
}

/// `text` as it fits `cells` display cells: whole when it fits, otherwise
/// statically truncated to end with `…` within them (owner decision on
/// #112, 2026-11-16: nothing marquees).
/// Text with no cell at all is empty.
pub fn truncate(text: &str, cells: usize) -> Cow<'_, str> {
    if text.width() <= cells {
        Cow::Borrowed(text)
    } else if cells == 0 {
        Cow::Borrowed("")
    } else {
        // The ellipsis takes one cell.
        Cow::Owned(format!("{}…", clip(text, cells - 1)))
    }
}

/// The leading part of `text` that fits `cells` display cells, never
/// splitting a wide character; zero-width characters stay with the
/// character before them.
pub(crate) fn clip(text: &str, cells: usize) -> &str {
    let mut used = 0;
    for (index, character) in text.char_indices() {
        used += character.width().unwrap_or_default();
        if used > cells {
            return &text[..index];
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::labels;
    use std::time::Duration;

    const OWN: &str = "00000000-0000-4000-8000-0000000000aa";

    fn metadata(id: &str, created: &str, command: &str, args: &[&str]) -> SessionMetadata {
        serde_json::from_value(serde_json::json!({
            "format_version": 1, "session_id": id, "socket_path": "/tmp/s",
            "daemon_pid": 1, "daemon_start_time": 0, "command": command, "args": args,
            "cwd": "/", "depth": 1, "created_at": created, "climon2_version": "0.1.0"
        }))
        .unwrap()
    }

    /// The local session `metadata` lists.
    fn local(metadata: &SessionMetadata) -> SessionAt {
        SessionAt::local(metadata.session_id.clone())
    }

    fn id(suffix: u8) -> String {
        format!("00000000-0000-4000-8000-0000000000{suffix:02x}")
    }

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// Each row as `status|label`, in order, each status a label of the
    /// state the row carries (#848).
    fn shown(registry: &Registry) -> Vec<String> {
        let labelled = |row: View| {
            assert!(labels(row.state, &row.status), "{row:?}");
            format!("{}|{}", row.status, row.label)
        };
        registry.rows().into_iter().map(labelled).collect()
    }

    /// Finds `suffix`'s live session, with `command` as its label, at
    /// `second`, when its client also opens, with `status-v1` or without it.
    fn opened(
        registry: &mut Registry,
        (suffix, command): (u8, &str),
        status: bool,
        second: u64,
    ) -> SessionAt {
        let session = metadata(&id(suffix), "2026-11-13T10:00:00.000Z", command, &[]);
        let key = SessionAt::local(session.session_id.clone());
        registry.discovered(session, Found::Live, at(second));
        registry.client(&key, ClientEvent::Opened { status }, at(second));
        key
    }

    fn titled(title: Option<&str>) -> ClientEvent {
        ClientEvent::Report(Report::Title(title.map(str::to_owned)))
    }

    fn status(state: State, changed: u64) -> ClientEvent {
        ClientEvent::Report(Report::Status(Status {
            state,
            changed: at(changed),
            episode: None,
        }))
    }

    /// A status in `state` for attention episode `episode`.
    fn episode(state: State, episode: u64) -> ClientEvent {
        ClientEvent::Report(Report::Status(Status {
            state,
            changed: at(episode),
            episode: Some(episode),
        }))
    }

    fn ended(outcome: Outcome, changed: Option<u64>) -> ClientEvent {
        ClientEvent::Report(Report::Final(Final {
            outcome,
            changed: changed.map(at),
        }))
    }

    /// DSC-03 (pure supplement): live sessions need one client each, asked
    /// once however often they are found again. Rows waiting together for
    /// their clients tie on the time they started, so ascending full session
    /// ID orders them, whatever their creation times.
    #[test]
    fn live_sessions_need_one_client_each() {
        let mut registry = Registry::new(None);
        let tied = "2026-11-13T10:00:00.000Z";
        let found = [
            metadata(&id(3), tied, "c", &[]),
            metadata(&id(1), "2026-11-13T09:00:00.000Z", "old", &[]),
            metadata(&id(2), tied, "b", &[]),
            metadata(&id(9), "2026-11-13T11:00:00.000Z", "new", &[]),
        ];
        for metadata in &found {
            let wanted = registry.discovered(metadata.clone(), Found::Live, at(1));
            assert_eq!(wanted.as_ref(), Some(metadata));
        }
        for metadata in &found {
            assert_eq!(
                registry.discovered(metadata.clone(), Found::Live, at(2)),
                None
            );
        }
        assert_eq!(
            shown(&registry),
            ["Starting|old", "Starting|b", "Starting|c", "Starting|new"]
        );
    }

    /// DSC-01 (status order, pure supplement) and STA-07 (Monitor, pure
    /// supplement): rows order by group (needs attention, acknowledged,
    /// running, idle, failed, completed, then not connected), within a group
    /// by the daemon's change time, newest first, never the time the monitor
    /// heard it or the creation time, then by ascending full session ID on a
    /// tie. Only a new effective change time moves a row; a disconnected row
    /// keeps its last status as stale detail, sorting and labelled by its
    /// disconnection instead.
    #[test]
    fn rows_order_by_group_then_newest_daemon_change_then_session_id() {
        let mut registry = Registry::new(None);
        let events = [
            (9, "attention older", status(State::NeedsAttention, 100)),
            (8, "attention newer", status(State::NeedsAttention, 200)),
            (7, "acknowledged", status(State::Acknowledged, 50)),
            (5, "running tied low", status(State::Running, 300)),
            (6, "running tied high", status(State::Running, 300)),
            (4, "idle", status(State::Idle, 400)),
            (3, "failed", ended(Outcome::Exit(3), Some(10))),
            (2, "succeeded", ended(Outcome::Exit(0), Some(500))),
            (1, "disconnected", status(State::Running, 700)),
        ];
        let mut keys = BTreeMap::new();
        for (suffix, command, event) in events {
            let key = opened(&mut registry, (suffix, command), true, 1);
            registry.client(&key, event, at(900 - u64::from(suffix)));
            keys.insert(command, key);
        }
        registry.client(&keys["disconnected"], ClientEvent::Ended, at(600));
        let starting = metadata(&id(10), "2026-11-13T12:00:00.000Z", "starting", &[]);
        registry.discovered(starting, Found::Live, at(2));
        assert_eq!(
            shown(&registry),
            [
                "Needs attention|attention newer",
                "Needs attention|attention older",
                "Acknowledged|acknowledged",
                "Running|running tied low",
                "Running|running tied high",
                "Idle|idle",
                "Failed (exit 3)|failed",
                "Succeeded|succeeded",
                "Disconnected|disconnected",
                "Starting|starting",
            ]
        );
        let older = &keys["attention older"];
        registry.client(older, status(State::NeedsAttention, 100), at(950));
        assert_eq!(shown(&registry)[0], "Needs attention|attention newer");
        registry.client(older, status(State::NeedsAttention, 250), at(951));
        assert_eq!(shown(&registry)[0], "Needs attention|attention older");
    }

    /// NOT-03 and NOT-04 (pure supplement, #114): the attention jump target
    /// is the connected row needing attention whose daemon change is newest,
    /// the lower full session ID on a tie; acknowledged, final, disconnected
    /// (its stale status needing attention) and not-connected rows never
    /// qualify, and with none left there is no target, so the host is told
    /// nothing is pending.
    #[test]
    fn the_attention_target_is_the_newest_connected_row_needing_attention() {
        let mut registry = Registry::new(None);
        assert_eq!(registry.attention(), None);
        let events = [
            (1, "acknowledged", status(State::Acknowledged, 900)),
            (2, "final", ended(Outcome::Exit(0), Some(900))),
            (3, "lost", status(State::NeedsAttention, 900)),
            (4, "older", status(State::NeedsAttention, 100)),
            (6, "tied high", status(State::NeedsAttention, 200)),
            (5, "tied low", status(State::NeedsAttention, 200)),
            (7, "running", status(State::Running, 950)),
        ];
        let mut keys = BTreeMap::new();
        for (suffix, command, event) in events {
            let key = opened(&mut registry, (suffix, command), true, 1);
            registry.client(&key, event, at(2));
            keys.insert(command, key);
        }
        registry.client(&keys["lost"], ClientEvent::Ended, at(3));
        let starting = metadata(&id(8), "2026-11-13T12:00:00.000Z", "starting", &[]);
        registry.discovered(starting, Found::Live, at(4));
        assert_eq!(registry.attention().as_ref(), Some(&keys["tied low"]));
        assert_eq!(registry.needing_attention(), 3);
        let acknowledged = status(State::Acknowledged, 300);
        registry.client(&keys["tied low"], acknowledged.clone(), at(5));
        assert_eq!(registry.attention().as_ref(), Some(&keys["tied high"]));
        registry.client(&keys["tied high"], acknowledged, at(6));
        assert_eq!(registry.attention().as_ref(), Some(&keys["older"]));
        assert_eq!(registry.needing_attention(), 1);
        registry.client(&keys["older"], ended(Outcome::Signal(9), None), at(7));
        assert_eq!(registry.attention(), None);
        assert_eq!(registry.needing_attention(), 0);
    }

    /// NOT-01 (pure supplement; owner decision on #115): each status needing
    /// attention announces its episode, every time, for toasts to
    /// deduplicate; acknowledged, running and idle statuses, titles and
    /// connection events announce nothing. A final outcome is announced
    /// once, and only once the row was seen running: its Initial metadata
    /// knew no final outcome. A final that the first Initial metadata
    /// already knew, at startup or first connection, is never announced.
    /// The pending episodes are those of connected rows that still need
    /// attention, never an acknowledged, final or disconnected one. A final
    /// says whether it succeeded, exit zero, or failed (#859).
    #[test]
    fn attention_episodes_and_finals_learned_while_running_are_announced() {
        let mut registry = Registry::new(None);
        let alpha = opened(&mut registry, (1, "alpha"), true, 1);
        let unfinished = ClientEvent::Report(Report::Unfinished);
        assert_eq!(registry.client(&alpha, titled(Some("A")), at(2)), None);
        assert_eq!(registry.client(&alpha, unfinished.clone(), at(2)), None);
        let attention = episode(State::NeedsAttention, 7);
        let announced = registry.client(&alpha, attention.clone(), at(3));
        assert_eq!(announced, Some(News::Attention(7)));
        assert_eq!(registry.label(&alpha).as_deref(), Some("A"));
        assert_eq!(registry.pending(), [(alpha.clone(), News::Attention(7))]);
        let again = registry.client(&alpha, attention, at(4));
        assert_eq!(again, Some(News::Attention(7)));
        for state in [State::Acknowledged, State::Running, State::Idle] {
            assert_eq!(registry.client(&alpha, episode(state, 7), at(5)), None);
        }
        assert_eq!(registry.pending(), []);
        let beta = opened(&mut registry, (2, "beta"), false, 1);
        registry.client(&beta, unfinished, at(2));
        registry.client(&beta, episode(State::NeedsAttention, 1), at(2));
        let finished = ended(Outcome::Exit(0), None);
        let first = registry.client(&beta, finished.clone(), at(6));
        assert_eq!(first, Some(News::Final { succeeded: true }));
        for (number, outcome) in [(5, Outcome::Exit(2)), (6, Outcome::Signal(9))] {
            let failing = opened(&mut registry, (number, "failing"), false, 1);
            registry.client(&failing, ClientEvent::Report(Report::Unfinished), at(2));
            let failed = registry.client(&failing, ended(outcome, None), at(6));
            assert_eq!(failed, Some(News::Final { succeeded: false }));
        }
        assert_eq!(registry.client(&beta, finished.clone(), at(7)), None);
        assert_eq!(registry.client(&beta, ClientEvent::Ended, at(8)), None);
        assert_eq!(registry.pending(), []);
        let known = opened(&mut registry, (3, "known"), true, 1);
        assert_eq!(registry.client(&known, finished, at(9)), None);
        let lost = opened(&mut registry, (4, "lost"), true, 1);
        registry.client(&lost, episode(State::NeedsAttention, 2), at(9));
        registry.client(&lost, ClientEvent::Ended, at(10));
        assert_eq!(registry.pending(), []);
        assert_eq!(
            registry.label(&SessionAt::local(id(9).parse().unwrap())),
            None
        );
    }

    /// #658: an exit code with its high bit set, a Windows NTSTATUS, is
    /// labelled in hexadecimal with eight upper-case digits; every smaller
    /// code, every Unix status among them, and every signal stay decimal.
    #[test]
    fn an_ntstatus_exit_is_labelled_in_hexadecimal() {
        let label = |outcome: Outcome| {
            let (group, labelled) = outcome.shown();
            assert_eq!(group, Group::Failed, "{outcome:?}");
            assert_eq!(labelled.state, SessionState::FailedExit, "{outcome:?}");
            labelled.text
        };
        assert_eq!(label(Outcome::Exit(0xC000_013A)), "Failed (0xC000013A)");
        assert_eq!(label(Outcome::Exit(0x8000_0000)), "Failed (0x80000000)");
        assert_eq!(label(Outcome::Exit(0xFFFF_FFFF)), "Failed (0xFFFFFFFF)");
        assert_eq!(
            label(Outcome::Exit(0x7FFF_FFFF)),
            "Failed (exit 2147483647)"
        );
        assert_eq!(label(Outcome::Exit(255)), "Failed (exit 255)");
        let (_, signal) = Outcome::Signal(0xC000_013A).shown();
        assert_eq!(signal.text, "Failed (signal 3221225786)");
    }

    /// COM-06 (Monitor labels, pure supplement) and final rows (derived):
    /// exit zero is Succeeded, a nonzero exit or a signal Failed with its
    /// exact code or signal, exit 143 apart from signal 15. A final row sorts
    /// by the daemon's terminal status time when it reported one, otherwise
    /// by when the monitor learned the outcome, with or without `status-v1`.
    /// The outcome survives disconnection, a later status never replaces it,
    /// and a repeated final changes nothing.
    #[test]
    fn final_outcomes_are_labelled_exactly_and_sort_by_their_time() {
        let mut registry = Registry::new(None);
        let outcomes = [
            (1, "signal", true, ended(Outcome::Signal(15), Some(25)), 99),
            (2, "exit 143", true, ended(Outcome::Exit(143), None), 20),
            (3, "exit 1", false, ended(Outcome::Exit(1), None), 10),
            (4, "exit 0", false, ended(Outcome::Exit(0), None), 30),
        ];
        let mut keys = Vec::new();
        for (suffix, command, selected, event, learned) in outcomes {
            let key = opened(&mut registry, (suffix, command), selected, 1);
            registry.client(&key, event, at(learned));
            keys.push(key);
        }
        let expected = [
            "Failed (signal 15)|signal",
            "Failed (exit 143)|exit 143",
            "Failed (exit 1)|exit 1",
            "Succeeded|exit 0",
        ];
        assert_eq!(shown(&registry), expected);
        registry.client(&keys[1], ClientEvent::Ended, at(40));
        registry.client(&keys[0], status(State::Running, 50), at(41));
        registry.client(&keys[2], ended(Outcome::Exit(0), Some(99)), at(42));
        assert_eq!(shown(&registry), expected);
    }

    /// Not-connected rows (confirmed 2026-11-08) and STA-07 (Monitor, pure
    /// supplement): a row with no current status and no final outcome sorts
    /// after every status and final row, by the newest time it entered its
    /// condition: Starting (also a client opened with `status-v1` awaiting
    /// its Initial metadata), Unavailable (uncertain, failed, or connected
    /// without `status-v1`) and Disconnected, whose stale status time neither
    /// sorts nor labels it. The own session has no row (owner decision on
    /// #110).
    #[test]
    fn not_connected_rows_sort_by_when_they_entered_their_condition() {
        let mut registry = Registry::new(Some(OWN.parse().unwrap()));
        let own = metadata(OWN, "2026-11-13T10:00:00.000Z", "own", &[]);
        registry.discovered(own, Found::Live, at(1));
        let starting = metadata(&id(1), "2026-11-13T10:00:00.000Z", "starting", &[]);
        registry.discovered(starting, Found::Live, at(2));
        let unsure = metadata(&id(2), "2026-11-13T10:00:00.000Z", "unsure", &[]);
        registry.discovered(unsure, Found::Uncertain, at(3));
        opened(&mut registry, (3, "without status"), false, 4);
        opened(&mut registry, (4, "awaiting"), true, 5);
        let lost = opened(&mut registry, (5, "lost"), true, 1);
        registry.client(&lost, status(State::Running, 100), at(5));
        registry.client(&lost, ClientEvent::Ended, at(6));
        let failed = opened(&mut registry, (6, "failed"), true, 1);
        registry.client(&failed, ClientEvent::Unavailable("no".into()), at(7));
        let idle = opened(&mut registry, (7, "idle"), true, 1);
        registry.client(&idle, status(State::Idle, 0), at(8));
        assert_eq!(
            shown(&registry),
            [
                "Idle|idle",
                "Unavailable|failed",
                "Disconnected|lost",
                "Starting|awaiting",
                "Unavailable|without status",
                "Unavailable|unsure",
                "Starting|starting",
            ]
        );
    }

    /// Own-session scenario (owner decision on #110, 2026-11-14): this
    /// monitor's own session never needs a client and has no row, live or
    /// uncertain, so it cannot be selected; other sessions still do.
    #[test]
    fn the_own_session_is_hidden_and_never_needs_a_client() {
        let mut registry = Registry::new(Some(OWN.parse().unwrap()));
        let own = metadata(OWN, "2026-11-13T10:00:00.000Z", "bash", &[]);
        assert_eq!(registry.discovered(own.clone(), Found::Live, at(1)), None);
        assert_eq!(
            registry.discovered(own.clone(), Found::Uncertain, at(2)),
            None
        );
        assert!(shown(&registry).is_empty());
        assert_eq!(registry.kind(&local(&own)), None);
        let other = metadata(&id(1), "2026-11-13T10:00:00.000Z", "other", &[]);
        assert_eq!(
            registry.discovered(other.clone(), Found::Live, at(3)),
            Some(other)
        );
        assert_eq!(shown(&registry), ["Starting|other"]);
    }

    /// DSC-04 (pure supplement): uncertainty and staleness never change a
    /// client's connection, an uncertain session shows Unavailable until
    /// proven live, and a stale session nobody knew adds no row.
    #[test]
    fn uncertainty_never_removes_rows_or_tears_down_clients() {
        let mut registry = Registry::new(None);
        let live = metadata(&id(1), "2026-11-13T10:00:00.000Z", "live", &[]);
        let unsure = metadata(&id(2), "2026-11-13T09:00:00.000Z", "unsure", &[]);
        let gone = metadata(&id(3), "2026-11-13T08:00:00.000Z", "gone", &[]);
        registry.discovered(live.clone(), Found::Live, at(1));
        registry.client(&local(&live), ClientEvent::Opened { status: true }, at(2));
        assert_eq!(
            registry.discovered(unsure.clone(), Found::Uncertain, at(2)),
            None
        );
        assert_eq!(registry.discovered(gone.clone(), Found::Stale, at(2)), None);
        assert_eq!(shown(&registry), ["Starting|live", "Unavailable|unsure"]);
        registry.discovered(live.clone(), Found::Uncertain, at(3));
        registry.discovered(live.clone(), Found::Stale, at(3));
        assert_eq!(shown(&registry), ["Starting|live", "Unavailable|unsure"]);
        assert_eq!(registry.rows()[0].since, at(2));
        assert_eq!(
            registry.discovered(unsure.clone(), Found::Live, at(5)),
            Some(unsure)
        );
        assert_eq!(shown(&registry), ["Starting|unsure", "Starting|live"]);
        assert_eq!(registry.rows()[0].since, at(5));
    }

    /// Stale rows (owner decision on #106): a session proven gone drops its
    /// row unless it was ever seen connected, whatever its status. A row that
    /// was connected stays, and shows Disconnected once its connection ends,
    /// with when that happened.
    #[test]
    fn a_session_proven_gone_drops_its_row_unless_it_was_ever_connected() {
        let mut registry = Registry::new(None);
        let sessions = [1, 2, 3, 4].map(|suffix| {
            let created = format!("2026-11-13T10:00:0{suffix}.000Z");
            metadata(&id(suffix), &created, &format!("s{suffix}"), &[])
        });
        let [unsure, starting, failed, connected] = &sessions;
        registry.discovered(unsure.clone(), Found::Uncertain, at(1));
        for live in [starting, failed, connected] {
            registry.discovered(live.clone(), Found::Live, at(1));
        }
        registry.client(
            &local(failed),
            ClientEvent::Unavailable("refused".into()),
            at(2),
        );
        registry.client(
            &local(connected),
            ClientEvent::Opened { status: false },
            at(2),
        );
        registry.client(
            &local(connected),
            ClientEvent::Unavailable("lost".into()),
            at(3),
        );
        for session in &sessions {
            assert_eq!(
                registry.discovered(session.clone(), Found::Stale, at(4)),
                None
            );
        }
        assert_eq!(shown(&registry), ["Unavailable|s4"]);
        registry.client(&local(connected), ClientEvent::Ended, at(5));
        registry.client(&local(starting), ClientEvent::Ended, at(5));
        assert_eq!(shown(&registry), ["Disconnected|s4"]);
        assert_eq!(registry.rows()[0].since, at(5));
    }

    /// COM-01 (Monitor, pure supplement) and the not-connected labels: a
    /// connected row shows no fabricated status: Starting until its status
    /// arrives, or Unavailable without `status-v1`; a failed client is Unavailable and an ended one
    /// Disconnected, each recording when it entered that status.
    #[test]
    fn connection_statuses_are_labelled_as_specified() {
        let mut registry = Registry::new(None);
        let session = metadata(&id(1), "2026-11-13T10:00:00.000Z", "cmd", &[]);
        let key = local(&session);
        registry.discovered(session, Found::Live, at(1));
        let steps = [
            (ClientEvent::Opened { status: false }, "Unavailable"),
            (ClientEvent::Opened { status: true }, "Starting"),
            (ClientEvent::Ended, "Disconnected"),
            (ClientEvent::Unavailable("refused".into()), "Unavailable"),
        ];
        for (second, (event, status)) in (2..).zip(steps) {
            registry.client(&key, event, at(second));
            assert_eq!(registry.rows()[0].status, status);
            assert_eq!(registry.rows()[0].since, at(second));
        }
        registry.client(&key, titled(Some("t")), at(9));
        assert_eq!(registry.rows()[0].since, at(5));
    }

    /// Awaiting resources rows (#120; LIM-04 Monitor, confirmed
    /// not-connected scenario): labelled `Awaiting resources`, they sort in
    /// the not-connected group by when they entered their condition, which
    /// a changed reason does not move, and carry that reason for the top
    /// row. They are settled, not starting, for the startup wait, Enter
    /// selects them without acquiring, and they are never the initial
    /// selection or the attention target, even with a stale status that
    /// needs attention. A release loading slowly keeps its rows Starting,
    /// still awaited, with `library loading slowly`.
    #[test]
    fn awaiting_resources_rows_are_settled_and_never_chosen() {
        let mut registry = Registry::new(None);
        let blocked = opened(&mut registry, (1, "blocked"), true, 1);
        registry.client(&blocked, episode(State::NeedsAttention, 2), at(2));
        assert_eq!(registry.attention(), Some(blocked.clone()));
        registry.client(&blocked, ClientEvent::Ended, at(3));
        let slow = metadata(&id(2), "2026-11-13T10:00:00.000Z", "slow", &[]);
        let slow = registry.discovered(slow, Found::Live, at(3)).unwrap();
        let slow = local(&slow);
        let later = metadata(&id(3), "2026-11-13T10:00:00.000Z", "later", &[]);
        let later = registry.discovered(later, Found::Live, at(3)).unwrap();
        let later = local(&later);
        let short = |why: &str| ClientEvent::AwaitingResources(why.into());
        registry.client(&blocked, ClientEvent::Starting, at(4));
        registry.client(&blocked, short("not enough memory: 2 bytes needed"), at(5));
        registry.client(&later, short("not enough memory: 1 bytes needed"), at(6));
        registry.client(
            &later,
            short("not enough file descriptors: 1 needed"),
            at(7),
        );
        registry.client(&slow, ClientEvent::LoadingSlowly, at(8));
        assert_eq!(
            shown(&registry),
            [
                "Starting|slow",
                "Awaiting resources|later",
                "Awaiting resources|blocked"
            ]
        );
        assert_eq!(registry.rows()[1].since, at(6));
        assert_eq!(
            registry.condition(&later),
            Some("not enough file descriptors: 1 needed")
        );
        assert_eq!(registry.condition(&slow), Some("library loading slowly"));
        assert!(!registry.starting(&blocked) && !registry.starting(&later));
        assert!(registry.starting(&slow));
        assert_eq!(registry.kind(&blocked), Some(Kind::Unconnected));
        assert_eq!(registry.eligible(), None);
        assert_eq!(registry.attention(), None);
        registry.client(&later, ClientEvent::Starting, at(9));
        assert_eq!(registry.condition(&later), None);
        assert!(registry.starting(&later));
    }

    /// REC-01, REC-02 (pure supplement; #107's review; owner decisions on
    /// #116): a lost client's row keeps its recovery, with its diagnostic,
    /// through a retry's Starting, which is no first start and makes the
    /// row unconnected; a reconnect ends recovery and drops the old
    /// connection's stale status until the new client reports one. A
    /// permanent rejection replaces retrying. Discovery proving the session
    /// gone stops recovery for good, the row staying, but changes nothing
    /// for a connected or final row, and drops a row never connected.
    #[test]
    fn recovery_follows_a_lost_client_until_it_reconnects_or_its_session_is_gone() {
        let mut registry = Registry::new(None);
        let lost = opened(&mut registry, (1, "lost"), true, 1);
        let retrying = |why: &str| ClientEvent::Recovery(Recovery::Retrying(why.into()));
        registry.client(&lost, status(State::Running, 5), at(2));
        registry.client(&lost, ClientEvent::Ended, at(3));
        registry.client(&lost, retrying("reset"), at(3));
        assert_eq!(shown(&registry), ["Disconnected|lost"]);
        assert_eq!(registry.rows()[0].state, SessionState::Disconnected);
        assert_eq!(registry.kind(&lost), Some(Kind::Retained));
        registry.client(&lost, ClientEvent::Starting, at(4));
        assert_eq!(shown(&registry), ["Starting|lost"]);
        assert_eq!(registry.kind(&lost), Some(Kind::Unconnected));
        assert!(!registry.starting(&lost));
        assert_eq!(
            registry.recovery(&lost),
            Some(&Recovery::Retrying("reset".into()))
        );
        registry.client(&lost, ClientEvent::Opened { status: true }, at(5));
        assert_eq!(shown(&registry), ["Starting|lost"]);
        assert!(registry.starting(&lost));
        assert_eq!(registry.recovery(&lost), None);
        registry.client(&lost, status(State::Idle, 6), at(6));
        assert_eq!(shown(&registry), ["Idle|lost"]);
        registry.client(&lost, ClientEvent::Ended, at(7));
        registry.client(&lost, retrying("reset"), at(7));
        let rejected = Recovery::Rejected("unsupported_capability".into());
        registry.client(&lost, ClientEvent::Recovery(rejected.clone()), at(8));
        assert_eq!(registry.recovery(&lost), Some(&rejected));
        let gone = |registry: &mut Registry, suffix, command| {
            let session = metadata(&id(suffix), "2026-11-13T10:00:00.000Z", command, &[]);
            registry.discovered(session, Found::Stale, at(9));
        };
        gone(&mut registry, 1, "lost");
        registry.client(&lost, retrying("reset"), at(10));
        assert_eq!(registry.recovery(&lost), Some(&Recovery::Gone));
        let connected = opened(&mut registry, (2, "connected"), true, 1);
        let finished = opened(&mut registry, (3, "finished"), true, 1);
        registry.client(&finished, ended(Outcome::Exit(0), None), at(2));
        registry.client(&finished, ClientEvent::Ended, at(3));
        let unopened = metadata(&id(4), "2026-11-13T10:00:00.000Z", "unopened", &[]);
        let unopened = registry.discovered(unopened, Found::Live, at(1)).unwrap();
        registry.client(&local(&unopened), retrying("missing"), at(2));
        for (suffix, command) in [(2, "connected"), (3, "finished"), (4, "unopened")] {
            gone(&mut registry, suffix, command);
        }
        assert_eq!(registry.recovery(&connected), None);
        assert_eq!(registry.recovery(&finished), None);
        assert!(registry.finished(&finished));
        assert!(!registry.finished(&lost) && !registry.finished(&connected));
        assert_eq!(registry.kind(&local(&unopened)), None);
        assert_eq!(
            shown(&registry),
            [
                "Succeeded|finished",
                "Disconnected|lost",
                "Starting|connected"
            ]
        );
    }

    /// Not-connected row labels (glossary) and DRW-07 (#1294): a row that was
    /// connected keeps Disconnected with its history once its session is
    /// proven gone, since its connection was lost, whether a passive retry's
    /// client failed before or after the proof, or the proof came from a
    /// retry's library. Before the proof a retry shows as it runs.
    #[test]
    fn a_lost_row_proven_gone_is_disconnected_whichever_the_monitor_learns_first() {
        let unavailable = || ClientEvent::Unavailable("no daemon".into());
        fn stale(registry: &mut Registry, _: &SessionAt, at: SystemTime) {
            let session = metadata(&id(1), "2026-11-13T10:00:00.000Z", "lost", &[]);
            registry.discovered(session, Found::Stale, at);
        }
        fn vanished(registry: &mut Registry, lost: &SessionAt, at: SystemTime) {
            registry.client(lost, ClientEvent::Recovery(Recovery::Gone), at);
        }
        type Proof = fn(&mut Registry, &SessionAt, SystemTime);
        let proofs: [Proof; 2] = [stale, vanished];
        for proof in proofs {
            for proven_first in [false, true] {
                let mut registry = Registry::new(None);
                let lost = opened(&mut registry, (1, "lost"), true, 1);
                registry.client(&lost, ClientEvent::Ended, at(3));
                registry.client(&lost, ClientEvent::Starting, at(4));
                if proven_first {
                    proof(&mut registry, &lost, at(5));
                    registry.client(&lost, unavailable(), at(6));
                } else {
                    registry.client(&lost, unavailable(), at(5));
                    assert_eq!(shown(&registry), ["Unavailable|lost"]);
                    proof(&mut registry, &lost, at(6));
                }
                assert_eq!(shown(&registry), ["Disconnected|lost"]);
                assert_eq!(registry.rows()[0].since, at(3));
                assert_eq!(registry.kind(&lost), Some(Kind::Retained));
                assert_eq!(registry.recovery(&lost), Some(&Recovery::Gone));
            }
        }
    }

    /// Enter (spec #73, Session registry; #108, #110, pure supplement): a
    /// connected row not known to be final, with or without `status-v1`, is
    /// connected (selected and acquired); a Starting row and an Unavailable
    /// row without a connected client, uncertain or failed, are unconnected
    /// (selected without acquiring); Disconnected and final rows are retained
    /// (selected read-only, #116); an unknown row has none.
    /// Control and display change nothing.
    #[test]
    fn enter_kinds_follow_each_row_condition() {
        let mut registry = Registry::new(Some(OWN.parse().unwrap()));
        let sessions = [1, 2, 3, 4, 5, 6].map(|suffix| {
            let created = format!("2026-11-13T10:00:0{suffix}.000Z");
            metadata(&id(suffix), &created, "cmd", &[])
        });
        for session in &sessions {
            registry.discovered(session.clone(), Found::Live, at(1));
        }
        let uncertain = metadata(&id(8), "2026-11-13T10:00:08.000Z", "cmd", &[]);
        registry.discovered(uncertain, Found::Uncertain, at(1));
        let key = |index: usize| local(&sessions[index]);
        registry.client(&key(0), ClientEvent::Opened { status: false }, at(2));
        registry.client(&key(1), ClientEvent::Opened { status: true }, at(2));
        registry.client(&key(2), ClientEvent::Opened { status: true }, at(2));
        registry.client(&key(2), ended(Outcome::Exit(0), None), at(3));
        registry.client(&key(3), ClientEvent::Unavailable("no".into()), at(2));
        registry.client(&key(4), ClientEvent::Opened { status: false }, at(2));
        registry.client(&key(4), ClientEvent::Ended, at(3));
        for event in [
            ClientEvent::Presentation(Presentation::Revoked(crate::terminal::Revocation::Takeover)),
            ClientEvent::Answer(
                2,
                Answer {
                    verdict: Verdict::Accepted,
                    ended: None,
                },
            ),
        ] {
            registry.client(&key(0), event, at(4));
        }
        let kinds: Vec<_> = (0..6).map(|index| registry.kind(&key(index))).collect();
        assert_eq!(
            kinds,
            [
                Some(Kind::Connected),
                Some(Kind::Connected),
                Some(Kind::Retained),
                Some(Kind::Unconnected),
                Some(Kind::Retained),
                Some(Kind::Unconnected),
            ]
        );
        assert_eq!(
            registry.kind(&SessionAt::local(id(8).parse().unwrap())),
            Some(Kind::Unconnected)
        );
        assert_eq!(
            registry.kind(&SessionAt::local(id(7).parse().unwrap())),
            None
        );
        let first = registry.rows().into_iter().find(|row| row.id == key(0));
        assert_eq!(first.map(|row| row.since), Some(at(2)));
    }

    /// DSC-01 (initial-selection case, pure supplement) and the confirmed
    /// exclusion: initial selection may take only a connected row whose
    /// status is known and not final, the first in row order; a final row,
    /// a disconnected row with a stale status and every not-connected row
    /// are never eligible. A row awaits its client while Starting, also
    /// once opened with `status-v1` until its status arrives.
    #[test]
    fn only_a_connected_row_with_a_known_nonfinal_status_is_eligible() {
        let mut registry = Registry::new(None);
        let starting = metadata(&id(1), "2026-11-13T10:00:00.000Z", "starting", &[]);
        let unsure = metadata(&id(2), "2026-11-13T10:00:00.000Z", "unsure", &[]);
        registry.discovered(starting.clone(), Found::Live, at(1));
        registry.discovered(unsure.clone(), Found::Uncertain, at(1));
        let awaiting = opened(&mut registry, (3, "awaiting"), true, 1);
        let without = opened(&mut registry, (4, "without"), false, 1);
        let lost = opened(&mut registry, (5, "lost"), true, 1);
        registry.client(&lost, status(State::NeedsAttention, 90), at(2));
        registry.client(&lost, ClientEvent::Ended, at(3));
        let failed = opened(&mut registry, (6, "failed"), true, 1);
        registry.client(&failed, ended(Outcome::Exit(1), Some(95)), at(2));
        assert_eq!(registry.eligible(), None);
        let starts: Vec<_> = [&local(&starting), &local(&unsure), &awaiting]
            .into_iter()
            .chain([&without, &lost, &failed])
            .map(|key| registry.starting(key))
            .collect();
        assert_eq!(starts, [true, false, true, false, false, false]);
        let idle = opened(&mut registry, (7, "idle"), true, 1);
        registry.client(&idle, status(State::Idle, 99), at(4));
        assert_eq!(registry.eligible(), Some(idle.clone()));
        registry.client(&awaiting, status(State::Running, 10), at(5));
        assert!(!registry.starting(&awaiting));
        assert_eq!(registry.eligible(), Some(awaiting));
        assert!(!registry.starting(&SessionAt::local(id(9).parse().unwrap())));
    }

    /// DEL-01 (pure supplement, #117, #1373): the words of each offer, which
    /// every monitor shows on the button that confirms it.
    #[test]
    fn an_offer_says_what_will_happen() {
        assert_eq!(Offer::TerminateAndRemove.label(), "Terminate and remove");
        assert_eq!(Offer::Remove.label(), "Remove");
    }

    /// DEL-01 and DEL-02 (pure supplement, #117): Delete offers Terminate
    /// and remove on a live row and Remove alone on a final row or one whose
    /// daemon is proven gone (owner decision on #116); confirming takes the
    /// offer made at that moment and shows the row Terminating or Removing in
    /// place, and nothing more is offered while it is under way, so a
    /// repeated Delete sends nothing. An unconfirmed Kill keeps it pending
    /// with why; a refused one ends it with why, and confirming again clears
    /// that. Dismissal drops the row for the run: rediscovery, live or
    /// stale, never lists it again.
    #[test]
    fn delete_offers_remove_once_final_or_gone_and_dismissal_is_run_local() {
        let mut registry = Registry::new(None);
        let live = opened(&mut registry, (1, "live"), true, 1);
        registry.client(&live, status(State::Running, 5), at(5));
        let refused = opened(&mut registry, (2, "refused"), true, 1);
        registry.client(&refused, status(State::Idle, 4), at(4));
        let finished = opened(&mut registry, (3, "finished"), true, 1);
        registry.client(&finished, ended(Outcome::Exit(0), Some(3)), at(3));
        let lost = opened(&mut registry, (4, "lost"), true, 1);
        registry.client(&lost, ClientEvent::Ended, at(2));
        assert_eq!(registry.offer(&lost), Some(Offer::TerminateAndRemove));
        let stale = metadata(&id(4), "2026-11-13T10:00:00.000Z", "lost", &[]);
        registry.discovered(stale, Found::Stale, at(6));
        let offers = [&live, &refused, &finished, &lost].map(|id| registry.offer(id));
        assert_eq!(
            offers,
            [
                Some(Offer::TerminateAndRemove),
                Some(Offer::TerminateAndRemove),
                Some(Offer::Remove),
                Some(Offer::Remove),
            ]
        );
        let confirmed = registry
            .confirm(&live)
            .map(|(subject, offer)| (subject.at(), offer));
        assert_eq!(confirmed, Some((live.clone(), Offer::TerminateAndRemove)));
        assert_eq!(registry.offer(&live), None);
        assert_eq!(registry.confirm(&live), None);
        let unconfirmed = ClientEvent::Termination(Termination::Unconfirmed("lost".into()));
        registry.client(&live, unconfirmed, at(6));
        assert_eq!(
            registry.error(&live),
            Some("Termination not confirmed: lost")
        );
        assert_eq!(registry.offer(&live), None);
        registry.confirm(&refused);
        let refusal = ClientEvent::Termination(Termination::Refused("busy".into()));
        registry.client(&refused, refusal, at(6));
        assert_eq!(registry.error(&refused), Some("Termination refused: busy"));
        assert_eq!(registry.offer(&refused), Some(Offer::TerminateAndRemove));
        let removed = registry.confirm(&finished).map(|(_, offer)| offer);
        assert_eq!(removed, Some(Offer::Remove));
        assert_eq!(
            shown(&registry),
            [
                "Terminating|live",
                "Idle|refused",
                "Removing|finished",
                "Disconnected|lost"
            ]
        );
        registry.confirm(&refused);
        assert_eq!(registry.error(&refused), None);
        registry.dismiss(&live);
        let again = metadata(&id(1), "2026-11-13T10:00:00.000Z", "live", &[]);
        assert_eq!(registry.discovered(again.clone(), Found::Live, at(7)), None);
        registry.discovered(again, Found::Stale, at(8));
        registry.client(&live, ClientEvent::Opened { status: true }, at(8));
        assert_eq!(registry.kind(&live), None);
        assert_eq!(registry.offer(&live), None);
        assert_eq!(registry.error(&live), None);
        assert_eq!(registry.rows().len(), 3);
    }

    /// TRM-06 label cases: the latest nonempty title, otherwise command and
    /// arguments, shown literally with controls escaped and never the
    /// session ID; an empty or unset title keeps the latest nonempty one.
    #[test]
    fn labels_are_the_latest_nonempty_title_or_command_and_arguments_literally() {
        let mut registry = Registry::new(None);
        let session = metadata(
            &id(1),
            "2026-11-13T10:00:00.000Z",
            "/bin/bash",
            &["-c", "echo\thi\x1b[2J"],
        );
        let key = local(&session);
        registry.discovered(session, Found::Live, at(1));
        assert_eq!(registry.rows()[0].label, "/bin/bash -c echo\\thi\\u{1b}[2J");
        for (title, expected) in [
            (Some("Build 日本"), "Build 日本"),
            (Some(""), "Build 日本"),
            (None, "Build 日本"),
            (Some("a\x07b"), "a\\u{7}b"),
        ] {
            registry.client(&key, titled(title), at(2));
            assert_eq!(registry.rows()[0].label, expected);
        }
        assert!(!registry.rows()[0].label.contains(key.id.as_str()));
    }

    /// TRM-06 / SEL-01 (cell-safe truncation; owner decision on #112,
    /// 2026-11-16: nothing marquees): text that fits its cells is kept
    /// whole, at the limit too; one cell past it, it ends with `…` within
    /// them. Truncation never splits a wide character, so a wide character
    /// that would cross the limit leaves a blank cell's room, and combining
    /// marks stay with their base. No cell holds nothing at all.
    #[test]
    fn overflowing_text_is_truncated_display_cell_safe_with_an_ellipsis() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("abcd", 3), "ab…");
        assert_eq!(truncate("日本語", 6), "日本語");
        assert_eq!(truncate("日本語", 5), "日本…");
        assert_eq!(truncate("日本語", 4), "日…");
        assert_eq!(truncate("e\u{301}xy", 2), "e\u{301}…");
        assert_eq!(truncate("e\u{301}x", 2), "e\u{301}x");
        assert_eq!(truncate("ab", 1), "…");
        assert_eq!(truncate("ab", 0), "");
        assert_eq!(truncate("", 0), "");
    }

    const FIRST: PublicKey = PublicKey::from_bytes([1; 32]);
    const SECOND: PublicKey = PublicKey::from_bytes([2; 32]);

    /// A session a relay advertises, with `id`'s session ID, running
    /// `command` with `arguments`.
    fn advertisement(suffix: u8, command: &[u8], arguments: &[&[u8]]) -> Session {
        let id: SessionId = id(suffix).parse().unwrap();
        Session {
            id: id.bytes(),
            encoding: 1,
            command: command.to_vec(),
            arguments: arguments.iter().map(|argument| argument.to_vec()).collect(),
            working_directory: b"/home/sam".to_vec(),
            depth: 1,
            created_at: *b"2026-11-27T09:30:00.000Z",
            release: "2.4.0".to_owned(),
        }
    }

    fn remote(relay: PublicKey, suffix: u8) -> SessionAt {
        SessionAt::remote(relay, id(suffix).parse().unwrap())
    }

    /// Each row as `status|machine|label`, in order.
    fn machines(registry: &Registry) -> Vec<String> {
        let rows = registry.rows().into_iter();
        let row = |row: View| format!("{}|{}|{}", row.status, row.machine.unwrap(), row.label);
        rows.map(row).collect()
    }

    /// ADV-05 and SEL-04 (pure supplement): a local session and sessions
    /// on two relays with one session ID are three rows, in the existing
    /// order, each with its machine: `local` or the relay's name.
    #[test]
    fn adv_05_one_session_id_on_three_machines_is_three_rows() {
        let mut registry = Registry::new(None);
        registry.relay(FIRST, "buildbox".to_owned());
        registry.relay(SECOND, "laptop".to_owned());
        let local = metadata(&id(1), "2026-11-13T10:00:00.000Z", "top", &[]);
        registry.discovered(local, Found::Uncertain, at(3));
        registry.advertised(FIRST, advertisement(1, b"vim", &[b"notes.txt"]), at(1));
        registry.advertised(SECOND, advertisement(1, b"htop", &[]), at(2));
        assert_eq!(
            machines(&registry),
            [
                "Unavailable|local|top",
                "Starting|laptop|htop",
                "Starting|buildbox|vim notes.txt"
            ]
        );
        let ids: Vec<_> = registry.rows().into_iter().map(|row| row.id).collect();
        assert_eq!(
            ids,
            [
                SessionAt::local(id(1).parse().unwrap()),
                remote(SECOND, 1),
                remote(FIRST, 1)
            ]
        );
    }

    /// SEL-04 (#199, item 1): a monitor that remembers no relay has no
    /// machine column.
    #[test]
    fn a_monitor_that_remembers_no_relay_has_no_machine_column() {
        let mut registry = Registry::new(None);
        let local = metadata(&id(1), "2026-11-13T10:00:00.000Z", "top", &[]);
        registry.discovered(local, Found::Uncertain, at(1));
        assert_eq!(registry.rows()[0].machine, None);
    }

    /// ADV-01, ADV-04 and STR-02 (pure supplement; #195, #503): an
    /// advertisement adds a row, which wants a client through a session
    /// stream, and a later one replaces what it lists; a withdrawal applies
    /// the local row rule, so a row never connected is dropped and a
    /// connected one stays Disconnected. A remote row offers Delete as a
    /// local one does, for its remote session.
    #[test]
    fn adv_04_advertisements_add_and_replace_rows_and_withdrawals_follow_the_local_rule() {
        let mut registry = Registry::new(None);
        registry.relay(FIRST, "buildbox".to_owned());
        let vim = advertisement(1, b"vim", &[]);
        let wanted = registry.advertised(FIRST, vim.clone(), at(1));
        assert_eq!(wanted, Some(Subject::Remote(FIRST, Box::new(vim))));
        registry.advertised(FIRST, advertisement(2, b"top", &[]), at(1));
        let nvim = advertisement(1, b"nvim", &[]);
        assert_eq!(registry.advertised(FIRST, nvim.clone(), at(2)), None);
        assert_eq!(
            machines(&registry),
            ["Starting|buildbox|nvim", "Starting|buildbox|top"]
        );
        assert_eq!(registry.rows()[0].since, at(1), "a change keeps its row");
        assert_eq!(registry.kind(&remote(FIRST, 1)), Some(Kind::Unconnected));
        assert_eq!(
            registry.offer(&remote(FIRST, 1)),
            Some(Offer::TerminateAndRemove)
        );
        let confirmed = registry.confirm(&remote(FIRST, 1));
        let subject = Subject::Remote(FIRST, Box::new(nvim));
        assert_eq!(confirmed, Some((subject, Offer::TerminateAndRemove)));

        let opened = ClientEvent::Opened { status: false };
        registry.client(&remote(FIRST, 2), opened, at(3));
        registry.client(&remote(FIRST, 2), ClientEvent::Ended, at(4));
        registry.withdrawn(FIRST, remote(FIRST, 1).id.bytes());
        registry.withdrawn(FIRST, remote(FIRST, 2).id.bytes());
        assert_eq!(machines(&registry), ["Disconnected|buildbox|top"]);
        assert_eq!(registry.recovery(&remote(FIRST, 2)), Some(&Recovery::Gone));
    }

    /// ADV-04 and STR-02 (#195, #503): a new link connection to a relay
    /// discards what the previous one advertised, and only that relay's. A
    /// connected row it advertises again recovers again and wants a fresh
    /// client; one whose client is starting or connected wants none, and a
    /// dismissed one never comes back.
    #[test]
    fn adv_04_a_new_link_connection_discards_what_its_relay_advertised() {
        let mut registry = Registry::new(None);
        registry.relay(FIRST, "buildbox".to_owned());
        registry.relay(SECOND, "laptop".to_owned());
        registry.advertised(FIRST, advertisement(1, b"vim", &[]), at(1));
        registry.advertised(FIRST, advertisement(2, b"top", &[]), at(1));
        registry.advertised(SECOND, advertisement(1, b"htop", &[]), at(1));
        let local = metadata(&id(1), "2026-11-13T10:00:00.000Z", "bash", &[]);
        registry.discovered(local, Found::Uncertain, at(1));
        let opened = ClientEvent::Opened { status: false };
        registry.client(&remote(FIRST, 1), opened.clone(), at(2));
        registry.client(&remote(FIRST, 1), ClientEvent::Ended, at(3));
        let held = registry.relinked(FIRST, at(3));
        assert_eq!(held, [remote(FIRST, 1), remote(FIRST, 2)]);
        assert_eq!(
            machines(&registry),
            [
                "Disconnected|buildbox|vim",
                "Unavailable|local|bash",
                "Starting|laptop|htop"
            ]
        );
        assert_eq!(registry.recovery(&remote(FIRST, 1)), Some(&Recovery::Gone));
        let again = registry.advertised(FIRST, advertisement(1, b"vim", &[]), at(4));
        assert!(again.is_some(), "a connected row wants a fresh client");
        assert_eq!(registry.recovery(&remote(FIRST, 1)), None);
        assert_eq!(registry.kind(&remote(FIRST, 1)), Some(Kind::Unconnected));
        assert!(
            registry
                .advertised(FIRST, advertisement(1, b"vim", &[]), at(5))
                .is_none()
        );
        registry.client(&remote(FIRST, 1), opened, at(6));
        assert!(
            registry
                .advertised(FIRST, advertisement(1, b"vim", &[]), at(7))
                .is_none()
        );
        registry.advertised(FIRST, advertisement(2, b"top", &[]), at(2));
        assert_eq!(machines(&registry).len(), 4);
        registry.dismiss(&remote(FIRST, 2));
        assert_eq!(
            registry.advertised(FIRST, advertisement(2, b"top", &[]), at(8)),
            None
        );
        assert_eq!(machines(&registry).len(), 3);
    }

    /// LOSS-02 and STR-02 (#1160): a relay can link again before the end
    /// of a client its last link connection held is heard. That client
    /// went with its link, so the row is Disconnected at once and the new
    /// snapshot's advertisement wants a fresh client. The old end heard
    /// late leaves the row Disconnected until the fresh client opens.
    #[test]
    fn a_relink_heard_before_an_old_clients_end_still_wants_a_fresh_client() {
        let mut registry = Registry::new(None);
        registry.relay(FIRST, "buildbox".to_owned());
        registry.advertised(FIRST, advertisement(1, b"vim", &[]), at(1));
        registry.advertised(FIRST, advertisement(2, b"top", &[]), at(1));
        let opened = ClientEvent::Opened { status: false };
        registry.client(&remote(FIRST, 1), opened.clone(), at(2));
        registry.client(&remote(FIRST, 2), opened.clone(), at(2));
        registry.client(&remote(FIRST, 2), ClientEvent::Ended, at(2));
        let restarted = registry.advertised(FIRST, advertisement(2, b"top", &[]), at(2));
        assert!(restarted.is_some(), "top starts again on the same link");
        registry.relinked(FIRST, at(3));
        assert_eq!(
            machines(&registry),
            ["Disconnected|buildbox|vim", "Disconnected|buildbox|top"]
        );
        for suffix in [1, 2] {
            let again = registry.advertised(FIRST, advertisement(suffix, b"x", &[]), at(4));
            assert!(again.is_some(), "{suffix}'s client went with its link");
        }
        registry.client(&remote(FIRST, 1), ClientEvent::Ended, at(5));
        assert_eq!(registry.kind(&remote(FIRST, 1)), Some(Kind::Retained));
        registry.client(&remote(FIRST, 1), opened, at(6));
        assert!(registry.connected(&remote(FIRST, 1)));
    }

    /// #195: every advertised field is hostile text: control characters
    /// are escaped and bytes that are not UTF-8 are replaced, in the label
    /// and in the relay's name alike.
    #[test]
    fn advertised_text_and_relay_names_are_shown_literally() {
        let mut registry = Registry::new(None);
        registry.relay(FIRST, "box\x1b[2J".to_owned());
        registry.advertised(FIRST, advertisement(1, b"vi\x1b[2J", &[b"\xff"]), at(1));
        let [row] = registry.rows().try_into().unwrap();
        assert_eq!(row.label, "vi\\u{1b}[2J \u{fffd}");
        assert_eq!(row.machine.as_deref(), Some("box\\u{1b}[2J"));
    }

    mod down {
        //! SEL-05 and REV-02 (pure supplements; #199, item 2; V17): the rows
        //! of a relay whose link is down.
        use super::*;
        use crate::down::Behind;
        use std::time::Duration;

        const FIRST: PublicKey = PublicKey::from_bytes([1; 32]);
        const SECOND: PublicKey = PublicKey::from_bytes([2; 32]);

        fn at(seconds: u64) -> SystemTime {
            SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
        }

        fn session(suffix: u8, command: &[u8]) -> Session {
            Session {
                id: [suffix; 16],
                encoding: 1,
                command: command.to_vec(),
                arguments: Vec::new(),
                working_directory: b"/".to_vec(),
                depth: 1,
                created_at: *b"2026-11-27T09:30:00.000Z",
                release: "2.4.0".to_owned(),
            }
        }

        fn remote(relay: PublicKey, suffix: u8) -> SessionAt {
            SessionAt::remote(relay, SessionId::from_bytes([suffix; 16]))
        }

        /// Each row as `status|machine|label|since`, in order.
        fn rows(registry: &Registry) -> Vec<String> {
            let row = |row: View| {
                let since = row.since.duration_since(SystemTime::UNIX_EPOCH).unwrap();
                let machine = row.machine.unwrap();
                format!("{}|{machine}|{}|{}", row.status, row.label, since.as_secs())
            };
            registry.rows().into_iter().map(row).collect()
        }

        /// The rows of a relay whose link is down say its label since the
        /// monitor first heard that label, whatever their connection or current
        /// status, and sort where Disconnected rows sort; a final row keeps its
        /// outcome, and a confirmed Delete still shows. Each recovers as the
        /// link's ending says. Another relay's rows are untouched; a new label
        /// starts its own time, and a link established again ends it.
        #[test]
        fn sel_05_a_down_relays_rows_say_its_label_until_it_links_again() {
            let mut registry = Registry::new(None);
            registry.relay(FIRST, "buildbox".to_owned());
            registry.relay(SECOND, "laptop".to_owned());
            for (suffix, command) in [(1, &b"vim"[..]), (2, b"top"), (3, b"make"), (4, b"htop")] {
                registry.advertised(FIRST, session(suffix, command), at(1));
            }
            registry.advertised(SECOND, session(1, b"mutt"), at(1));
            registry.client(
                &remote(FIRST, 1),
                ClientEvent::Opened { status: true },
                at(2),
            );
            let running = Status {
                state: State::Running,
                changed: at(2),
                episode: None,
            };
            let report = ClientEvent::Report(Report::Status(running));
            registry.client(&remote(FIRST, 1), report.clone(), at(2));
            registry.client(
                &remote(SECOND, 1),
                ClientEvent::Opened { status: true },
                at(2),
            );
            registry.client(&remote(SECOND, 1), report, at(2));
            let done = Final {
                outcome: Outcome::Exit(0),
                changed: Some(at(3)),
            };
            registry.client(
                &remote(FIRST, 3),
                ClientEvent::Report(Report::Final(done)),
                at(3),
            );
            registry.confirm(&remote(FIRST, 4));

            let retrying = Recovery::Retrying("buildbox: incompatible".to_owned());
            let upgrade = Label::Upgrade(Behind::Monitor);
            registry.down(FIRST, &retrying, upgrade, at(5));
            registry.down(FIRST, &retrying, upgrade, at(9));
            assert_eq!(
                rows(&registry),
                [
                    "Running|laptop|mutt|2",
                    "Succeeded|buildbox|make|1",
                    "Upgrade|buildbox|vim|5",
                    "Upgrade|buildbox|top|5",
                    "Terminating|buildbox|htop|5",
                ]
            );
            assert_eq!(registry.eligible(), Some(remote(SECOND, 1)));
            assert_eq!(registry.recovery(&remote(FIRST, 2)), Some(&retrying));
            assert_eq!(registry.recovery(&remote(SECOND, 1)), None);

            let says = |registry: &Registry| -> Vec<String> {
                let rows = registry.rows().into_iter();
                let buildbox = rows.filter(|row| row.machine.as_deref() == Some("buildbox"));
                let at = |row: &View| row.since.duration_since(SystemTime::UNIX_EPOCH).unwrap();
                buildbox
                    .map(|row| format!("{}|{}", row.status, at(&row).as_secs()))
                    .collect()
            };
            let rejected = Recovery::Rejected("buildbox: disconnected".to_owned());
            for (label, text, state, now, recovery) in [
                (
                    Label::LinkLost,
                    "Link lost",
                    SessionState::LinkLost,
                    10,
                    &retrying,
                ),
                (
                    Label::OnHold,
                    "On hold",
                    SessionState::OnHold,
                    11,
                    &retrying,
                ),
                (
                    Label::RelayFull,
                    "Relay full",
                    SessionState::RelayFull,
                    12,
                    &retrying,
                ),
                (
                    Label::Disconnected,
                    "Disconnected",
                    SessionState::LinkDisconnected,
                    13,
                    &rejected,
                ),
            ] {
                registry.down(FIRST, recovery, label, at(now));
                let rows = registry.rows();
                let down = rows.iter().filter(|row| row.status == text);
                let states: Vec<_> = down.map(|row| row.state).collect();
                assert_eq!(states, [state; 2], "{text}");
                let down = format!("{text}|{now}");
                let terminating = format!("Terminating|{now}");
                assert_eq!(
                    says(&registry),
                    ["Succeeded|1", &down, &down, &terminating],
                    "{text}"
                );
                assert_eq!(registry.recovery(&remote(FIRST, 1)), Some(recovery));
            }
            registry.relinked(FIRST, at(20));
            let labels = ["Link lost", "On hold", "Relay full", "Upgrade"];
            let rows = registry.rows();
            let still = rows
                .iter()
                .filter(|row| labels.contains(&row.status.as_str()));
            assert_eq!(still.count(), 0, "a relay linked again: {rows:?}");
        }
    }

    mod held {
        //! ST-17 and ST-18 (pure supplements, #2078): a row under a confirmed Delete
        //! keeps the group and place it had, whatever becomes of its session, until
        //! it goes or the Delete fails.
        use super::*;

        /// A row that needs attention since 300, one Running since 200 and one Idle
        /// since 100, in that order.
        fn three() -> (Registry, [SessionAt; 3]) {
            let mut registry = Registry::new(None);
            let ids = [
                (3, "asks", status(State::NeedsAttention, 300)),
                (2, "works", status(State::Running, 200)),
                (1, "rests", status(State::Idle, 100)),
            ]
            .map(|(suffix, command, report)| {
                let id = opened(&mut registry, (suffix, command), true, 1);
                registry.client(&id, report, at(2));
                id
            });
            (registry, ids)
        }

        fn unconfirmed() -> ClientEvent {
            ClientEvent::Termination(Termination::Unconfirmed("lost".into()))
        }

        fn refused() -> ClientEvent {
            ClientEvent::Termination(Termination::Refused("busy".into()))
        }

        /// Its command ending, either way, its status changing, its connection lost
        /// or its Kill unconfirmed never moves a Terminating row, up or down; it goes
        /// from its place.
        #[test]
        fn st_17_a_terminating_row_keeps_its_place_whatever_its_session_does() {
            for event in [
                ended(Outcome::Exit(1), Some(900)),
                ended(Outcome::Exit(0), None),
                ended(Outcome::Signal(9), Some(1)),
                status(State::NeedsAttention, 900),
                status(State::Running, 900),
                status(State::Idle, 1),
                ClientEvent::Ended,
                unconfirmed(),
            ] {
                let (mut registry, [_, works, _]) = three();
                registry.confirm(&works);
                registry.client(&works, event.clone(), at(950));
                assert_eq!(
                    shown(&registry),
                    ["Needs attention|asks", "Terminating|works", "Idle|rests"],
                    "{event:?}"
                );
                registry.dismiss(&works);
                assert_eq!(shown(&registry), ["Needs attention|asks", "Idle|rests"]);
            }
        }

        /// A relay's link going down, its label changing or it linking again never
        /// moves a Terminating row, nor one confirmed while the link was down.
        #[test]
        fn st_17_a_terminating_row_keeps_its_place_whatever_its_link_does() {
            let mut registry = Registry::new(None);
            registry.relay(FIRST, "buildbox".to_owned());
            for (suffix, command, state) in [
                (1, &b"vim"[..], State::Running),
                (2, b"top", State::Idle),
                (3, b"make", State::Idle),
            ] {
                let id = remote(FIRST, suffix);
                registry.advertised(FIRST, advertisement(suffix, command, &[]), at(1));
                registry.client(&id, ClientEvent::Opened { status: true }, at(1));
                registry.client(&id, status(state, 10 - u64::from(suffix)), at(2));
            }
            registry.confirm(&remote(FIRST, 1));
            let retrying = Recovery::Retrying("lost".to_owned());
            registry.down(FIRST, &retrying, Label::LinkLost, at(20));
            let lost = ["Terminating|vim", "Link lost|top", "Link lost|make"];
            assert_eq!(shown(&registry), lost);
            registry.confirm(&remote(FIRST, 2));
            registry.down(FIRST, &retrying, Label::OnHold, at(30));
            let held = ["Terminating|vim", "On hold|make", "Terminating|top"];
            assert_eq!(shown(&registry), held);
            registry.relinked(FIRST, at(40));
            let relinked = ["Terminating|vim", "Disconnected|make", "Terminating|top"];
            assert_eq!(shown(&registry), relinked);
        }

        /// A Delete that fails gives the row the group and place of its status at
        /// that moment, not the ones it had; an unconfirmed Kill is no failure yet.
        /// Deleting it again holds the place it has then.
        #[test]
        fn st_17_a_failed_delete_gives_the_row_its_status_place() {
            let (mut registry, [asks, _, _]) = three();
            registry.confirm(&asks);
            registry.client(&asks, status(State::Idle, 50), at(4));
            registry.client(&asks, unconfirmed(), at(5));
            let held = ["Terminating|asks", "Running|works", "Idle|rests"];
            assert_eq!(shown(&registry), held);
            registry.client(&asks, refused(), at(6));
            assert_eq!(
                shown(&registry),
                ["Running|works", "Idle|rests", "Idle|asks"]
            );
            registry.confirm(&asks);
            registry.client(&asks, status(State::NeedsAttention, 900), at(7));
            let again = ["Running|works", "Idle|rests", "Terminating|asks"];
            assert_eq!(shown(&registry), again);
        }

        /// A Removing row whose relay advertises its session again keeps its place
        /// too.
        #[test]
        fn st_18_a_removing_row_keeps_its_place() {
            let mut registry = Registry::new(None);
            for suffix in [1, 2] {
                let id = remote(FIRST, suffix);
                registry.advertised(FIRST, advertisement(suffix, b"vim", &[]), at(1));
                registry.client(&id, ClientEvent::Opened { status: true }, at(1));
                registry.client(&id, ClientEvent::Ended, at(10 - u64::from(suffix)));
                registry.withdrawn(FIRST, id.id.bytes());
            }
            let (_, offer) = registry.confirm(&remote(FIRST, 2)).unwrap();
            assert_eq!(offer, Offer::Remove);
            let held = ["Disconnected|vim", "Removing|vim"];
            assert_eq!(shown(&registry), held);
            registry.advertised(FIRST, advertisement(2, b"vim", &[]), at(50));
            assert_eq!(shown(&registry), held);
        }

        /// The attention jump and the host attention count go by what a session's
        /// daemon says now, never by the place its Delete holds: the row counts
        /// while it is connected and needs attention, by the time that began, and
        /// no longer once it is acknowledged, final, disconnected or behind a link
        /// that is down.
        #[test]
        fn a_held_row_counts_for_the_jump_only_while_it_needs_attention_now() {
            for (event, needing) in [
                (unconfirmed(), 1),
                (status(State::NeedsAttention, 900), 1),
                (status(State::Acknowledged, 900), 0),
                (ended(Outcome::Exit(0), Some(900)), 0),
                (ClientEvent::Ended, 0),
            ] {
                let (mut registry, [asks, _, _]) = three();
                registry.confirm(&asks);
                assert_eq!(registry.attention().as_ref(), Some(&asks));
                registry.client(&asks, event.clone(), at(950));
                assert_eq!(shown(&registry)[0], "Terminating|asks", "{event:?}");
                assert_eq!(registry.needing_attention(), needing, "{event:?}");
                let target = (needing == 1).then_some(&asks);
                assert_eq!(registry.attention().as_ref(), target, "{event:?}");
            }
            let (mut registry, [asks, works, _]) = three();
            registry.confirm(&works);
            registry.client(&works, status(State::NeedsAttention, 900), at(950));
            assert_eq!(shown(&registry)[1], "Terminating|works");
            assert_eq!(registry.needing_attention(), 2);
            assert_eq!(
                registry.attention(),
                Some(works),
                "the newest: not {asks:?}"
            );

            let mut registry = Registry::new(None);
            let id = remote(FIRST, 1);
            registry.advertised(FIRST, advertisement(1, b"vim", &[]), at(1));
            registry.client(&id, ClientEvent::Opened { status: true }, at(1));
            registry.client(&id, status(State::NeedsAttention, 2), at(2));
            registry.confirm(&id);
            assert_eq!(registry.needing_attention(), 1);
            let retrying = Recovery::Retrying("lost".to_owned());
            registry.down(FIRST, &retrying, Label::LinkLost, at(3));
            assert_eq!(registry.needing_attention(), 0);
            assert_eq!(registry.attention(), None);
        }

        /// Initial selection never takes a session that ended, or waits for one
        /// that has reported, because of the place its Delete holds.
        #[test]
        fn initial_selection_goes_by_a_held_rows_status_now() {
            let (mut registry, [asks, works, _]) = three();
            registry.confirm(&asks);
            assert_eq!(registry.eligible().as_ref(), Some(&asks));
            registry.client(&asks, ended(Outcome::Exit(0), None), at(5));
            assert_eq!(shown(&registry)[0], "Terminating|asks");
            assert_eq!(registry.eligible(), Some(works));

            let new = opened(&mut registry, (4, "new"), true, 5);
            registry.confirm(&new);
            assert!(registry.starting(&new));
            registry.client(&new, status(State::Idle, 6), at(6));
            assert!(!registry.starting(&new));
        }
    }
}
