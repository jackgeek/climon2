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
const DATA: [DataBuilder; 14] = [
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
mod tests;
