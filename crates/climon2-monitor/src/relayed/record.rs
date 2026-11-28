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
        Data::Response(response) => match &response.answer {
            Answer::Opened(opened) => opened.selected.iter().map(|token| text(token)).collect(),
            _ => Vec::new(),
        },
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

/// The record's tag and data; an Opened answer's tokens are `selected`.
fn data(data: &Data, selected: &[Bytes]) -> (u32, native::RecordData) {
    match data {
        Data::Response(response) => {
            let response = native::Response {
                request_id: response.request_id,
                outcome: response.outcome,
                result_tag: answer_tag(&response.answer),
                error: error(&response.error),
                result: result(&response.answer, selected),
            };
            (native::RESPONSE, native::RecordData { response })
        }
        Data::InitialMetadata(metadata) => {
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
            (native::INITIAL_METADATA, native::RecordData { metadata })
        }
        Data::Title(value) => (
            native::TITLE,
            native::RecordData {
                title: title(value),
            },
        ),
        Data::Status(value) => (
            native::STATUS,
            native::RecordData {
                status: status(value),
            },
        ),
        Data::Notification(notification) => {
            let notification = native::Notification {
                source: notification.source,
                episode_present: notification.episode_present,
                episode_id: notification.episode_id,
                source_id: optional_text(&notification.source_id),
                title: optional_text(&notification.title),
                body: optional_text(&notification.body),
            };
            (native::NOTIFICATION, native::RecordData { notification })
        }
        Data::Progress(value) => (
            native::PROGRESS,
            native::RecordData {
                progress: progress(value),
            },
        ),
        Data::Granted(granted) => {
            let granted = native::Granted {
                period: granted.period,
                restoration_id: granted.restoration_id,
                geometry: geometry(&granted.geometry),
                reason: granted.reason,
                reserved: 0,
            };
            (native::GRANTED, native::RecordData { granted })
        }
        Data::Revoked(revoked) => {
            let revoked = native::Revoked {
                period: revoked.period,
                restoration_id: revoked.restoration_id,
                reason: revoked.reason,
                reserved: 0,
            };
            (native::REVOKED, native::RecordData { revoked })
        }
        Data::RestorationStart(restoration) => {
            let restoration = native::Restoration {
                period: restoration.period,
                restoration_id: restoration.restoration_id,
                geometry: geometry(&restoration.geometry),
            };
            (
                native::RESTORATION_BEGIN,
                native::RecordData { restoration },
            )
        }
        Data::Display(display) => {
            let display = native::Display {
                authority: barrier(&display.authority),
                bytes: counted(&display.bytes),
            };
            (native::DISPLAY, native::RecordData { display })
        }
        Data::RestorationComplete(value) => (
            native::RESTORATION_COMPLETE,
            native::RecordData {
                barrier: barrier(value),
            },
        ),
        Data::Final(ended) => {
            let ended = native::Final {
                command_result: command(&ended.command),
                status: available_status(&ended.status),
            };
            (native::FINAL, native::RecordData { r#final: ended })
        }
        Data::Geometry(change) => {
            let geometry = native::GeometryEvent {
                period: change.period,
                geometry: geometry(&change.geometry),
            };
            (native::GEOMETRY, native::RecordData { geometry })
        }
        Data::Diagnostic(value) => (
            native::DIAGNOSTIC,
            native::RecordData {
                diagnostic: error(value),
            },
        ),
    }
}

/// The result tag that selects `answer`.
fn answer_tag(answer: &Answer) -> u32 {
    use climon2_link::client::Answer as A;
    match answer {
        A::None => native::RESULT_NONE,
        A::Opened(_) => native::OPENED,
        A::InputAccepted(_) => native::INPUT_ACCEPTED,
        A::ResizeAccepted => native::RESIZE_ACCEPTED,
        A::Acquired(_) => native::ACQUIRED,
        A::Ready(_) => native::READY_RESULT,
        A::Viewing(_) => native::VIEWING_RESULT,
        A::Acknowledgement(_) => native::ACKNOWLEDGEMENT,
        A::Left(_) => native::LEFT,
        A::Termination(_) => native::TERMINATION,
        A::Focus(_) => native::FOCUS_RESULT,
        A::KnownFinal(_) => native::KNOWN_FINAL,
        A::BreakSent => native::BREAK_SENT,
    }
}

/// The result member `answer` selects; a result with nothing in it is
/// zero.
fn result(answer: &Answer, selected: &[Bytes]) -> native::ResponseResult {
    match answer {
        Answer::Opened(opened) => native::ResponseResult {
            opened: native::Opened {
                connection_id: native::Guid {
                    bytes: opened.connection_id,
                },
                selected: native::Tokens {
                    data: [selected.as_ptr(), ptr::null()][usize::from(selected.is_empty())],
                    count: selected.len() as u64,
                },
            },
        },
        Answer::InputAccepted(accepted_bytes) => native::ResponseResult {
            accepted_bytes: *accepted_bytes,
        },
        Answer::Acquired(authority) | Answer::Ready(authority) => native::ResponseResult {
            authority: native::AuthorityResult {
                changed: authority.changed,
                reserved: [0; 7],
                period: authority.period,
                restoration_id: authority.restoration_id,
            },
        },
        Answer::Viewing(flag) | Answer::Focus(flag) => native::ResponseResult {
            flag: native::FlagResult {
                changed: flag.changed,
                value: flag.value,
                reserved: [0; 2],
                accepted_bytes: flag.accepted_bytes,
            },
        },
        Answer::Acknowledgement(changed) => native::ResponseResult { changed: *changed },
        Answer::Left(detached) => native::ResponseResult {
            attachment_detached: *detached,
        },
        Answer::Termination(termination) => native::ResponseResult {
            termination: native::Termination {
                command_result: optional_command(&termination.command),
                cleanup: termination.cleanup,
                reserved: 0,
            },
        },
        Answer::KnownFinal(known) => native::ResponseResult {
            known_final: command(known),
        },
        Answer::None | Answer::ResizeAccepted | Answer::BreakSent => {
            // SAFETY: an all-zero result is a valid plain value.
            unsafe { std::mem::zeroed() }
        }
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
    let authority = |held: &climon2_embed::request::Authority| Authority {
        generation: held.generation,
        period: held.period,
        restoration_id: held.restoration,
    };
    let flag = |held, value: bool| Flag {
        authority: authority(held),
        value: u8::from(value),
    };
    let arguments = match request {
        Asked::Acquire => Arguments::TakeControl(generation),
        Asked::Ready(held) => Arguments::Ready(authority(held)),
        Asked::Acknowledge(held) => Arguments::Acknowledge(authority(held)),
        Asked::Resize(held, size) => Arguments::Resize(Resize {
            authority: authority(held),
            geometry: Geometry {
                columns: size.cols.into(),
                rows: size.rows.into(),
            },
        }),
        Asked::Input(held, bytes) | Asked::Paste(held, Paste { bytes, .. }) => {
            Arguments::Input(Input {
                authority: authority(held),
                bytes: bytes.clone(),
            })
        }
        Asked::Focus(held, focused) => Arguments::Focus(flag(held, *focused)),
        Asked::Viewing(held, viewing) => Arguments::Viewing(flag(held, *viewing)),
    };
    Request { id, arguments }
}

#[cfg(test)]
mod tests;
