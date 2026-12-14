//! The settings of a `c2 config` view as `config.toml` text: one block per
//! table, under its live header, each setting's description and allowed
//! values above its line. Values the file sets are written as the file
//! writes them; defaults as the registry holds them.
use super::Found;
use crate::config::registry::{Kind, Setting, SettingDefault, Value as Default};
use toml::Value;

/// Tables whose deeper settings are written with dotted keys under their
/// header, as each holds only one or two of them.
const DOTTED: [&str; 2] = ["tui.chrome_dimensions.session_drawer", "tui.toast"];

/// Where a setting sits: under a header, or alone, and by what key.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    header: Option<&'static str>,
    key: &'static str,
}

fn place(setting: &Setting) -> Place {
    let path = setting.path;
    match setting.kind {
        Kind::StatusItems => Place {
            header: None,
            key: path,
        },
        Kind::KeyBindings => Place {
            header: Some(path),
            key: path,
        },
        _ => {
            let dotted = DOTTED.iter().find(|table| super::within(path, Some(table)));
            let header = dotted.copied().unwrap_or_else(|| parent(path));
            Place {
                header: Some(header),
                key: &path[header.len() + 1..],
            }
        }
    }
}

/// `path` without its last part.
fn parent(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |(table, _)| table)
}

/// `settings` in blocks: a new one for each header, and for a setting
/// with none. The first theme table starts with what a style is.
pub(super) fn blocks(settings: &[&Setting], found: &Found) -> Vec<Vec<String>> {
    let mut blocks: Vec<(Option<&str>, Vec<String>)> = Vec::new();
    let mut styled = false;
    for setting in settings {
        let place = place(setting);
        let same = blocks
            .last()
            .is_some_and(|(header, _)| place.header.is_some() && *header == place.header);
        if !same {
            let mut lines: Vec<String> =
                place.header.map(|h| format!("[{h}]")).into_iter().collect();
            if !styled && place.header.is_some_and(|h| h.starts_with("tui.theme.")) {
                styled = true;
                lines.push(STYLE.to_owned());
            }
            blocks.push((place.header, lines));
        }
        let (_, lines) = blocks.last_mut().expect("a block was just pushed");
        lines.extend(setting_lines(setting, place.key, found));
    }
    blocks.into_iter().map(|(_, lines)| lines).collect()
}

const STYLE: &str =
    "# A style is { color, bold, inverted, italic }. A member left out keeps its default.";

fn setting_lines(setting: &Setting, key: &str, found: &Found) -> Vec<String> {
    match setting.default {
        SettingDefault::Value(default) => valued(setting, key, &written(default), found),
        SettingDefault::Unset { meaning, example } => unset(setting, meaning, example, found),
    }
}

/// A setting with a default: live with its default above it when the
/// file sets it, else commented at its default, with the value in use
/// above it when it gave way.
fn valued(setting: &Setting, key: &str, default: &str, found: &Found) -> Vec<String> {
    let mut lines = vec![described(setting)];
    match (found.value(setting), found.fitted(setting.path)) {
        (Some(value), _) => {
            lines.push(format!("# Default: {default}"));
            lines.push(format!("{key} = {value}"));
        }
        (None, fitted) => {
            lines.extend(fitted.map(|f| format!("# In use: {}, to fit {}.", f.value, f.fits)));
            lines.push(format!("# {key} = {default}"));
        }
    }
    lines
}

/// A setting with no single default: live when the file sets it, else
/// what leaving it unset does and a commented example.
fn unset(setting: &Setting, meaning: &str, example: &str, found: &Found) -> Vec<String> {
    let mut lines = vec![format!("# {}", setting.description)];
    match found.value(setting) {
        Some(value) => lines.extend(spelled(setting, value)),
        None => {
            lines.push(format!("# Unset: {meaning} Example:"));
            let example = example_value(example);
            lines.extend(spelled(setting, &example).map(|line| format!("# {line}")));
        }
    }
    lines
}

/// A registry example, written as a TOML value, read.
fn example_value(example: &str) -> Value {
    let mut table: toml::Table = format!("example = {example}")
        .parse()
        .expect("a registry example is TOML");
    table
        .remove("example")
        .expect("the example was just written")
}

/// The lines that write `value` for a setting with no default: one
/// `[[...]]` table per status bar item, or one line per command ID.
fn spelled(setting: &Setting, value: &Value) -> impl Iterator<Item = String> {
    let lines = match setting.kind {
        Kind::StatusItems => items(setting.path, value),
        _ => entries(value),
    };
    lines.into_iter()
}

fn items(path: &str, value: &Value) -> Vec<String> {
    let items = value.as_array().map(Vec::as_slice).unwrap_or_default();
    if items.is_empty() {
        let (table, key) = path.rsplit_once('.').unwrap_or_default();
        return vec![format!("[{table}]"), format!("{key} = []")];
    }
    let tables = items.iter().map(|item| {
        let header = format!("[[{path}]]");
        [header].into_iter().chain(entries(item))
    });
    tables.flatten().collect()
}

/// `key = value` for each member of the table `value`.
fn entries(value: &Value) -> Vec<String> {
    let members = value.as_table().into_iter().flatten();
    members
        .map(|(name, member)| format!("{} = {member}", key(name)))
        .collect()
}

/// `name` as a TOML key: bare when it can be, quoted otherwise.
fn key(name: &str) -> String {
    let bare = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if !name.is_empty() && name.chars().all(bare) {
        name.to_owned()
    } else {
        quoted(name)
    }
}

fn quoted(text: &str) -> String {
    Value::String(text.to_owned()).to_string()
}

/// The description, then the allowed values when they say more than the
/// value does.
fn described(setting: &Setting) -> String {
    match allowed(setting.kind) {
        Some(allowed) => format!("# {} {allowed}", setting.description),
        None => format!("# {}", setting.description),
    }
}

const COLOURS: &str = "a colour name, \"color(N)\" or \"#rrggbb\"";

/// What a setting of `kind` may hold, as a sentence.
fn allowed(kind: Kind) -> Option<String> {
    match kind {
        Kind::Integer { min, max } => Some(format!("{min} to {max}.")),
        Kind::Choice(choices) => Some(format!("{}.", one_of(choices))),
        Kind::ControlKey => Some(
            "A Ctrl key: Ctrl+A to Ctrl+Z, Ctrl+[, Ctrl+\\, Ctrl+], Ctrl+^, Ctrl+_ or Ctrl+Space."
                .to_owned(),
        ),
        Kind::TakeControlKey => {
            Some("A Ctrl key, or a key that types one printable character.".to_owned())
        }
        Kind::Width { least } => Some(format!("At least {least} cells, or \"1%\" to \"100%\".")),
        Kind::Color => Some(format!("{}.", capitalised(COLOURS))),
        Kind::Background => Some(format!("\"auto\", {COLOURS}.")),
        Kind::Border => Some(format!("Only its color: {COLOURS}.")),
        Kind::Boolean | Kind::Style | Kind::StatusItems | Kind::KeyBindings => None,
    }
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// `"a"`, `"a" or "b"`, `"a", "b" or "c"`.
fn one_of(choices: &[&str]) -> String {
    let quoted: Vec<String> = choices.iter().map(|choice| quoted(choice)).collect();
    match quoted.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// A default as `config.toml` writes it: a style with only its members
/// that are on.
fn written(default: Default) -> String {
    match default {
        Default::Integer(number) => number.to_string(),
        Default::Boolean(on) => on.to_string(),
        Default::Text(text) => quoted(text),
        Default::Style {
            color,
            bold,
            inverted,
            italic,
        } => inline(
            color,
            [("bold", bold), ("inverted", inverted), ("italic", italic)],
        ),
        Default::Border { color } => inline(color, []),
    }
}

fn inline<const N: usize>(color: &str, members: [(&str, bool); N]) -> String {
    let on = members.iter().filter(|(_, on)| *on);
    let on: String = on.map(|(name, _)| format!(", {name} = true")).collect();
    format!("{{ color = {}{on} }}", quoted(color))
}
