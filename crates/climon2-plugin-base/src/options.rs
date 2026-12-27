//! A plugin's options: the one list in its source, and the judging of what
//! the user wrote against it. A key the list lacks is refused, never
//! ignored, because an option can widen who reaches the transport.
use serde_json::{Map, Value};

/// One option of a plugin. Its key, its kind and its meaning never change
/// and it is never removed: one no longer used is `retired`.
pub struct Opt {
    pub key: &'static str,
    pub kind: Kind,
    /// What it does, in one line for the user.
    pub description: &'static str,
    pub shown: Shown,
    /// Still accepted, and ignored. Never set on an option that narrows who
    /// reaches the transport: that one goes on working, or the plugin
    /// refuses to start while it is set.
    pub retired: bool,
}

/// What an option holds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// `true` or `false`.
    Flag,
    /// Text of any length but none.
    Text,
    /// A list of one text or more, each of any length but none.
    Texts,
    /// A port, from 1 to 65535.
    Port,
}

/// The value the metadata file shows for an option.
pub enum Shown {
    /// The value in force when the option is absent.
    Default(Fixed),
    /// An example, where the default is not a fixed value. The description
    /// says what happens when the option is absent.
    Example(Fixed),
}

/// A value written in a plugin's source.
pub enum Fixed {
    Flag(bool),
    Text(&'static str),
    Texts(&'static [&'static str]),
    Port(u16),
}

impl Kind {
    /// Whether an option of this kind may hold `value`.
    fn holds(self, value: &Value) -> bool {
        match self {
            Self::Flag => value.is_boolean(),
            Self::Text => is_text(value),
            Self::Texts => value.as_array().is_some_and(|list| is_texts(list)),
            Self::Port => value.as_u64().is_some_and(|port| is_port(port).is_some()),
        }
    }

    /// The end of the sentence `<key> must be`.
    fn rule(self) -> &'static str {
        match self {
            Self::Flag => "true or false",
            Self::Text => "text that is not empty",
            Self::Texts => "a list of one text or more, none empty",
            Self::Port => "a port number from 1 to 65535",
        }
    }
}

fn is_text(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty())
}

/// An empty list is refused: one that names who may pass would be read as
/// nobody by some and as anybody by others.
fn is_texts(list: &[Value]) -> bool {
    !list.is_empty() && list.iter().all(is_text)
}

/// `number` as a port, if it is one.
pub(crate) fn is_port(number: u64) -> Option<u16> {
    u16::try_from(number).ok().filter(|port| *port != 0)
}

impl Fixed {
    /// The value as JSON writes it, which for these is TOML too.
    pub(crate) fn json(&self) -> Value {
        match self {
            Self::Flag(flag) => (*flag).into(),
            Self::Text(text) => (*text).into(),
            Self::Texts(texts) => (*texts).into(),
            Self::Port(port) => (*port).into(),
        }
    }
}

/// The options the user wrote, each a key of the plugin's list with a value
/// of its kind.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options(Map<String, Value>);

impl Options {
    /// `written` judged against `list`, or what is wrong with it, as text
    /// for the user that names the key.
    pub(crate) fn judge(list: &[Opt], written: Map<String, Value>) -> Result<Self, String> {
        for (key, value) in &written {
            let option = list.iter().find(|option| option.key == key);
            let option = option.ok_or_else(|| format!("unknown option {key}"))?;
            if !option.kind.holds(value) {
                return Err(format!("{key} must be {}", option.kind.rule()));
            }
        }
        Ok(Self(written))
    }

    /// What the user wrote for `key`, if anything.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }
}
