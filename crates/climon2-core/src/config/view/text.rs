//! The settings of a `c2 config` view as `config.toml` text: one block per
//! table, under its live header, each setting's description and allowed
//! values above its line. Values the file sets are written as the file
//! writes them; defaults as the registry holds them.
use super::Found;
use crate::{
    config::registry::{Example, Kind, Setting, SettingDefault, Value as Default},
    layout::RUNTIME_DIRECTORY_MAX,
};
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
        Kind::StatusItems | Kind::WebItems => Place {
            header: None,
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
/// with none. The first theme table starts with what a style is. `folder`
/// is the platform's example runtime folder.
pub(super) fn blocks(settings: &[&Setting], found: &Found, folder: &str) -> Vec<Vec<String>> {
    let mut blocks: Vec<(Option<&str>, Vec<String>)> = Vec::new();
    let mut styled = false;
    for setting in settings {
        let place = place(setting);
        let same = blocks
            .last()
            .is_some_and(|(header, _)| place.header.is_some() && *header == place.header);
        if !same {
            blocks.push((place.header, opened(place.header, &mut styled)));
        }
        let (_, lines) = blocks.last_mut().expect("a block was just pushed");
        lines.extend(setting_lines(setting, place.key, found, folder));
    }
    blocks.into_iter().map(|(_, lines)| lines).collect()
}

/// A block's first lines: its header, and what a style is when it is the
/// first theme table.
fn opened(header: Option<&str>, styled: &mut bool) -> Vec<String> {
    let mut lines: Vec<String> = header.map(|h| format!("[{h}]")).into_iter().collect();
    if !*styled && header.is_some_and(|h| h.starts_with("tui.theme.")) {
        *styled = true;
        lines.push(STYLE.to_owned());
    }
    lines
}

const STYLE: &str = "# A style is { color, bold, inverted, italic, fill, brighten }. A member left out keeps its default.";

fn setting_lines(setting: &Setting, key: &str, found: &Found, folder: &str) -> Vec<String> {
    match setting.default {
        SettingDefault::Value(default) => valued(setting, key, &written(default), found),
        SettingDefault::Unset { meaning, example } => {
            let example = example_value(example, folder);
            unset(setting, key, (meaning, &example), found)
        }
    }
}

/// A setting with a default: live with its default above it when the
/// file sets it, else commented at its default, with the value in use
/// above it when it gave way.
fn valued(setting: &Setting, key: &str, default: &str, found: &Found) -> Vec<String> {
    let mut lines = vec![described(setting)];
    lines.extend(invalid(setting, found));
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
fn unset(
    setting: &Setting,
    key: &str,
    (meaning, example): (&str, &Value),
    found: &Found,
) -> Vec<String> {
    let mut lines = vec![format!("# {}", setting.description)];
    lines.extend(invalid(setting, found));
    match found.value(setting) {
        Some(value) => lines.extend(spelled(setting, key, value)),
        None => {
            lines.push(format!("# Unset: {meaning} Example:"));
            lines.extend(spelled(setting, key, example).map(|line| format!("# {line}")));
        }
    }
    lines
}

/// Why the file's value of `setting` is wrong on its own, if it is.
fn invalid(setting: &Setting, found: &Found) -> Option<String> {
    let reason = found.invalid_reason(setting)?;
    Some(format!("# INVALID: {reason}."))
}

/// A registry example as a TOML value: `folder` for the platform's folder.
fn example_value(example: Example, folder: &str) -> Value {
    let example = match example {
        Example::Toml(example) => example,
        Example::Folder => return Value::String(folder.to_owned()),
    };
    let mut table: toml::Table = format!("example = {example}")
        .parse()
        .expect("a registry example is TOML");
    table
        .remove("example")
        .expect("the example was just written")
}

/// The lines that write `value` for a setting with no default: one
/// `[[...]]` table per status bar item, or the one line of `key`.
fn spelled(setting: &Setting, key: &str, value: &Value) -> impl Iterator<Item = String> {
    let lines = match setting.kind {
        Kind::StatusItems | Kind::WebItems => items(setting.path, value),
        _ => vec![format!("{key} = {value}")],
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

/// `key = value` for each member of the table `value`, each key quoted
/// as TOML needs it.
fn entries(value: &Value) -> Vec<String> {
    let members = value.as_table().into_iter().flatten();
    members
        .map(|(name, member)| {
            let line = toml::Table::from_iter([(name.clone(), member.clone())]).to_string();
            line.trim_end().to_owned()
        })
        .collect()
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

/// What a setting of `kind` may hold, as a sentence; nothing when its
/// value says as much.
pub(super) fn allowed(kind: Kind) -> Option<String> {
    ranged(kind)
        .or_else(|| sized(kind))
        .or_else(|| keyed(kind))
        .or_else(|| coloured(kind))
        .or_else(|| named(kind))
}

fn ranged(kind: Kind) -> Option<String> {
    match kind {
        Kind::Integer { min, max } => Some(format!("{min} to {max}.")),
        Kind::Choice(choices) => Some(format!("{}.", one_of(choices))),
        _ => None,
    }
}

fn sized(kind: Kind) -> Option<String> {
    match kind {
        Kind::Directory => Some(format!(
            "An absolute path of at most {RUNTIME_DIRECTORY_MAX} bytes."
        )),
        Kind::Width { least } => Some(format!("At least {least} cells, or \"1%\" to \"100%\".")),
        _ => None,
    }
}

fn keyed(kind: Kind) -> Option<String> {
    let sentence = match kind {
        Kind::ControlKey => {
            "A Ctrl key: Ctrl+A to Ctrl+Z, Ctrl+[, Ctrl+\\, Ctrl+], Ctrl+^, Ctrl+_ or Ctrl+Space."
        }
        Kind::TakeControlKey => "A Ctrl key, or a key that types one printable character.",
        _ => return None,
    };
    Some(sentence.to_owned())
}

fn coloured(kind: Kind) -> Option<String> {
    match kind {
        Kind::Background => Some(format!("\"auto\", {COLOURS}.")),
        Kind::Color | Kind::Border => Some(format!("Its color: {COLOURS}.")),
        _ => None,
    }
}

fn named(kind: Kind) -> Option<String> {
    match kind {
        Kind::Origins { most } => Some(format!(
            "At most {most} \"https://\" origins: a host name and an optional port, no path."
        )),
        Kind::Hosts => Some("Exact host names, with no wildcard.".to_owned()),
        Kind::Plugin => Some("\"none\", or a transport plugin's name.".to_owned()),
        _ => None,
    }
}

/// `"a" or "b"`, `"a", "b" or "c"`: a choice setting has at least two.
fn one_of(choices: &[&str]) -> String {
    let mut quoted: Vec<String> = choices.iter().map(|choice| quoted(choice)).collect();
    let last = quoted.pop().unwrap_or_default();
    format!("{} or {last}", quoted.join(", "))
}

/// A default as `config.toml` writes it: a style with only its members
/// that are on.
pub(super) fn written(default: Default) -> String {
    match default {
        Default::Style {
            color,
            bold,
            inverted,
            italic,
            fill,
            brighten,
        } => inline(
            color,
            [
                ("bold", bold),
                ("inverted", inverted),
                ("italic", italic),
                ("fill", fill),
                ("brighten", brighten),
            ],
        ),
        Default::Border { color } => inline(color, []),
        plain => toml::Value::try_from(plain)
            .expect("a plain default is a TOML value")
            .to_string(),
    }
}

fn inline<const N: usize>(color: &str, members: [(&str, bool); N]) -> String {
    let on = members.iter().filter(|(_, on)| *on);
    let on: String = on.map(|(name, _)| format!(", {name} = true")).collect();
    format!("{{ color = {}{on} }}", quoted(color))
}
