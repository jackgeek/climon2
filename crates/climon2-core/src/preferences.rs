//! The preferences registry (#974): one ordered list of every field of the
//! monitor's preferences file, `<climon2 home>/monitor-preferences.toml`,
//! each with its name, its type with its allowed values or range, its
//! default and what changes it. The order is the order of the table in
//! docs/for-humans/behaviour/monitor/saved-files.md.
//!
//! It is the config registry's shape ([`crate::config::registry`]) for the
//! monitor's other file, under the same rules (ADR 0022): a field is never
//! dropped and its name, type and meaning never change; its values may
//! widen but never narrow; its default is free to change. A field climon2
//! no longer uses moves to [`retired`], and the reader ignores it like a
//! field it does not know. `tests/preferences_registry.rs` holds this list
//! to its own past and to that table, and the terminal interface's tests
//! hold its reader and its writer to this list.
//!
//! The file's `version` is not a preference, so it is not listed: the
//! monitor library's `saved` module keeps the one rule for it.
use serde::Serialize;
use std::fmt;

/// The version of the file this release writes: a new file's, and that of
/// an older file it changes. A file with a higher version keeps it.
pub const VERSION: i64 = 1;

/// One preference: a field of the file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Field {
    pub name: &'static str,
    pub kind: Kind,
    pub default: FieldDefault,
    /// What in the monitor changes it, as the specification's table words
    /// it.
    pub changed_by: &'static str,
}

/// A field's type, with its allowed values or range.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// One of these strings.
    Choice(&'static [&'static str]),
    /// A whole number from `min` to `max`.
    Integer {
        min: i64,
        max: i64,
    },
    Boolean,
    /// A list of the names of a key row
    /// ([`crate::web_preferences::key_row`]). Only a web view has one.
    KeyRow,
}

/// What a field is when the file leaves it out or holds a wrong value.
/// Serialized, it is that value itself, and a setting its path.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum FieldDefault {
    Text(&'static str),
    Integer(i64),
    Boolean(bool),
    KeyRow(&'static [&'static str]),
    /// The `config.toml` setting at this path.
    Setting(&'static str),
}

/// A field climon2 no longer uses, as it was when it was live.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Retired {
    pub name: &'static str,
    pub kind: Kind,
    /// The first final release without it, such as `0.1.0`.
    pub retired_in: &'static str,
    /// The live field that replaced it, if one did.
    pub replaced_by: Option<&'static str>,
}

/// What a value of this type must be, as a sentence after "must be" says
/// it.
impl fmt::Display for Kind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Choice(names) => {
                let names: Vec<String> = names.iter().map(|name| format!("\"{name}\"")).collect();
                formatter.write_str(&names.join(" or "))
            }
            Self::Integer { min, max } => write!(formatter, "a whole number from {min} to {max}"),
            Self::Boolean => formatter.write_str("true or false"),
            Self::KeyRow => formatter.write_str("a list of key names"),
        }
    }
}

/// How often the monitor has shown one of its tips (#2082): a whole number,
/// which a write raises by one.
const SHOWINGS: Kind = Kind::Integer {
    min: 0,
    max: u16::MAX as i64,
};

/// No tip has been shown yet.
const NOT_SHOWN: FieldDefault = FieldDefault::Integer(0);

/// The count of one tip's [showings](SHOWINGS).
const fn tip(name: &'static str, changed_by: &'static str) -> Field {
    Field {
        name,
        kind: SHOWINGS,
        default: NOT_SHOWN,
        changed_by,
    }
}

const FIELDS: [Field; 13] = [
    Field {
        name: "key_mode",
        kind: Kind::Choice(&["direct", "prefixed"]),
        default: FieldDefault::Setting("tui.keys.mode"),
        changed_by: "The key mode commands ([keys](keys.md#key-modes))",
    },
    Field {
        name: "sessions_drawer",
        kind: Kind::Choice(&["hidden", "small"]),
        default: FieldDefault::Text("hidden"),
        changed_by: "Opening and closing the drawer ([sessions drawer](sessions-drawer.md#states-focus-and-saving))",
    },
    Field {
        name: "sessions_drawer_collapsed",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(false),
        changed_by: "\"Toggle collapsed sessions drawer\" ([sessions drawer](sessions-drawer.md#the-collapsed-drawer)); the [focus commands](keys.md#areas-and-tab) clear it",
    },
    Field {
        name: "small_width",
        // 8 cells is the least width of the small sessions drawer.
        kind: Kind::Integer {
            min: 8,
            max: u16::MAX as i64,
        },
        default: FieldDefault::Setting("tui.chrome_dimensions.session_drawer.small.width"),
        changed_by: "`+`, `-` and dragging the drawer's edge",
    },
    Field {
        name: "chrome",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(true),
        changed_by: "\"Toggle chrome\" ([chrome](chrome.md#chrome-on-and-off))",
    },
    Field {
        name: "drawers_hidden",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(false),
        changed_by: "\"Hide all drawers\" ([chrome](chrome.md#hiding-every-drawer))",
    },
    Field {
        name: "bell",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(true),
        changed_by: "\"Toggle bell\" ([toasts](toasts.md#the-bell))",
    },
    Field {
        name: "first_run_hint_shown",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(false),
        changed_by: "The first-run toast ([keys](keys.md#key-hints-and-the-first-run-toast))",
    },
    tip(
        "tip_attention_jump_shown",
        "Each showing of the [tip](toasts.md#tips) about jumping to a session that needs attention",
    ),
    tip(
        "tip_name_and_colour_shown",
        "Each showing of the tip about naming and colouring a session",
    ),
    tip(
        "tip_snapshot_mode_shown",
        "Each showing of the tip about Snapshot mode",
    ),
    tip(
        "tip_machine_links_shown",
        "Each showing of the tip about linking another machine",
    ),
    tip(
        "tip_vscode_title_shown",
        "Each showing of the tip about VS Code's terminal tab",
    ),
];

/// Every live field, in the order of the specification's table.
pub fn fields() -> &'static [Field] {
    &FIELDS
}

/// Every retired field. None has been yet.
pub fn retired() -> &'static [Retired] {
    &[]
}
