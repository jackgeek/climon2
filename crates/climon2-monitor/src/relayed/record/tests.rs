//! Each relayed Event as the native record it carries, field for field,
//! and each request as the Request that carries it, against the layouts
//! of the protocol's record pages and the native header (#480).
use super::*;
use climon2_core::protocol::TerminalSize;
use climon2_embed::request::{Authority as Held, Paste, Request as Asked};
use climon2_link::client::{
    AuthorityResult, AvailableProgress, Display, Final, FlagResult, GeometryChange, Granted,
    Metadata, Notification, Opened, Response, Restoration, Revoked, Termination,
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
                    progress.state, progress.percent_present, progress.percent, progress.reserved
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
