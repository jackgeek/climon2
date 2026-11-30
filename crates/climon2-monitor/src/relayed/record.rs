//! A relayed Event as the client library record it carries (#503;
//! resolution #480), so the supervisor reads a remote session's records
//! with the one reader it reads a local session's with. The record points
//! into the Event, and lives only while it is read.
use climon2_core::native::{self, Bytes};
use climon2_link::client::{
    Answer, Authority, AvailableStatus, Barrier, CommandResult, Data, Error, Event, Geometry,
    OptionalCommand, OptionalText, Progress, Request, Status, Title,
};
use climon2_link::client::{Arguments, Flag, Input, Resize};
use std::ptr;

/// Reads `event` as the record it carries, with `read`.
pub(crate) fn read<R>(event: &Event, read: impl FnOnce(&native::Record) -> R) -> R {
    let selected: Vec<Bytes> = match &event.data {
        Data::Response(response) => selected(&response.answer),
        _ => Vec::new(),
    };
    let (tag, data) = data(&event.data, &selected);
    read(&native::Record {
        tag,
        reserved: 0,
        generation: event.generation,
        data,
    })
}

/// An Opened answer's tokens; none for any other answer.
fn selected(answer: &Answer) -> Vec<Bytes> {
    match answer {
        Answer::Opened(opened) => opened.selected.iter().map(|token| text(token)).collect(),
        _ => Vec::new(),
    }
}

/// Builds one record kind's tag and data, if `data` is of its kind; an
/// Opened answer's tokens are the second argument.
type DataBuilder = fn(&Data, &[Bytes]) -> Option<(u32, native::RecordData)>;

/// How each record kind becomes its native record.
const DATA: [DataBuilder; 15] = [
    |data, selected| {
        let Data::Response(response) = data else {
            return None;
        };
        let (result_tag, result) = answer(&response.answer, selected);
        let response = native::Response {
            request_id: response.request_id,
            outcome: response.outcome,
            result_tag,
            error: error(&response.error),
            result,
        };
        Some((native::RESPONSE, native::RecordData { response }))
    },
    |data, _| {
        let Data::InitialMetadata(metadata) = data else {
            return None;
        };
        let metadata = native::Metadata {
            title: title(&metadata.title),
            status: available_status(&metadata.status),
            progress: native::AvailableProgress {
                available: metadata.progress.available,
                reserved: 0,
                value: progress(&metadata.progress.progress),
            },
            command_result: optional_command(&metadata.command),
        };
        Some((native::INITIAL_METADATA, native::RecordData { metadata }))
    },
    |data, _| {
        let Data::Title(value) = data else {
            return None;
        };
        let title = title(value);
        Some((native::TITLE, native::RecordData { title }))
    },
    |data, _| {
        let Data::Status(value) = data else {
            return None;
        };
        let status = status(value);
        Some((native::STATUS, native::RecordData { status }))
    },
    |data, _| {
        let Data::Notification(notification) = data else {
            return None;
        };
        let notification = native::Notification {
            source: notification.source,
            episode_present: notification.episode_present,
            episode_id: notification.episode_id,
            source_id: optional_text(&notification.source_id),
            title: optional_text(&notification.title),
            body: optional_text(&notification.body),
        };
        Some((native::NOTIFICATION, native::RecordData { notification }))
    },
    |data, _| {
        let Data::Progress(value) = data else {
            return None;
        };
        let progress = progress(value);
        Some((native::PROGRESS, native::RecordData { progress }))
    },
    |data, _| {
        let Data::Granted(granted) = data else {
            return None;
        };
        let granted = native::Granted {
            period: granted.period,
            restoration_id: granted.restoration_id,
            geometry: geometry(&granted.geometry),
            reason: granted.reason,
            reserved: 0,
        };
        Some((native::GRANTED, native::RecordData { granted }))
    },
    |data, _| {
        let Data::Revoked(revoked) = data else {
            return None;
        };
        let revoked = native::Revoked {
            period: revoked.period,
            restoration_id: revoked.restoration_id,
            reason: revoked.reason,
            reserved: 0,
        };
        Some((native::REVOKED, native::RecordData { revoked }))
    },
    |data, _| {
        let Data::RestorationStart(restoration) = data else {
            return None;
        };
        let restoration = native::Restoration {
            period: restoration.period,
            restoration_id: restoration.restoration_id,
            geometry: geometry(&restoration.geometry),
        };
        Some((
            native::RESTORATION_BEGIN,
            native::RecordData { restoration },
        ))
    },
    |data, _| {
        let Data::Display(display) = data else {
            return None;
        };
        let display = native::Display {
            authority: barrier(&display.authority),
            bytes: counted(&display.bytes),
        };
        Some((native::DISPLAY, native::RecordData { display }))
    },
    |data, _| {
        let Data::RestorationComplete(value) = data else {
            return None;
        };
        let barrier = barrier(value);
        Some((native::RESTORATION_COMPLETE, native::RecordData { barrier }))
    },
    |data, _| {
        let Data::Final(ended) = data else {
            return None;
        };
        let ended = native::Final {
            command_result: command(&ended.command),
            status: available_status(&ended.status),
        };
        Some((native::FINAL, native::RecordData { r#final: ended }))
    },
    |data, _| {
        let Data::Geometry(change) = data else {
            return None;
        };
        let geometry = native::GeometryEvent {
            period: change.period,
            geometry: geometry(&change.geometry),
        };
        Some((native::GEOMETRY, native::RecordData { geometry }))
    },
    |data, _| {
        let Data::Diagnostic(value) = data else {
            return None;
        };
        let diagnostic = error(value);
        Some((native::DIAGNOSTIC, native::RecordData { diagnostic }))
    },
    |data, _| {
        let Data::Clipboard(copy) = data else {
            return None;
        };
        let clipboard = native::Clipboard {
            kind: copy.kind,
            reserved: 0,
            bytes: counted(&copy.bytes),
        };
        Some((native::CLIPBOARD, native::RecordData { clipboard }))
    },
];

/// The record's tag and data; an Opened answer's tokens are `selected`.
fn data(data: &Data, selected: &[Bytes]) -> (u32, native::RecordData) {
    DATA.iter()
        .find_map(|build| build(data, selected))
        .expect("every record kind has its builder")
}

/// Builds one answer's result tag and result, if `answer` is of its kind.
type AnswerBuilder = fn(&Answer, &[Bytes]) -> Option<(u32, native::ResponseResult)>;

/// How each answer becomes the result its tag selects.
const ANSWERS: [AnswerBuilder; 13] = [
    |answer, _| matches!(answer, Answer::None).then(|| (native::RESULT_NONE, zero())),
    |answer, selected| {
        let Answer::Opened(opened) = answer else {
            return None;
        };
        let opened = native::Opened {
            connection_id: native::Guid {
                bytes: opened.connection_id,
            },
            selected: native::Tokens {
                data: [selected.as_ptr(), ptr::null()][usize::from(selected.is_empty())],
                count: selected.len() as u64,
            },
        };
        Some((native::OPENED, native::ResponseResult { opened }))
    },
    |answer, _| {
        let Answer::InputAccepted(accepted_bytes) = answer else {
            return None;
        };
        let accepted_bytes = *accepted_bytes;
        Some((
            native::INPUT_ACCEPTED,
            native::ResponseResult { accepted_bytes },
        ))
    },
    |answer, _| matches!(answer, Answer::ResizeAccepted).then(|| (native::RESIZE_ACCEPTED, zero())),
    |answer, _| {
        let Answer::Acquired(authority) = answer else {
            return None;
        };
        Some((native::ACQUIRED, authority_result(authority)))
    },
    |answer, _| {
        let Answer::Ready(authority) = answer else {
            return None;
        };
        Some((native::READY_RESULT, authority_result(authority)))
    },
    |answer, _| {
        let Answer::Viewing(flag) = answer else {
            return None;
        };
        Some((native::VIEWING_RESULT, flag_result(flag)))
    },
    |answer, _| {
        let Answer::Acknowledgement(changed) = answer else {
            return None;
        };
        let changed = *changed;
        Some((native::ACKNOWLEDGEMENT, native::ResponseResult { changed }))
    },
    |answer, _| {
        let Answer::Left(attachment_detached) = answer else {
            return None;
        };
        let attachment_detached = *attachment_detached;
        let result = native::ResponseResult {
            attachment_detached,
        };
        Some((native::LEFT, result))
    },
    |answer, _| {
        let Answer::Termination(termination) = answer else {
            return None;
        };
        let termination = native::Termination {
            command_result: optional_command(&termination.command),
            cleanup: termination.cleanup,
            reserved: 0,
        };
        Some((native::TERMINATION, native::ResponseResult { termination }))
    },
    |answer, _| {
        let Answer::Focus(flag) = answer else {
            return None;
        };
        Some((native::FOCUS_RESULT, flag_result(flag)))
    },
    |answer, _| {
        let Answer::KnownFinal(known) = answer else {
            return None;
        };
        let known_final = command(known);
        Some((native::KNOWN_FINAL, native::ResponseResult { known_final }))
    },
    |answer, _| matches!(answer, Answer::BreakSent).then(|| (native::BREAK_SENT, zero())),
];

/// The result tag that selects `answer`, and the result member it
/// selects; an Opened answer's tokens are `selected`.
fn answer(answer: &Answer, selected: &[Bytes]) -> (u32, native::ResponseResult) {
    ANSWERS
        .iter()
        .find_map(|build| build(answer, selected))
        .expect("every answer has its builder")
}

/// A result with nothing in it.
fn zero() -> native::ResponseResult {
    // SAFETY: an all-zero result is a valid plain value.
    unsafe { std::mem::zeroed() }
}

fn authority_result(authority: &climon2_link::client::AuthorityResult) -> native::ResponseResult {
    native::ResponseResult {
        authority: native::AuthorityResult {
            changed: authority.changed,
            reserved: [0; 7],
            period: authority.period,
            restoration_id: authority.restoration_id,
        },
    }
}

fn flag_result(flag: &climon2_link::client::FlagResult) -> native::ResponseResult {
    native::ResponseResult {
        flag: native::FlagResult {
            changed: flag.changed,
            value: flag.value,
            reserved: [0; 2],
            accepted_bytes: flag.accepted_bytes,
        },
    }
}

/// Counted bytes as the header requires: empty as a null pointer.
fn counted(bytes: &[u8]) -> Bytes {
    Bytes {
        data: [bytes.as_ptr(), ptr::null()][usize::from(bytes.is_empty())],
        length: bytes.len() as u64,
    }
}

fn text(text: &str) -> Bytes {
    counted(text.as_bytes())
}

fn error(error: &Error) -> native::Error {
    native::Error {
        origin: error.origin,
        reserved: 0,
        code: text(&error.code),
        message: text(&error.message),
    }
}

fn geometry(geometry: &Geometry) -> native::Geometry {
    native::Geometry {
        cols: geometry.columns,
        rows: geometry.rows,
    }
}

fn optional_text(optional: &OptionalText) -> native::OptionalText {
    native::OptionalText {
        present: optional.present,
        reserved: 0,
        value: text(&optional.value),
    }
}

fn title(title: &Title) -> native::Title {
    native::Title {
        state: title.state,
        reserved: 0,
        value: counted(&title.value),
    }
}

fn status(status: &Status) -> native::Status {
    native::Status {
        state: status.state,
        episode_present: status.episode_present,
        episode_id: status.episode_id,
        changed_at: native::Utc {
            bytes: status.changed_at,
        },
    }
}

fn available_status(status: &AvailableStatus) -> native::AvailableStatus {
    native::AvailableStatus {
        available: status.available,
        reserved: 0,
        value: self::status(&status.status),
    }
}

fn progress(progress: &Progress) -> native::Progress {
    native::Progress {
        state: progress.state,
        percent_present: progress.percent_present,
        percent: progress.percent,
        reserved: 0,
    }
}

fn command(command: &CommandResult) -> native::CommandResult {
    native::CommandResult {
        kind: command.kind,
        value: command.value,
        signal_name: optional_text(&command.signal_name),
    }
}

fn optional_command(command: &OptionalCommand) -> native::OptionalCommand {
    native::OptionalCommand {
        present: command.present,
        reserved: 0,
        value: self::command(&command.command),
    }
}

fn barrier(barrier: &Barrier) -> native::Barrier {
    native::Barrier {
        period: barrier.period,
        restoration_id: barrier.restoration_id,
    }
}

/// The request a session's client submits, as the Request that carries it
/// across the link: input and a paste's part as input, and taking control
/// in `generation`, the stream's.
pub(crate) fn request(
    id: u64,
    request: &climon2_embed::request::Request,
    generation: u64,
) -> Request {
    use climon2_embed::request::{Paste, Request as Asked};
    let arguments = match request {
        Asked::Acquire => Arguments::TakeControl(generation),
        Asked::Input(held, bytes) | Asked::Paste(held, Paste { bytes, .. }) => {
            Arguments::Input(Input {
                authority: authority(held),
                bytes: bytes.clone(),
            })
        }
        held => authorized(held),
    };
    Request { id, arguments }
}

/// A request that carries its authority, alone, with a flag or with a
/// size.
fn authorized(request: &climon2_embed::request::Request) -> Arguments {
    use climon2_embed::request::Request as Asked;
    match request {
        Asked::Ready(held) => Arguments::Ready(authority(held)),
        Asked::Acknowledge(held) => Arguments::Acknowledge(authority(held)),
        Asked::Focus(..) | Asked::Viewing(..) => flagged(request),
        resized => self::resized(resized),
    }
}

/// Focus or Set viewing, under its authority, with its value as 1 or 0.
fn flagged(request: &climon2_embed::request::Request) -> Arguments {
    use climon2_embed::request::Request as Asked;
    match request {
        Asked::Focus(held, focused) => Arguments::Focus(flag(held, *focused)),
        Asked::Viewing(held, viewing) => Arguments::Viewing(flag(held, *viewing)),
        other => unreachable!("{other:?} carries no flag"),
    }
}

/// A Resize, under its authority.
fn resized(request: &climon2_embed::request::Request) -> Arguments {
    let climon2_embed::request::Request::Resize(held, size) = request else {
        unreachable!("{request:?} carries no size");
    };
    Arguments::Resize(Resize {
        authority: authority(held),
        geometry: Geometry {
            columns: size.cols.into(),
            rows: size.rows.into(),
        },
    })
}

fn authority(held: &climon2_embed::request::Authority) -> Authority {
    Authority {
        generation: held.generation,
        period: held.period,
        restoration_id: held.restoration,
    }
}

fn flag(held: &climon2_embed::request::Authority, value: bool) -> Flag {
    Flag {
        authority: authority(held),
        value: u8::from(value),
    }
}

#[cfg(test)]
mod tests {
    //! Each relayed Event as the native record it carries, field for field,
    //! and each request as the Request that carries it, against the layouts
    //! of the protocol's record pages and the native header (#480).
    use super::*;
    use climon2_core::protocol::TerminalSize;
    use climon2_embed::request::{Authority as Held, Paste, Request as Asked};
    use climon2_link::client::{
        AuthorityResult, AvailableProgress, Clipboard, Display, Final, FlagResult, GeometryChange,
        Granted, Metadata, Notification, Opened, Response, Restoration, Revoked, Termination,
    };

    fn bytes(bytes: Bytes) -> String {
        // SAFETY: the record points into the Event, which outlives the read.
        let read = unsafe { climon2_embed::instance::slice(bytes.data, bytes.length) };
        assert_eq!(bytes.data.is_null(), bytes.length == 0, "empty is null");
        String::from_utf8_lossy(read).into_owned()
    }

    fn optional(text: native::OptionalText) -> String {
        format!("{}:{}:{}", text.present, text.reserved, bytes(text.value))
    }

    fn command(command: native::CommandResult) -> String {
        format!(
            "{}/{}/{}",
            command.kind,
            command.value,
            optional(command.signal_name)
        )
    }

    fn optional_command(command: native::OptionalCommand) -> String {
        format!(
            "{}:{}:{}",
            command.present,
            command.reserved,
            self::command(command.value)
        )
    }

    fn status(status: native::Status) -> String {
        format!(
            "{}/{}/{}/{}",
            status.state,
            status.episode_present,
            status.episode_id,
            String::from_utf8_lossy(&status.changed_at.bytes)
        )
    }

    fn available(status: native::AvailableStatus) -> String {
        format!(
            "{}:{}:{}",
            status.available,
            status.reserved,
            self::status(status.value)
        )
    }

    fn error(error: native::Error) -> String {
        format!(
            "{}/{}/{}/{}",
            error.origin,
            error.reserved,
            bytes(error.code),
            bytes(error.message)
        )
    }

    fn geometry(geometry: native::Geometry) -> String {
        format!("{}x{}", geometry.cols, geometry.rows)
    }

    /// A native record as text, read with the header's layout alone.
    fn describe(record: &native::Record) -> String {
        let data = &record.data;
        // SAFETY (each arm): the tag names the active member.
        let body = unsafe {
            match record.tag {
                native::RESPONSE => response(&data.response),
                native::INITIAL_METADATA => {
                    let metadata = data.metadata;
                    let progress = metadata.progress;
                    format!(
                        "title {}:{}:{} status {} progress {}:{}:{}/{}/{}/{} command {}",
                        metadata.title.state,
                        metadata.title.reserved,
                        bytes(metadata.title.value),
                        available(metadata.status),
                        progress.available,
                        progress.reserved,
                        progress.value.state,
                        progress.value.percent_present,
                        progress.value.percent,
                        progress.value.reserved,
                        optional_command(metadata.command_result)
                    )
                }
                native::TITLE => format!(
                    "{}:{}:{}",
                    data.title.state,
                    data.title.reserved,
                    bytes(data.title.value)
                ),
                native::STATUS => status(data.status),
                native::NOTIFICATION => {
                    let notification = data.notification;
                    format!(
                        "{}/{}/{} {} {} {}",
                        notification.source,
                        notification.episode_present,
                        notification.episode_id,
                        optional(notification.source_id),
                        optional(notification.title),
                        optional(notification.body)
                    )
                }
                native::PROGRESS => {
                    let progress = data.progress;
                    format!(
                        "{}/{}/{}/{}",
                        progress.state,
                        progress.percent_present,
                        progress.percent,
                        progress.reserved
                    )
                }
                native::GRANTED => {
                    let granted = data.granted;
                    format!(
                        "{}/{} {} {}/{}",
                        granted.period,
                        granted.restoration_id,
                        geometry(granted.geometry),
                        granted.reason,
                        granted.reserved
                    )
                }
                native::REVOKED => {
                    let revoked = data.revoked;
                    format!(
                        "{}/{} {}/{}",
                        revoked.period, revoked.restoration_id, revoked.reason, revoked.reserved
                    )
                }
                native::RESTORATION_BEGIN => {
                    let begun = data.restoration;
                    format!(
                        "{}/{} {}",
                        begun.period,
                        begun.restoration_id,
                        geometry(begun.geometry)
                    )
                }
                native::DISPLAY => {
                    let display = data.display;
                    format!(
                        "{}/{} {}",
                        display.authority.period,
                        display.authority.restoration_id,
                        bytes(display.bytes)
                    )
                }
                native::RESTORATION_COMPLETE => {
                    format!("{}/{}", data.barrier.period, data.barrier.restoration_id)
                }
                native::FINAL => {
                    let ended = data.r#final;
                    format!(
                        "{} {}",
                        command(ended.command_result),
                        available(ended.status)
                    )
                }
                native::GEOMETRY => {
                    let changed = data.geometry;
                    format!("{} {}", changed.period, geometry(changed.geometry))
                }
                native::DIAGNOSTIC => error(data.diagnostic),
                native::CLIPBOARD => {
                    let copy = data.clipboard;
                    format!("{}/{}/{}", copy.kind, copy.reserved, bytes(copy.bytes))
                }
                other => panic!("no record kind {other}"),
            }
        };
        format!(
            "{} gen {} res {}: {body}",
            record.tag, record.generation, record.reserved
        )
    }

    /// # Safety
    /// The result tag names the active member.
    unsafe fn response(response: &native::Response) -> String {
        let result = &response.result;
        // SAFETY (each arm): as the caller promises.
        let answer = unsafe {
            match response.result_tag {
                native::OPENED => {
                    let opened = result.opened;
                    let selected =
                        climon2_embed::instance::slice(opened.selected.data, opened.selected.count);
                    assert_eq!(opened.selected.data.is_null(), selected.is_empty());
                    let selected: Vec<_> = selected.iter().map(|token| bytes(*token)).collect();
                    format!("{:?} {selected:?}", opened.connection_id.bytes)
                }
                native::INPUT_ACCEPTED => result.accepted_bytes.to_string(),
                native::ACQUIRED | native::READY_RESULT => {
                    let authority = result.authority;
                    format!(
                        "{}/{:?}/{}/{}",
                        authority.changed,
                        authority.reserved,
                        authority.period,
                        authority.restoration_id
                    )
                }
                native::VIEWING_RESULT | native::FOCUS_RESULT => {
                    let flag = result.flag;
                    format!(
                        "{}/{}/{:?}/{}",
                        flag.changed, flag.value, flag.reserved, flag.accepted_bytes
                    )
                }
                native::ACKNOWLEDGEMENT => result.changed.to_string(),
                native::LEFT => result.attachment_detached.to_string(),
                native::TERMINATION => {
                    let termination = result.termination;
                    format!(
                        "{} {}/{}",
                        optional_command(termination.command_result),
                        termination.cleanup,
                        termination.reserved
                    )
                }
                native::KNOWN_FINAL => command(result.known_final),
                _ => {
                    let zeroed: [u8; size_of::<native::ResponseResult>()] =
                        std::mem::transmute(*result);
                    assert!(
                        zeroed.iter().all(|byte| *byte == 0),
                        "an empty result is zero"
                    );
                    String::new()
                }
            }
        };
        format!(
            "{} {} {} {} [{answer}]",
            response.request_id,
            response.outcome,
            response.result_tag,
            error(response.error)
        )
    }

    fn described(data: Data) -> String {
        let event = Event {
            generation: 41,
            data,
        };
        read(&event, describe)
    }

    const UTC: [u8; 24] = *b"2026-11-28T10:11:12.345Z";

    fn link_status(state: u32) -> Status {
        Status {
            state,
            episode_present: 1,
            episode_id: 77,
            changed_at: UTC,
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

    fn link_error() -> Error {
        Error {
            origin: native::ORIGIN_DAEMON,
            code: "timeout".into(),
            message: "no answer".into(),
        }
    }

    /// Every Event but a Response becomes the record it carries, field for
    /// field, with every reserved field zero and empty text null.
    ///
    /// STR-05 (Monitor): status and notifications become a local client's records.
    #[test]
    fn each_event_becomes_the_record_it_carries() {
        let geometry = Geometry {
            columns: 80,
            rows: 24,
        };
        let text = |present, value: &str| OptionalText {
            present,
            value: value.into(),
        };
        let cases = [
            (
                Data::InitialMetadata(Metadata {
                    title: Title {
                        state: native::VALUE,
                        value: b"vim".to_vec(),
                    },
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
                "2 gen 41 res 0: title 2:0:vim status 1:0:2/1/77/2026-11-28T10:11:12.345Z \
                 progress 1:0:2/1/42/0 command 1:0:2/9/1:0:KILL",
            ),
            (
                Data::Title(Title {
                    state: native::UNSET,
                    value: Vec::new(),
                }),
                "3 gen 41 res 0: 1:0:",
            ),
            (
                Data::Status(link_status(native::NEEDS_ATTENTION)),
                "4 gen 41 res 0: 3/1/77/2026-11-28T10:11:12.345Z",
            ),
            (
                Data::Notification(Notification {
                    source: 2,
                    episode_present: 1,
                    episode_id: 5,
                    source_id: text(1, "src"),
                    title: text(1, "Done"),
                    body: text(0, ""),
                }),
                "5 gen 41 res 0: 2/1/5 1:0:src 1:0:Done 0:0:",
            ),
            (
                Data::Progress(Progress {
                    state: native::PROGRESS_PAUSED,
                    percent_present: 0,
                    percent: 3,
                }),
                "6 gen 41 res 0: 5/0/3/0",
            ),
            (
                Data::Granted(Granted {
                    period: 3,
                    restoration_id: 4,
                    geometry: geometry.clone(),
                    reason: native::TAKE_CONTROL,
                }),
                "7 gen 41 res 0: 3/4 80x24 2/0",
            ),
            (
                Data::Revoked(Revoked {
                    period: 3,
                    restoration_id: 4,
                    reason: native::TAKEOVER,
                }),
                "8 gen 41 res 0: 3/4 1/0",
            ),
            (
                Data::RestorationStart(Restoration {
                    period: 6,
                    restoration_id: 7,
                    geometry,
                }),
                "9 gen 41 res 0: 6/7 80x24",
            ),
            (
                Data::Display(Display {
                    authority: Barrier {
                        period: 8,
                        restoration_id: 9,
                    },
                    bytes: b"hi".to_vec(),
                }),
                "10 gen 41 res 0: 8/9 hi",
            ),
            (
                Data::RestorationComplete(Barrier {
                    period: 10,
                    restoration_id: 11,
                }),
                "11 gen 41 res 0: 10/11",
            ),
            (
                Data::Final(Final {
                    command: link_command(),
                    status: AvailableStatus {
                        available: 0,
                        status: link_status(native::COMPLETED),
                    },
                }),
                "12 gen 41 res 0: 2/9/1:0:KILL 0:0:5/1/77/2026-11-28T10:11:12.345Z",
            ),
            (
                Data::Geometry(GeometryChange {
                    period: 12,
                    geometry: Geometry {
                        columns: 132,
                        rows: 43,
                    },
                }),
                "13 gen 41 res 0: 12 132x43",
            ),
            (
                Data::Diagnostic(link_error()),
                "14 gen 41 res 0: 2/0/timeout/no answer",
            ),
            (
                Data::Clipboard(Clipboard {
                    kind: native::COPIED,
                    bytes: b"copied".to_vec(),
                }),
                "15 gen 41 res 0: 1/0/copied",
            ),
            (
                Data::Clipboard(Clipboard {
                    kind: native::COPY_TOO_LARGE,
                    bytes: Vec::new(),
                }),
                "15 gen 41 res 0: 2/0/",
            ),
        ];
        for (data, expected) in cases {
            assert_eq!(described(data), expected);
        }
    }

    /// A Response keeps its request ID, outcome and error, and each answer
    /// becomes the result its tag selects; an answer with nothing in it is a
    /// zero result.
    #[test]
    fn each_answer_becomes_the_result_its_tag_selects() {
        let authority = AuthorityResult {
            changed: 1,
            period: 2,
            restoration_id: 3,
        };
        let flag = FlagResult {
            changed: 1,
            value: 0,
            accepted_bytes: 99,
        };
        let cases = [
            (Answer::None, "0 2/0/timeout/no answer []"),
            (
                Answer::Opened(Opened {
                    connection_id: [7; 16],
                    selected: vec!["status-v1".into(), "focus-v1".into()],
                }),
                "1 2/0/timeout/no answer [[7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7] \
                 [\"status-v1\", \"focus-v1\"]]",
            ),
            (
                Answer::Opened(Opened {
                    connection_id: [0; 16],
                    selected: Vec::new(),
                }),
                "1 2/0/timeout/no answer [[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] []]",
            ),
            (Answer::InputAccepted(5), "2 2/0/timeout/no answer [5]"),
            (Answer::ResizeAccepted, "3 2/0/timeout/no answer []"),
            (
                Answer::Acquired(authority.clone()),
                "4 2/0/timeout/no answer [1/[0, 0, 0, 0, 0, 0, 0]/2/3]",
            ),
            (
                Answer::Ready(authority),
                "5 2/0/timeout/no answer [1/[0, 0, 0, 0, 0, 0, 0]/2/3]",
            ),
            (
                Answer::Viewing(flag.clone()),
                "6 2/0/timeout/no answer [1/0/[0, 0]/99]",
            ),
            (Answer::Acknowledgement(1), "7 2/0/timeout/no answer [1]"),
            (Answer::Left(1), "8 2/0/timeout/no answer [1]"),
            (
                Answer::Termination(Termination {
                    command: OptionalCommand {
                        present: 1,
                        command: link_command(),
                    },
                    cleanup: native::CLEANUP_INCOMPLETE,
                }),
                "9 2/0/timeout/no answer [1:0:2/9/1:0:KILL 2/0]",
            ),
            (
                Answer::Focus(flag),
                "10 2/0/timeout/no answer [1/0/[0, 0]/99]",
            ),
            (
                Answer::KnownFinal(link_command()),
                "11 2/0/timeout/no answer [2/9/1:0:KILL]",
            ),
            (Answer::BreakSent, "12 2/0/timeout/no answer []"),
        ];
        for (answer, expected) in cases {
            let data = Data::Response(Response {
                request_id: 17,
                outcome: native::REJECTED,
                error: link_error(),
                answer,
            });
            assert_eq!(described(data), format!("1 gen 41 res 0: 17 2 {expected}"));
        }
    }

    fn held() -> Held {
        Held {
            generation: 4,
            period: 5,
            restoration: 6,
        }
    }

    fn link_held() -> Authority {
        Authority {
            generation: 4,
            period: 5,
            restoration_id: 6,
        }
    }

    /// Each request a session's client submits crosses as the Request that
    /// carries it: input and a paste's part as input of its bytes, a flag as
    /// 1 or 0, and taking control in the stream's own generation.
    #[test]
    fn each_request_crosses_as_its_record() {
        let paste = Paste {
            bracketed: true,
            starts: true,
            bytes: b"pasted".to_vec(),
            ends: false,
        };
        let size = TerminalSize { cols: 81, rows: 25 };
        let cases = [
            (Asked::Acquire, Arguments::TakeControl(3)),
            (Asked::Ready(held()), Arguments::Ready(link_held())),
            (
                Asked::Acknowledge(held()),
                Arguments::Acknowledge(link_held()),
            ),
            (
                Asked::Resize(held(), size),
                Arguments::Resize(Resize {
                    authority: link_held(),
                    geometry: Geometry {
                        columns: 81,
                        rows: 25,
                    },
                }),
            ),
            (
                Asked::Input(held(), b"ls\r".to_vec()),
                Arguments::Input(Input {
                    authority: link_held(),
                    bytes: b"ls\r".to_vec(),
                }),
            ),
            (
                Asked::Paste(held(), paste),
                Arguments::Input(Input {
                    authority: link_held(),
                    bytes: b"pasted".to_vec(),
                }),
            ),
            (
                Asked::Focus(held(), true),
                Arguments::Focus(Flag {
                    authority: link_held(),
                    value: 1,
                }),
            ),
            (
                Asked::Viewing(held(), false),
                Arguments::Viewing(Flag {
                    authority: link_held(),
                    value: 0,
                }),
            ),
        ];
        for (asked, arguments) in cases {
            assert_eq!(request(9, &asked, 3), Request { id: 9, arguments });
        }
    }
}
