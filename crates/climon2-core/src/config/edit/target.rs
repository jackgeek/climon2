//! What a path given to `c2 config set` or `unset` names, and how the
//! value on the command line is read for it. The registry's type decides:
//! a text setting takes the argument as typed, and a number, a true-or-false
//! setting, a style and a list take a TOML literal: a list is one inline
//! array, as `[{ item = "status" }]`.
use crate::config::{
    registry::{self, Kind, Retired, Setting, SettingDefault},
    view,
};
use toml::{Table, Value};

/// One line of `config.toml` that `set` and `unset` may change.
#[derive(Debug)]
pub(super) struct Target {
    /// Its keys from the top of the file.
    pub(super) keys: Vec<String>,
    /// How a sentence saying the file leaves it unset ends.
    pub(super) tail: String,
    /// What applies while the file leaves it unset, for `(was …)`.
    pub(super) unset: String,
    /// How its value is read, or why it cannot be set.
    reading: Result<Reading, String>,
}

/// How a setting's value is read from the command line.
#[derive(Clone, Copy, Debug)]
enum Reading {
    /// As typed, with no quotes.
    Text,
    /// A TOML literal.
    Literal,
    /// A TOML literal when it is one of this kind, else as typed.
    Either(fn(&Value) -> bool),
}

/// What `path` names, or why neither verb takes it.
pub(super) fn of(path: &str) -> Result<Target, String> {
    if let Some(setting) = registry::find(path) {
        return Ok(live(setting));
    }
    let retired = registry::retired().iter().find(|r| r.path == path);
    retired.map(gone).ok_or_else(|| view::not_a_setting(path))
}

fn keys(path: &str) -> Vec<String> {
    path.split('.').map(str::to_owned).collect()
}

/// A setting the registry has. One with no single default, as the item
/// lists, says what leaving it unset does.
fn live(setting: &Setting) -> Target {
    let (tail, unset) = match (setting.default, setting.kind) {
        (SettingDefault::Value(default), _) => {
            let default = view::default_text(default);
            (
                format!("; the default, {default}, applies."),
                format!("the default, {default}"),
            )
        }
        (_, Kind::Directory) => (
            "; climon2 makes a folder for this climon2 home.".to_owned(),
            "a folder climon2 makes for this climon2 home".to_owned(),
        ),
        (SettingDefault::Unset { meaning, .. }, _) => (format!(". {meaning}"), "unset".to_owned()),
    };
    Target {
        keys: keys(setting.path),
        tail,
        unset,
        reading: Ok(reading(setting.kind)),
    }
}

/// A retired setting: `unset` removes it, and `set` refuses it.
fn gone(retired: &Retired) -> Target {
    let path = retired.path;
    Target {
        keys: keys(path),
        tail: "; climon2 no longer uses it.".to_owned(),
        unset: "not used".to_owned(),
        reading: Err(format!(
            "{path} is no longer used ({}), so it cannot be set.",
            view::since(retired)
        )),
    }
}

fn reading(kind: Kind) -> Reading {
    match kind {
        Kind::Integer { .. }
        | Kind::Boolean
        | Kind::Style
        | Kind::Border
        | Kind::StatusItems
        | Kind::Origins { .. }
        | Kind::Hosts
        | Kind::WebItems => Reading::Literal,
        Kind::Width { .. } => Reading::Either(Value::is_integer),
        Kind::Choice(_)
        | Kind::ControlKey
        | Kind::TakeControlKey
        | Kind::Directory
        | Kind::Color
        | Kind::Background
        | Kind::Plugin => Reading::Text,
    }
}

impl Target {
    /// The value `argument` gives the setting at `path`, or why it gives
    /// none. Whether the setting may hold it is the loader's to say.
    pub(super) fn value(&self, path: &str, argument: &str) -> Result<Value, String> {
        let typed = || Value::String(argument.to_owned());
        match self.reading.clone()? {
            Reading::Text => Ok(typed()),
            Reading::Literal => literal(argument)
                .ok_or_else(|| format!("{path} takes a TOML value, and `{argument}` is not one.")),
            Reading::Either(is) => Ok(literal(argument).filter(is).unwrap_or_else(typed)),
        }
    }
}

/// `argument` as one TOML value, when it is one and nothing more.
pub(super) fn literal(argument: &str) -> Option<Value> {
    let mut table: Table = format!("value = {argument}").parse().ok()?;
    let value = table.remove("value")?;
    table.is_empty().then_some(value)
}
