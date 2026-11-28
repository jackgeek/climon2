//! The client interface's records as a session stream carries them (#503;
//! resolution #480): each record a client instance delivers becomes the
//! Event that carries it, and each Request the hub monitor sends becomes
//! the native request the relay submits. Every value is passed on as the
//! library or the hub monitor gave it; what a value means is theirs. Text
//! that is not UTF-8 is carried lossily.
use climon2_core::{
    SessionId,
    native::{self, Bytes},
};
use climon2_embed::instance::{slice, text};
use climon2_link::client::{
    Answer, Arguments, Authority, AuthorityResult, AvailableProgress, AvailableStatus, Barrier,
    CommandResult, Data, Display, Error, Event, Final, Flag, FlagResult, Geometry, GeometryChange,
    Granted, Metadata, Notification, Opened, OptionalCommand, OptionalText, Progress, Request,
    Response, Restoration, Revoked, Status, Termination, Title,
};
use std::{marker::PhantomData, ptr};

/// The Event that carries `record`, delivered for `_id`; none for a record
/// kind or a result the client interface does not define. A client
/// embedding reader: the record lives until its delivery is released.
pub(crate) fn read(_id: &SessionId, record: &native::Record) -> Vec<Event> {
    // SAFETY: a delivered record's tag names its active member, and its
    // counted data lives until the delivery is released, after this.
    let data = unsafe { data(record) };
    data.map(|data| Event {
        generation: record.generation,
        data,
    })
    .into_iter()
    .collect()
}

/// `record`'s data.
///
/// # Safety
/// The tag names the active member, whose counted data is readable.
unsafe fn data(record: &native::Record) -> Option<Data> {
    let data = &record.data;
    // SAFETY (each arm): as the caller promises.
    unsafe {
        Some(match record.tag {
            native::RESPONSE => Data::Response(response(&data.response)?),
            native::INITIAL_METADATA => Data::InitialMetadata(metadata(&data.metadata)),
            native::TITLE => Data::Title(title(data.title)),
            native::STATUS => Data::Status(status(data.status)),
            native::NOTIFICATION => Data::Notification(notification(&data.notification)),
            native::PROGRESS => Data::Progress(progress(data.progress)),
            native::GRANTED => Data::Granted(granted(data.granted)),
            native::REVOKED => Data::Revoked(revoked(data.revoked)),
            native::RESTORATION_BEGIN => Data::RestorationStart(restoration(data.restoration)),
            native::DISPLAY => Data::Display(display(data.display)),
            native::RESTORATION_COMPLETE => Data::RestorationComplete(barrier(data.barrier)),
            native::FINAL => Data::Final(ended(&data.r#final)),
            native::GEOMETRY => Data::Geometry(geometry_change(data.geometry)),
            native::DIAGNOSTIC => Data::Diagnostic(error(&data.diagnostic)),
            _ => return None,
        })
    }
}

/// # Safety (every reader below)
/// Its counted data is readable.
unsafe fn bytes(bytes: Bytes) -> Vec<u8> {
    // SAFETY: as the caller promises.
    unsafe { slice(bytes.data, bytes.length) }.to_vec()
}

unsafe fn error(error: &native::Error) -> Error {
    // SAFETY (both): as the caller promises.
    let (code, message) = unsafe { (text(error.code), text(error.message)) };
    Error {
        origin: error.origin,
        code,
        message,
    }
}

fn geometry(geometry: native::Geometry) -> Geometry {
    Geometry {
        columns: geometry.cols,
        rows: geometry.rows,
    }
}

unsafe fn optional_text(optional: native::OptionalText) -> OptionalText {
    OptionalText {
        present: optional.present,
        // SAFETY: as the caller promises.
        value: unsafe { text(optional.value) },
    }
}

unsafe fn title(title: native::Title) -> Title {
    Title {
        state: title.state,
        // SAFETY: as the caller promises.
        value: unsafe { bytes(title.value) },
    }
}

fn status(status: native::Status) -> Status {
    Status {
        state: status.state,
        episode_present: status.episode_present,
        episode_id: status.episode_id,
        changed_at: status.changed_at.bytes,
    }
}

fn available_status(status: native::AvailableStatus) -> AvailableStatus {
    AvailableStatus {
        available: status.available,
        status: self::status(status.value),
    }
}

fn progress(progress: native::Progress) -> Progress {
    Progress {
        state: progress.state,
        percent_present: progress.percent_present,
        percent: progress.percent,
    }
}

unsafe fn command(command: native::CommandResult) -> CommandResult {
    CommandResult {
        kind: command.kind,
        value: command.value,
        // SAFETY: as the caller promises.
        signal_name: unsafe { optional_text(command.signal_name) },
    }
}

unsafe fn optional_command(command: native::OptionalCommand) -> OptionalCommand {
    OptionalCommand {
        present: command.present,
        // SAFETY: as the caller promises.
        command: unsafe { self::command(command.value) },
    }
}

unsafe fn metadata(metadata: &native::Metadata) -> Metadata {
    Metadata {
        // SAFETY: as the caller promises.
        title: unsafe { title(metadata.title) },
        status: available_status(metadata.status),
        progress: AvailableProgress {
            available: metadata.progress.available,
            progress: progress(metadata.progress.value),
        },
        // SAFETY: as the caller promises.
        command: unsafe { optional_command(metadata.command_result) },
    }
}

unsafe fn notification(notification: &native::Notification) -> Notification {
    // SAFETY (all three): as the caller promises.
    let (source_id, title, body) = unsafe {
        (
            optional_text(notification.source_id),
            optional_text(notification.title),
            optional_text(notification.body),
        )
    };
    Notification {
        source: notification.source,
        episode_present: notification.episode_present,
        episode_id: notification.episode_id,
        source_id,
        title,
        body,
    }
}

fn granted(granted: native::Granted) -> Granted {
    Granted {
        period: granted.period,
        restoration_id: granted.restoration_id,
        geometry: geometry(granted.geometry),
        reason: granted.reason,
    }
}

fn revoked(revoked: native::Revoked) -> Revoked {
    Revoked {
        period: revoked.period,
        restoration_id: revoked.restoration_id,
        reason: revoked.reason,
    }
}

fn restoration(restoration: native::Restoration) -> Restoration {
    Restoration {
        period: restoration.period,
        restoration_id: restoration.restoration_id,
        geometry: geometry(restoration.geometry),
    }
}

fn barrier(barrier: native::Barrier) -> Barrier {
    Barrier {
        period: barrier.period,
        restoration_id: barrier.restoration_id,
    }
}

unsafe fn display(display: native::Display) -> Display {
    Display {
        authority: barrier(display.authority),
        // SAFETY: as the caller promises.
        bytes: unsafe { bytes(display.bytes) },
    }
}

unsafe fn ended(ended: &native::Final) -> Final {
    Final {
        // SAFETY: as the caller promises.
        command: unsafe { command(ended.command_result) },
        status: available_status(ended.status),
    }
}

fn geometry_change(change: native::GeometryEvent) -> GeometryChange {
    GeometryChange {
        period: change.period,
        geometry: geometry(change.geometry),
    }
}

/// A response, unless its result tag is one the interface does not define.
unsafe fn response(response: &native::Response) -> Option<Response> {
    Some(Response {
        request_id: response.request_id,
        outcome: response.outcome,
        // SAFETY (both): as the caller promises.
        error: unsafe { error(&response.error) },
        answer: unsafe { answer(response.result_tag, &response.result)? },
    })
}

/// # Safety
/// `tag` names `result`'s active member, whose counted data is readable.
unsafe fn answer(tag: u32, result: &native::ResponseResult) -> Option<Answer> {
    // SAFETY (each arm): as the caller promises.
    unsafe {
        Some(match tag {
            native::RESULT_NONE => Answer::None,
            native::OPENED => Answer::Opened(opened(&result.opened)),
            native::INPUT_ACCEPTED => Answer::InputAccepted(result.accepted_bytes),
            native::RESIZE_ACCEPTED => Answer::ResizeAccepted,
            native::ACQUIRED => Answer::Acquired(authority_result(result.authority)),
            native::READY_RESULT => Answer::Ready(authority_result(result.authority)),
            native::VIEWING_RESULT => Answer::Viewing(flag_result(result.flag)),
            native::ACKNOWLEDGEMENT => Answer::Acknowledgement(result.changed),
            native::LEFT => Answer::Left(result.attachment_detached),
            native::TERMINATION => Answer::Termination(termination(&result.termination)),
            native::FOCUS_RESULT => Answer::Focus(flag_result(result.flag)),
            native::KNOWN_FINAL => Answer::KnownFinal(command(result.known_final)),
            native::BREAK_SENT => Answer::BreakSent,
            _ => return None,
        })
    }
}

unsafe fn opened(opened: &native::Opened) -> Opened {
    // SAFETY: as the caller promises.
    let selected = unsafe { slice(opened.selected.data, opened.selected.count) };
    Opened {
        connection_id: opened.connection_id.bytes,
        // SAFETY: as the caller promises.
        selected: selected
            .iter()
            .map(|token| unsafe { text(*token) })
            .collect(),
    }
}

fn authority_result(result: native::AuthorityResult) -> AuthorityResult {
    AuthorityResult {
        changed: result.changed,
        period: result.period,
        restoration_id: result.restoration_id,
    }
}

fn flag_result(result: native::FlagResult) -> FlagResult {
    FlagResult {
        changed: result.changed,
        value: result.value,
        accepted_bytes: result.accepted_bytes,
    }
}

unsafe fn termination(termination: &native::Termination) -> Termination {
    Termination {
        // SAFETY: as the caller promises.
        command: unsafe { optional_command(termination.command_result) },
        cleanup: termination.cleanup,
    }
}

/// A request the hub monitor sent, as the native request the relay
/// submits: it points into the hub monitor's request and into the token
/// lists it holds itself, so it lives no longer than either.
pub(crate) struct Submitted<'a> {
    request: native::Request,
    /// The token lists of an Open (required, then optional) or a Kill.
    _tokens: [Vec<Bytes>; 2],
    _borrowed: PhantomData<&'a Request>,
}

impl Submitted<'_> {
    /// The native request, which points into what this holds.
    pub(crate) fn request(&self) -> &native::Request {
        &self.request
    }
}

/// The native request `request` asks for, borrowing its bytes.
pub(crate) fn submitted(request: &Request) -> Submitted<'_> {
    let mut tokens = [Vec::new(), Vec::new()];
    let (tag, args) = arguments(&request.arguments, &mut tokens);
    Submitted {
        request: native::Request {
            tag,
            reserved: 0,
            request_id: request.id,
            args,
        },
        _tokens: tokens,
        _borrowed: PhantomData,
    }
}

/// The tag and arguments of `arguments`; token lists go into `tokens`,
/// which keeps them where the arguments point.
fn arguments(arguments: &Arguments, tokens: &mut [Vec<Bytes>; 2]) -> (u32, native::RequestArgs) {
    match arguments {
        Arguments::Open(open) => {
            tokens[0] = open
                .required
                .iter()
                .map(|token| counted(token.as_bytes()))
                .collect();
            tokens[1] = open
                .optional
                .iter()
                .map(|token| counted(token.as_bytes()))
                .collect();
            let open = native::Open {
                mode: open.mode,
                reserved: 0,
                geometry: native_geometry(&open.geometry),
                required: listed(&tokens[0]),
                optional: listed(&tokens[1]),
            };
            (native::OPEN, native::RequestArgs { open })
        }
        Arguments::Input(input) => {
            let input = native::Input {
                authority: native_authority(&input.authority),
                bytes: counted(&input.bytes),
            };
            (native::INPUT, native::RequestArgs { input })
        }
        Arguments::Resize(resize) => {
            let resize = native::Resize {
                authority: native_authority(&resize.authority),
                geometry: native_geometry(&resize.geometry),
            };
            (native::RESIZE, native::RequestArgs { resize })
        }
        Arguments::TakeControl(generation) => (
            native::ACQUIRE,
            native::RequestArgs {
                generation: *generation,
            },
        ),
        Arguments::Ready(authority) => authorized(native::READY, authority),
        Arguments::Viewing(flag) => flagged(native::VIEWING, flag),
        Arguments::Acknowledge(authority) => authorized(native::ACKNOWLEDGE, authority),
        Arguments::Leave(generation) => (
            native::LEAVE,
            native::RequestArgs {
                generation: *generation,
            },
        ),
        Arguments::Kill(required) => {
            tokens[0] = required
                .iter()
                .map(|token| counted(token.as_bytes()))
                .collect();
            let required = listed(&tokens[0]);
            (native::KILL, native::RequestArgs { required })
        }
        Arguments::Focus(flag) => flagged(native::FOCUS, flag),
        Arguments::Break(authority) => authorized(native::BREAK, authority),
    }
}

fn authorized(tag: u32, authority: &Authority) -> (u32, native::RequestArgs) {
    let authority = native_authority(authority);
    (tag, native::RequestArgs { authority })
}

fn flagged(tag: u32, flag: &Flag) -> (u32, native::RequestArgs) {
    let flag = native::Flag {
        authority: native_authority(&flag.authority),
        value: flag.value,
        reserved: [0; 7],
    };
    (tag, native::RequestArgs { flag })
}

fn native_authority(authority: &Authority) -> native::Authority {
    native::Authority {
        generation: authority.generation,
        period: authority.period,
        restoration_id: authority.restoration_id,
    }
}

fn native_geometry(geometry: &Geometry) -> native::Geometry {
    native::Geometry {
        cols: geometry.columns,
        rows: geometry.rows,
    }
}

/// Counted bytes as the header requires: empty as a null pointer and zero
/// length.
fn counted(bytes: &[u8]) -> Bytes {
    let data = if bytes.is_empty() {
        ptr::null()
    } else {
        bytes.as_ptr()
    };
    Bytes {
        data,
        length: bytes.len() as u64,
    }
}

/// A token list over `tokens`: none as a null pointer and zero count.
fn listed(tokens: &[Bytes]) -> native::Tokens {
    let data = if tokens.is_empty() {
        ptr::null()
    } else {
        tokens.as_ptr()
    };
    native::Tokens {
        data,
        count: tokens.len() as u64,
    }
}

#[cfg(test)]
mod tests;
