//! `tui.keys`: the starting key mode and the keys the settings give
//! commands (docs/tui/keyboard.md). Only the checks the settings alone can
//! make are here: which key a default gives up to a setting, and what the
//! saved key bindings file changes, belong to the command registry.
use super::{Section, report};
use crate::keys::{ControlKey, Key, KeyError};
use serde_json::json;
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

const MODES: [(&str, KeyMode); 2] = [("direct", KeyMode::Direct), ("prefixed", KeyMode::Prefixed)];

/// `tui.keys`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KeySettings {
    pub mode: KeyMode,
    /// The keys the settings give each command they name, in order, none
    /// repeated; an empty list means no keys.
    pub bindings: BTreeMap<&'static str, Vec<Key>>,
}

impl KeySettings {
    /// `mode`, and `bindings` as each command's key names, or null when
    /// the settings give no command a key.
    pub(super) fn report(&self) -> serde_json::Value {
        let Self { mode, bindings } = self;
        let named: BTreeMap<&str, Vec<String>> = bindings
            .iter()
            .map(|(id, keys)| (*id, keys.iter().map(ToString::to_string).collect()))
            .collect();
        let bindings = (!named.is_empty()).then_some(named);
        json!({ "mode": report::named(&MODES, *mode), "bindings": bindings })
    }

    pub(super) fn read(keys: &Section<'_>, prefix: ControlKey) -> Result<Self, String> {
        let refusal = "must be \"direct\" or \"prefixed\"";
        let mode = keys.choice("mode", &MODES, KeyMode::Direct, refusal)?;
        let bindings = keys.section("bindings")?;
        let read = configured(&bindings, prefix)?;
        shared(&bindings, &read)?;
        Ok(Self {
            mode,
            bindings: read,
        })
    }
}

/// The keys each command that `bindings` sets is given, in ID order.
fn configured(
    bindings: &Section<'_>,
    prefix: ControlKey,
) -> Result<BTreeMap<&'static str, Vec<Key>>, String> {
    let mut ids = COMMAND_IDS;
    ids.sort_unstable();
    ids.into_iter()
        .filter_map(|id| {
            let value = bindings.get(id)?;
            Some(entry(&bindings.path(id), value, prefix).map(|keys| (id, keys)))
        })
        .collect()
}

/// The keys one command's setting at `path` gives it.
fn entry(path: &str, value: &Value, prefix: ControlKey) -> Result<Vec<Key>, String> {
    if path.ends_with(TAKE_CONTROL) {
        return Err(format!("{path}: set client.take_control_key instead"));
    }
    texts(path, value)
        .and_then(|texts| {
            let keys = texts.into_iter().map(|text| bound(path, text, prefix));
            keys.collect::<Result<Vec<_>, _>>()
        })
        .map(distinct)
}

/// The key strings the setting at `path` holds: one, or a list of up to
/// two.
fn texts<'v>(path: &str, value: &'v Value) -> Result<Vec<&'v str>, String> {
    let shape = || format!("{path} must be a key or a list of up to two keys");
    let texts = match value {
        Value::String(text) => Ok(vec![text.as_str()]),
        Value::Array(list) => list
            .iter()
            .map(|item| item.as_str().ok_or_else(shape))
            .collect(),
        _ => Err(shape()),
    };
    texts.and_then(|texts| {
        (texts.len() <= 2)
            .then_some(texts)
            .ok_or_else(|| format!("{path} has more than two keys"))
    })
}

/// The key `text` names at `path`, if a command may have it.
fn bound(path: &str, text: &str, prefix: ControlKey) -> Result<Key, String> {
    let key = Key::parse(text).map_err(|error| match error {
        KeyError::Invalid => format!("{path}: invalid key string \"{text}\""),
        KeyError::Unbindable(key, why) => format!("{path}: {key} cannot be bound: {why}"),
    });
    key.and_then(|key| {
        (key != Key::from(prefix))
            .then_some(key)
            .ok_or_else(|| format!("{path}: {prefix} is the prefix"))
    })
}

/// `keys` without repeats, in order.
fn distinct(keys: Vec<Key>) -> Vec<Key> {
    let mut kept = Vec::new();
    for key in keys {
        if !kept.contains(&key) {
            kept.push(key);
        }
    }
    kept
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
