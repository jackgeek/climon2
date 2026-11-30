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
    Clipboard, CommandResult, Data, Display, Error, Event, Final, Flag, FlagResult, Geometry,
    GeometryChange, Granted, Metadata, Notification, Opened, OptionalCommand, OptionalText,
    Progress, Request, Response, Restoration, Revoked, Status, Termination, Title,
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

/// Reads one record kind's data; the tag names its active member.
type DataReader = unsafe fn(&native::RecordData) -> Option<Data>;

/// The data of each record kind the client interface defines, by tag.
// SAFETY (every reader): its caller holds a record whose tag is the one
// beside it, so it reads the active member, whose counted data is readable.
const DATA: [(u32, DataReader); 15] = [
    (native::RESPONSE, |data| unsafe {
        Some(Data::Response(response(&data.response)?))
    }),
    (native::INITIAL_METADATA, |data| unsafe {
        Some(Data::InitialMetadata(metadata(&data.metadata)))
    }),
    (native::TITLE, |data| unsafe {
        Some(Data::Title(title(data.title)))
    }),
    (native::STATUS, |data| unsafe {
        Some(Data::Status(status(data.status)))
    }),
    (native::NOTIFICATION, |data| unsafe {
        Some(Data::Notification(notification(&data.notification)))
    }),
    (native::PROGRESS, |data| unsafe {
        Some(Data::Progress(progress(data.progress)))
    }),
    (native::GRANTED, |data| unsafe {
        Some(Data::Granted(granted(data.granted)))
    }),
    (native::REVOKED, |data| unsafe {
        Some(Data::Revoked(revoked(data.revoked)))
    }),
    (native::RESTORATION_BEGIN, |data| unsafe {
        Some(Data::RestorationStart(restoration(data.restoration)))
    }),
    (native::DISPLAY, |data| unsafe {
        Some(Data::Display(display(data.display)))
    }),
    (native::RESTORATION_COMPLETE, |data| unsafe {
        Some(Data::RestorationComplete(barrier(data.barrier)))
    }),
    (native::FINAL, |data| unsafe {
        Some(Data::Final(ended(&data.r#final)))
    }),
    (native::GEOMETRY, |data| unsafe {
        Some(Data::Geometry(geometry_change(data.geometry)))
    }),
    (native::DIAGNOSTIC, |data| unsafe {
        Some(Data::Diagnostic(error(&data.diagnostic)))
    }),
    (native::CLIPBOARD, |data| unsafe {
        Some(Data::Clipboard(clipboard(&data.clipboard)))
    }),
];

/// `record`'s data, unless its kind is one the interface does not define.
///
/// # Safety
/// The tag names the active member, whose counted data is readable.
unsafe fn data(record: &native::Record) -> Option<Data> {
    let (_, read) = DATA.iter().find(|(tag, _)| *tag == record.tag)?;
    // SAFETY: as the caller promises, and `read` is the tag's reader.
    unsafe { read(&record.data) }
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

/// A clipboard copy (#517), passed on as the library gave it: the relay
/// applies no bound, so the hub monitor's own bound is the one that counts.
unsafe fn clipboard(copy: &native::Clipboard) -> Clipboard {
    Clipboard {
        kind: copy.kind,
        // SAFETY: as the caller promises.
        bytes: unsafe { bytes(copy.bytes) },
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

/// Reads one result; its tag names the active member.
type AnswerReader = unsafe fn(&native::ResponseResult) -> Answer;

/// Each result the client interface defines, by its result tag.
// SAFETY (every reader): as for [`DATA`].
const ANSWERS: [(u32, AnswerReader); 13] = [
    (native::RESULT_NONE, |_| Answer::None),
    (native::OPENED, |result| unsafe {
        Answer::Opened(opened(&result.opened))
    }),
    (native::INPUT_ACCEPTED, |result| unsafe {
        Answer::InputAccepted(result.accepted_bytes)
    }),
    (native::RESIZE_ACCEPTED, |_| Answer::ResizeAccepted),
    (native::ACQUIRED, |result| unsafe {
        Answer::Acquired(authority_result(result.authority))
    }),
    (native::READY_RESULT, |result| unsafe {
        Answer::Ready(authority_result(result.authority))
    }),
    (native::VIEWING_RESULT, |result| unsafe {
        Answer::Viewing(flag_result(result.flag))
    }),
    (native::ACKNOWLEDGEMENT, |result| unsafe {
        Answer::Acknowledgement(result.changed)
    }),
    (native::LEFT, |result| unsafe {
        Answer::Left(result.attachment_detached)
    }),
    (native::TERMINATION, |result| unsafe {
        Answer::Termination(termination(&result.termination))
    }),
    (native::FOCUS_RESULT, |result| unsafe {
        Answer::Focus(flag_result(result.flag))
    }),
    (native::KNOWN_FINAL, |result| unsafe {
        Answer::KnownFinal(command(result.known_final))
    }),
    (native::BREAK_SENT, |_| Answer::BreakSent),
];

/// The answer `tag` selects, unless it is a tag the interface does not
/// define.
///
/// # Safety
/// `tag` names `result`'s active member, whose counted data is readable.
unsafe fn answer(tag: u32, result: &native::ResponseResult) -> Option<Answer> {
    let (_, read) = ANSWERS.iter().find(|(known, _)| *known == tag)?;
    // SAFETY: as the caller promises, and `read` is the tag's reader.
    Some(unsafe { read(result) })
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

/// Builds one request kind's tag and arguments, if `arguments` is of its
/// kind; token lists go into the second argument, which keeps them where
/// the arguments point.
type Builder = fn(&Arguments, &mut [Vec<Bytes>; 2]) -> Option<(u32, native::RequestArgs)>;

/// How each request kind becomes its native request.
const BUILDERS: [Builder; 11] = [
    |arguments, tokens| {
        let Arguments::Open(open) = arguments else {
            return None;
        };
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
        Some((native::OPEN, native::RequestArgs { open }))
    },
    |arguments, _| {
        let Arguments::Input(input) = arguments else {
            return None;
        };
        let input = native::Input {
            authority: native_authority(&input.authority),
            bytes: counted(&input.bytes),
        };
        Some((native::INPUT, native::RequestArgs { input }))
    },
    |arguments, _| {
        let Arguments::Resize(resize) = arguments else {
            return None;
        };
        let resize = native::Resize {
            authority: native_authority(&resize.authority),
            geometry: native_geometry(&resize.geometry),
        };
        Some((native::RESIZE, native::RequestArgs { resize }))
    },
    |arguments, _| {
        let Arguments::TakeControl(generation) = arguments else {
            return None;
        };
        let generation = *generation;
        Some((native::ACQUIRE, native::RequestArgs { generation }))
    },
    |arguments, _| {
        let Arguments::Ready(authority) = arguments else {
            return None;
        };
        Some(authorized(native::READY, authority))
    },
    |arguments, _| {
        let Arguments::Viewing(flag) = arguments else {
            return None;
        };
        Some(flagged(native::VIEWING, flag))
    },
    |arguments, _| {
        let Arguments::Acknowledge(authority) = arguments else {
            return None;
        };
        Some(authorized(native::ACKNOWLEDGE, authority))
    },
    |arguments, _| {
        let Arguments::Leave(generation) = arguments else {
            return None;
        };
        let generation = *generation;
        Some((native::LEAVE, native::RequestArgs { generation }))
    },
    |arguments, tokens| {
        let Arguments::Kill(required) = arguments else {
            return None;
        };
        tokens[0] = required
            .iter()
            .map(|token| counted(token.as_bytes()))
            .collect();
        let required = listed(&tokens[0]);
        Some((native::KILL, native::RequestArgs { required }))
    },
    |arguments, _| {
        let Arguments::Focus(flag) = arguments else {
            return None;
        };
        Some(flagged(native::FOCUS, flag))
    },
    |arguments, _| {
        let Arguments::Break(authority) = arguments else {
            return None;
        };
        Some(authorized(native::BREAK, authority))
    },
];

/// The tag and arguments of `arguments`; token lists go into `tokens`,
/// which keeps them where the arguments point.
fn arguments(arguments: &Arguments, tokens: &mut [Vec<Bytes>; 2]) -> (u32, native::RequestArgs) {
    BUILDERS
        .iter()
        .find_map(|build| build(arguments, tokens))
        .expect("every request kind has its builder")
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
mod tests {
    //! Each record kind and each request, with every field a value of its
    //! own, against the record the protocol pages lay out (#480).
    use super::*;
    use climon2_link::client::Open;

    mod content;

    const fn counted_text(text: &'static [u8]) -> Bytes {
        Bytes {
            data: text.as_ptr(),
            length: text.len() as u64,
        }
    }

    fn record(tag: u32, data: native::RecordData) -> native::Record {
        native::Record {
            tag,
            reserved: 0,
            generation: 41,
            data,
        }
    }

    fn id() -> SessionId {
        "0d5c0000-0000-4000-8000-000000000001".parse().unwrap()
    }

    /// The Event `record` becomes, if any.
    fn event(record: &native::Record) -> Option<Data> {
        let mut events = read(&id(), record);
        assert!(events.len() <= 1);
        let event = events.pop()?;
        assert_eq!(event.generation, 41);
        Some(event.data)
    }

    const UTC: native::Utc = native::Utc {
        bytes: *b"2026-11-28T10:11:12.345Z",
    };

    fn native_status(state: u32) -> native::Status {
        native::Status {
            state,
            episode_present: 1,
            episode_id: 77,
            changed_at: UTC,
        }
    }

    fn link_status(state: u32) -> Status {
        Status {
            state,
            episode_present: 1,
            episode_id: 77,
            changed_at: UTC.bytes,
        }
    }

    fn native_command() -> native::CommandResult {
        native::CommandResult {
            kind: native::SIGNAL,
            value: 9,
            signal_name: native::OptionalText {
                present: 1,
                reserved: 0,
                value: counted_text(b"KILL"),
            },
        }
    }

    fn link_command() -> CommandResult {
        CommandResult {
            kind: native::SIGNAL,
            value: 9,
            signal_name: OptionalText {
                present: 1,
                value: "KILL".into(),
            },
        }
    }

    fn native_error() -> native::Error {
        native::Error {
            origin: native::ORIGIN_DAEMON,
            reserved: 0,
            code: counted_text(b"timeout"),
            message: counted_text(b"no answer \xff"),
        }
    }

    fn link_error() -> Error {
        Error {
            origin: native::ORIGIN_DAEMON,
            code: "timeout".into(),
            message: "no answer \u{fffd}".into(),
        }
    }

    /// Every record kind but Response becomes the Event that carries it,
    /// field for field; text that is not UTF-8 is carried lossily.
    #[test]
    fn each_record_kind_becomes_its_event() {
        let geometry = native::Geometry { cols: 80, rows: 24 };
        let link_geometry = Geometry {
            columns: 80,
            rows: 24,
        };
        let title = native::Title {
            state: native::VALUE,
            reserved: 0,
            value: counted_text(b"vim"),
        };
        let link_title = Title {
            state: native::VALUE,
            value: b"vim".to_vec(),
        };
        let metadata = native::Metadata {
            title,
            status: native::AvailableStatus {
                available: 1,
                reserved: 0,
                value: native_status(native::RUNNING),
            },
            progress: native::AvailableProgress {
                available: 1,
                reserved: 0,
                value: native::Progress {
                    state: native::PROGRESS_NORMAL,
                    percent_present: 1,
                    percent: 42,
                    reserved: 0,
                },
            },
            command_result: native::OptionalCommand {
                present: 1,
                reserved: 0,
                value: native_command(),
            },
        };
        let text = |present, text| native::OptionalText {
            present,
            reserved: 0,
            value: counted_text(text),
        };
        let link_text = |present, text: &str| OptionalText {
            present,
            value: text.into(),
        };
        let cases = [
            (
                record(native::INITIAL_METADATA, native::RecordData { metadata }),
                Data::InitialMetadata(Metadata {
                    title: link_title.clone(),
                    status: AvailableStatus {
                        available: 1,
                        status: link_status(native::RUNNING),
                    },
                    progress: AvailableProgress {
                        available: 1,
                        progress: Progress {
                            state: native::PROGRESS_NORMAL,
                            percent_present: 1,
                            percent: 42,
                        },
                    },
                    command: OptionalCommand {
                        present: 1,
                        command: link_command(),
                    },
                }),
            ),
            (
                record(native::TITLE, native::RecordData { title }),
                Data::Title(link_title),
            ),
            (
                record(
                    native::STATUS,
                    native::RecordData {
                        status: native_status(native::NEEDS_ATTENTION),
                    },
                ),
                Data::Status(link_status(native::NEEDS_ATTENTION)),
            ),
            (
                record(
                    native::NOTIFICATION,
                    native::RecordData {
                        notification: native::Notification {
                            source: 2,
                            episode_present: 1,
                            episode_id: 5,
                            source_id: text(1, b"src"),
                            title: text(1, b"Done"),
                            body: text(0, b""),
                        },
                    },
                ),
                Data::Notification(Notification {
                    source: 2,
                    episode_present: 1,
                    episode_id: 5,
                    source_id: link_text(1, "src"),
                    title: link_text(1, "Done"),
                    body: link_text(0, ""),
                }),
            ),
            (
                record(
                    native::PROGRESS,
                    native::RecordData {
                        progress: native::Progress {
                            state: native::PROGRESS_PAUSED,
                            percent_present: 0,
                            percent: 3,
                            reserved: 0,
                        },
                    },
                ),
                Data::Progress(Progress {
                    state: native::PROGRESS_PAUSED,
                    percent_present: 0,
                    percent: 3,
                }),
            ),
            (
                record(
                    native::GRANTED,
                    native::RecordData {
                        granted: native::Granted {
                            period: 3,
                            restoration_id: 4,
                            geometry,
                            reason: native::TAKE_CONTROL,
                            reserved: 0,
                        },
                    },
                ),
                Data::Granted(Granted {
                    period: 3,
                    restoration_id: 4,
                    geometry: link_geometry.clone(),
                    reason: native::TAKE_CONTROL,
                }),
            ),
            (
                record(
                    native::REVOKED,
                    native::RecordData {
                        revoked: native::Revoked {
                            period: 3,
                            restoration_id: 4,
                            reason: native::TAKEOVER,
                            reserved: 0,
                        },
                    },
                ),
                Data::Revoked(Revoked {
                    period: 3,
                    restoration_id: 4,
                    reason: native::TAKEOVER,
                }),
            ),
            (
                record(
                    native::RESTORATION_BEGIN,
                    native::RecordData {
                        restoration: native::Restoration {
                            period: 6,
                            restoration_id: 7,
                            geometry,
                        },
                    },
                ),
                Data::RestorationStart(Restoration {
                    period: 6,
                    restoration_id: 7,
                    geometry: link_geometry.clone(),
                }),
            ),
            (
                record(
                    native::DISPLAY,
                    native::RecordData {
                        display: native::Display {
                            authority: native::Barrier {
                                period: 8,
                                restoration_id: 9,
                            },
                            bytes: counted_text(b"hi\x1b"),
                        },
                    },
                ),
                Data::Display(Display {
                    authority: Barrier {
                        period: 8,
                        restoration_id: 9,
                    },
                    bytes: b"hi\x1b".to_vec(),
                }),
            ),
            (
                record(
                    native::RESTORATION_COMPLETE,
                    native::RecordData {
                        barrier: native::Barrier {
                            period: 10,
                            restoration_id: 11,
                        },
                    },
                ),
                Data::RestorationComplete(Barrier {
                    period: 10,
                    restoration_id: 11,
                }),
            ),
            (
                record(
                    native::FINAL,
                    native::RecordData {
                        r#final: native::Final {
                            command_result: native_command(),
                            status: native::AvailableStatus {
                                available: 0,
                                reserved: 0,
                                value: native_status(native::COMPLETED),
                            },
                        },
                    },
                ),
                Data::Final(Final {
                    command: link_command(),
                    status: AvailableStatus {
                        available: 0,
                        status: link_status(native::COMPLETED),
                    },
                }),
            ),
            (
                record(
                    native::GEOMETRY,
                    native::RecordData {
                        geometry: native::GeometryEvent {
                            period: 12,
                            geometry: native::Geometry {
                                cols: 132,
                                rows: 43,
                            },
                        },
                    },
                ),
                Data::Geometry(GeometryChange {
                    period: 12,
                    geometry: Geometry {
                        columns: 132,
                        rows: 43,
                    },
                }),
            ),
            (
                record(
                    native::DIAGNOSTIC,
                    native::RecordData {
                        diagnostic: native_error(),
                    },
                ),
                Data::Diagnostic(link_error()),
            ),
            (
                record(
                    native::CLIPBOARD,
                    native::RecordData {
                        clipboard: native::Clipboard {
                            kind: native::COPIED,
                            reserved: 0,
                            bytes: counted_text(b"copied \xff"),
                        },
                    },
                ),
                Data::Clipboard(Clipboard {
                    kind: native::COPIED,
                    bytes: b"copied \xff".to_vec(),
                }),
            ),
            (
                record(
                    native::CLIPBOARD,
                    native::RecordData {
                        clipboard: native::Clipboard {
                            kind: native::COPY_TOO_LARGE,
                            reserved: 0,
                            bytes: counted_text(b""),
                        },
                    },
                ),
                Data::Clipboard(Clipboard {
                    kind: native::COPY_TOO_LARGE,
                    bytes: Vec::new(),
                }),
            ),
        ];
        for (record, expected) in cases {
            assert_eq!(event(&record), Some(expected), "{}", record.tag);
        }
    }

    fn response(tag: u32, result: native::ResponseResult) -> native::Record {
        record(
            native::RESPONSE,
            native::RecordData {
                response: native::Response {
                    request_id: 17,
                    outcome: native::REJECTED,
                    result_tag: tag,
                    error: native_error(),
                    result,
                },
            },
        )
    }

    /// A Response keeps its request ID, outcome and error, and each result
    /// its tag selects becomes its Answer.
    #[test]
    fn each_response_result_becomes_its_answer() {
        let selected = [counted_text(b"status-v1"), counted_text(b"")];
        let authority = native::AuthorityResult {
            changed: 1,
            reserved: [0; 7],
            period: 2,
            restoration_id: 3,
        };
        let link_authority = AuthorityResult {
            changed: 1,
            period: 2,
            restoration_id: 3,
        };
        let flag = native::FlagResult {
            changed: 1,
            value: 0,
            reserved: [0; 2],
            accepted_bytes: 99,
        };
        let link_flag = FlagResult {
            changed: 1,
            value: 0,
            accepted_bytes: 99,
        };
        let cases = [
            (
                native::RESULT_NONE,
                native::ResponseResult { changed: 0 },
                Answer::None,
            ),
            (
                native::OPENED,
                native::ResponseResult {
                    opened: native::Opened {
                        connection_id: native::Guid { bytes: [7; 16] },
                        selected: native::Tokens {
                            data: selected.as_ptr(),
                            count: 2,
                        },
                    },
                },
                Answer::Opened(Opened {
                    connection_id: [7; 16],
                    selected: vec!["status-v1".into(), String::new()],
                }),
            ),
            (
                native::INPUT_ACCEPTED,
                native::ResponseResult { accepted_bytes: 5 },
                Answer::InputAccepted(5),
            ),
            (
                native::RESIZE_ACCEPTED,
                native::ResponseResult { changed: 0 },
                Answer::ResizeAccepted,
            ),
            (
                native::ACQUIRED,
                native::ResponseResult { authority },
                Answer::Acquired(link_authority.clone()),
            ),
            (
                native::READY_RESULT,
                native::ResponseResult { authority },
                Answer::Ready(link_authority),
            ),
            (
                native::VIEWING_RESULT,
                native::ResponseResult { flag },
                Answer::Viewing(link_flag.clone()),
            ),
            (
                native::ACKNOWLEDGEMENT,
                native::ResponseResult { changed: 1 },
                Answer::Acknowledgement(1),
            ),
            (
                native::LEFT,
                native::ResponseResult {
                    attachment_detached: 1,
                },
                Answer::Left(1),
            ),
            (
                native::TERMINATION,
                native::ResponseResult {
                    termination: native::Termination {
                        command_result: native::OptionalCommand {
                            present: 1,
                            reserved: 0,
                            value: native_command(),
                        },
                        cleanup: native::CLEANUP_INCOMPLETE,
                        reserved: 0,
                    },
                },
                Answer::Termination(Termination {
                    command: OptionalCommand {
                        present: 1,
                        command: link_command(),
                    },
                    cleanup: native::CLEANUP_INCOMPLETE,
                }),
            ),
            (
                native::FOCUS_RESULT,
                native::ResponseResult { flag },
                Answer::Focus(link_flag),
            ),
            (
                native::KNOWN_FINAL,
                native::ResponseResult {
                    known_final: native_command(),
                },
                Answer::KnownFinal(link_command()),
            ),
            (
                native::BREAK_SENT,
                native::ResponseResult { changed: 0 },
                Answer::BreakSent,
            ),
        ];
        for (tag, result, answer) in cases {
            let expected = Data::Response(Response {
                request_id: 17,
                outcome: native::REJECTED,
                error: link_error(),
                answer,
            });
            assert_eq!(event(&response(tag, result)), Some(expected), "{tag}");
        }
    }

    /// A record kind or a result the interface does not define carries
    /// nothing.
    #[test]
    fn an_unknown_record_kind_or_result_carries_nothing() {
        let unknown = record(
            16,
            native::RecordData {
                diagnostic: native_error(),
            },
        );
        assert_eq!(event(&unknown), None);
        let unknown = response(13, native::ResponseResult { changed: 0 });
        assert_eq!(event(&unknown), None);
    }

    fn copied(bytes: Bytes) -> Vec<u8> {
        // SAFETY: the request's bytes outlive the read.
        unsafe { slice(bytes.data, bytes.length) }.to_vec()
    }

    fn tokens(tokens: native::Tokens) -> Vec<Vec<u8>> {
        // SAFETY: as above.
        let tokens = unsafe { slice(tokens.data, tokens.count) };
        tokens.iter().map(|token| copied(*token)).collect()
    }

    fn authority() -> Authority {
        Authority {
            generation: 4,
            period: 5,
            restoration_id: 6,
        }
    }

    fn words(authority: native::Authority) -> [u64; 3] {
        [
            authority.generation,
            authority.period,
            authority.restoration_id,
        ]
    }

    fn request(arguments: Arguments) -> Request {
        Request { id: 9, arguments }
    }

    /// Each request the hub monitor sends becomes the native request with
    /// its tag, its ID and its arguments; empty bytes and token lists are
    /// null.
    #[test]
    fn each_request_becomes_its_native_request() {
        let open = request(Arguments::Open(Open {
            mode: native::MONITOR,
            geometry: Geometry {
                columns: 81,
                rows: 25,
            },
            required: vec!["monitor-v1".into()],
            optional: vec!["status-v1".into(), "focus-v1".into()],
        }));
        let opened = submitted(&open);
        let native = *opened.request();
        assert_eq!(
            (native.tag, native.reserved, native.request_id),
            (native::OPEN, 0, 9)
        );
        // SAFETY (each read below): the tag names the active member.
        let open = unsafe { native.args.open };
        assert_eq!((open.mode, open.reserved), (native::MONITOR, 0));
        assert_eq!((open.geometry.cols, open.geometry.rows), (81, 25));
        assert_eq!(tokens(open.required), [b"monitor-v1".to_vec()]);
        assert_eq!(
            tokens(open.optional),
            [b"status-v1".to_vec(), b"focus-v1".to_vec()]
        );

        let input = request(Arguments::Input(climon2_link::client::Input {
            authority: authority(),
            bytes: b"ls\r".to_vec(),
        }));
        let held = submitted(&input);
        let native = *held.request();
        assert_eq!(native.tag, native::INPUT);
        let input = unsafe { native.args.input };
        assert_eq!(words(input.authority), [4, 5, 6]);
        assert_eq!(copied(input.bytes), b"ls\r");
        let empty = request(Arguments::Input(climon2_link::client::Input {
            authority: authority(),
            bytes: Vec::new(),
        }));
        let held = submitted(&empty);
        let empty = unsafe { held.request().args.input }.bytes;
        assert!(empty.data.is_null() && empty.length == 0);

        let resize = request(Arguments::Resize(climon2_link::client::Resize {
            authority: authority(),
            geometry: Geometry {
                columns: 100,
                rows: 30,
            },
        }));
        let held = submitted(&resize);
        let native = *held.request();
        assert_eq!(native.tag, native::RESIZE);
        let resize = unsafe { native.args.resize };
        assert_eq!(words(resize.authority), [4, 5, 6]);
        assert_eq!((resize.geometry.cols, resize.geometry.rows), (100, 30));

        for (arguments, tag) in [
            (Arguments::TakeControl(12), native::ACQUIRE),
            (Arguments::Leave(13), native::LEAVE),
        ] {
            let asked = request(arguments);
            let held = submitted(&asked);
            let native = *held.request();
            assert_eq!(native.tag, tag);
            let generation = unsafe { native.args.generation };
            assert_eq!(generation, [12, 13][usize::from(tag == native::LEAVE)]);
        }
        for (arguments, tag) in [
            (Arguments::Ready(authority()), native::READY),
            (Arguments::Acknowledge(authority()), native::ACKNOWLEDGE),
            (Arguments::Break(authority()), native::BREAK),
        ] {
            let asked = request(arguments);
            let held = submitted(&asked);
            let native = *held.request();
            assert_eq!(native.tag, tag);
            assert_eq!(words(unsafe { native.args.authority }), [4, 5, 6]);
        }
        for (arguments, tag) in [
            (
                Arguments::Viewing(Flag {
                    authority: authority(),
                    value: 1,
                }),
                native::VIEWING,
            ),
            (
                Arguments::Focus(Flag {
                    authority: authority(),
                    value: 1,
                }),
                native::FOCUS,
            ),
        ] {
            let asked = request(arguments);
            let held = submitted(&asked);
            let native = *held.request();
            assert_eq!(native.tag, tag);
            let flag = unsafe { native.args.flag };
            assert_eq!(words(flag.authority), [4, 5, 6]);
            assert_eq!((flag.value, flag.reserved), (1, [0; 7]));
        }

        let kill = request(Arguments::Kill(vec!["kill-v1".into()]));
        let held = submitted(&kill);
        let native = *held.request();
        assert_eq!(native.tag, native::KILL);
        assert_eq!(
            tokens(unsafe { native.args.required }),
            [b"kill-v1".to_vec()]
        );
        let bare = request(Arguments::Kill(Vec::new()));
        let held = submitted(&bare);
        let required = unsafe { held.request().args.required };
        assert!(required.data.is_null() && required.count == 0);
    }
}
