//! The preferences registry (#974) held to its own past, to itself, to the
//! config registry it names settings of, and to the table in
//! docs/for-humans/behaviour/monitor/saved-files.md, which is generated
//! from it. Rewrite the table with
//! `CLIMON2_SAVED_FILES=write cargo test -p climon2-core --test preferences_registry`
//! and commit the diff.
//!
//! That the terminal interface reads and writes exactly these fields is
//! proven beside its reader (`crates/climon2-monitor-tui/src/preferences.rs`).
use climon2_core::{
    config::registry,
    preferences::{Field, FieldDefault, Kind, Retired, VERSION, fields, retired},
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

/// How the registry's `live` and `gone` fields break the past's rules.
fn faults(live: &[Field], gone: &[Retired]) -> Vec<String> {
    let live = live.iter().map(|field| (field.name, field.kind));
    let gone = gone.iter().map(|field| (field.name, field.kind));
    let now: Vec<(&str, Kind)> = live.chain(gone).collect();
    let mut faults = Vec::new();
    for (name, then) in EVER_ADDED {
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
        if !EVER_ADDED.iter().any(|(each, _)| *each == name) {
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
    for field in fields() {
        let fits = match (field.default, field.kind) {
            (FieldDefault::Text(text), Kind::Choice(names)) => names.contains(&text),
            (FieldDefault::Boolean(_), Kind::Boolean) => true,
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

const TABLE: (&str, &str) = (
    "<!-- The table below is generated from the preferences registry. -->",
    "<!-- End of the generated table. -->",
);

/// The specification's table: `version`, then every field.
fn table() -> String {
    let mut table = format!(
        "| Field | Values | When missing | Changed by |\n|---|---|---|---|\n\
         | `version` | A whole number, at least 1 | The file counts as missing | \
         A write, which raises it to {VERSION}, this release's version, and never lowers it |\n"
    );
    for field in fields() {
        let values = match field.kind {
            Kind::Choice(names) => {
                let names: Vec<_> = names.iter().map(|name| format!("`\"{name}\"`")).collect();
                names.join(" or ")
            }
            Kind::Integer { min, max } => format!("A whole number, {min} to {max}"),
            Kind::Boolean => "`true` or `false`".to_owned(),
        };
        let missing = match field.default {
            FieldDefault::Text(text) => format!("`\"{text}\"`"),
            FieldDefault::Boolean(on) => format!("`{on}`"),
            FieldDefault::Integer(number) => format!("`{number}`"),
            FieldDefault::Setting(path) => format!("The setting `{path}`"),
        };
        let (name, changed_by) = (field.name, field.changed_by);
        table.push_str(&format!(
            "| `{name}` | {values} | {missing} | {changed_by} |\n"
        ));
    }
    table
}

#[test]
fn the_specifications_table_is_the_registrys() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/for-humans/behaviour/monitor/saved-files.md");
    let page = fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
    let (before, rest) = page.split_once(TABLE.0).expect("the table's first marker");
    let (_, after) = rest.split_once(TABLE.1).expect("the table's last marker");
    let generated = format!("{before}{}\n\n{}\n{}{after}", TABLE.0, table(), TABLE.1);
    if env::var_os("CLIMON2_SAVED_FILES").is_some_and(|mode| mode == "write") {
        fs::write(&path, generated).unwrap();
        return;
    }
    assert!(
        page == generated,
        "saved-files.md does not show the preferences registry; run \
         CLIMON2_SAVED_FILES=write cargo test -p climon2-core --test preferences_registry"
    );
}
