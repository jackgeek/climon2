//! The config registry (#1051; resolution #968) held to the loader and to
//! its own past. The loader keeps its own typed structures and defaults;
//! these tests compare what it reports with what the registry lists.
//!
//! - An empty file's effective values, flattened to paths, are the
//!   registry's paths and defaults.
//! - For each entry, a file that sets only it to another valid value
//!   changes that path and no other.
//! - A setting the registry does not know is ignored wherever it sits.
//! - Every setting ever added (`settings_ever_added.txt`) is still in the
//!   registry with its type and at least its range, live or retired.
//! - A retired setting (#1053; resolution #973) is ignored whatever its
//!   value, and the registry keeps its retired entries consistent with the
//!   live list and the workspace's version.
//!
//! When limits give way (#1052), a file that sets one limit may move
//! another: [`changed_paths`] is the one place the second test compares.
use climon2_core::config::{
    ExecConfig, MonitorConfig, RelayConfig,
    registry::{self, Kind, Replacement, Retired, Setting, SettingDefault},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// What every read of `text` reports, merged in the file's own shape:
/// `exec` for `scrollback`, the monitor for `client`, `monitor` and `tui`,
/// and the relay for `relay.limits`.
fn effective(text: &str) -> Result<Value, String> {
    let bytes = text.as_bytes();
    let exec = ExecConfig::parse(bytes).map_err(|error| format!("exec: {error}"))?;
    let monitor = MonitorConfig::parse(bytes).map_err(|error| format!("monitor: {error}"))?;
    let relay = RelayConfig::parse(bytes).map_err(|error| format!("relay: {error}"))?;
    let mut report = serde_json::to_value(&monitor).unwrap();
    report["scrollback"] = serde_json::to_value(exec.scrollback).unwrap();
    report["tui"] = serde_json::to_value(monitor.tui()).unwrap();
    report["relay"] = json!({ "limits": relay.limits });
    Ok(report)
}

/// `value` as one entry per setting: a table the registry lists is one
/// setting; any other table is walked into.
fn flatten(value: &Value) -> BTreeMap<String, Value> {
    let mut flat = BTreeMap::new();
    walk("", value, &mut flat);
    flat
}

fn walk(path: &str, value: &Value, flat: &mut BTreeMap<String, Value>) {
    match value {
        Value::Object(table) if registry::find(path).is_none() && !table.is_empty() => {
            for (name, member) in table {
                let inner = if path.is_empty() {
                    name.clone()
                } else {
                    format!("{path}.{name}")
                };
                walk(&inner, member, flat);
            }
        }
        _ => {
            flat.insert(path.to_owned(), value.clone());
        }
    }
}

/// The value an unset setting reports: its default, or null when it has
/// none.
fn reported_default(setting: &Setting) -> Value {
    match &setting.default {
        SettingDefault::Value(value) => serde_json::to_value(value).unwrap(),
        SettingDefault::Unset { .. } => Value::Null,
    }
}

fn empty() -> BTreeMap<String, Value> {
    flatten(&effective("").unwrap())
}

/// The paths whose effective value `text` changes from an empty file's.
fn changed_paths(text: &str) -> Result<BTreeSet<String>, String> {
    let before = empty();
    let after = flatten(&effective(text)?);
    let paths = before.keys().chain(after.keys());
    Ok(paths
        .filter(|path| before.get(*path) != after.get(*path))
        .cloned()
        .collect())
}

#[test]
fn an_empty_files_effective_values_are_the_registrys_defaults() {
    let reported = empty();
    let listed: BTreeMap<String, Value> = registry::settings()
        .iter()
        .map(|setting| (setting.path.to_owned(), reported_default(setting)))
        .collect();
    let unlisted: Vec<_> = reported
        .keys()
        .filter(|path| !listed.contains_key(*path))
        .collect();
    let unread: Vec<_> = listed
        .keys()
        .filter(|path| !reported.contains_key(*path))
        .collect();
    let differing: Vec<_> = listed
        .iter()
        .filter_map(|(path, default)| {
            let value = reported.get(path)?;
            (value != default).then(|| format!("{path}: loader {value}, registry {default}"))
        })
        .collect();
    assert!(unlisted.is_empty(), "the registry lacks {unlisted:?}");
    assert!(unread.is_empty(), "the loader does not report {unread:?}");
    assert!(differing.is_empty(), "defaults differ: {differing:#?}");
}

#[test]
fn every_setting_the_registry_lists_is_unique_and_found_by_its_path() {
    let mut seen = BTreeSet::new();
    for setting in registry::settings() {
        assert!(seen.insert(setting.path), "{} twice", setting.path);
        let found = registry::find(setting.path).map(|found| found.path);
        assert_eq!(found, Some(setting.path));
    }
    assert!(registry::find("scrollback").is_none());
    assert!(registry::find("scrollback.max_rows.x").is_none());
}

/// Values of `setting`'s type other than its default, each written as
/// TOML, in the order they are tried.
fn others(setting: &Setting) -> Vec<String> {
    let quoted = |text: &str| format!("\"{text}\"");
    let default = match &setting.default {
        SettingDefault::Value(value) => serde_json::to_value(value).unwrap(),
        SettingDefault::Unset { example, .. } => return vec![(*example).to_owned()],
    };
    match setting.kind {
        Kind::Integer { min, max } => {
            let at = default.as_u64().unwrap();
            let above = (at < max).then(|| (at + 1).to_string());
            let below = (at > min).then(|| (at - 1).to_string());
            above.into_iter().chain(below).collect()
        }
        Kind::Boolean => vec![(!default.as_bool().unwrap()).to_string()],
        Kind::Choice(choices) => choices
            .iter()
            .filter(|choice| Some(**choice) != default.as_str())
            .map(|choice| quoted(choice))
            .collect(),
        Kind::ControlKey => vec![quoted("Ctrl+A")],
        Kind::TakeControlKey => vec![quoted("U")],
        Kind::Width { least } => vec![least.to_string(), quoted("50%")],
        Kind::Color | Kind::Background => vec![quoted("#123456")],
        Kind::Style => vec!["{ color = \"#123456\", italic = true }".to_owned()],
        Kind::Border => vec!["{ color = \"#123456\" }".to_owned()],
        Kind::StatusItems | Kind::KeyBindings => Vec::new(),
    }
}

/// Why no value of [`others`] set alone changes exactly `setting`'s path,
/// if none does.
fn unread(setting: &Setting) -> Option<String> {
    let path = setting.path;
    let tried: Vec<String> = others(setting)
        .into_iter()
        .map(|value| {
            let text = format!("{path} = {value}");
            match changed_paths(&text) {
                Ok(changed) if changed == BTreeSet::from([path.to_owned()]) => String::new(),
                Ok(changed) => format!("{value} changed {changed:?}"),
                Err(error) => format!("{value} was refused: {error}"),
            }
        })
        .collect();
    (!tried.iter().any(String::is_empty)).then(|| format!("{path}: {tried:?}"))
}

#[test]
fn a_file_that_sets_one_setting_changes_that_path_alone() {
    let unread: Vec<String> = registry::settings().iter().filter_map(unread).collect();
    assert!(unread.is_empty(), "{unread:#?}");
}

#[test]
fn a_setting_the_registry_does_not_know_is_ignored() {
    let mut tables = BTreeSet::from([String::new()]);
    for setting in registry::settings() {
        let mut parts: Vec<&str> = setting.path.split('.').collect();
        if matches!(setting.kind, Kind::Style | Kind::Border | Kind::KeyBindings) {
            tables.insert(setting.path.to_owned());
        }
        while parts.pop().is_some() {
            tables.insert(parts.join("."));
        }
    }
    let lines: Vec<String> = tables
        .iter()
        .map(|table| match table.as_str() {
            "" => "no_such_setting = 1".to_owned(),
            table => format!("{table}.no_such_setting = \"x\""),
        })
        .collect();
    let text = lines.join("\n");
    assert_eq!(changed_paths(&text), Ok(BTreeSet::new()), "{text}");
}

/// The committed list's text for `kind`: its type and range.
fn listed_kind(kind: Kind) -> String {
    match kind {
        Kind::Integer { min, max } => format!("integer {min} to {max}"),
        Kind::Boolean => "boolean".to_owned(),
        Kind::Choice(choices) => format!("one of {}", choices.join(" ")),
        Kind::ControlKey => "control key".to_owned(),
        Kind::TakeControlKey => "take-control key".to_owned(),
        Kind::Width { least } => format!("width of at least {least} cells or a percentage"),
        Kind::Color => "colour".to_owned(),
        Kind::Background => "background".to_owned(),
        Kind::Style => "style".to_owned(),
        Kind::Border => "border".to_owned(),
        Kind::StatusItems => "status bar items".to_owned(),
        Kind::KeyBindings => "key bindings".to_owned(),
    }
}

/// Whether `now` accepts at least what `then` did: the same text, a range
/// no narrower, or the same choices and more.
fn accepts_at_least(then: &str, now: &str) -> bool {
    let range = |text: &str| -> Option<(u64, u64)> {
        let (min, max) = text.strip_prefix("integer ")?.split_once(" to ")?;
        Some((min.parse().ok()?, max.parse().ok()?))
    };
    let choices = |text: &str| -> Option<BTreeSet<String>> {
        let names = text.strip_prefix("one of ")?.split(' ');
        Some(names.map(str::to_owned).collect())
    };
    let least = |text: &str| -> Option<u64> {
        let rest = text.strip_prefix("width of at least ")?;
        rest.strip_suffix(" cells or a percentage")?.parse().ok()
    };
    match (range(then), range(now)) {
        (Some((then_min, then_max)), Some((min, max))) => min <= then_min && max >= then_max,
        _ => match (choices(then), choices(now)) {
            (Some(then), Some(now)) => now.is_superset(&then),
            _ => match (least(then), least(now)) {
                (Some(then), Some(now)) => now <= then,
                _ => then == now,
            },
        },
    }
}

#[test]
fn a_narrower_range_is_not_accepted() {
    assert!(accepts_at_least("integer 1 to 10", "integer 0 to 11"));
    assert!(!accepts_at_least("integer 1 to 10", "integer 2 to 10"));
    assert!(!accepts_at_least("integer 1 to 10", "integer 1 to 9"));
    assert!(accepts_at_least("one of a b", "one of b c a"));
    assert!(!accepts_at_least("one of a b", "one of a"));
    let width = |least| format!("width of at least {least} cells or a percentage");
    assert!(accepts_at_least(&width(8), &width(1)));
    assert!(!accepts_at_least(&width(8), &width(9)));
    assert!(!accepts_at_least("boolean", "colour"));
    assert!(!accepts_at_least("integer 1 to 10", "boolean"));
}

/// Every line of the committed list: path and listed type.
fn ever_added() -> Vec<(String, String)> {
    let text = include_str!("settings_ever_added.txt");
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (path, kind) = line.split_once(": ").expect("path: type");
            (path.to_owned(), kind.to_owned())
        })
        .collect()
}

#[test]
fn every_setting_ever_added_is_kept_with_its_type_and_range() {
    let listed = ever_added();
    let live = registry::settings()
        .iter()
        .map(|setting| (setting.path, setting.kind));
    let retired = registry::retired()
        .iter()
        .map(|entry| (entry.path, entry.kind));
    let now: BTreeMap<&str, String> = live
        .chain(retired)
        .map(|(path, kind)| (path, listed_kind(kind)))
        .collect();
    let mut broken: Vec<String> = listed
        .iter()
        .filter_map(|(path, then)| match now.get(path.as_str()) {
            None => Some(format!("{path} was dropped")),
            Some(kind) if !accepts_at_least(then, kind) => {
                Some(format!("{path} was {then}, is now {kind}"))
            }
            Some(_) => None,
        })
        .collect();
    let paths: BTreeSet<&str> = listed.iter().map(|(path, _)| path.as_str()).collect();
    broken.extend(
        now.iter()
            .filter(|(path, _)| !paths.contains(*path))
            .map(|(path, kind)| format!("not listed; add the line \"{path}: {kind}\"")),
    );
    assert!(broken.is_empty(), "{broken:#?}");
}

/// One value of each TOML type, the integer past every budget.
const EVERY_TOML_TYPE: [&str; 10] = [
    "\"many\"",
    "9223372036854775807",
    "1.5",
    "false",
    "1979-05-27T07:32:00Z",
    "1979-05-27T07:32:00",
    "1979-05-27",
    "07:32:00",
    "[1, \"a\"]",
    "{ a = 1 }",
];

/// CFG-01 (Contract; #1053, resolution #973): a retired setting accepts any
/// value of any type and is ignored, like a setting climon2 does not know:
/// every read is handed what an empty file gives it. The removed toast
/// limits (#115) are two of these cases.
#[test]
fn cfg01_every_retired_setting_is_ignored_whatever_its_value() {
    let empty = effective("").unwrap();
    for entry in registry::retired() {
        for value in EVERY_TOML_TYPE {
            let text = format!("{} = {value}", entry.path);
            assert_eq!(effective(&text).as_ref(), Ok(&empty), "{text}");
        }
    }
}

/// #973: a replaced setting's value is never carried to its replacement.
#[test]
fn a_retired_show_key_hints_leaves_its_replacement_at_its_default() {
    let replaced = registry::retired()
        .iter()
        .find(|entry| entry.path == "monitor.show_key_hints")
        .and_then(|entry| entry.replaced_by);
    assert_eq!(replaced, Some(Replacement::Setting("tui.show_key_hints")));
    let shown = effective("monitor.show_key_hints = false").unwrap();
    assert_eq!(shown["tui"]["show_key_hints"], Value::Bool(true));
}

/// `version` as its release, without an `-rc.N`, in numbers.
fn release(version: &str) -> Option<Vec<u64>> {
    let release = version
        .split_once("-rc.")
        .map_or(version, |(release, _)| release);
    let parts: Option<Vec<u64>> = release.split('.').map(|part| part.parse().ok()).collect();
    parts.filter(|parts| parts.len() == 3)
}

/// What is wrong with `retired` beside `live` in a workspace at `version`:
/// a path both live and retired, a "replaced by" path that is not a live
/// setting, and a "retired in" that is not a release or is later than the
/// workspace's.
fn retired_faults(live: &[Setting], retired: &[Retired], version: &str) -> Vec<String> {
    let live: BTreeSet<&str> = live.iter().map(|setting| setting.path).collect();
    let workspace = release(version).expect("the workspace version is a release");
    let mut faults = Vec::new();
    for entry in retired {
        let path = entry.path;
        if live.contains(path) {
            faults.push(format!("{path} is both live and retired"));
        }
        if let Some(Replacement::Setting(by)) = entry.replaced_by
            && !live.contains(by)
        {
            faults.push(format!(
                "{path} is replaced by {by}, which is not a setting"
            ));
        }
        match release(entry.retired_in) {
            Some(_) if entry.retired_in.contains('-') => faults.push(format!(
                "{path} was retired in {}, not a final release",
                entry.retired_in
            )),
            Some(retired_in) if retired_in > workspace => faults.push(format!(
                "{path} was retired in {}, after {version}",
                entry.retired_in
            )),
            Some(_) => {}
            None => faults.push(format!("{path} was retired in {}", entry.retired_in)),
        }
    }
    faults
}

#[test]
fn every_retired_entry_is_consistent_with_the_registry_and_the_workspace() {
    let version = env!("CARGO_PKG_VERSION");
    let faults = retired_faults(registry::settings(), registry::retired(), version);
    assert!(faults.is_empty(), "{faults:#?}");
    assert_eq!(registry::retired().len(), 5);
}

#[test]
fn a_retired_entry_that_breaks_a_rule_is_a_fault() {
    let live = registry::settings();
    let fine = Retired {
        path: "monitor.gone",
        kind: Kind::Boolean,
        retired_in: "0.1.0",
        replaced_by: Some(Replacement::Setting(live[0].path)),
    };
    let faults = |entry: Retired| retired_faults(live, &[entry], "0.1.0-rc.1");
    assert_eq!(faults(fine), Vec::<String>::new());
    let note = Replacement::Text("a command");
    assert!(
        faults(Retired {
            replaced_by: Some(note),
            ..fine
        })
        .is_empty()
    );
    assert!(
        faults(Retired {
            replaced_by: None,
            ..fine
        })
        .is_empty()
    );
    let broken = [
        Retired {
            path: live[0].path,
            ..fine
        },
        Retired {
            replaced_by: Some(Replacement::Setting("monitor.none")),
            ..fine
        },
        Retired {
            replaced_by: Some(Replacement::Setting("monitor.gone")),
            ..fine
        },
        Retired {
            retired_in: "0.1.1",
            ..fine
        },
        Retired {
            retired_in: "0.2.0",
            ..fine
        },
        Retired {
            retired_in: "1.0.0",
            ..fine
        },
        Retired {
            retired_in: "0.1.0-rc.1",
            ..fine
        },
        Retired {
            retired_in: "0.1",
            ..fine
        },
        Retired {
            retired_in: "next",
            ..fine
        },
    ];
    for entry in broken {
        assert_eq!(faults(entry).len(), 1, "{entry:?}");
    }
    assert!(
        faults(Retired {
            retired_in: "0.0.9",
            ..fine
        })
        .is_empty()
    );
}
