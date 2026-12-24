//! The client interface's records as a session stream carries them (#503;
//! resolution #480): each record a client instance delivers becomes the
//! Event that carries it, and each Request the hub monitor sends becomes
//! the native request the relay submits. Every value is passed on as the
//! library or the hub monitor gave it; what a value means is theirs. Text
//! that is not UTF-8 is carried lossily.
mod answers;
mod requests;

use answers::answer;
use climon2_core::{
    SessionId,
    native::{self, Bytes},
};
use climon2_embed::instance::{slice, text};
use climon2_link::client::{
    AnnotationText, Annotations, AvailableProgress, AvailableStatus, Barrier, Clipboard,
    CommandResult, Data, Display, Error, Event, Final, Geometry, GeometryChange, Granted, Metadata,
    Notification, OptionalCommand, OptionalText, Progress, Response, Restoration, Revoked, Status,
    Title,
};
pub(crate) use requests::submitted;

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
const DATA: [(u32, DataReader); 17] = [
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
    (native::ANNOTATIONS, |data| unsafe {
        Some(Data::Annotations(annotations(&data.annotations)))
    }),
    // The beginning of a last screen (#1913) has a restoration's layout.
    (native::LAST_SCREEN_BEGIN, |data| unsafe {
        Some(Data::LastScreenStart(restoration(data.restoration)))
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

/// A clipboard record (#517, ADR 0023), passed on as the library gave it:
/// the relay holds no copy and applies no bound, so the hub monitor's own
/// limit is the one that counts.
unsafe fn clipboard(copy: &native::Clipboard) -> Clipboard {
    Clipboard {
        kind: copy.kind,
        number: copy.number,
        size: copy.size,
        // SAFETY: as the caller promises.
        bytes: unsafe { bytes(copy.bytes) },
    }
}

/// A session's annotations (#862), passed on as the library gave them,
/// bytes and all: the hub monitor checks them against the annotations
/// limits, and the relay's own screen never shows them.
unsafe fn annotations(annotations: &native::Annotations) -> Annotations {
    // SAFETY (both): as the caller promises.
    let (name, note) = unsafe {
        (
            annotation_text(annotations.name),
            annotation_text(annotations.note),
        )
    };
    Annotations {
        color: annotations.color,
        name,
        note,
    }
}

unsafe fn annotation_text(text: native::OptionalText) -> AnnotationText {
    AnnotationText {
        present: text.present,
        // SAFETY: as the caller promises.
        value: unsafe { bytes(text.value) },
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

#[cfg(test)]
mod tests {
    //! Each record kind and each request, with every field a value of its
    //! own, against the record the protocol pages lay out (#480).
    use super::*;

    mod content;

    pub(super) const fn counted_text(text: &'static [u8]) -> Bytes {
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
    pub(super) fn event(record: &native::Record) -> Option<Data> {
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

    pub(super) fn native_command() -> native::CommandResult {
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

    pub(super) fn link_command() -> CommandResult {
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

    pub(super) fn link_error() -> Error {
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
                // #1913: a last screen begins as a restoration does, under
                // its own tag.
                record(
                    native::LAST_SCREEN_BEGIN,
                    native::RecordData {
                        restoration: native::Restoration {
                            period: 16,
                            restoration_id: 17,
                            geometry,
                        },
                    },
                ),
                Data::LastScreenStart(Restoration {
                    period: 16,
                    restoration_id: 17,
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
                            number: 7,
                            size: 300,
                            bytes: counted_text(b""),
                        },
                    },
                ),
                Data::Clipboard(Clipboard {
                    kind: native::COPIED,
                    number: 7,
                    size: 300,
                    bytes: Vec::new(),
                }),
            ),
            (
                record(
                    native::CLIPBOARD,
                    native::RecordData {
                        clipboard: native::Clipboard {
                            kind: native::COPY_CHUNK,
                            reserved: 0,
                            number: 0,
                            size: 0,
                            bytes: counted_text(b"copied \xff"),
                        },
                    },
                ),
                Data::Clipboard(Clipboard {
                    kind: native::COPY_CHUNK,
                    number: 0,
                    size: 0,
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
                            number: 0,
                            size: 1_048_576,
                            bytes: counted_text(b""),
                        },
                    },
                ),
                Data::Clipboard(Clipboard {
                    kind: native::COPY_TOO_LARGE,
                    number: 0,
                    size: 1_048_576,
                    bytes: Vec::new(),
                }),
            ),
            // Annotations pass unchanged, bytes and all (#862): the hub
            // monitor checks them against the limits, the relay does not.
            (
                record(
                    native::ANNOTATIONS,
                    native::RecordData {
                        annotations: native::Annotations {
                            color: 6,
                            reserved: 0,
                            name: text(1, b"api \xff"),
                            note: text(0, b""),
                        },
                    },
                ),
                Data::Annotations(Annotations {
                    color: 6,
                    name: AnnotationText {
                        present: 1,
                        value: b"api \xff".to_vec(),
                    },
                    note: AnnotationText {
                        present: 0,
                        value: Vec::new(),
                    },
                }),
            ),
        ];
        for (record, expected) in cases {
            assert_eq!(event(&record), Some(expected), "{}", record.tag);
        }
    }

    pub(super) fn response(tag: u32, result: native::ResponseResult) -> native::Record {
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

    /// A record kind or a result the interface does not define carries
    /// nothing.
    #[test]
    fn an_unknown_record_kind_or_result_carries_nothing() {
        let unknown = record(
            native::LAST_SCREEN_BEGIN + 1,
            native::RecordData {
                diagnostic: native_error(),
            },
        );
        assert_eq!(event(&unknown), None);
        let unknown = response(
            native::RETAKE_DECLINED + 1,
            native::ResponseResult { changed: 0 },
        );
        assert_eq!(event(&unknown), None);
    }
}
