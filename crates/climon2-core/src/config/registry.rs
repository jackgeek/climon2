//! The config registry (#968): one ordered list of every setting climon2
//! reads from `config.toml`, each with its full path, its type with its
//! range or allowed values, its default and a one-line description. The
//! order is the order of the commented `config.toml`.
//!
//! The loader keeps its own typed structures and defaults; tests hold it to
//! this list (`tests/config_registry.rs`), and a committed list of every
//! setting ever added holds this list to its own past. Nothing in an entry
//! is computed. Rules between settings stay in the loader.
//!
//! A setting climon2 no longer uses is retired, never dropped (#973): its
//! entry moves to a separate list, [`retired`], and the loader ignores it
//! like a setting it does not know.
mod limits;
mod retired;
mod tui;

pub use retired::{Replacement, Retired, retired};

use serde::Serialize;
use std::sync::LazyLock;

/// One setting: a named value identified by its full path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Setting {
    pub path: &'static str,
    pub kind: Kind,
    pub default: SettingDefault,
    /// One line.
    pub description: &'static str,
}

/// A setting's type, with its range or allowed values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// A whole number from `min` to `max`.
    Integer {
        min: u64,
        max: u64,
    },
    Boolean,
    /// One of these strings.
    Choice(&'static [&'static str]),
    /// `Ctrl+A` to `Ctrl+Z`, `Ctrl+[`, `Ctrl+\`, `Ctrl+]`, `Ctrl+^`,
    /// `Ctrl+_` or `Ctrl+Space`.
    ControlKey,
    /// A control key, or any key that sends one printable byte.
    TakeControlKey,
    /// At least `least` whole cells, or `"1%"` to `"100%"`.
    Width {
        least: u16,
    },
    /// A colour name, `"color(N)"` or `"#rrggbb"`.
    Color,
    /// `"auto"` or a colour.
    Background,
    /// An inline table of `color`, `bold`, `inverted` and `italic`, each
    /// optional.
    Style,
    /// An inline table holding a border `color`.
    Border,
    /// A list of tables, each an `item` and an optional `width`.
    StatusItems,
    /// A table from command ID to a key, a list of up to two keys, or `[]`.
    KeyBindings,
}

/// What a setting is when the file leaves it out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingDefault {
    /// A constant, as written.
    Value(Value),
    /// No single default: what leaving it unset does, and an example value
    /// written as TOML.
    Unset {
        meaning: &'static str,
        example: &'static str,
    },
}

/// A default value, in the shape the file writes it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Value {
    Integer(u64),
    Boolean(bool),
    Text(&'static str),
    Style {
        color: &'static str,
        bold: bool,
        inverted: bool,
        italic: bool,
    },
    Border {
        color: &'static str,
    },
}

impl Setting {
    const fn new(
        path: &'static str,
        kind: Kind,
        default: Value,
        description: &'static str,
    ) -> Self {
        Self {
            path,
            kind,
            default: SettingDefault::Value(default),
            description,
        }
    }

    /// A whole number within `range`.
    const fn integer(
        path: &'static str,
        range: super::Range,
        default: u64,
        description: &'static str,
    ) -> Self {
        let kind = Kind::Integer {
            min: range.min,
            max: range.max,
        };
        Self::new(path, kind, Value::Integer(default), description)
    }
}

static SETTINGS: LazyLock<Vec<Setting>> = LazyLock::new(|| {
    [
        &CLIENT[..],
        &SCROLLBACK,
        &limits::MONITOR_FIRST,
        &limits::MONITOR_SHARED,
        &limits::MONITOR_LAST,
        &limits::RELAY_MEMORY,
        &limits::RELAY_SHARED,
        &tui::TUI,
        &tui::THEME,
        &tui::KEYS,
    ]
    .concat()
});

const CLIENT: [Setting; 2] = [
    Setting::new(
        "client.escape_prefix",
        Kind::ControlKey,
        Value::Text("Ctrl+]"),
        "The key that starts a command in an attached session.",
    ),
    Setting::new(
        "client.take_control_key",
        Kind::TakeControlKey,
        Value::Text("T"),
        "The key that takes control of a session shown elsewhere; not the escape prefix.",
    ),
];

const SCROLLBACK: [Setting; 1] = [Setting::integer(
    "scrollback.max_rows",
    super::MAX_ROWS_RANGE,
    10_000,
    "Rows of history a session keeps for redrawing; 0 keeps none.",
)];

/// Every setting, in the order of the commented `config.toml`.
pub fn settings() -> &'static [Setting] {
    &SETTINGS
}

/// The setting at `path`, if there is one.
pub fn find(path: &str) -> Option<&'static Setting> {
    settings().iter().find(|setting| setting.path == path)
}
