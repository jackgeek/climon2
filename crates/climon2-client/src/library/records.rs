//! The records the library delivers (native revision 1's events), owned by
//! the instance until drained and then by their delivery until it is
//! released: every buffer a delivered record points to lives in that
//! delivery.

use super::{
    allowance::{Held, Load},
    failure::{Fault, bytes},
    families::Selection,
};
use climon2_core::{
    native,
    wire::{
        self, AuthorityIds, Counter, Geometry, GrantReason, NotificationSource, ProgressState,
        RevocationReason, StatusState,
    },
};
pub(super) use clipboard::Copied;
use std::mem;

mod annotations;
mod clipboard;

/// Bytes every record is charged before its variable data: a delivered
/// record is held twice, as its `cm1_record` and as the library's own copy,
/// each charged `sizeof(cm1_record)`. Every buffer either points to is the
/// library copy's, charged once as its payload.
pub(super) const CHARGE: u64 = 2 * mem::size_of::<native::Record>() as u64;

// The library's own copy never outgrows the `cm1_record` charged for it.
const _: () = assert!(mem::size_of::<Event>() <= mem::size_of::<native::Record>());
const TOKEN: u64 = mem::size_of::<native::Bytes>() as u64;

// SAFETY (all three): every field is an integer, a raw pointer or a union of
// them, for which zero (null) is a valid value.
const NO_RECORD: native::Record = unsafe { mem::zeroed() };
const NO_ERROR: native::Error = unsafe { mem::zeroed() };
const NO_COMMAND: native::OptionalCommand = unsafe { mem::zeroed() };
// SAFETY: every field is an integer, for which zero is valid, and zero is
// "unavailable".
const NO_STATUS: native::AvailableStatus = unsafe { mem::zeroed() };
// SAFETY: every field is an integer, for which zero is valid, and zero is
// "unavailable".
const NO_PROGRESS: native::AvailableProgress = unsafe { mem::zeroed() };

// The native status codes follow the wire's states in order, from one.
const _: () = assert!(StatusState::Idle as u32 + 1 == native::IDLE);
const _: () = assert!(StatusState::Running as u32 + 1 == native::RUNNING);
const _: () = assert!(StatusState::NeedsAttention as u32 + 1 == native::NEEDS_ATTENTION);
const _: () = assert!(StatusState::Acknowledged as u32 + 1 == native::ACKNOWLEDGED);
const _: () = assert!(StatusState::Completed as u32 + 1 == native::COMPLETED);
const _: () = assert!(StatusState::Failed as u32 + 1 == native::STATUS_FAILED);

// The native progress codes follow the wire's states in order, from one.
const _: () = assert!(ProgressState::None as u32 + 1 == native::PROGRESS_NONE);
const _: () = assert!(ProgressState::Normal as u32 + 1 == native::PROGRESS_NORMAL);
const _: () = assert!(ProgressState::Indeterminate as u32 + 1 == native::PROGRESS_INDETERMINATE);
const _: () = assert!(ProgressState::Error as u32 + 1 == native::PROGRESS_ERROR);
const _: () = assert!(ProgressState::Paused as u32 + 1 == native::PROGRESS_PAUSED);

/// What a record does to the restoration under way (#99).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Restoring {
    Begins,
    Progresses,
    Ends,
    Neither,
}

/// One record, as the library holds it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Event {
    /// One accepted request's outcome.
    Response(Response),
    /// What the session reports about itself.
    Metadata(Metadata),
    /// A control, restoration or display record (#94).
    Presentation(Presentation),
    /// An explicit error the stream reports, such as a connection failure.
    Diagnostic(Fault),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Response {
    /// The caller's public request ID.
    pub(super) id: u64,
    pub(super) outcome: Outcome,
    /// Its active result, if it carries one.
    pub(super) answer: Option<Answer>,
}

/// Session metadata records.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Metadata {
    /// The atomic Initial metadata after a successful Open.
    Initial(Initial),
    /// A Title changed, by value; never unavailable.
    Title(Title),
    /// A change of the session's status, a notification or a change of
    /// its progress.
    Report(Report),
    /// The command's final result, after an Initial metadata that did not
    /// know it (#94), and its final status when `status-v1` is selected
    /// (#95).
    Final(Command, Option<Status>),
}

/// What the session reports about its status, notifications and progress.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Report {
    /// A Status changed: an effective nonfinal status (#95).
    Status(Status),
    /// A Notification (#98): inert text and the episode it requested or
    /// joined.
    Notification(Notification),
    /// A Progress changed (#98): the retained normalized progress.
    Progress(wire::Progress),
    /// User content carried by value and never logged.
    Content(Content),
}

/// User content a record carries by value, which the library never logs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Content {
    /// A Clipboard (#476, ADR 0023): the notice of a copy or of a write
    /// too large to hold, or bytes of a pulled copy and their end.
    Clipboard(Copied),
    /// The session's whole current annotations (#607): the initial record,
    /// right after the Initial metadata, or a change.
    Annotations {
        initial: bool,
        value: wire::Annotations,
    },
}

impl From<wire::Clipboard> for Report {
    fn from(clipboard: wire::Clipboard) -> Self {
        Self::Content(Content::Clipboard(Copied::from(clipboard)))
    }
}

impl Report {
    fn bytes(&self) -> u64 {
        match self {
            Self::Notification(notification) => notification.bytes(),
            Self::Content(content) => content.bytes(),
            Self::Status(_) | Self::Progress(_) => 0,
        }
    }

    fn native(&self) -> (u32, native::RecordData) {
        match self {
            Self::Status(status) => (
                native::STATUS,
                native::RecordData {
                    status: status.native(),
                },
            ),
            Self::Notification(notification) => (
                native::NOTIFICATION,
                native::RecordData {
                    notification: notification.native(),
                },
            ),
            Self::Progress(value) => (
                native::PROGRESS,
                native::RecordData {
                    progress: progress(*value),
                },
            ),
            Self::Content(content) => content.native(),
        }
    }
}

impl Content {
    /// A change of the session's annotations, after the initial record:
    /// ordinary work (#607).
    pub(super) fn changed(value: wire::Annotations) -> Self {
        Self::Annotations {
            initial: false,
            value,
        }
    }

    fn bytes(&self) -> u64 {
        match self {
            Self::Clipboard(copied) => copied.bytes(),
            Self::Annotations { value, .. } => annotations::bytes(value),
        }
    }

    fn native(&self) -> (u32, native::RecordData) {
        match self {
            Self::Clipboard(copied) => (
                native::CLIPBOARD,
                native::RecordData {
                    clipboard: copied.native(),
                },
            ),
            Self::Annotations { value, .. } => (
                native::ANNOTATIONS,
                native::RecordData {
                    annotations: annotations::annotations(value),
                },
            ),
        }
    }
}

/// What the daemon presents to the role it controls, under immutable
/// period and restoration identities.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Presentation {
    /// Control granted: a new period and its restoration, at the session's
    /// effective geometry.
    Granted(AuthorityIds, Geometry, GrantReason),
    /// Control revoked under the authority it ends.
    Revoked(AuthorityIds, RevocationReason),
    /// What the held period shows.
    Screen(Screen),
}

/// The records of a held period: its restorations, terminal bytes and
/// geometry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Screen {
    /// A restoration's beginning, at the geometry its bytes use.
    Begin(AuthorityIds, Geometry),
    /// The beginning of a session's last screen (#1913), which comes with
    /// no control: its Display and its complete follow as a restoration's
    /// do.
    Last(AuthorityIds, Geometry),
    /// Nonempty exact terminal bytes, of a restoration or live.
    Display(AuthorityIds, Box<[u8]>),
    /// Every Display of the restoration was sent.
    Complete(AuthorityIds),
    /// The session's effective geometry in a period.
    Geometry(Counter, Geometry),
}

/// A response's outcome: success, or a non-success with the error that
/// explains it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Outcome {
    Ok,
    /// The request never executed.
    Rejected(Fault),
    Failed(Fault),
    /// Its effect is unknown.
    Indeterminate(Fault),
}

impl Outcome {
    /// `CM1_OK`, `CM1_REJECTED`, `CM1_FAILED` or `CM1_INDETERMINATE`.
    fn code(&self) -> u32 {
        match self {
            Self::Ok => native::OK,
            Self::Rejected(_) => native::REJECTED,
            Self::Failed(_) => native::FAILED,
            Self::Indeterminate(_) => native::INDETERMINATE,
        }
    }

    pub(super) fn fault(&self) -> Option<&Fault> {
        match self {
            Self::Ok => None,
            Self::Rejected(fault) | Self::Failed(fault) | Self::Indeterminate(fault) => Some(fault),
        }
    }
}

impl Response {
    /// A request that never executed.
    pub(super) fn rejected(id: u64, fault: Fault) -> Self {
        Self::unanswered(id, Outcome::Rejected(fault))
    }

    /// A request whose effect is unknown.
    pub(super) fn uncertain(id: u64, fault: Fault) -> Self {
        Self::unanswered(id, Outcome::Indeterminate(fault))
    }

    /// Whether it is a Yield's success, which ends the control period and
    /// any restoration the connection held, with no revocation (ADR 0019).
    pub(super) fn yielded(&self) -> bool {
        matches!(
            self,
            Self {
                outcome: Outcome::Ok,
                answer: Some(Answer::Done(Done::Changed(Changed::Yielded(_)))),
                ..
            }
        )
    }

    /// What it does to a restoration under way (#99): a Yield's success
    /// ends one, for no complete or revocation follows it.
    pub(super) fn restoring(&self) -> Restoring {
        if self.yielded() {
            Restoring::Ends
        } else {
            Restoring::Neither
        }
    }

    fn unanswered(id: u64, outcome: Outcome) -> Self {
        Self {
            id,
            outcome,
            answer: None,
        }
    }
}

/// A response's active result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Answer {
    Opened {
        connection: [u8; 16],
        selected: Selection,
    },
    Left {
        detached: bool,
    },
    /// What the response knows of the command's end.
    Ending(Ending),
    /// A command's result (#94).
    Done(Done),
}

/// What a response knows of the command's end.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Ending {
    /// An initial role rejection's known command result.
    KnownFinal(Command),
    /// What a Kill learned of termination: the command result, if known,
    /// and the daemon's cleanup, `CM1_CLEANUP_*` (#96).
    Termination {
        command: Option<Command>,
        cleanup: u32,
    },
}

impl Ending {
    /// Whether it makes the command's final result known.
    pub(super) fn concludes(&self) -> bool {
        self.command().is_some()
    }

    fn command(&self) -> Option<&Command> {
        match self {
            Self::KnownFinal(command) => Some(command),
            Self::Termination { command, .. } => command.as_ref(),
        }
    }

    /// Writes its result tag and active result into `response`.
    fn native(&self, response: &mut native::Response) {
        match self {
            Self::KnownFinal(command) => {
                response.result_tag = native::KNOWN_FINAL;
                response.result.known_final = command.native();
            }
            Self::Termination { command, cleanup } => {
                response.result_tag = native::TERMINATION;
                response.result.termination = native::Termination {
                    command_result: optional_command(command.as_ref()),
                    cleanup: *cleanup,
                    reserved: 0,
                };
            }
        }
    }
}

/// What a command did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Done {
    /// A result under its native result tag whose only member, if it has
    /// one, is the bytes accepted: Input's, all of its bytes, and Resize's
    /// and Break's, which have none (#326).
    Plain { tag: u32, accepted_bytes: u32 },
    /// Acquire's or Ready's authority result, under its native result tag.
    Authority(u32, wire::AuthorityResult),
    /// Whether a state the request reported changed.
    Changed(Changed),
    /// Pull clipboard's (ADR 0023): the copy whose bytes follow, or none
    /// when the session holds no copy.
    Copy(Option<wire::HeldCopy>),
}

/// The results that say whether something changed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Changed {
    /// Focus's or Set viewing's (#95), under its native result tag: the
    /// state now, and the bytes forwarded (none for viewing).
    Flag {
        tag: u32,
        changed: bool,
        value: bool,
        bytes: u32,
    },
    /// Acknowledge's (#95): whether pending attention became acknowledged.
    Acknowledged(bool),
    /// Set annotations' (#607): whether a stored value changed.
    Annotations(bool),
    /// Yield's (ADR 0019): whether the connection was an attachment until
    /// then.
    Yielded(bool),
}

/// An effective status, its stored change time, exact, and the episode
/// only attention carries: held inline, owning no buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Status {
    state: StatusState,
    changed_at: [u8; 24],
    episode: Option<Counter>,
}

impl From<&wire::Status> for Status {
    fn from(status: &wire::Status) -> Self {
        let changed_at = status.changed_at().as_str().as_bytes();
        Self {
            state: status.state(),
            changed_at: changed_at
                .try_into()
                .expect("a wire UTC time is 24 ASCII bytes"),
            episode: status.episode(),
        }
    }
}

impl Status {
    fn native(self) -> native::Status {
        native::Status {
            state: self.state as u32 + 1,
            episode_present: u32::from(self.episode.is_some()),
            episode_id: self.episode.map_or(0, Counter::get),
            changed_at: native::Utc {
                bytes: self.changed_at,
            },
        }
    }
}

/// An optional status as native availability: unavailable is all zero.
fn available(status: Option<Status>) -> native::AvailableStatus {
    status.map_or(NO_STATUS, |status| native::AvailableStatus {
        available: u32::from(true),
        value: status.native(),
        ..NO_STATUS
    })
}

/// Progress as native: its state code, and its percentage when present.
fn progress(progress: wire::Progress) -> native::Progress {
    let percent = progress.percent();
    native::Progress {
        state: progress.state() as u32 + 1,
        percent_present: u32::from(percent.is_some()),
        percent: percent.map_or(0, |percent| percent.get().into()),
        ..NO_PROGRESS.value
    }
}

/// Optional progress as native availability: unavailable is all zero.
fn available_progress(value: Option<wire::Progress>) -> native::AvailableProgress {
    value.map_or(NO_PROGRESS, |value| native::AvailableProgress {
        available: u32::from(true),
        value: progress(value),
        ..NO_PROGRESS
    })
}

/// A notification as the library holds it: its source's native code, the
/// episode and its owned text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Notification {
    source: u32,
    episode: Option<Counter>,
    source_id: Option<Box<str>>,
    title: Option<Box<str>>,
    body: Option<Box<str>>,
}

impl From<wire::Notification> for Notification {
    fn from(notification: wire::Notification) -> Self {
        let source = match notification.source {
            NotificationSource::Osc9 => native::OSC9,
            NotificationSource::Osc99 => native::OSC99,
            NotificationSource::Osc777 => native::OSC777,
        };
        Self {
            source,
            episode: notification.episode_id,
            source_id: notification.source_id.map(Box::from),
            title: notification.title.map(Box::from),
            body: notification.body.map(Box::from),
        }
    }
}

impl Notification {
    fn bytes(&self) -> u64 {
        [&self.source_id, &self.title, &self.body]
            .into_iter()
            .flatten()
            .map(|text| text_bytes(text))
            .sum()
    }

    fn native(&self) -> native::Notification {
        native::Notification {
            source: self.source,
            episode_present: u32::from(self.episode.is_some()),
            episode_id: self.episode.map_or(0, Counter::get),
            source_id: optional(self.source_id.as_deref()),
            title: optional(self.title.as_deref()),
            body: optional(self.body.as_deref()),
        }
    }
}

/// Optional text as native: absent is not present, with no bytes.
fn optional(text: Option<&str>) -> native::OptionalText {
    native::OptionalText {
        present: u32::from(text.is_some()),
        reserved: 0,
        value: bytes(text.unwrap_or_default()),
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum Title {
    /// `title-v1` is not selected.
    Unavailable,
    Unset,
    /// A value, possibly empty.
    Value(Box<str>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Initial {
    pub(super) title: Title,
    /// Available exactly when `status-v1` is selected (#95).
    pub(super) status: Option<Status>,
    /// Available exactly when `progress-v1` is selected (#98).
    pub(super) progress: Option<wire::Progress>,
    pub(super) command: Option<Command>,
}

/// A raw normal exit or a source-host signal, with its optional name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Command {
    kind: u32,
    value: u32,
    name: Option<Box<str>>,
}

impl From<&wire::CommandResult> for Command {
    fn from(result: &wire::CommandResult) -> Self {
        match result {
            wire::CommandResult::Exit { code } => Self {
                kind: native::EXIT,
                value: *code,
                name: None,
            },
            wire::CommandResult::Signal { number, name } => Self {
                kind: native::SIGNAL,
                value: number.get(),
                name: name.as_deref().map(Box::from),
            },
        }
    }
}

impl Command {
    fn bytes(&self) -> u64 {
        self.name.as_deref().map_or(0, text_bytes)
    }

    fn native(&self) -> native::CommandResult {
        native::CommandResult {
            kind: self.kind,
            value: self.value,
            signal_name: optional(self.name.as_deref()),
        }
    }
}

fn text_bytes(text: &str) -> u64 {
    text.len() as u64
}

impl Title {
    fn bytes(&self) -> u64 {
        match self {
            Self::Value(value) => text_bytes(value),
            _ => 0,
        }
    }

    fn native(&self) -> native::Title {
        let (state, value) = match self {
            Self::Unavailable => (native::UNAVAILABLE, ""),
            Self::Unset => (native::UNSET, ""),
            Self::Value(value) => (native::VALUE, &**value),
        };
        native::Title {
            state,
            reserved: 0,
            value: bytes(value),
        }
    }
}

impl Event {
    /// The record as records of at most `chunk` bytes each (#94): a
    /// Display's bytes in order, under its authority, or a pulled copy's
    /// (ADR 0023); any other record whole.
    pub(super) fn split(self, chunk: usize) -> Vec<Self> {
        match self {
            Self::Presentation(Presentation::Screen(Screen::Display(ids, bytes))) => bytes
                .chunks(chunk)
                .map(|part| {
                    Self::Presentation(Presentation::Screen(Screen::Display(ids, Box::from(part))))
                })
                .collect(),
            Self::Metadata(Metadata::Report(Report::Content(Content::Clipboard(copied)))) => {
                let parts = copied.split(chunk).into_iter();
                parts
                    .map(|part| {
                        Self::Metadata(Metadata::Report(Report::Content(Content::Clipboard(part))))
                    })
                    .collect()
            }
            event => vec![event],
        }
    }

    /// The record as records that own at most `largest` bytes each, the
    /// most the event allowance can hold (#1267): a Display or a pulled
    /// copy's bytes split.
    pub(super) fn fitted(self, largest: u64) -> Vec<Self> {
        // A record of exactly `largest` bytes splits into itself, so the
        // subtraction says all that a comparison could.
        if largest.checked_sub(self.payload()).is_some() {
            return vec![self];
        }
        self.split(largest as usize)
    }

    /// What the record takes of the event allowance.
    pub(super) fn load(&self) -> Load {
        Load::record(self.payload())
    }

    /// What the record may take of the progress reserve: all of it for
    /// protected progress, nothing for ordinary work, nor for an outcome,
    /// which has the room its request reserved (#1227).
    pub(super) fn progress(&self) -> Load {
        if self.ordinary() || matches!(self, Self::Response(_)) {
            Load::default()
        } else {
            self.load()
        }
    }

    /// What it does to a restoration under way (#99): a beginning starts
    /// one, a Display of it is progress, its complete or a revocation ends
    /// it.
    pub(super) fn restoring(&self) -> Restoring {
        match self {
            Self::Presentation(Presentation::Screen(Screen::Begin(..) | Screen::Last(..))) => {
                Restoring::Begins
            }
            Self::Presentation(Presentation::Screen(Screen::Display(..))) => Restoring::Progresses,
            Self::Presentation(
                Presentation::Screen(Screen::Complete(..)) | Presentation::Revoked(..),
            ) => Restoring::Ends,
            _ => Restoring::Neither,
        }
    }

    /// Whether it is ordinary work, which may not use the progress reserve
    /// (#99): a Display, Title changed, Notification, Progress changed,
    /// Clipboard, Geometry or an annotations change (#607). Every other
    /// record but an outcome is protected progress.
    fn ordinary(&self) -> bool {
        if let Self::Metadata(Metadata::Report(Report::Content(Content::Annotations {
            initial,
            ..
        }))) = self
        {
            return !initial;
        }
        matches!(
            self,
            Self::Metadata(
                Metadata::Title(_)
                    | Metadata::Report(
                        Report::Notification(_)
                            | Report::Progress(_)
                            | Report::Content(Content::Clipboard(_))
                    )
            ) | Self::Presentation(Presentation::Screen(
                Screen::Display(..) | Screen::Geometry(..)
            ))
        )
    }

    /// The terminal bytes it carries: a Display's, which `snapshot` counts
    /// as delivered once drained (#99).
    fn display(&self) -> u64 {
        match self {
            Self::Presentation(presentation) => presentation.bytes(),
            _ => 0,
        }
    }

    /// The bytes of its variable data.
    pub(super) fn payload(&self) -> u64 {
        match self {
            Self::Response(response) => response.bytes(),
            Self::Metadata(metadata) => metadata.bytes(),
            Self::Presentation(presentation) => presentation.bytes(),
            Self::Diagnostic(fault) => fault.bytes(),
        }
    }
}

impl Metadata {
    fn bytes(&self) -> u64 {
        match self {
            Self::Initial(initial) => {
                initial.title.bytes() + initial.command.as_ref().map_or(0, Command::bytes)
            }
            Self::Title(title) => title.bytes(),
            Self::Report(report) => report.bytes(),
            Self::Final(command, _) => command.bytes(),
        }
    }

    /// Its tag and data, pointing into its own text.
    fn native(&self) -> (u32, native::RecordData) {
        match self {
            Self::Initial(initial) => (
                native::INITIAL_METADATA,
                native::RecordData {
                    metadata: initial.native(),
                },
            ),
            Self::Title(title) => (
                native::TITLE,
                native::RecordData {
                    title: title.native(),
                },
            ),
            Self::Report(report) => report.native(),
            Self::Final(command, status) => (
                native::FINAL,
                native::RecordData {
                    r#final: native::Final {
                        command_result: command.native(),
                        status: available(*status),
                    },
                },
            ),
        }
    }
}

impl Response {
    fn bytes(&self) -> u64 {
        let answer = match &self.answer {
            Some(Answer::Opened { selected, .. }) => TOKEN * selected.families().count() as u64,
            Some(Answer::Ending(ending)) => ending.command().into_iter().map(Command::bytes).sum(),
            _ => 0,
        };
        answer + self.outcome.fault().map_or(0, Fault::bytes)
    }
}

/// One delivery's records and everything they point to, immutable once
/// built.
pub(super) struct Batch {
    events: Vec<Event>,
    /// The selected tokens of each Opened response.
    _tokens: Vec<Box<[native::Bytes]>>,
    records: Vec<native::Record>,
}

impl Batch {
    pub(super) fn new(generation: u64, events: Vec<Event>) -> Self {
        let mut tokens = Vec::new();
        let records = events
            .iter()
            .map(|event| record(generation, event, &mut tokens))
            .collect();
        Self {
            events,
            _tokens: tokens,
            records,
        }
    }

    pub(super) fn records(&self) -> (*const native::Record, u64) {
        (self.records.as_ptr(), self.records.len() as u64)
    }

    /// What the batch's records take of the event allowance, and of the
    /// progress reserve.
    pub(super) fn held(&self) -> Held {
        let held = Held::default();
        self.events
            .iter()
            .fold(held, |held, event| held.with(event))
    }

    pub(super) fn len(&self) -> u32 {
        self.records.len() as u32
    }

    /// The Display bytes its records carry.
    pub(super) fn display(&self) -> u64 {
        self.events.iter().map(Event::display).sum()
    }
}

/// The native record of `event`, pointing into `event` and `tokens`.
fn record(
    generation: u64,
    event: &Event,
    tokens: &mut Vec<Box<[native::Bytes]>>,
) -> native::Record {
    let mut record = native::Record {
        generation,
        ..NO_RECORD
    };
    match event {
        Event::Response(response) => {
            record.tag = native::RESPONSE;
            record.data.response = response.native(tokens);
        }
        Event::Metadata(metadata) => {
            (record.tag, record.data) = metadata.native();
        }
        Event::Diagnostic(fault) => {
            record.tag = native::DIAGNOSTIC;
            record.data.diagnostic = fault.error();
        }
        Event::Presentation(presentation) => {
            (record.tag, record.data) = presentation.native();
        }
    }
    record
}

fn geometry(geometry: Geometry) -> native::Geometry {
    native::Geometry {
        cols: geometry.cols.get(),
        rows: geometry.rows.get(),
    }
}

fn barrier(ids: AuthorityIds) -> native::Barrier {
    native::Barrier {
        period: ids.period.get(),
        restoration_id: ids.restoration_id.get(),
    }
}

/// The native reason of a grant.
fn granted(reason: GrantReason) -> u32 {
    match reason {
        GrantReason::Attach => native::ATTACH,
        GrantReason::Acquire => native::TAKE_CONTROL,
        GrantReason::Retake => native::RETAKE_CONTROL,
        GrantReason::HandBack | GrantReason::Successor => passed(reason),
    }
}

/// The native reason of a grant the connection did not ask for, another's
/// departure passing control to it.
fn passed(reason: GrantReason) -> u32 {
    if reason == GrantReason::HandBack {
        native::HAND_BACK
    } else {
        native::SUCCESSOR
    }
}

fn revoked(reason: RevocationReason) -> u32 {
    match reason {
        RevocationReason::Takeover => native::TAKEOVER,
        RevocationReason::SessionEnding => native::SESSION_ENDING,
    }
}

impl Presentation {
    /// The bytes it owns: a Display's.
    fn bytes(&self) -> u64 {
        match self {
            Self::Screen(Screen::Display(_, bytes)) => bytes.len() as u64,
            _ => 0,
        }
    }

    /// Its tag and data, pointing into its own bytes.
    fn native(&self) -> (u32, native::RecordData) {
        match self {
            Self::Granted(ids, size, reason) => (
                native::GRANTED,
                native::RecordData {
                    granted: native::Granted {
                        period: ids.period.get(),
                        restoration_id: ids.restoration_id.get(),
                        geometry: geometry(*size),
                        reason: granted(*reason),
                        reserved: 0,
                    },
                },
            ),
            Self::Revoked(ids, reason) => (
                native::REVOKED,
                native::RecordData {
                    revoked: native::Revoked {
                        period: ids.period.get(),
                        restoration_id: ids.restoration_id.get(),
                        reason: revoked(*reason),
                        reserved: 0,
                    },
                },
            ),
            Self::Screen(screen) => screen.native(),
        }
    }
}

impl Screen {
    /// The tag of a beginning: a restoration's, or the last screen's.
    fn begins(&self) -> u32 {
        match self {
            Self::Last(..) => native::LAST_SCREEN_BEGIN,
            _ => native::RESTORATION_BEGIN,
        }
    }

    fn native(&self) -> (u32, native::RecordData) {
        match self {
            Self::Begin(ids, size) | Self::Last(ids, size) => (
                self.begins(),
                native::RecordData {
                    restoration: native::Restoration {
                        period: ids.period.get(),
                        restoration_id: ids.restoration_id.get(),
                        geometry: geometry(*size),
                    },
                },
            ),
            Self::Display(ids, bytes) => (
                native::DISPLAY,
                native::RecordData {
                    display: native::Display {
                        authority: barrier(*ids),
                        bytes: native::Bytes {
                            data: bytes.as_ptr(),
                            length: bytes.len() as u64,
                        },
                    },
                },
            ),
            Self::Complete(ids) => (
                native::RESTORATION_COMPLETE,
                native::RecordData {
                    barrier: barrier(*ids),
                },
            ),
            Self::Geometry(period, size) => (
                native::GEOMETRY,
                native::RecordData {
                    geometry: native::GeometryEvent {
                        period: period.get(),
                        geometry: geometry(*size),
                    },
                },
            ),
        }
    }
}

impl Initial {
    fn native(&self) -> native::Metadata {
        // SAFETY: every field is an integer or a raw pointer, for which zero
        // (null) is valid, and zero is "unavailable".
        let mut metadata: native::Metadata = unsafe { mem::zeroed() };
        metadata.title = self.title.native();
        metadata.status = available(self.status);
        metadata.progress = available_progress(self.progress);
        metadata.command_result = optional_command(self.command.as_ref());
        metadata
    }
}

/// An optional command result's native view: absent is all zero.
fn optional_command(command: Option<&Command>) -> native::OptionalCommand {
    command.map_or(NO_COMMAND, |command| native::OptionalCommand {
        present: u32::from(true),
        value: command.native(),
        ..NO_COMMAND
    })
}

impl Response {
    fn native(&self, tokens: &mut Vec<Box<[native::Bytes]>>) -> native::Response {
        // SAFETY: every field is an integer, a raw pointer or a union of
        // them, for which zero (null) is valid.
        let mut response: native::Response = unsafe { mem::zeroed() };
        response.request_id = self.id;
        response.outcome = self.outcome.code();
        response.error = self.outcome.fault().map_or(NO_ERROR, Fault::error);
        if let Some(answer) = &self.answer {
            answer.native(&mut response, tokens);
        }
        response
    }
}

impl Answer {
    /// Writes its result tag and active result into `response`.
    fn native(&self, response: &mut native::Response, tokens: &mut Vec<Box<[native::Bytes]>>) {
        match self {
            Self::Opened {
                connection,
                selected,
            } => {
                response.result_tag = native::OPENED;
                response.result.opened = opened(*connection, *selected, tokens);
            }
            Self::Left { detached } => {
                response.result_tag = native::LEFT;
                response.result.attachment_detached = u8::from(*detached);
            }
            Self::Ending(ending) => ending.native(response),
            Self::Done(done) => done.native(response),
        }
    }
}

impl Done {
    /// Input accepted, all `accepted_bytes` of it.
    pub(super) fn input(accepted_bytes: u32) -> Self {
        Self::Plain {
            tag: native::INPUT_ACCEPTED,
            accepted_bytes,
        }
    }

    /// A result with no active member, under its native result `tag`.
    pub(super) fn bare(tag: u32) -> Self {
        Self::Plain {
            tag,
            accepted_bytes: 0,
        }
    }

    /// Writes its result tag and active result into `response`, whose
    /// other bytes stay zero.
    fn native(self, response: &mut native::Response) {
        match self {
            Self::Plain {
                tag,
                accepted_bytes,
            } => {
                response.result_tag = tag;
                response.result.accepted_bytes = accepted_bytes;
            }
            Self::Authority(tag, result) => {
                response.result_tag = tag;
                response.result.authority = authority(&result);
            }
            Self::Changed(changed) => changed.native(response),
            Self::Copy(copy) => {
                response.result_tag = native::CLIPBOARD_RESULT;
                response.result.copy = clipboard::pulled(copy);
            }
        }
    }
}

impl Changed {
    /// Writes its result tag and active result into `response`, whose
    /// other bytes stay zero.
    fn native(self, response: &mut native::Response) {
        match self {
            Self::Flag {
                tag,
                changed,
                value,
                bytes,
            } => {
                response.result_tag = tag;
                response.result.flag = native::FlagResult {
                    changed: u8::from(changed),
                    value: u8::from(value),
                    reserved: [0; 2],
                    accepted_bytes: bytes,
                };
            }
            Self::Acknowledged(changed) => {
                response.result_tag = native::ACKNOWLEDGEMENT;
                response.result.changed = u8::from(changed);
            }
            Self::Annotations(changed) => {
                response.result_tag = native::ANNOTATIONS_RESULT;
                response.result.changed = u8::from(changed);
            }
            Self::Yielded(changed) => {
                response.result_tag = native::YIELDED;
                response.result.changed = u8::from(changed);
            }
        }
    }
}

fn authority(result: &wire::AuthorityResult) -> native::AuthorityResult {
    native::AuthorityResult {
        changed: u8::from(result.changed),
        reserved: [0; 7],
        period: result.authority.period.get(),
        restoration_id: result.authority.restoration_id.get(),
    }
}

/// A list's native view: null and zero when empty, as every empty native
/// list is.
fn listed(list: &[native::Bytes]) -> native::Tokens {
    if list.is_empty() {
        return native::Tokens {
            data: std::ptr::null(),
            count: 0,
        };
    }
    native::Tokens {
        data: list.as_ptr(),
        count: list.len() as u64,
    }
}

fn opened(
    connection: [u8; 16],
    selected: Selection,
    tokens: &mut Vec<Box<[native::Bytes]>>,
) -> native::Opened {
    let list: Box<[native::Bytes]> = selected
        .families()
        .map(|family| bytes(family.token()))
        .collect();
    let selected = listed(&list);
    tokens.push(list);
    native::Opened {
        connection_id: native::Guid { bytes: connection },
        selected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The result tag and the input count `done` writes into a response
    /// that was all zero.
    fn written(done: Done) -> (u32, u32) {
        // SAFETY: zero is valid for every field, as in `Response::native`.
        let mut response: native::Response = unsafe { mem::zeroed() };
        done.native(&mut response);
        // SAFETY: the member is an integer, valid whatever was written.
        let accepted = unsafe { response.result.accepted_bytes };
        (response.result_tag, accepted)
    }

    /// A result with no active member writes its tag and leaves the result
    /// zero, as the interface promises of such a tag; accepted input
    /// writes its count.
    #[test]
    fn a_result_with_no_active_member_leaves_the_result_zero() {
        let resized = written(Done::bare(native::RESIZE_ACCEPTED));
        assert_eq!(resized, (native::RESIZE_ACCEPTED, 0));
        assert_eq!(written(Done::input(7)), (native::INPUT_ACCEPTED, 7));
    }

    /// #1913: the last screen's beginning has its own tag, so that it is
    /// never taken for a restoration's, which comes with control; like one
    /// it begins a restoration under way.
    #[test]
    fn the_last_screens_beginning_has_its_own_tag() {
        let counter = Counter::new(3).unwrap();
        let ids = AuthorityIds {
            period: counter,
            restoration_id: counter,
        };
        let side = std::num::NonZeroU32::new(80).unwrap();
        let size = Geometry {
            cols: side,
            rows: side,
        };
        let tagged = [
            (Screen::Last(ids, size), native::LAST_SCREEN_BEGIN),
            (Screen::Begin(ids, size), native::RESTORATION_BEGIN),
        ];
        for (screen, tag) in tagged {
            assert_eq!(screen.native().0, tag);
            let event = Event::Presentation(Presentation::Screen(screen));
            assert!(matches!(event.restoring(), Restoring::Begins));
        }
    }

    /// ADR 0019: Yield's result is `CM1_YIELDED` with whether the
    /// connection was an attachment until then.
    #[test]
    fn a_yield_writes_whether_it_was_an_attachment() {
        for changed in [false, true] {
            // SAFETY: zero is valid for every field.
            let mut response: native::Response = unsafe { mem::zeroed() };
            Done::Changed(Changed::Yielded(changed)).native(&mut response);
            // SAFETY: the member is an integer, valid whatever was written.
            let written = unsafe { response.result.changed };
            assert_eq!(
                (response.result_tag, written),
                (native::YIELDED, u8::from(changed))
            );
        }
    }

    /// ADR 0019: a grant for the connection's own Retake has its own
    /// native reason; every other reason keeps its own.
    #[test]
    fn each_grant_reason_is_its_native_reason() {
        let reasons = [
            (GrantReason::Attach, native::ATTACH),
            (GrantReason::Acquire, native::TAKE_CONTROL),
            (GrantReason::HandBack, native::HAND_BACK),
            (GrantReason::Successor, native::SUCCESSOR),
            (GrantReason::Retake, native::RETAKE_CONTROL),
        ];
        for (reason, native) in reasons {
            assert_eq!(granted(reason), native, "{reason:?}");
        }
    }

    /// ADR 0019: only a Yield's success ends the control the connection
    /// held and any restoration of it; a refused Yield, and any other
    /// success, end neither.
    #[test]
    fn only_a_yields_success_ends_control_and_its_restoration() {
        let response = |outcome, done| Response {
            id: 3,
            outcome,
            answer: Some(Answer::Done(done)),
        };
        let fault = || super::super::failure::Fault::library("x", "y");
        let yielded = Done::Changed(Changed::Yielded(true));
        let acknowledged = Done::Changed(Changed::Acknowledged(true));
        let ends = |response: Response| (response.yielded(), response.restoring());
        assert_eq!(
            ends(response(Outcome::Ok, yielded)),
            (true, Restoring::Ends)
        );
        let neither = [
            response(Outcome::Rejected(fault()), yielded),
            response(Outcome::Ok, acknowledged),
            Response::rejected(3, fault()),
        ];
        for response in neither {
            assert_eq!(ends(response), (false, Restoring::Neither));
        }
    }
}
