//! `tui.keys`: the starting key mode and the keys the settings give
//! commands (docs/tui/keyboard.md). Only the checks the settings alone can
//! make are here: which key a default gives up to a setting, and what the
//! saved key bindings file changes, belong to the command registry.
use super::Section;
use crate::keys::{ControlKey, Key, KeyError};
use std::collections::BTreeMap;
use toml::Value;

/// Every command ID (docs/tui/keyboard.md, "Commands"). A binding for any
/// other name is ignored.
pub const COMMAND_IDS: [&str; 29] = [
    "palette",
    "mode.direct",
    "mode.prefixed",
    "sessions.focus",
    "sessions.large",
    "sessions.next",
    "sessions.previous",
    "attention.jump",
    "clipboard.copy",
    "session.take_control",
    "session.delete",
    "session.annotations",
    "session.rename",
    "session.colour",
    "session.note",
    "session.revert_field",
    "session.send_prefix",
    "session.send_key",
    "drawers.toggle",
    "chrome.toggle",
    "bell.toggle",
    "keys.list",
    "links.open",
    "links.pair",
    "links.edit",
    "links.disconnect",
    "links.reconnect",
    "links.forget",
    "exit",
];

/// Whose key `session.take_control` has: `client.take_control_key`'s.
const TAKE_CONTROL: &str = "session.take_control";

/// `tui.keys.mode`: the key mode the monitor starts in until the user
/// switches it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KeyMode {
    /// Commands on their own keys.
    #[default]
    Direct,
    /// Every command needs the prefix.
    Prefixed,
}

/// `tui.keys`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KeySettings {
    pub mode: KeyMode,
    /// The keys the settings give each command they name, in order, none
    /// repeated; an empty list means no keys.
    pub bindings: BTreeMap<&'static str, Vec<Key>>,
}

impl KeySettings {
    pub(super) fn read(keys: &Section<'_>, prefix: ControlKey) -> Result<Self, String> {
        let modes = [("direct", KeyMode::Direct), ("prefixed", KeyMode::Prefixed)];
        let refusal = "must be \"direct\" or \"prefixed\"";
        let mode = keys.choice("mode", &modes, KeyMode::Direct, refusal)?;
        let bindings = keys.section("bindings")?;
        let mut read = BTreeMap::new();
        let mut ids = COMMAND_IDS;
        ids.sort_unstable();
        for id in ids {
            if let Some(value) = bindings.get(id) {
                read.insert(id, entry(&bindings.path(id), value, prefix)?);
            }
        }
        shared(&bindings, &read)?;
        Ok(Self {
            mode,
            bindings: read,
        })
    }
}

/// The keys one command's setting at `path` gives it.
fn entry(path: &str, value: &Value, prefix: ControlKey) -> Result<Vec<Key>, String> {
    if path.ends_with(TAKE_CONTROL) {
        return Err(format!("{path}: set client.take_control_key instead"));
    }
    let shape = || format!("{path} must be a key or a list of up to two keys");
    let texts = match value {
        Value::String(text) => vec![text.as_str()],
        Value::Array(list) => list
            .iter()
            .map(|item| item.as_str().ok_or_else(shape))
            .collect::<Result<_, _>>()?,
        _ => return Err(shape()),
    };
    if texts.len() > 2 {
        return Err(format!("{path} has more than two keys"));
    }
    let mut keys = Vec::new();
    for text in texts {
        let key = Key::parse(text).map_err(|error| match error {
            KeyError::Invalid => format!("{path}: invalid key string \"{text}\""),
            KeyError::Unbindable(key, why) => format!("{path}: {key} cannot be bound: {why}"),
        })?;
        if key == Key::from(prefix) {
            return Err(format!("{path}: {prefix} is the prefix"));
        }
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    Ok(keys)
}

/// Refuses a key two commands' settings both give.
fn shared(bindings: &Section<'_>, read: &BTreeMap<&str, Vec<Key>>) -> Result<(), String> {
    let mut owners: BTreeMap<Key, &str> = BTreeMap::new();
    for (id, keys) in read {
        for key in keys {
            if let Some(first) = owners.insert(*key, id) {
                let (first, second) = (bindings.path(first), bindings.path(id));
                return Err(format!("{first} and {second} both use {key}"));
            }
        }
    }
    Ok(())
}
