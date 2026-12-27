//! A session's annotations (`annotations-v1`, #607, ADR 0015): the session
//! daemon holds the name, colour and note in memory for the session's life.
//! Every connection that selected the family receives the whole current
//! value right after its Initial metadata and after each change, whatever
//! its control; Set annotations changes it from any such connection.
//! Expected records are written out by hand from the wire reference.
use super::{
    assert_fatal, assert_rejected, committed_kill, end_by_kill,
    interactive::{Attached, geometry, ready_attachment, rejected},
    message, monitor, peer, raw_frame, request, signalled,
};
use crate::{Session, advertised};
use climon2_core::{
    hello::Advertised,
    wire::{
        Annotations, AnnotationsChanged, Color, ControlRecord, Counter, Name, Note, Outcome,
        RevocationReason, ServerMessage, SetAnnotations, Success,
    },
};
use std::io::Write;

const FAMILY: &str = "annotations-v1";

fn name(text: &str) -> Option<Name> {
    Some(Name::new(text.to_owned()).unwrap())
}

fn note(text: &str) -> Option<Note> {
    Some(Note::new(text.to_owned()).unwrap())
}

fn text(value: &str) -> Option<Option<String>> {
    Some(Some(value.to_owned()))
}

fn changed(annotations: &Annotations) -> ServerMessage {
    ServerMessage::AnnotationsChanged(AnnotationsChanged(annotations.clone()))
}

/// A Set annotations as `request_id`, each field left out, null or text.
fn set(
    request_id: Counter,
    name: Option<Option<String>>,
    color: Option<Option<String>>,
    note: Option<Option<String>>,
) -> SetAnnotations {
    SetAnnotations {
        request_id,
        name,
        color,
        note,
    }
}

fn stored(changed: bool) -> Outcome {
    Outcome::Ok(Success::Annotations { changed })
}

/// A passive monitor connection that selected `annotations-v1`, after its
/// initial annotations, which must be `initial`.
fn subscribed(session: &Session, initial: &Annotations) -> Attached {
    let (mut stream, _) = monitor(session, &[FAMILY]);
    assert_eq!(message(&mut stream), changed(initial));
    Attached::passive(stream)
}

/// Sends `record` from `sender` as its next request.
fn ask(sender: &mut Attached, record: impl FnOnce(Counter) -> SetAnnotations) {
    sender.send(|request_id| record(request_id).to_frame());
}

/// #607 items 1 and 2 (Contract): every connection that selected the family
/// gets the current annotations right after its Initial metadata, all null
/// at first, an attachment before its grant; each changing Set reaches
/// every subscriber, passive or attached, controlling or revoked, with the
/// whole value, and on the sender before its `changed:true` Response. A
/// partial Set keeps the fields it leaves out, null and empty text clear,
/// a Set to the stored values is `changed:false` with no record, and the
/// later of two Sets wins. A later Open gets the current value. A
/// connection that did not select the family gets none of it.
#[test]
fn annotations_follow_initial_metadata_and_each_change_reaches_every_subscriber() {
    let session = Session::start("ignore-hup");
    let none = Annotations::default();
    let mut revoked = ready_attachment(&session, &[FAMILY]);
    assert_eq!(revoked.initial_annotations, Some(none.clone()));
    let mut controller = Attached::open(&session, geometry(91, 37), &[FAMILY], geometry(91, 37));
    assert_eq!(controller.initial_annotations, Some(none.clone()));
    revoked.revoked(RevocationReason::Takeover);
    let mut first = subscribed(&session, &none);
    let mut second = subscribed(&session, &none);
    let (mut unsubscribed, _) = monitor(&session, &["title-v1"]);

    ask(&mut first, |id| {
        set(id, text("api server"), text("cyan"), None)
    });
    let named = Annotations {
        name: name("api server"),
        color: Some(Color::Cyan),
        note: None,
    };
    assert_eq!(first.next_after_display(), changed(&named));
    assert_eq!(first.response(), stored(true));
    for other in [&mut second, &mut controller, &mut revoked] {
        assert_eq!(other.next_after_display(), changed(&named));
    }

    let written = "Deploys from main.\nAsk Sam\tbefore killing it.";
    ask(&mut controller, |id| {
        set(id, None, Some(None), text(written))
    });
    let noted = Annotations {
        color: None,
        note: note(written),
        ..named.clone()
    };
    assert_eq!(controller.next_after_display(), changed(&noted));
    assert_eq!(controller.response(), stored(true));
    for other in [&mut first, &mut second, &mut revoked] {
        assert_eq!(other.next_after_display(), changed(&noted));
    }

    ask(&mut revoked, |id| {
        set(id, text("api server"), Some(None), None)
    });
    assert_eq!(revoked.response(), stored(false));
    ask(&mut second, |id| set(id, text("first"), None, None));
    let first_wins = Annotations {
        name: name("first"),
        ..noted.clone()
    };
    assert_eq!(second.next_after_display(), changed(&first_wins));
    assert_eq!(second.response(), stored(true));
    ask(&mut first, |id| set(id, text("second"), None, None));
    let last_wins = Annotations {
        name: name("second"),
        ..noted.clone()
    };
    assert_eq!(first.next_after_display(), changed(&first_wins));
    assert_eq!(first.next_after_display(), changed(&last_wins));
    assert_eq!(first.response(), stored(true));
    for other in [&mut controller, &mut revoked] {
        assert_eq!(other.next_after_display(), changed(&first_wins));
        assert_eq!(other.next_after_display(), changed(&last_wins));
    }
    assert_eq!(second.next_after_display(), changed(&last_wins));

    let mut later = subscribed(&session, &last_wins);
    ask(&mut later, |id| set(id, text(""), None, Some(None)));
    let cleared = Annotations {
        name: None,
        color: None,
        note: None,
    };
    assert_eq!(later.next_after_display(), changed(&cleared));
    assert_eq!(later.response(), stored(true));
    for other in [&mut first, &mut second, &mut controller, &mut revoked] {
        assert_eq!(other.next_after_display(), changed(&cleared));
    }

    ask(&mut first, |id| set(id, None, text("red"), None));
    assert_eq!(
        first.next_after_display(),
        changed(&Annotations {
            color: Some(Color::Red),
            ..cleared
        })
    );
    assert_eq!(first.response(), stored(true));
    let mut killer = committed_kill(&session);
    session.pass_grace();
    let record = message(&mut unsubscribed);
    assert!(
        matches!(record, ServerMessage::CommandFinal(_)),
        "only the Command final reaches a connection without the family: {record:?}"
    );
    super::assert_killed(&mut killer, &signalled(9));
    let mut session = session;
    session.finish();
}

/// #600: a daemon `exec` hands annotations has them from the start: in its
/// first hello reply, so `c2 list` never sees the session without them, and
/// in the first connection's initial record. A later change shows in the next
/// reply. The session metadata file holds none of them (ADR 0005, ADR 0015).
#[test]
fn a_session_starts_with_the_annotations_it_is_handed_and_hello_reports_them() {
    let session = Session::configured("ignore-hup", |command, _| {
        let handed = r#"{"name":"api server","color":"cyan","note":"Ask Sam."}"#;
        command.env("CLIMON2_SESSION_ANNOTATIONS", handed);
    });
    let started = Annotations {
        name: name("api server"),
        color: Some(Color::Cyan),
        note: note("Ask Sam."),
    };
    let reported = || advertised(&session).annotations;
    assert_eq!(reported(), Advertised::Valid(started.clone()));
    let metadata = std::fs::read_to_string(&session.metadata).unwrap();
    for text in ["api server", "cyan", "Ask Sam."] {
        assert!(!metadata.contains(text), "{metadata}");
    }
    let _controller = ready_attachment(&session, &[]);
    let mut sender = subscribed(&session, &started);
    ask(&mut sender, |id| set(id, text("web"), Some(None), None));
    let renamed = Annotations {
        name: name("web"),
        color: None,
        ..started
    };
    assert_eq!(sender.next_after_display(), changed(&renamed));
    assert_eq!(sender.response(), stored(true));
    assert_eq!(reported(), Advertised::Valid(renamed));
    end_by_kill(session);
}

/// #607 item 3 (Contract): Set annotations needs `annotations-v1`. A
/// connection whose Open did not select it, and one that opened nothing,
/// get `unsupported_capability`, and the stream goes on.
#[test]
fn a_set_without_the_family_is_unsupported_capability() {
    let session = Session::start("ignore-hup");
    let _controller = ready_attachment(&session, &[]);
    let (stream, _) = monitor(&session, &["title-v1"]);
    let mut unselected = Attached::passive(stream);
    ask(&mut unselected, |id| set(id, text("api"), None, None));
    rejected(unselected.response(), "unsupported_capability");
    ask(&mut unselected, |id| set(id, text("api"), None, None));
    rejected(unselected.response(), "unsupported_capability");

    let mut roleless = peer(&session);
    request(
        &mut roleless,
        &set(super::counter(1), text("api"), None, None),
    );
    assert_rejected(&mut roleless, 1, "unsupported_capability");
    let _ = subscribed(&session, &Annotations::default());
    end_by_kill(session);
}

/// #607 item 4 (Contract): a Set that names no field, or any invalid value,
/// is `invalid_argument` and changes nothing, even the fields it names
/// validly: the request is atomic. No record follows a rejection.
#[test]
fn an_invalid_set_is_rejected_atomically() {
    let session = Session::start("ignore-hup");
    let _controller = ready_attachment(&session, &[]);
    let mut sender = subscribed(&session, &Annotations::default());
    let long_name = "x".repeat(65);
    let long_note = "x".repeat(4_097);
    let invalid: [SetAnnotations; 6] = [
        set(super::counter(2), None, None, None),
        set(super::counter(3), text(&long_name), text("red"), None),
        set(super::counter(4), text("ok"), text(""), None),
        set(super::counter(5), text("ok"), text("Red"), text("fine")),
        set(super::counter(6), None, text("red"), text(&long_note)),
        set(super::counter(7), text("ok"), None, text("a\r\nb")),
    ];
    for record in invalid {
        ask(&mut sender, |_| record);
        rejected(sender.response(), "invalid_argument");
    }
    ask(&mut sender, |id| set(id, None, text("blue"), None));
    let blue = Annotations {
        color: Some(Color::Blue),
        ..Annotations::default()
    };
    assert_eq!(sender.next_after_display(), changed(&blue));
    assert_eq!(sender.response(), stored(true));
    let _ = subscribed(&session, &blue);
    end_by_kill(session);
}

/// ANN-05 (the daemon's part, #2072): no text is trimmed. A name and a note
/// with spaces around them, and a name of spaces alone, are stored exactly
/// as sent: the sender's record, a later connection's initial value and the
/// hello reply carry every space, and the name of spaces is not unset. The
/// same name without its spaces is another value.
#[test]
fn ann_05_no_text_is_trimmed() {
    let session = Session::start("ignore-hup");
    let _controller = ready_attachment(&session, &[]);
    let mut sender = subscribed(&session, &Annotations::default());
    let written = " \n\t Ask Sam. \t\n ";
    for (sent, noted) in [("  api  ", Some(written)), ("api", None), ("   ", None)] {
        ask(&mut sender, |id| {
            set(id, text(sent), None, noted.and_then(text))
        });
        let kept = Annotations {
            name: name(sent),
            color: None,
            note: note(written),
        };
        assert_eq!(kept.name.as_ref().unwrap().as_str(), sent);
        assert_eq!(kept.note.as_ref().unwrap().as_str(), written);
        assert_eq!(sender.next_after_display(), changed(&kept));
        assert_eq!(sender.response(), stored(true));
        let _ = subscribed(&session, &kept);
        assert_eq!(advertised(&session).annotations, Advertised::Valid(kept));
    }
    end_by_kill(session);
}

/// #607 (Contract): a Set whose member has the wrong JSON type is
/// connection-fatal `invalid_record`.
#[test]
fn a_malformed_set_is_connection_fatal() {
    let session = Session::start("ignore-hup");
    let _controller = ready_attachment(&session, &[]);
    let (mut stream, _) = monitor(&session, &[FAMILY]);
    assert_eq!(message(&mut stream), changed(&Annotations::default()));
    let body = br#"{"request_id":"2","name":5}"#;
    stream
        .write_all(&raw_frame(SetAnnotations::CODE, body))
        .unwrap();
    assert_fatal(&mut stream, "invalid_record");
    let _ = subscribed(&session, &Annotations::default());
    end_by_kill(session);
}

/// #607 item 5 (Contract, committed termination): once a Kill has committed
/// the session's termination, a Set is `session_terminating` and changes
/// nothing.
#[test]
fn committed_termination_rejects_a_set() {
    let mut session = Session::start("ignore-hup");
    let _controller = ready_attachment(&session, &[]);
    let mut sender = subscribed(&session, &Annotations::default());
    let mut killer = committed_kill(&session);
    ask(&mut sender, |id| set(id, text("late"), None, None));
    rejected(sender.response(), "session_terminating");
    session.pass_grace();
    super::assert_killed(&mut killer, &signalled(9));
    session.finish();
}
