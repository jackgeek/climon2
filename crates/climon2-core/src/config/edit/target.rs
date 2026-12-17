//! What a path given to `c2 config set` or `unset` names, and how the
//! value on the command line is read for it. The registry's type decides:
//! a text setting takes the argument as typed, a number, a true-or-false
//! setting and a style take a TOML literal, and `tui.keys.bindings.<command
//! ID>` takes a key or a TOML list of keys.
use crate::{
    commands,
    config::{
        registry::{self, Kind, Setting, SettingDefault},
        view,
    },
};
use toml::{Table, Value};

/// The table of one line per command ID.
const BINDINGS: &str = "tui.keys.bindings";

/// One line of `config.toml` that `set` and `unset` may change.
#[derive(Debug)]
pub(super) struct Target {
    /// Its keys from the top of the file. A command ID is one key, dots
    /// and all.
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

/// What `path` names, or why neither verb takes it. `file` is where
/// `config.toml` is.
pub(super) fn of(path: &str, file: &str) -> Result<Target, String> {
    if let Some(setting) = registry::find(path) {
        return live(setting, file);
    }
    let retired = registry::retired().iter().find(|r| r.path == path);
    retired
        .map(|retired| gone(path, keys(path), &view::since(retired)))
        .or_else(|| binding(path, commands::retired()))
        .ok_or_else(|| view::not_a_setting(path))
}

fn keys(path: &str) -> Vec<String> {
    path.split('.').map(str::to_owned).collect()
}

/// A setting that is one line of the file: every one but the status bar
/// items and the key bindings.
fn live(setting: &Setting, file: &str) -> Result<Target, String> {
    let path = setting.path;
    match (setting.default, setting.kind) {
        (SettingDefault::Value(default), kind) => Ok(Target {
            keys: keys(path),
            tail: format!("; the default, {}, applies.", view::default_text(default)),
            unset: format!("the default, {}", view::default_text(default)),
            reading: Ok(reading(kind)),
        }),
        (_, Kind::Directory) => Ok(Target {
            keys: keys(path),
            tail: "; climon2 makes a folder for this climon2 home.".to_owned(),
            unset: "a folder climon2 makes for this climon2 home".to_owned(),
            reading: Ok(Reading::Text),
        }),
        (_, Kind::KeyBindings) => Err(format!(
            "{path} holds a line for each command. Name one command: {path}.<command ID>."
        )),
        _ => Err(format!(
            "{path} is more than one line, so `c2 config` cannot change it. Edit {file} by hand."
        )),
    }
}

/// What climon2 no longer uses, `since` as [`view::since`] says it:
/// `unset` removes it, and `set` refuses it.
fn gone(path: &str, keys: Vec<String>, since: &str) -> Target {
    Target {
        keys,
        tail: "; climon2 no longer uses it.".to_owned(),
        unset: "not used".to_owned(),
        reading: Err(format!(
            "{path} is no longer used ({since}), so it cannot be set."
        )),
    }
}

/// One command's keys, when `path` names a live command or one of the
/// `retired`.
fn binding(path: &str, retired: &[commands::Retired]) -> Option<Target> {
    let id = path.strip_prefix(BINDINGS)?.strip_prefix('.')?;
    let keys = keys(BINDINGS).into_iter().chain([id.to_owned()]).collect();
    if let Some(retired) = retired.iter().find(|retired| retired.id == id) {
        let since = view::since_release(retired.retired_in, retired.replaced_by);
        return Some(gone(path, keys, &since));
    }
    commands::ids().contains(&id).then(|| Target {
        keys,
        tail: "; the command's default keys apply.".to_owned(),
        unset: "the command's default keys".to_owned(),
        reading: Ok(Reading::Either(Value::is_array)),
    })
}

fn reading(kind: Kind) -> Reading {
    match kind {
        Kind::Integer { .. }
        | Kind::Boolean
        | Kind::Style
        | Kind::Border
        | Kind::StatusItems
        | Kind::KeyBindings => Reading::Literal,
        Kind::Width { .. } => Reading::Either(Value::is_integer),
        Kind::Choice(_)
        | Kind::ControlKey
        | Kind::TakeControlKey
        | Kind::Directory
        | Kind::Color
        | Kind::Background => Reading::Text,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// #975: a retired command's keys are treated as a retired setting is:
    /// `unset` removes them, and `set` refuses them. No command has been
    /// retired yet, so the one here is made up.
    #[test]
    fn a_retired_commands_keys_can_only_be_removed() {
        let retired = [commands::Retired {
            id: "session.kill",
            retired_in: "0.1.0",
            replaced_by: Some("session.delete"),
        }];
        let path = "tui.keys.bindings.session.kill";
        assert!(binding(path, &[]).is_none());
        let target = binding(path, &retired).unwrap();
        assert_eq!(target.keys, ["tui", "keys", "bindings", "session.kill"]);
        assert_eq!(
            target.value(path, "Q"),
            Err(format!(
                "{path} is no longer used (since climon2 0.1.0; session.delete replaced it), \
                 so it cannot be set."
            ))
        );
    }
}
