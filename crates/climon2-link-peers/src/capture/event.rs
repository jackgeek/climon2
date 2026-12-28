//! A client interface event as a content fixture writes it: the
//! `cm1_record` an Event carries, its fields named as `client-v1.h` names
//! them, reserved fields left out, byte buffers in hex and texts as strings.
//! The relay's replay builds the native record back from this.

use climon2_core::native;
use climon2_link::client::{
    AnnotationText, Answer, AvailableProgress, AvailableStatus, Barrier, CommandResult, Data,
    Error, Event, Geometry, Metadata, Notification, OptionalCommand, OptionalText, Progress,
    Response, Status, Title,
};
use serde_json::{Value, json};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The JSON of the `cm1_record` that `event` carries.
pub fn json(event: &Event) -> Value {
    let (tag, member, value) = data(&event.data);
    let mut record = json!({ "tag": tag, "generation": event.generation });
    record[member] = value;
    record
}

fn data(data: &Data) -> (u32, &'static str, Value) {
    match data {
        Data::Response(response) => (native::RESPONSE, "response", self::response(response)),
        Data::InitialMetadata(metadata) => (
            native::INITIAL_METADATA,
            "metadata",
            self::metadata(metadata),
        ),
        Data::Title(title) => (native::TITLE, "title", self::title(title)),
        Data::Status(status) => (native::STATUS, "status", self::status(status)),
        Data::Notification(notification) => (
            native::NOTIFICATION,
            "notification",
            self::notification(notification),
        ),
        Data::Progress(progress) => (native::PROGRESS, "progress", self::progress(progress)),
        Data::Granted(granted) => (
            native::GRANTED,
            "granted",
            json!({
                "period": granted.period,
                "restoration_id": granted.restoration_id,
                "geometry": geometry(&granted.geometry),
                "reason": granted.reason,
            }),
        ),
        Data::Revoked(revoked) => (
            native::REVOKED,
            "revoked",
            json!({
                "period": revoked.period,
                "restoration_id": revoked.restoration_id,
                "reason": revoked.reason,
            }),
        ),
        Data::RestorationStart(restoration) | Data::LastScreenStart(restoration) => (
            [native::RESTORATION_BEGIN, native::LAST_SCREEN_BEGIN]
                [usize::from(matches!(data, Data::LastScreenStart(_)))],
            "restoration",
            json!({
                "period": restoration.period,
                "restoration_id": restoration.restoration_id,
                "geometry": geometry(&restoration.geometry),
            }),
        ),
        Data::Display(display) => (
            native::DISPLAY,
            "display",
            json!({ "authority": barrier(&display.authority), "bytes": hex(&display.bytes) }),
        ),
        Data::RestorationComplete(complete) => {
            (native::RESTORATION_COMPLETE, "barrier", barrier(complete))
        }
        Data::Final(ended) => (
            native::FINAL,
            "final",
            json!({
                "command_result": command(&ended.command),
                "status": available_status(&ended.status),
            }),
        ),
        Data::Geometry(change) => (
            native::GEOMETRY,
            "geometry",
            json!({ "period": change.period, "geometry": geometry(&change.geometry) }),
        ),
        Data::Diagnostic(diagnostic) => (native::DIAGNOSTIC, "diagnostic", error(diagnostic)),
        Data::Clipboard(copy) => (
            native::CLIPBOARD,
            "clipboard",
            json!({
                "kind": copy.kind,
                "number": copy.number,
                "size": copy.size,
                "bytes": hex(&copy.bytes),
            }),
        ),
        Data::Annotations(annotations) => (
            native::ANNOTATIONS,
            "annotations",
            json!({
                "color": annotations.color,
                "name": annotation_text(&annotations.name),
                "note": annotation_text(&annotations.note),
            }),
        ),
    }
}

/// An annotations value, its bytes in hex: they are carried as sent,
/// UTF-8 or not (#862).
fn annotation_text(text: &AnnotationText) -> Value {
    json!({ "present": text.present, "value": hex(&text.value) })
}

fn error(error: &Error) -> Value {
    json!({ "origin": error.origin, "code": error.code, "message": error.message })
}

fn geometry(geometry: &Geometry) -> Value {
    json!({ "cols": geometry.columns, "rows": geometry.rows })
}

fn barrier(barrier: &Barrier) -> Value {
    json!({ "period": barrier.period, "restoration_id": barrier.restoration_id })
}

fn optional_text(text: &OptionalText) -> Value {
    json!({ "present": text.present, "value": text.value })
}

fn title(title: &Title) -> Value {
    json!({ "state": title.state, "value": hex(&title.value) })
}

fn status(status: &Status) -> Value {
    let changed_at = String::from_utf8(status.changed_at.to_vec()).expect("a UTC timestamp");
    json!({
        "state": status.state,
        "episode_present": status.episode_present,
        "episode_id": status.episode_id,
        "changed_at": changed_at,
    })
}

fn available_status(status: &AvailableStatus) -> Value {
    json!({ "available": status.available, "value": self::status(&status.status) })
}

fn progress(progress: &Progress) -> Value {
    json!({
        "state": progress.state,
        "percent_present": progress.percent_present,
        "percent": progress.percent,
    })
}

fn available_progress(progress: &AvailableProgress) -> Value {
    json!({ "available": progress.available, "value": self::progress(&progress.progress) })
}

fn command(command: &CommandResult) -> Value {
    json!({
        "kind": command.kind,
        "value": command.value,
        "signal_name": optional_text(&command.signal_name),
    })
}

fn optional_command(command: &OptionalCommand) -> Value {
    json!({ "present": command.present, "value": self::command(&command.command) })
}

fn metadata(metadata: &Metadata) -> Value {
    json!({
        "title": title(&metadata.title),
        "status": available_status(&metadata.status),
        "progress": available_progress(&metadata.progress),
        "command_result": optional_command(&metadata.command),
    })
}

fn notification(notification: &Notification) -> Value {
    json!({
        "source": notification.source,
        "episode_present": notification.episode_present,
        "episode_id": notification.episode_id,
        "source_id": optional_text(&notification.source_id),
        "title": optional_text(&notification.title),
        "body": optional_text(&notification.body),
    })
}

fn response(response: &Response) -> Value {
    let (tag, result) = answer(&response.answer);
    json!({
        "request_id": response.request_id,
        "outcome": response.outcome,
        "result_tag": tag,
        "error": error(&response.error),
        "result": result,
    })
}

fn answer(answer: &Answer) -> (u32, Value) {
    match answer {
        Answer::None => (native::RESULT_NONE, Value::Null),
        Answer::Opened(opened) => (
            native::OPENED,
            json!({
                "connection_id": hex(&opened.connection_id),
                "selected": opened.selected,
            }),
        ),
        Answer::InputAccepted(bytes) => {
            (native::INPUT_ACCEPTED, json!({ "accepted_bytes": bytes }))
        }
        Answer::ResizeAccepted => (native::RESIZE_ACCEPTED, Value::Null),
        Answer::Retaken(result) => (native::RETAKEN, authority(result)),
        Answer::Yielded(changed) => (native::YIELDED, json!({ "changed": changed })),
        Answer::RetakeDeclined => (native::RETAKE_DECLINED, Value::Null),
        Answer::Acquired(result) | Answer::Ready(result) => (
            [native::ACQUIRED, native::READY_RESULT]
                [usize::from(matches!(answer, Answer::Ready(_)))],
            authority(result),
        ),
        Answer::Viewing(result) | Answer::Focus(result) => (
            [native::VIEWING_RESULT, native::FOCUS_RESULT]
                [usize::from(matches!(answer, Answer::Focus(_)))],
            json!({
                "changed": result.changed,
                "value": result.value,
                "accepted_bytes": result.accepted_bytes,
            }),
        ),
        Answer::Acknowledgement(changed) => {
            (native::ACKNOWLEDGEMENT, json!({ "changed": changed }))
        }
        Answer::Left(detached) => (native::LEFT, json!({ "attachment_detached": detached })),
        Answer::Termination(termination) => (
            native::TERMINATION,
            json!({
                "command_result": optional_command(&termination.command),
                "cleanup": termination.cleanup,
            }),
        ),
        Answer::KnownFinal(result) => (native::KNOWN_FINAL, command(result)),
        Answer::BreakSent => (native::BREAK_SENT, Value::Null),
        Answer::Annotations(changed) => (native::ANNOTATIONS_RESULT, json!({ "changed": changed })),
        Answer::Clipboard(copy) => (
            native::CLIPBOARD_RESULT,
            json!({ "held": copy.held, "number": copy.number, "size": copy.size }),
        ),
    }
}

/// An authority result's members.
fn authority(result: &climon2_link::client::AuthorityResult) -> Value {
    json!({
        "changed": result.changed,
        "period": result.period,
        "restoration_id": result.restoration_id,
    })
}
