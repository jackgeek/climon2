//! `annotations_set` (web view protocol): one field of a session's
//! annotations, its name, its colour or its note, as a web view asks to
//! save it.
//!
//! What a browser sends is held to the limits of a session daemon here,
//! before the monitor library or any daemon sees it (resolution #1138,
//! items 18 and 42). The check is the session daemon's own
//! ([`SetAnnotations::change`]), so the two cannot differ, and what passes
//! it is a [`Change`]: a value outside a limit cannot be written as one. A
//! value that is refused is named by its field and never repeated, and
//! nothing of a value is written to a log here or anywhere on its way.
use crate::asked::{Code, Refusal};
use climon2_core::wire::{Change, Counter, SetAnnotations};
use serde::Deserialize;
use std::num::NonZeroU64;

/// A request to save one field of the annotations of the session with the
/// session reference `session`. Like every request it has `id`, its number,
/// which [`crate::asked::Requests`] holds to the rule of all requests.
#[derive(Debug, Deserialize, Eq, PartialEq)]
#[serde(try_from = "Said")]
pub(crate) struct AnnotationsSet {
    pub(crate) id: u64,
    pub(crate) session: String,
    field: Field,
}

/// The one field a request names, with the text to save or nothing to
/// unset it.
#[derive(Debug, Eq, PartialEq)]
enum Field {
    Name(Option<String>),
    Colour(Option<String>),
    Note(Option<String>),
}

/// The request as a web view writes it: each of the three fields left out,
/// null, or text.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Said {
    id: u64,
    session: String,
    #[serde(default, deserialize_with = "present")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    colour: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    note: Option<Option<String>>,
}

/// A field that is there, as text or null. One that is left out is none.
fn present<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

impl TryFrom<Said> for AnnotationsSet {
    type Error = &'static str;

    /// A request names exactly one of the three fields.
    fn try_from(said: Said) -> Result<Self, Self::Error> {
        let field = match (said.name, said.colour, said.note) {
            (Some(name), None, None) => Field::Name(name),
            (None, Some(colour), None) => Field::Colour(colour),
            (None, None, Some(note)) => Field::Note(note),
            _ => return Err("a request saves exactly one of name, colour and note"),
        };
        Ok(Self {
            id: said.id,
            session: said.session,
            field,
        })
    }
}

/// A save that passed the check, for the library's thread: the session
/// reference of its session, and the change of its one field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Save {
    pub(crate) session: String,
    pub(crate) change: Change,
}

impl AnnotationsSet {
    /// The save it asks for, when a session daemon would take its value:
    /// a name of 1 to 64 characters without control characters, a note of
    /// 1 to 4,096 bytes whose only control characters are line feed and
    /// tab, or one of the sixteen colour names. Empty text unsets a name or
    /// a note, as null does. Otherwise the value is refused as `invalid`,
    /// in the session daemon's words, which name the field and never the
    /// value.
    pub(crate) fn save(self) -> Result<(u64, Save), (u64, Refusal)> {
        let Self { id, session, field } = self;
        match field.asked().change() {
            Ok(change) => Ok((id, Save { session, change })),
            Err(invalid) => Err((
                id,
                Refusal {
                    code: Code::Invalid,
                    text: Some(invalid.message().to_owned()),
                },
            )),
        }
    }
}

impl Field {
    /// The field as a session daemon is asked to set it, alone.
    fn asked(self) -> SetAnnotations {
        let (name, color, note) = match self {
            Self::Name(name) => (Some(name), None, None),
            Self::Colour(colour) => (None, Some(colour), None),
            Self::Note(note) => (None, None, Some(note)),
        };
        // The number is a session daemon's own to count requests by: it
        // takes no part in the check.
        SetAnnotations {
            request_id: Counter::from(NonZeroU64::MIN),
            name,
            color,
            note,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // WANN-06 of the web monitor acceptance documents, in the crate: what
    // a browser sends is held to a session daemon's limits. Each
    // expectation is written from resolution #1138 (items 18 and 42), the
    // web view protocol's page for `annotations_set` and the session
    // daemon's Set annotations page, never taken from the code under test.
    use super::*;
    use crate::hello::{Message, read};
    use climon2_core::wire::{Color, Name, Note};
    use serde_json::{Value, json};

    const SESSION: &str = "0b7c0000-0000-4000-8000-000000000001";

    /// The sixteen colour names of the protocol.
    pub(crate) const COLOURS: [&str; 16] = [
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

    /// The request `id` that saves `value` as `field`.
    fn request(id: u64, field: &str, value: &Value) -> Value {
        let mut request = json!({ "type": "annotations_set", "id": id, "session": SESSION });
        request[field] = value.clone();
        request
    }

    /// The `annotations_set` that `message` is read as, if it is one.
    fn set(message: &Value) -> Option<AnnotationsSet> {
        match read(&message.to_string())? {
            Message::AnnotationsSet(set) => Some(set),
            other => panic!("{other:?}"),
        }
    }

    /// What saving `value` as `field` comes to.
    fn saved(field: &str, value: Value) -> Result<(u64, Save), (u64, Refusal)> {
        set(&request(4, field, &value)).expect("a request").save()
    }

    /// The change that saving `value` as `field` asks for.
    fn change(field: &str, value: Value) -> Change {
        let (id, save) = saved(field, value).expect("a value within the limits");
        assert_eq!(id, 4);
        assert_eq!(save.session, SESSION);
        save.change
    }

    /// The refusal of saving `value` as `field`: `invalid`, in words.
    fn refused(field: &str, value: Value) -> String {
        let (id, refusal) = saved(field, value).expect_err("a value outside the limits");
        assert_eq!(id, 4);
        assert_eq!(refusal.code, Code::Invalid);
        refusal.text.expect("the reason in words")
    }

    const NAME_REFUSED: &str = "name is not 1 to 64 characters without control characters";
    const NOTE_REFUSED: &str =
        "note is not 1 to 4,096 bytes without control characters but line feed and tab";
    const COLOUR_REFUSED: &str = "color is not a colour token";

    /// WANN-06 (AN18, AN42): a name of 64 characters is saved as it was
    /// sent, whatever bytes its characters take, and one of 65 is refused.
    #[test]
    fn wann_06_a_name_has_64_characters_at_most() {
        for character in ["a", "é", "語", "🙂"] {
            let most = character.repeat(64);
            let name = Name::new(most.clone());
            let expected = Change::new(Some(name), None, None).unwrap();
            assert_eq!(change("name", json!(most)), expected, "{character}");
            let over = character.repeat(65);
            assert_eq!(refused("name", json!(over)), NAME_REFUSED, "{character}");
        }
        let one = change("name", json!("a"));
        assert_eq!(one.name().flatten().map(Name::as_str), Some("a"));
    }

    /// WANN-06 (AN18, AN42): a note of 4,096 bytes is saved as it was
    /// sent, and one of 4,097 bytes is refused, also when the byte over is
    /// the last of a character.
    #[test]
    fn wann_06_a_note_has_4096_bytes_at_most() {
        let most = "n".repeat(4096);
        let note = Note::new(most.clone());
        let expected = Change::new(None, None, Some(note)).unwrap();
        assert_eq!(change("note", json!(most)), expected);
        assert_eq!(refused("note", json!("n".repeat(4097))), NOTE_REFUSED);
        let wide = "é".repeat(2048);
        let saved = change("note", json!(wide));
        assert_eq!(saved.note().flatten().map(Note::as_str), Some(&*wide));
        let over = format!("{}é", "n".repeat(4095));
        assert_eq!(over.len(), 4097);
        assert_eq!(refused("note", json!(over)), NOTE_REFUSED);
        let lines = "one\n\ttwo";
        let saved = change("note", json!(lines));
        assert_eq!(saved.note().flatten().map(Note::as_str), Some(lines));
    }

    /// WANN-06 (AN18): a control character is refused in a name, and in a
    /// note but for line feed and tab. The refusal names the field and
    /// holds nothing of the value.
    #[test]
    fn wann_06_control_characters_are_refused_and_the_value_is_never_repeated() {
        for control in [
            "\n", "\t", "\r", "\u{0}", "\u{1b}", "\u{7f}", "\u{85}", "\u{9b}",
        ] {
            let value = format!("secret{control}value");
            let said = refused("name", json!(value));
            assert_eq!(said, NAME_REFUSED, "{control:?}");
        }
        for control in ["\r", "\u{0}", "\u{1b}", "\u{7f}", "\u{85}", "\u{9b}"] {
            let value = format!("secret{control}value");
            let said = refused("note", json!(value));
            assert_eq!(said, NOTE_REFUSED, "{control:?}");
        }
        for said in [NAME_REFUSED, NOTE_REFUSED, COLOUR_REFUSED] {
            assert!(!said.contains("secret"), "{said}");
        }
    }

    /// WANN-11 (AN41, LK36), on the way in: a colour is one of the sixteen
    /// known names, exactly as written, and nothing else is one.
    #[test]
    fn a_colour_is_one_of_the_sixteen_known_names() {
        for (number, name) in (1..).zip(COLOURS) {
            let saved = change("colour", json!(name));
            let colour = saved.color().flatten().expect("a colour");
            assert_eq!(colour.token(), name);
            assert_eq!(Color::from_number(number), Some(colour), "{name}");
        }
        for other in ["", "Red", "red ", "orange", "#ff0000", "bright_red", "17"] {
            assert_eq!(refused("colour", json!(other)), COLOUR_REFUSED, "{other:?}");
        }
    }

    /// Null unsets a field, and so does empty text for a name and a note,
    /// as a session daemon has it.
    #[test]
    fn null_unsets_a_field() {
        let unset = [
            ("name", Change::new(Some(None), None, None)),
            ("colour", Change::new(None, Some(None), None)),
            ("note", Change::new(None, None, Some(None))),
        ];
        for (field, expected) in unset {
            assert_eq!(Some(change(field, Value::Null)), expected, "{field}");
        }
        assert_eq!(change("name", json!("")), change("name", Value::Null));
        assert_eq!(change("note", json!("")), change("note", Value::Null));
    }

    /// A request names its session and exactly one field, whose value is
    /// text or null. Anything else is a protocol violation.
    #[test]
    fn an_annotations_set_is_read_as_the_protocol_says() {
        for field in ["name", "colour", "note"] {
            let read = set(&request(9, field, &json!("red"))).expect(field);
            assert_eq!((read.id, read.session.as_str()), (9, SESSION));
            assert!(set(&request(9, field, &Value::Null)).is_some(), "{field}");
            for other in [json!(7), json!(true), json!(["red"]), json!({})] {
                assert!(set(&request(9, field, &other)).is_none(), "{field} {other}");
            }
        }
        let none = json!({ "type": "annotations_set", "id": 9, "session": SESSION });
        assert!(set(&none).is_none(), "no field");
        for (first, second) in [("name", "colour"), ("name", "note"), ("colour", "note")] {
            let mut two = request(9, first, &json!("red"));
            two[second] = Value::Null;
            assert!(set(&two).is_none(), "{first} and {second}");
        }
        let mut all = request(9, "name", &json!("a"));
        all["colour"] = json!("red");
        all["note"] = json!("n");
        assert!(set(&all).is_none(), "all three");
        let mut unknown = request(9, "name", &json!("a"));
        unknown["color"] = json!("red");
        assert!(set(&unknown).is_none(), "an unknown field");
        for missing in ["id", "session"] {
            let mut request = request(9, "name", &json!("a"));
            request.as_object_mut().unwrap().remove(missing);
            assert!(set(&request).is_none(), "{missing}");
        }
        let twice = format!(
            r#"{{"type":"annotations_set","id":9,"session":"{SESSION}","name":"a","name":"b"}}"#
        );
        assert!(read(&twice).is_none(), "a field given twice");
        let mut wrong = request(9, "name", &json!("a"));
        wrong["session"] = json!(7);
        assert!(set(&wrong).is_none(), "a session that is no text");
        wrong = request(9, "name", &json!("a"));
        wrong["id"] = json!(-1);
        assert!(set(&wrong).is_none(), "a number below 0");
    }
}
