//! Daemon wire revision 1, `annotations-v1` (#607): Set annotations `0x3b`
//! and Annotations changed `0x4f`, a session's name, colour and note.
//! Expected values come from the wire reference's Set annotations page and
//! the operational limits.
mod support;

use climon2_core::native::*;
use climon2_core::wire::{
    Annotations, AnnotationsChanged, Change, Color, ControlRecord, FatalCode, Frame, Invalid, Name,
    Note, Request, ServerMessage, SetAnnotations,
};
use support::counter;

const SET: u8 = 0x3b;
const CHANGED: u8 = 0x4f;

fn set(body: &str) -> Result<SetAnnotations, FatalCode> {
    match Request::from_frame(&Frame::new(SET, body.as_bytes().to_vec()))? {
        Request::SetAnnotations(request) => Ok(request),
        other => panic!("{other:?}"),
    }
}

fn changed(body: &str) -> Result<Annotations, FatalCode> {
    match ServerMessage::from_frame(&Frame::new(CHANGED, body.as_bytes().to_vec()))? {
        ServerMessage::AnnotationsChanged(AnnotationsChanged(annotations)) => Ok(annotations),
        other => panic!("{other:?}"),
    }
}

fn name(text: &str) -> Name {
    Name::new(text.to_owned()).unwrap()
}

fn note(text: &str) -> Note {
    Note::new(text.to_owned()).unwrap()
}

/// #607 (codec case): a name is 1 to 64 Unicode scalar values, counted as
/// scalars, not bytes, so 64 four-byte scalars (256 bytes) fit; none may
/// be a C0 control, DEL or a C1 control, tab and line feed included.
#[test]
fn a_name_is_one_to_64_scalars_without_control_characters() {
    for text in [
        "a",
        "api server",
        &"x".repeat(64),
        &"😀".repeat(64),
        "é\u{a0}",
    ] {
        assert_eq!(Name::new(text.to_owned()).unwrap().as_str(), text);
    }
    assert_eq!("😀".repeat(64).len(), 256);
    for text in [
        String::new(),
        "x".repeat(65),
        "😀".repeat(65),
        "a\tb".into(),
        "a\nb".into(),
        "\u{0}".into(),
        "\u{1f}".into(),
        "\u{7f}".into(),
        "\u{80}".into(),
        "\u{85}".into(),
        "\u{9f}".into(),
    ] {
        assert_eq!(Name::new(text.clone()), None, "{text:?}");
    }
}

/// #607 (codec case): a note is 1 to 4,096 UTF-8 bytes, counted as bytes;
/// line feed and tab are its only allowed control characters.
#[test]
fn a_note_is_one_to_4096_bytes_with_only_line_feed_and_tab() {
    let full = "x".repeat(4_096);
    for text in [
        "a",
        "Deploys from main.\nAsk Sam\tbefore killing it.",
        &full,
    ] {
        assert_eq!(Note::new(text.to_owned()).unwrap().as_str(), text);
    }
    for text in [
        String::new(),
        "x".repeat(4_097),
        "😀".repeat(1_025),
        "a\r\nb".into(),
        "\r".into(),
        "\u{0}".into(),
        "\u{1b}[31m".into(),
        "\u{7f}".into(),
        "\u{85}".into(),
    ] {
        assert_eq!(Note::new(text.clone()), None, "{text:?}");
    }
}

/// #607 and #1210 (codec case): the sixteen colour tokens, case-sensitive,
/// in the native order 1 to 16; 0 and 17 are no colour number.
#[test]
fn the_sixteen_colours_have_their_tokens_and_native_numbers() {
    let tokens = [
        "black",
        "red",
        "green",
        "yellow",
        "blue",
        "magenta",
        "cyan",
        "white",
        "bright-black",
        "bright-red",
        "bright-green",
        "bright-yellow",
        "bright-blue",
        "bright-magenta",
        "bright-cyan",
        "bright-white",
    ];
    for (index, token) in tokens.iter().enumerate() {
        let color = Color::from_token(token).unwrap();
        assert_eq!(color.token(), *token);
        assert_eq!(color.number(), index as u32 + 1);
        assert_eq!(Color::from_number(index as u32 + 1), Some(color));
    }
    assert_eq!(Color::from_number(1), Color::from_token("black"));
    assert_eq!(Color::from_number(16), Some(Color::BrightWhite));
    for number in [0, 17, u32::MAX] {
        assert_eq!(Color::from_number(number), None);
    }
    for token in ["", "Red", "RED", "bright red", "brightblack", "grey"] {
        assert_eq!(Color::from_token(token), None, "{token:?}");
    }
}

/// #1210 (native interface): every `CM1_COLOR_*` value, none first, then the
/// eight ANSI colours and their bright forms in the same order, is the
/// number of the colour its token names; none is no colour.
#[test]
fn every_native_colour_value_is_its_tokens_number() {
    let native = [
        (COLOR_NONE, None),
        (COLOR_BLACK, Some("black")),
        (COLOR_RED, Some("red")),
        (COLOR_GREEN, Some("green")),
        (COLOR_YELLOW, Some("yellow")),
        (COLOR_BLUE, Some("blue")),
        (COLOR_MAGENTA, Some("magenta")),
        (COLOR_CYAN, Some("cyan")),
        (COLOR_WHITE, Some("white")),
        (COLOR_BRIGHT_BLACK, Some("bright-black")),
        (COLOR_BRIGHT_RED, Some("bright-red")),
        (COLOR_BRIGHT_GREEN, Some("bright-green")),
        (COLOR_BRIGHT_YELLOW, Some("bright-yellow")),
        (COLOR_BRIGHT_BLUE, Some("bright-blue")),
        (COLOR_BRIGHT_MAGENTA, Some("bright-magenta")),
        (COLOR_BRIGHT_CYAN, Some("bright-cyan")),
        (COLOR_BRIGHT_WHITE, Some("bright-white")),
    ];
    for (number, (value, token)) in (0u32..).zip(native) {
        assert_eq!(value, number, "{token:?}");
        assert_eq!(Color::from_number(value).map(Color::token), token);
    }
}

/// #1210 (codec case): a Set annotations of each of the two new colours
/// asks for it, and the Annotations changed that reports it reads back the
/// same; a token that names no colour is still refused both ways.
#[test]
fn black_and_bright_black_are_set_and_read_back() {
    for token in ["black", "bright-black"] {
        let body = format!(r#"{{"request_id":"1","color":"{token}"}}"#);
        let request = set(&body).unwrap();
        let change = request.change().unwrap();
        let color = change.color().flatten().unwrap();
        assert_eq!(color.token(), token);
        assert_eq!(SetAnnotations::new(counter(1), &change), request);
        let mut stored = Annotations::default();
        assert!(stored.apply(&change));
        let report = format!(r#"{{"name":null,"color":"{token}","note":null}}"#);
        assert_eq!(
            AnnotationsChanged(stored).to_frame().body(),
            report.as_bytes()
        );
        assert_eq!(changed(&report).unwrap().color, Some(color));
    }
    let unknown = r#"{"request_id":"1","color":"grey"}"#;
    assert_eq!(set(unknown).unwrap().change(), Err(Invalid::Color));
    let unknown = r#"{"name":null,"color":"grey","note":null}"#;
    assert_eq!(changed(unknown), Err(FatalCode::InvalidRecord));
}

/// #607 (DOC-01): the published Set annotations requests round trip: the
/// first names and colours the session and leaves the note; the second
/// clears the colour and writes a two-line note, leaving the name.
#[test]
fn published_requests_ask_for_their_partial_changes() {
    let body = r#"{"request_id":"12","name":"api server","color":"cyan"}"#;
    let request = set(body).unwrap();
    let change = request.change().unwrap();
    assert_eq!(change.name(), Some(Some(&name("api server"))));
    assert_eq!(change.color(), Some(Some(Color::Cyan)));
    assert_eq!(change.note(), None);
    assert_eq!(request.to_frame().body(), body.as_bytes());
    assert_eq!(SetAnnotations::new(counter(12), &change), request);

    let body = r#"{"request_id":"13","color":null,"note":"Deploys from main.\nAsk Sam before killing it."}"#;
    let request = set(body).unwrap();
    let change = request.change().unwrap();
    assert_eq!(change.name(), None);
    assert_eq!(change.color(), Some(None));
    assert_eq!(
        change.note(),
        Some(Some(&note(
            "Deploys from main.\nAsk Sam before killing it."
        )))
    );
    assert_eq!(request.to_frame().body(), body.as_bytes());
    assert_eq!(SetAnnotations::new(counter(13), &change), request);
}

/// #607 (codec case): null clears a field, and so does an empty name or
/// note, so a field has one unset form; an empty colour is no token.
/// Clearing writes null.
#[test]
fn null_and_empty_text_clear_a_field_but_an_empty_colour_is_invalid() {
    let request = set(r#"{"request_id":"1","name":"","color":null,"note":""}"#).unwrap();
    let change = request.change().unwrap();
    assert_eq!(
        (change.name(), change.color(), change.note()),
        (Some(None), Some(None), Some(None))
    );
    assert_eq!(
        SetAnnotations::new(counter(1), &change).to_frame().body(),
        br#"{"request_id":"1","name":null,"color":null,"note":null}"#
    );
    let request = set(r#"{"request_id":"1","color":""}"#).unwrap();
    assert_eq!(request.change(), Err(Invalid::Color));
}

/// #607 (codec case): a well-formed request that names no field, or a value
/// out of bounds, decodes, for the daemon to reject with `invalid_argument`
/// naming the first invalid field, in the order name, colour, note; its
/// message never carries the value.
#[test]
fn invalid_values_decode_and_name_their_field() {
    let long_name = "x".repeat(65);
    let long_note = "x".repeat(4_097);
    let cases = [
        (r#"{"request_id":"1"}"#.to_owned(), Invalid::NoField),
        (
            format!(r#"{{"request_id":"1","name":"{long_name}"}}"#),
            Invalid::Name,
        ),
        (
            r#"{"request_id":"1","name":"a\u0007"}"#.into(),
            Invalid::Name,
        ),
        (
            r#"{"request_id":"1","color":"Cyan"}"#.into(),
            Invalid::Color,
        ),
        (
            format!(r#"{{"request_id":"1","note":"{long_note}"}}"#),
            Invalid::Note,
        ),
        (
            r#"{"request_id":"1","note":"a\r\nb"}"#.into(),
            Invalid::Note,
        ),
        (
            r#"{"request_id":"1","name":"a\n","color":"nope","note":"\r"}"#.into(),
            Invalid::Name,
        ),
        (
            r#"{"request_id":"1","name":"ok","color":"nope","note":"\r"}"#.into(),
            Invalid::Color,
        ),
        (
            r#"{"request_id":"1","name":"ok","color":"red","note":"\r"}"#.into(),
            Invalid::Note,
        ),
    ];
    for (body, invalid) in cases {
        assert_eq!(set(&body).unwrap().change(), Err(invalid), "{body}");
    }
    assert_eq!(
        Invalid::Color.message(),
        "color is not a colour token",
        "the published rejection"
    );
    for invalid in [
        Invalid::NoField,
        Invalid::Name,
        Invalid::Color,
        Invalid::Note,
    ] {
        assert!(!invalid.message().contains('"'), "{invalid:?}");
    }
}

/// #607 (codec case): a member of the wrong JSON type, an unknown or
/// repeated member, or a body that is not an object is `invalid_record`.
#[test]
fn a_malformed_set_annotations_is_invalid_record() {
    for body in [
        r#"{"request_id":"1","name":5}"#,
        r#"{"request_id":"1","color":true}"#,
        r#"{"request_id":"1","note":["a"]}"#,
        r#"{"request_id":"1","note":{"a":null}}"#,
        r#"{"request_id":"1","title":"x"}"#,
        r#"{"request_id":"1","name":"a","name":"b"}"#,
        r#"["1"]"#,
    ] {
        assert_eq!(set(body), Err(FatalCode::InvalidRecord), "{body}");
    }
    assert_eq!(set(r#"{"name":"a"}"#), Err(FatalCode::InvalidRecord));
    assert_eq!(
        set(r#"{"request_id":"01","name":"a"}"#),
        Err(FatalCode::InvalidRequestId)
    );
}

/// #607 (DOC-01): the published Annotations changed carries the whole
/// value; all null is a session with no annotations.
#[test]
fn annotations_changed_carries_the_whole_value() {
    let body = r#"{"name":"api server","color":"cyan","note":"Deploys from main.\nAsk Sam before killing it."}"#;
    let expected = Annotations {
        name: Some(name("api server")),
        color: Some(Color::Cyan),
        note: Some(note("Deploys from main.\nAsk Sam before killing it.")),
    };
    assert_eq!(changed(body), Ok(expected.clone()));
    assert_eq!(
        AnnotationsChanged(expected).to_frame().body(),
        body.as_bytes()
    );
    let none = r#"{"name":null,"color":null,"note":null}"#;
    assert_eq!(changed(none), Ok(Annotations::default()));
    assert_eq!(
        AnnotationsChanged::default().to_frame().body(),
        none.as_bytes()
    );
}

/// #607 (codec case): an Annotations changed with an empty or out-of-bounds
/// value, an unknown colour, a missing, repeated or unknown member, or a
/// wrong type is `invalid_record`, never truncated.
#[test]
fn a_malformed_annotations_changed_is_invalid_record() {
    let long_name = "x".repeat(65);
    let long_note = "x".repeat(4_097);
    for body in [
        r#"{"name":"","color":null,"note":null}"#.to_owned(),
        r#"{"name":null,"color":null,"note":""}"#.into(),
        r#"{"name":null,"color":"","note":null}"#.into(),
        r#"{"name":null,"color":"grey","note":null}"#.into(),
        format!(r#"{{"name":"{long_name}","color":null,"note":null}}"#),
        format!(r#"{{"name":null,"color":null,"note":"{long_note}"}}"#),
        r#"{"name":"a\tb","color":null,"note":null}"#.into(),
        r#"{"name":null,"color":null,"note":"\r"}"#.into(),
        r#"{"name":null,"color":null}"#.into(),
        r#"{"name":null,"color":null,"note":null,"title":null}"#.into(),
        r#"{"name":null,"name":null,"color":null,"note":null}"#.into(),
        r#"{"name":1,"color":null,"note":null}"#.into(),
        r#"[null,null,null]"#.into(),
    ] {
        assert_eq!(changed(&body), Err(FatalCode::InvalidRecord), "{body}");
    }
}

/// #607 (operational limits): the largest Annotations changed body is 8,494
/// bytes: a full name of four-byte scalars, the longest colour token, and a
/// full note of quotes, each escaped to two bytes.
#[test]
fn the_largest_annotations_changed_body_is_8494_bytes() {
    let largest = Annotations {
        name: Some(name(&"😀".repeat(64))),
        color: Some(Color::BrightMagenta),
        note: Some(note(&"\"".repeat(4_096))),
    };
    assert_eq!(AnnotationsChanged(largest).to_frame().body().len(), 8_494);
}

/// #607 (codec case): a change replaces each field it names and leaves the
/// others; it reports a change only when a stored value differs, so
/// setting the stored value again changes nothing. The later of two
/// changes to one field wins.
#[test]
fn a_change_replaces_the_fields_it_names_by_value() {
    let mut annotations = Annotations::default();
    let named = Change::new(Some(Some(name("api"))), Some(Some(Color::Red)), None).unwrap();
    assert!(annotations.apply(&named));
    assert!(!annotations.apply(&named));
    let noted = Change::new(None, None, Some(Some(note("hi")))).unwrap();
    assert!(annotations.apply(&noted));
    let renamed = Change::new(Some(Some(name("web"))), None, None).unwrap();
    assert!(annotations.apply(&renamed));
    let uncoloured = Change::new(None, Some(None), None).unwrap();
    assert!(annotations.apply(&uncoloured));
    assert_eq!(
        annotations,
        Annotations {
            name: Some(name("web")),
            color: None,
            note: Some(note("hi")),
        }
    );
    let cleared = Change::new(Some(None), Some(None), Some(None)).unwrap();
    assert!(annotations.apply(&cleared));
    assert_eq!(annotations, Annotations::default());
    assert!(!annotations.apply(&cleared));
    assert_eq!(Change::new(None, None, None), None);
}

fn given(
    name: Option<&str>,
    color: Option<&str>,
    note: Option<&str>,
) -> Result<Annotations, Invalid> {
    let text = |value: Option<&str>| value.map(str::to_owned);
    Annotations::given(text(name), text(color), text(note))
}

/// #600: the annotations a session starts with are checked as Set
/// annotations checks them, at the same bounds and with the same refusals;
/// a value left out is unset, and so is an empty name or note.
#[test]
fn the_annotations_a_session_starts_with_are_checked_as_set_annotations_are() {
    assert_eq!(given(None, None, None), Ok(Annotations::default()));
    assert_eq!(
        given(Some("api server"), Some("cyan"), Some("a\nb\tc")),
        Ok(Annotations {
            name: Some(name("api server")),
            color: Some(Color::Cyan),
            note: Some(note("a\nb\tc")),
        })
    );
    let texts = [
        "".to_owned(),
        "x".repeat(64),
        "x".repeat(65),
        "x".repeat(4_096),
        "x".repeat(4_097),
        "a\nb".to_owned(),
        "a\r\nb".to_owned(),
        "\u{1b}[31m".to_owned(),
        "\u{9b}31m".to_owned(),
        "red".to_owned(),
        "Red".to_owned(),
    ];
    for text in &texts {
        let field = serde_json::to_string(text).unwrap();
        for (member, started) in [
            ("name", given(Some(text), None, None)),
            ("color", given(None, Some(text), None)),
            ("note", given(None, None, Some(text))),
        ] {
            let request = set(&format!(r#"{{"request_id":"1","{member}":{field}}}"#)).unwrap();
            let stored = request.change().map(|change| {
                let mut annotations = Annotations::default();
                annotations.apply(&change);
                annotations
            });
            assert_eq!(started, stored, "{member} {text:?}");
        }
    }
    assert_eq!(given(Some(""), None, Some("")), Ok(Annotations::default()));
    let long = "x".repeat(4_097);
    assert_eq!(given(Some("a\tb"), None, None), Err(Invalid::Name));
    assert_eq!(given(None, Some(""), None), Err(Invalid::Color));
    assert_eq!(given(None, None, Some(&long)), Err(Invalid::Note));
}

/// #600: `exec` hands a new daemon its annotations in one environment
/// variable, and nothing when there are none; the daemon reads back the same
/// values, and refuses anything that is not a whole valid set.
#[test]
fn a_new_daemon_reads_the_annotations_exec_hands_it() {
    let read = |value: &str| Annotations::started(Some(std::ffi::OsStr::new(value)));
    assert_eq!(Annotations::default().handed_over(), None);
    assert_eq!(Annotations::started(None), Some(Annotations::default()));
    for annotations in [
        given(Some("é \"api\" 😀"), None, None),
        given(None, Some("bright-black"), None),
        given(Some("api"), Some("cyan"), Some("a\nb\t\\")),
    ] {
        let annotations = annotations.unwrap();
        let (variable, value) = annotations.handed_over().unwrap();
        assert_eq!(variable, "CLIMON2_SESSION_ANNOTATIONS");
        assert_eq!(read(&value), Some(annotations));
    }
    for value in [
        "",
        "api",
        "[]",
        r#"{"name":"api"}"#,
        r#"{"name":"a\tb","color":null,"note":null}"#,
        r#"{"name":null,"color":"grey","note":null}"#,
    ] {
        assert_eq!(read(value), None, "{value}");
    }
}
