//! The two registries of preferences, the TUI monitor's (#974) and the web
//! views' (#1345), held each to its own past, to itself, to the config
//! registry it names settings of, and to its table, which is generated from
//! it: in docs/for-humans/behaviour/monitor/saved-files.md and in
//! docs/for-humans/behaviour/web-monitor/preferences.md. Rewrite the tables
//! with
//! `CLIMON2_SAVED_FILES=write cargo test -p climon2-core --test preferences_registry`
//! and commit the diff. The same command writes `key-row-names.json` beside
//! the crate's manifest: the default key row and the names outside it, to
//! which the web view's page holds the lists of its editor (#1394).
//!
//! That the terminal interface reads and writes exactly these fields is
//! proven beside its reader (`crates/climon2-monitor-tui/src/preferences.rs`),
//! and that the web monitor does beside its own
//! (`crates/climon2-web/src/preferences.rs`).
use climon2_core::{
    config::registry,
    preferences::{self, Field, FieldDefault, Kind, Retired, fields, retired},
    web_preferences,
};
use std::{collections::BTreeSet, env, fs, path::PathBuf};

/// Every field ever added to the preferences file, with its type and range
/// when it was added (docs/adr/0022-config-toml-compatibility.md).
///
/// Adding a field adds a line. A line is never changed or removed: a field
/// is never dropped and its name, type and meaning never change, so its
/// values may only widen in the registry. A field climon2 stops using is
/// retired there and keeps its line. Defaults are not listed: they may
/// change.
const EVER_ADDED: [(&str, Kind); 13] = [
    ("key_mode", Kind::Choice(&["direct", "prefixed"])),
    ("sessions_drawer", Kind::Choice(&["hidden", "small"])),
    ("small_width", Kind::Integer { min: 8, max: 65535 }),
    ("chrome", Kind::Boolean),
    ("drawers_hidden", Kind::Boolean),
    ("bell", Kind::Boolean),
    ("first_run_hint_shown", Kind::Boolean),
    ("sessions_drawer_collapsed", Kind::Boolean),
    ("tip_attention_jump_shown", COUNT),
    ("tip_name_and_colour_shown", COUNT),
    ("tip_snapshot_mode_shown", COUNT),
    ("tip_machine_links_shown", COUNT),
    ("tip_vscode_title_shown", COUNT),
];

/// Every field ever added to the web preferences file, under the same rule.
const EVER_ADDED_TO_THE_WEB: [(&str, Kind); 14] = [
    ("key_mode", Kind::Choice(&["direct", "prefixed"])),
    (
        "sidebar",
        Kind::Choice(&["expanded", "collapsed", "closed"]),
    ),
    ("sidebar_width", Kind::Integer { min: 1, max: 65535 }),
    ("annotations_height", Kind::Integer { min: 1, max: 65535 }),
    ("drawers_hidden", Kind::Boolean),
    ("font_size_wide", Kind::Integer { min: 6, max: 40 }),
    ("font_size_phone", Kind::Integer { min: 6, max: 40 }),
    ("key_row", Kind::KeyRow),
    ("bell", Kind::Boolean),
    ("first_run_hint_shown", Kind::Boolean),
    ("strip_decorations", Kind::Boolean),
    ("screen_reader_mode", Kind::Boolean),
    ("minimum_contrast", Kind::Boolean),
    ("phone_zoom", Kind::Boolean),
];

/// The names a key row could hold once and holds no more. A saved row that has
/// one is loaded without it.
const GONE_FROM_THE_KEY_ROW: [&str; 1] = ["sessions.large"];

/// Every name a key row could ever hold: a list like the ones above.
const EVER_IN_A_KEY_ROW: [&str; 40] = [
    "sessions.large",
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
    "web.settings",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "|",
    "/",
    "-",
    "~",
    ":",
];

/// How often a tip has shown.
const COUNT: Kind = Kind::Integer { min: 0, max: 65535 };

/// Whether `now` accepts every value `then` did.
fn accepts_at_least(then: Kind, now: Kind) -> bool {
    match (then, now) {
        (Kind::Choice(then), Kind::Choice(now)) => then.iter().all(|name| now.contains(name)),
        (
            Kind::Integer { min, max },
            Kind::Integer {
                min: low,
                max: high,
            },
        ) => low <= min && high >= max,
        (then, now) => then == now,
    }
}

/// How the TUI registry's `live` and `gone` fields break the past's rules.
fn faults(live: &[Field], gone: &[Retired]) -> Vec<String> {
    faults_since(&EVER_ADDED, live, gone)
}

/// How the `live` and `gone` fields of a registry break the rules of its
/// past, `ever`.
fn faults_since(ever: &[(&str, Kind)], live: &[Field], gone: &[Retired]) -> Vec<String> {
    let live = live.iter().map(|field| (field.name, field.kind));
    let gone = gone.iter().map(|field| (field.name, field.kind));
    let now: Vec<(&str, Kind)> = live.chain(gone).collect();
    let mut faults = Vec::new();
    for &(name, then) in ever {
        match now.iter().find(|(each, _)| *each == name) {
            None => faults.push(format!("{name} was dropped")),
            Some((_, kind)) if !accepts_at_least(then, *kind) => {
                faults.push(format!("{name} was {then}, is now {kind}"));
            }
            Some(_) => {}
        }
    }
    let mut seen = BTreeSet::new();
    for (name, kind) in now {
        if !ever.iter().any(|(each, _)| *each == name) {
            faults.push(format!("{name}, {kind}, is not in EVER_ADDED; add it"));
        }
        if !seen.insert(name) {
            faults.push(format!("{name} is listed twice"));
        }
    }
    faults
}

#[test]
fn every_field_ever_added_is_kept_with_its_type_and_values() {
    assert_eq!(faults(fields(), retired()), Vec::<String>::new());
    let (live, gone) = (web_preferences::fields(), web_preferences::retired());
    let faults = faults_since(&EVER_ADDED_TO_THE_WEB, live, gone);
    assert_eq!(faults, Vec::<String>::new());
    // Its names are closed too: a new one is listed here as well.
    let names: Vec<_> = web_preferences::key_row_names().collect();
    let gone = |name: &&str| GONE_FROM_THE_KEY_ROW.contains(name);
    let (gone, live): (Vec<_>, Vec<_>) = EVER_IN_A_KEY_ROW.into_iter().partition(gone);
    assert_eq!(names, live);
    assert_eq!(gone, GONE_FROM_THE_KEY_ROW);
    let without = web_preferences::key_row(gone.into_iter().chain(["Esc"]));
    assert_eq!(without, ["Esc", "web.settings"]);
}

/// A field may be retired and may widen; it may not go, change type, narrow
/// or be used again.
#[test]
fn a_field_dropped_changed_narrowed_or_reused_is_a_fault() {
    let changed = |name: &str, kind: Kind| {
        let change = |field: &Field| match field.name == name {
            true => Field { kind, ..*field },
            false => *field,
        };
        faults(&fields().iter().map(change).collect::<Vec<_>>(), &[])
    };
    let drawer = |names| changed("sessions_drawer", Kind::Choice(names));
    assert!(drawer(&["hidden", "small", "large"]).is_empty());
    assert_eq!(
        drawer(&["hidden", "large"]),
        ["sessions_drawer was \"hidden\" or \"small\", is now \"hidden\" or \"large\""]
    );
    let width = |min, max| changed("small_width", Kind::Integer { min, max }).len();
    assert_eq!(
        [width(1, 70_000), width(9, 65535), width(8, 65534)],
        [0, 1, 1]
    );
    assert_eq!(
        changed("bell", Kind::Integer { min: 0, max: 1 }),
        ["bell was true or false, is now a whole number from 0 to 1"]
    );
    let last = Retired {
        name: "tip_vscode_title_shown",
        kind: COUNT,
        retired_in: "0.1.0",
        replaced_by: None,
    };
    let rest = &fields()[..fields().len() - 1];
    assert_eq!(faults(rest, &[]), ["tip_vscode_title_shown was dropped"]);
    assert!(faults(rest, &[last]).is_empty());
    assert_eq!(
        faults(fields(), &[last]),
        ["tip_vscode_title_shown is listed twice"]
    );
}

/// A default is a value the field may have, or a setting of `config.toml`,
/// and a retired field's replacement is a live one.
#[test]
fn every_default_and_replacement_is_one_there_is() {
    for field in fields().iter().chain(web_preferences::fields()) {
        let fits = match (field.default, field.kind) {
            (FieldDefault::Text(text), Kind::Choice(names)) => names.contains(&text),
            (FieldDefault::Boolean(_), Kind::Boolean) => true,
            (FieldDefault::KeyRow(names), Kind::KeyRow) => {
                web_preferences::key_row(names.iter().copied()) == names
            }
            (FieldDefault::Integer(number), Kind::Integer { min, max }) => {
                (min..=max).contains(&number)
            }
            (FieldDefault::Setting(path), _) => registry::find(path).is_some(),
            _ => false,
        };
        assert!(fits, "{}", field.name);
    }
    for field in retired() {
        let live = |name| fields().iter().any(|field| field.name == name);
        assert!(field.replaced_by.is_none_or(live), "{}", field.name);
    }
}

/// The marker before each table, and the one after it.
const TABLE: &str = "<!-- The table below is generated from the preferences registry. -->";
const WEB_TABLE: &str =
    "<!-- The table below is generated from the registry of web view preferences. -->";
const TABLE_ENDS: &str = "<!-- End of the generated table. -->";

/// A specification's table: `version`, then each of `fields`.
fn table(version: i64, fields: &[Field]) -> String {
    let mut table = format!(
        "| Field | Values | When missing | Changed by |\n|---|---|---|---|\n\
         | `version` | A whole number, at least 1 | The file counts as missing | \
         A write, which raises it to {version}, this release's version, and never lowers it |\n"
    );
    for field in fields {
        let values = match field.kind {
            Kind::Choice(names) => {
                let names: Vec<_> = names.iter().map(|name| format!("`\"{name}\"`")).collect();
                names.join(" or ")
            }
            Kind::Integer { min, max } => format!("A whole number, {min} to {max}"),
            Kind::Boolean => "`true` or `false`".to_owned(),
            Kind::KeyRow => "A list of [key row names](#the-key-row)".to_owned(),
        };
        let missing = match field.default {
            FieldDefault::Text(text) => format!("`\"{text}\"`"),
            FieldDefault::Boolean(on) => format!("`{on}`"),
            FieldDefault::Integer(number) => format!("`{number}`"),
            FieldDefault::KeyRow(_) => "[The default row](#the-key-row)".to_owned(),
            FieldDefault::Setting(path) => format!("The setting `{path}`"),
        };
        let (name, changed_by) = (field.name, field.changed_by);
        table.push_str(&format!(
            "| `{name}` | {values} | {missing} | {changed_by} |\n"
        ));
    }
    table
}

/// Holds the specification at `page`, under docs/for-humans/behaviour, to
/// `table`, which follows the marker `begins`, or writes it there.
fn holds(page: &str, begins: &str, table: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/for-humans/behaviour")
        .join(page);
    let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    let (before, rest) = text.split_once(begins).expect("the table's first marker");
    let (_, after) = rest
        .split_once(TABLE_ENDS)
        .expect("the table's last marker");
    let generated = format!("{before}{begins}\n\n{table}\n{TABLE_ENDS}{after}");
    if env::var_os("CLIMON2_SAVED_FILES").is_some_and(|mode| mode == "write") {
        fs::write(&path, generated).unwrap();
        return;
    }
    assert!(
        text == generated,
        "{page} does not show its registry; run \
         CLIMON2_SAVED_FILES=write cargo test -p climon2-core --test preferences_registry"
    );
}

#[test]
fn the_specifications_table_is_the_registrys() {
    let monitor = table(preferences::VERSION, fields());
    holds("monitor/saved-files.md", TABLE, &monitor);
    let web = table(web_preferences::VERSION, web_preferences::fields());
    holds("web-monitor/preferences.md", WEB_TABLE, &web);
}

#[test]
fn the_pages_file_of_key_row_names_is_the_registrys() {
    let field = web_preferences::fields().iter();
    let default = field
        .filter_map(|field| match field.default {
            FieldDefault::KeyRow(names) => Some(names),
            _ => None,
        })
        .next()
        .expect("the default key row");
    let outside: Vec<_> = web_preferences::key_row_names()
        .filter(|name| !default.contains(name))
        .collect();
    let names = serde_json::json!({ "default": default, "outside": outside });
    let generated = format!("{names:#}\n");
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("key-row-names.json");
    if env::var_os("CLIMON2_SAVED_FILES").is_some_and(|mode| mode == "write") {
        fs::write(&path, generated).unwrap();
        return;
    }
    let text = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    assert!(
        text == generated,
        "key-row-names.json is not the registry's; run \
         CLIMON2_SAVED_FILES=write cargo test -p climon2-core --test preferences_registry"
    );
}
