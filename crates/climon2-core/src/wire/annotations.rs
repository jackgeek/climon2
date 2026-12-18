//! A session's annotations (`annotations-v1`, #607, ADR 0015): its name,
//! colour and note, which the session daemon holds for the session's life.
//! Set annotations `0x3b` changes them; Annotations changed `0x4f` reports
//! the whole current value. Values are checked against fixed bounds and
//! never clamped, truncated or rewritten.
use super::{Counter, record::ControlRecord};
use crate::{
    ContractError,
    json::Object,
    names::{name, named},
};
use serde::{Deserialize, Deserializer, Serialize};
use std::ffi::OsStr;

/// The most Unicode scalar values a name holds.
pub const NAME_SCALARS: usize = 64;
/// The most UTF-8 bytes a note holds.
pub const NOTE_BYTES: usize = 4_096;

/// A session name: 1 to 64 Unicode scalar values, none of them a control
/// character (C0, DEL or C1), so one line of at most 256 UTF-8 bytes.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Name(String);

impl Name {
    pub fn new(text: String) -> Option<Self> {
        let scalars = text.chars().count();
        let valid = (1..=NAME_SCALARS).contains(&scalars) && !text.chars().any(char::is_control);
        valid.then_some(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A session note: 1 to 4,096 UTF-8 bytes whose only control characters
/// are line feed and tab.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Note(String);

impl Note {
    pub fn new(text: String) -> Option<Self> {
        let allowed = |character: char| !character.is_control() || matches!(character, '\n' | '\t');
        let valid = (1..=NOTE_BYTES).contains(&text.len()) && text.chars().all(allowed);
        valid.then_some(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

macro_rules! text_conversions {
    ($text:ident, $what:literal) => {
        impl TryFrom<String> for $text {
            type Error = ContractError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                Self::new(text).ok_or_else(|| ContractError(concat!("invalid ", $what).into()))
            }
        }

        impl From<$text> for String {
            fn from(text: $text) -> Self {
                text.0
            }
        }
    };
}

text_conversions!(Name, "name");
text_conversions!(Note, "note");

/// A session colour, one of sixteen tokens, in the order of the native
/// interface's `CM1_COLOR_*` values: the eight ANSI colours, then the bright
/// form of each.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum Color {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    BrightBlack,
    BrightRed,
    BrightGreen,
    BrightYellow,
    BrightBlue,
    BrightMagenta,
    BrightCyan,
    BrightWhite,
}

/// Every colour with its token, in native order.
const COLORS: [(Color, &str); 16] = [
    (Color::Black, "black"),
    (Color::Red, "red"),
    (Color::Green, "green"),
    (Color::Yellow, "yellow"),
    (Color::Blue, "blue"),
    (Color::Magenta, "magenta"),
    (Color::Cyan, "cyan"),
    (Color::White, "white"),
    (Color::BrightBlack, "bright-black"),
    (Color::BrightRed, "bright-red"),
    (Color::BrightGreen, "bright-green"),
    (Color::BrightYellow, "bright-yellow"),
    (Color::BrightBlue, "bright-blue"),
    (Color::BrightMagenta, "bright-magenta"),
    (Color::BrightCyan, "bright-cyan"),
    (Color::BrightWhite, "bright-white"),
];

impl Color {
    pub fn token(self) -> &'static str {
        name(&COLORS, self)
    }

    /// The colour a token names; tokens are case-sensitive.
    pub fn from_token(token: &str) -> Option<Self> {
        named(&COLORS, token)
    }

    /// Its native number, 1 to 16 (`CM1_COLOR_BLACK` to
    /// `CM1_COLOR_BRIGHT_WHITE`).
    pub fn number(self) -> u32 {
        self as u32 + 1
    }

    /// The colour native number `number` names; 0 is no colour, not one.
    pub fn from_number(number: u32) -> Option<Self> {
        let index = usize::try_from(number.checked_sub(1)?).ok()?;
        COLORS.get(index).map(|(color, _)| *color)
    }
}

impl TryFrom<String> for Color {
    type Error = ContractError;

    fn try_from(token: String) -> Result<Self, Self::Error> {
        Self::from_token(&token).ok_or_else(|| ContractError("invalid colour".into()))
    }
}

impl From<Color> for String {
    fn from(color: Color) -> Self {
        color.token().to_owned()
    }
}

/// The whole current annotations: each value, or `None` when unset. The
/// wire never carries an empty string; null is the only unset form.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(from = "Object<AnnotationsFields>")]
pub struct Annotations {
    pub name: Option<Name>,
    pub color: Option<Color>,
    pub note: Option<Note>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnnotationsFields {
    #[serde(deserialize_with = "super::record::nullable")]
    name: Option<Name>,
    #[serde(deserialize_with = "super::record::nullable")]
    color: Option<Color>,
    #[serde(deserialize_with = "super::record::nullable")]
    note: Option<Note>,
}

impl From<Object<AnnotationsFields>> for Annotations {
    fn from(Object(fields): Object<AnnotationsFields>) -> Self {
        Self {
            name: fields.name,
            color: fields.color,
            note: fields.note,
        }
    }
}

/// The environment variable in which `exec` hands a new session's daemon
/// the annotations it starts with (#600): not an argument, which other users
/// of the machine can read. It never reaches the session's command.
pub const STARTUP_VARIABLE: &str = "CLIMON2_SESSION_ANNOTATIONS";

impl Annotations {
    /// The annotations a session starts with, each text checked as the
    /// daemon checks that field of a Set annotations: the first invalid one
    /// is refused, and an empty name or note is unset.
    pub fn given(
        name: Option<String>,
        color: Option<String>,
        note: Option<String>,
    ) -> Result<Self, Invalid> {
        Ok(Self {
            name: edit(&name.map(Some), Name::new, Invalid::Name)?.flatten(),
            color: colour(&color.map(Some))?.flatten(),
            note: edit(&note.map(Some), Note::new, Invalid::Note)?.flatten(),
        })
    }

    /// [`STARTUP_VARIABLE`] with these annotations, when any is set.
    pub fn handed_over(&self) -> Option<(&'static str, String)> {
        let set = *self != Self::default();
        set.then(|| serde_json::to_string(self).expect("annotations always serialize"))
            .map(|value| (STARTUP_VARIABLE, value))
    }

    /// What [`STARTUP_VARIABLE`]'s value hands over, none when it is not
    /// set. `None` when it is not a whole valid set of annotations.
    pub fn started(value: Option<&OsStr>) -> Option<Self> {
        value.map_or_else(
            || Some(Self::default()),
            |value| serde_json::from_str(value.to_str()?).ok(),
        )
    }

    /// Applies `change`: each field it names is replaced, and the others
    /// stay. Whether a stored value changed, by value.
    pub fn apply(&mut self, change: &Change) -> bool {
        let before = self.clone();
        set(&mut self.name, &change.name);
        set(&mut self.color, &change.color);
        set(&mut self.note, &change.note);
        *self != before
    }
}

fn set<T: Clone>(field: &mut Option<T>, edit: &Option<Option<T>>) {
    if let Some(value) = edit {
        field.clone_from(value);
    }
}

/// Annotations changed `0x4f`: the whole current annotations, right after
/// Initial metadata and after each change.
#[derive(Clone, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AnnotationsChanged(pub Annotations);

impl ControlRecord for AnnotationsChanged {
    const CODE: u8 = 0x4f;
}

/// A valid change of annotations: for each field, `None` to keep it,
/// `Some(None)` to clear it, or `Some(Some(value))` to set it. It names at
/// least one field.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Change {
    name: Option<Option<Name>>,
    color: Option<Option<Color>>,
    note: Option<Option<Note>>,
}

impl Change {
    pub fn new(
        name: Option<Option<Name>>,
        color: Option<Option<Color>>,
        note: Option<Option<Note>>,
    ) -> Option<Self> {
        let names = name.is_some() || color.is_some() || note.is_some();
        names.then_some(Self { name, color, note })
    }

    pub fn name(&self) -> Option<Option<&Name>> {
        self.name.as_ref().map(Option::as_ref)
    }

    pub fn color(&self) -> Option<Option<Color>> {
        self.color
    }

    pub fn note(&self) -> Option<Option<&Note>> {
        self.note.as_ref().map(Option::as_ref)
    }
}

/// Why the daemon refuses a well-formed Set annotations: its
/// `invalid_argument` message, which names the field and never its value.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Invalid {
    NoField,
    Name,
    Color,
    Note,
}

impl Invalid {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoField => "the request names no annotation",
            Self::Name => "name is not 1 to 64 characters without control characters",
            Self::Color => "color is not a colour token",
            Self::Note => {
                "note is not 1 to 4,096 bytes without control characters but line feed and tab"
            }
        }
    }
}

/// Set annotations `0x3b`, as written: each field left out, null, or a
/// string the daemon still checks. A member of the wrong JSON type is
/// connection-fatal; a string out of bounds is the daemon's
/// `invalid_argument` to answer ([`SetAnnotations::change`]).
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(from = "Object<SetAnnotationsFields>")]
pub struct SetAnnotations {
    pub request_id: Counter,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<Option<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetAnnotationsFields {
    request_id: Counter,
    #[serde(default, deserialize_with = "present")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    color: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    note: Option<Option<String>>,
}

/// A member that is present, as a string or null; a missing one defaults
/// to `None`.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

impl From<Object<SetAnnotationsFields>> for SetAnnotations {
    fn from(Object(fields): Object<SetAnnotationsFields>) -> Self {
        Self {
            request_id: fields.request_id,
            name: fields.name,
            color: fields.color,
            note: fields.note,
        }
    }
}

impl ControlRecord for SetAnnotations {
    const CODE: u8 = 0x3b;
}

impl SetAnnotations {
    /// The request that makes `change`, as `request_id`: a cleared field
    /// is null.
    pub fn new(request_id: Counter, change: &Change) -> Self {
        let text = |value: Option<&str>| value.map(str::to_owned);
        Self {
            request_id,
            name: change.name().map(|name| text(name.map(Name::as_str))),
            color: change
                .color()
                .map(|color| color.map(|color| color.token().to_owned())),
            note: change.note().map(|note| text(note.map(Note::as_str))),
        }
    }

    /// The change it asks for, or the first invalid field: it names at
    /// least one field, and each is valid. An empty name or note clears
    /// it; an empty colour is no token.
    pub fn change(&self) -> Result<Change, Invalid> {
        let name = edit(&self.name, Name::new, Invalid::Name)?;
        let color = colour(&self.color)?;
        let note = edit(&self.note, Note::new, Invalid::Note)?;
        Change::new(name, color, note).ok_or(Invalid::NoField)
    }
}

/// A text field's edit: kept, cleared by null or an empty string, or set
/// to a valid value.
fn edit<T>(
    field: &Option<Option<String>>,
    valid: fn(String) -> Option<T>,
    invalid: Invalid,
) -> Result<Option<Option<T>>, Invalid> {
    match field {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(text)) if text.is_empty() => Ok(Some(None)),
        Some(Some(text)) => valid(text.clone())
            .map(|value| Some(Some(value)))
            .ok_or(invalid),
    }
}

fn colour(field: &Option<Option<String>>) -> Result<Option<Option<Color>>, Invalid> {
    match field {
        None => Ok(None),
        Some(None) => Ok(Some(None)),
        Some(Some(token)) => Color::from_token(token)
            .map(|color| Some(Some(color)))
            .ok_or(Invalid::Color),
    }
}
