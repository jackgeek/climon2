//! The registry of the web view preferences (#1345): one ordered list of
//! every field of the web monitor's preferences file,
//! `<climon2 home>/web-preferences.toml`, and of the `preferences` and
//! `preference_set` messages of the web view protocol. The order is the
//! order of the table in
//! docs/for-humans/behaviour/web-monitor/preferences.md.
//!
//! It is the shape of the TUI's registry ([`crate::preferences`]) under the
//! same rules (ADR 0022), and `tests/preferences_registry.rs` holds both to
//! their own past and to their tables. The two files share no field: a
//! monitor in a terminal never reads this one, and the web monitor never
//! reads the other.
use crate::preferences::{Field, FieldDefault, Kind, Retired};

/// The version of the file this release writes: a new file's, and that of
/// an older file it changes. A file with a higher version keeps it.
pub const VERSION: i64 = 1;

/// The key row's Settings button, which can move and never leaves the row.
const SETTINGS: &str = "web.settings";

/// The key row of a user who has not changed it.
const DEFAULT_ROW: [&str; 22] = [
    "Esc",
    "Tab",
    "Ctrl",
    "Alt",
    "Shift",
    "Enter",
    "Left",
    "Down",
    "Up",
    "Right",
    "PageUp",
    "PageDown",
    "Home",
    "End",
    "Delete",
    "prefix",
    "web.compose",
    "web.copy",
    "web.font_smaller",
    "web.font_larger",
    "web.full_screen",
    SETTINGS,
];

/// The names a key row may hold besides those of [`DEFAULT_ROW`].
const OUTSIDE_THE_ROW: [&str; 17] = [
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "|", "/", "-", "~",
    ":",
];

/// A length in CSS pixels. The page keeps it within its layout's limits
/// each time it draws.
const PIXELS: Kind = Kind::Integer {
    min: 1,
    max: u16::MAX as i64,
};

/// The size of the session's text, in CSS pixels.
const FONT_SIZE: Kind = Kind::Integer { min: 6, max: 40 };

const FIELDS: [Field; 14] = [
    Field {
        name: "key_mode",
        kind: Kind::Choice(&["direct", "prefixed"]),
        default: FieldDefault::Setting("tui.keys.mode"),
        changed_by: "The key mode commands",
    },
    Field {
        name: "sidebar",
        kind: Kind::Choice(&["expanded", "collapsed", "closed"]),
        default: FieldDefault::Text("expanded"),
        changed_by: "Expanding and collapsing the sidebar",
    },
    Field {
        name: "sidebar_width",
        kind: PIXELS,
        default: FieldDefault::Integer(250),
        changed_by: "Dragging the sidebar's edge",
    },
    Field {
        name: "annotations_height",
        kind: PIXELS,
        default: FieldDefault::Integer(240),
        changed_by: "Dragging the annotations drawer's top edge",
    },
    Field {
        name: "drawers_hidden",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(false),
        changed_by: "\"Hide all drawers\"",
    },
    Field {
        name: "font_size_wide",
        kind: FONT_SIZE,
        default: FieldDefault::Integer(13),
        changed_by: "The font size in the wide layout",
    },
    Field {
        name: "font_size_phone",
        kind: FONT_SIZE,
        default: FieldDefault::Integer(12),
        changed_by: "The font size in the phone layout",
    },
    Field {
        name: "key_row",
        kind: Kind::KeyRow,
        default: FieldDefault::KeyRow(&DEFAULT_ROW),
        changed_by: "The key row's tab in Settings",
    },
    Field {
        name: "bell",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(false),
        changed_by: "\"Toggle bell\"",
    },
    Field {
        name: "first_run_hint_shown",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(false),
        changed_by: "The first-run hint, once it was drawn in full",
    },
    Field {
        name: "strip_decorations",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(true),
        changed_by: "Settings",
    },
    Field {
        name: "screen_reader_mode",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(false),
        changed_by: "\"Toggle screen reader mode\", and the tab This browser in Settings",
    },
    Field {
        name: "minimum_contrast",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(false),
        changed_by: "Settings",
    },
    Field {
        name: "phone_zoom",
        kind: Kind::Boolean,
        default: FieldDefault::Boolean(false),
        changed_by: "Settings",
    },
];

/// Every live field, in the order of the specification's table.
pub fn fields() -> &'static [Field] {
    &FIELDS
}

/// Every retired field. None has been yet.
pub fn retired() -> &'static [Retired] {
    &[]
}

/// Every name a key row may hold, those of the default row first.
pub fn key_row_names() -> impl Iterator<Item = &'static str> {
    DEFAULT_ROW.into_iter().chain(OUTSIDE_THE_ROW)
}

/// The key row that `names` make: each name that is one of a key row, the
/// first time it comes. The Settings button comes last when it is missing.
/// What no key row holds is skipped: a later release may have added it, and
/// an earlier one had `sessions.large`, a button that is beside the row now
/// (#2386).
pub fn key_row<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<&'static str> {
    let mut row = Vec::new();
    for name in names {
        let known = key_row_names().find(|known| *known == name);
        row.extend(known.filter(|known| !row.contains(known)));
    }
    if !row.contains(&SETTINGS) {
        row.push(SETTINGS);
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C32, C35: a row keeps its order. A name that no row holds and one
    /// that comes again are skipped, and the Settings button is put last
    /// when it is missing. So a row that an earlier version saved, with the
    /// button that is beside the row now, is that row without it (#2386).
    #[test]
    fn a_key_row_skips_what_it_does_not_know_and_keeps_its_fixed_button() {
        assert_eq!(key_row([]), [SETTINGS]);
        assert_eq!(key_row(["Paste", "esc", ""]), [SETTINGS]);
        assert_eq!(
            key_row(["F5", "Esc", "F5", "later", "|"]),
            ["F5", "Esc", "|", SETTINGS]
        );
        let moved = [SETTINGS, "~", "Tab"];
        assert_eq!(key_row(moved), moved);
        assert_eq!(key_row(["sessions.large", "Tab"]), ["Tab", SETTINGS]);
        assert_eq!(key_row(DEFAULT_ROW), DEFAULT_ROW);
        let all: Vec<_> = key_row_names().collect();
        assert_eq!(key_row(all.iter().copied()), all);
        assert_eq!(all.len(), 39);
    }
}
