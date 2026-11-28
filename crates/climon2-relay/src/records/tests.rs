//! Each record kind and each request, with every field a value of its
//! own, against the record the protocol pages lay out (#480).
use super::*;
use climon2_link::client::Open;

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
        15,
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
