//! What `c2 config` prints (#1055; resolution #969, with #970 and #973):
//! every setting as one commented `config.toml`, rendered from the config
//! registry in its order. A live line is a value the file sets, with its
//! default above it; a commented line is the default. A limit the file
//! leaves unset that gave way says the value in use and what it fits. The
//! retired settings the file sets, then the settings climon2 does not
//! know, are listed after the settings.
//!
//! A file some read refuses is still shown (#1056): each setting wrong on
//! its own is marked `# INVALID`, and the errors and the commands that
//! refuse the file come last. `--json` is the same view for programs.
//!
//! Rendering is pure: the caller reads the file, or does not for
//! `--defaults`, and prints the text. The configuration guide's settings
//! block is the same text.
pub(super) mod check;
mod file;
mod json;
mod text;

use super::{
    ConfigError, MonitorConfig,
    registry::{self, Replacement, Retired, Setting},
};
use crate::{exit::CLIMON2_ERROR, failure::Failure};
use file::Found;

/// Which settings a view shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shown {
    /// Every setting, with the file's values live.
    Every,
    /// Only the settings the file sets (`--changed`).
    Changed,
    /// Every setting at its default, without reading the file
    /// (`--defaults`).
    Defaults,
}

/// One `c2 config` view.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// The climon2 version printing it.
    pub version: &'a str,
    /// Where `config.toml` is, as the first line names it.
    pub file: &'a str,
    /// A table or a setting to narrow the view to.
    pub path: Option<&'a str>,
    pub shown: Shown,
    pub form: Form,
    /// The monitor's terminal model check, which only the monitor library
    /// can make: its read of the file passes through it.
    pub held: Held,
    /// The platform's example runtime folder, an absolute path, which
    /// `runtime.directory`'s example shows.
    pub folder: &'a str,
}

/// How a view is written.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Form {
    /// A commented `config.toml`.
    Text,
    /// One JSON object (`--json`).
    Json,
}

/// The monitor's check that its limits hold one session's terminal model:
/// the snapshot with the limits it raised, or why they cannot.
pub type Held = fn(MonitorConfig) -> Result<MonitorConfig, ConfigError>;

/// A view, and whether a read refuses the file it shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct View {
    pub text: String,
    /// Some command refuses the file: `c2 config` exits 125.
    pub refused: bool,
}

/// What a path names: a retired setting, or the live settings under it.
enum Chosen {
    Retired(&'static Retired),
    Settings(Vec<&'static Setting>),
}

/// The view `request` asks for of the file `text` (`None` when there is
/// none), or why it cannot be shown. `--defaults` never looks at `text`.
pub fn render(request: &Request<'_>, text: Option<&[u8]>) -> Result<View, Failure> {
    let found = file::read(
        text.filter(|_| request.shown != Shown::Defaults),
        request.held,
    )?;
    let chosen = chosen(request.path)?;
    Ok(View {
        text: written(request, &found, chosen),
        refused: found.refusal().is_some(),
    })
}

/// The view of `chosen`, written as `request` asks.
fn written(request: &Request<'_>, found: &Found, chosen: Chosen) -> String {
    match (request.form, chosen) {
        (Form::Text, Chosen::Retired(retired)) => paged(vec![notice(retired, found)], found),
        (Form::Text, chosen) => page(request, found, shown(request, found, chosen)),
        (Form::Json, chosen) => json::object(request, found, shown(request, found, chosen)),
    }
}

/// What `path` names, or why it names nothing.
fn chosen(path: Option<&str>) -> Result<Chosen, Failure> {
    if let Some(retired) = registry::retired().iter().find(|r| Some(r.path) == path) {
        return Ok(Chosen::Retired(retired));
    }
    let chosen: Vec<&Setting> = registry::settings()
        .iter()
        .filter(|setting| within(setting.path, path))
        .collect();
    match (chosen.is_empty(), path) {
        (true, Some(path)) => Err(Failure::new(CLIMON2_ERROR, not_a_setting(path))),
        _ => Ok(Chosen::Settings(chosen)),
    }
}

/// The settings of `chosen` that `request` shows.
fn shown(request: &Request<'_>, found: &Found, chosen: Chosen) -> Vec<&'static Setting> {
    let Chosen::Settings(chosen) = chosen else {
        return Vec::new();
    };
    chosen
        .into_iter()
        .filter(|setting| request.shown != Shown::Changed || found.is_set(setting.path))
        .collect()
}

/// The header, the `shown` settings, and the lists after them.
fn page(request: &Request<'_>, found: &Found, shown: Vec<&Setting>) -> String {
    let blocks = [header(request, found)]
        .into_iter()
        .chain(text::blocks(&shown, found, request.folder))
        .chain([
            retired_list(found, request.path),
            unknown_list(found, request.path),
        ]);
    paged(blocks.collect(), found)
}

/// `blocks`, then why the file is refused, a blank line between blocks.
fn paged(blocks: Vec<Vec<String>>, found: &Found) -> String {
    let blocks = blocks.into_iter().chain([refused(found)]);
    let blocks: Vec<String> = blocks
        .filter(|block| !block.is_empty())
        .map(|block| block.join("\n"))
        .collect();
    blocks.join("\n\n") + "\n"
}

fn header(request: &Request<'_>, found: &Found) -> Vec<String> {
    let version = request.version;
    match request.shown {
        Shown::Defaults => vec![
            format!("# Every climon2 {version} setting at its default, printed by `c2 config --defaults`."),
            "# To change a setting, remove the `# ` before it and edit its value.".to_owned(),
            "# A later climon2 may have other defaults: run the command again to see them."
                .to_owned(),
        ],
        Shown::Every | Shown::Changed => vec![
            first_line(request, found),
            "# Printed by `c2 config`. This is not your file: your own comments and order are not in it."
                .to_owned(),
            "# A live line is your value; a commented line is the default.".to_owned(),
        ],
    }
}

fn first_line(request: &Request<'_>, found: &Found) -> String {
    let Request { version, file, .. } = request;
    match found.settings_set() {
        Some(count) => format!("# {file} sets {count} of climon2 {version}'s settings."),
        None => format!("# No {file}: every setting is at its default."),
    }
}

/// Whether `candidate` is `path` or lies under it; everything lies under
/// no path.
fn within(candidate: &str, path: Option<&str>) -> bool {
    path.is_none_or(|path| {
        candidate
            .strip_prefix(path)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    })
}

/// The retired settings under `path` that the file sets, in the
/// registry's order.
fn retired_list(found: &Found, path: Option<&str>) -> Vec<String> {
    let rows = retired_set(found, path)
        .map(|retired| (retired.path.to_owned(), Some(since(retired))))
        .collect();
    listed("# In config.toml but no longer used, so ignored:", rows)
}

/// The retired settings under `path` that the file sets, in the
/// registry's order.
fn retired_set<'a>(
    found: &'a Found,
    path: Option<&'a str>,
) -> impl Iterator<Item = &'static Retired> + 'a {
    let retired = registry::retired().iter();
    retired.filter(move |retired| found.sets_retired(retired.path) && within(retired.path, path))
}

/// The paths under `path` that the file has and climon2 does not know.
fn unknown_set<'a>(found: &'a Found, path: Option<&'a str>) -> impl Iterator<Item = &'a str> {
    let unknown = found.unknown().iter().map(String::as_str);
    unknown.filter(move |unknown| within(unknown, path))
}

/// The paths under `path` that the file has and climon2 does not know,
/// each with the nearest setting when one is close.
fn unknown_list(found: &Found, path: Option<&str>) -> Vec<String> {
    let paths = registry::settings().iter().map(|setting| setting.path);
    let paths: Vec<&str> = paths.collect();
    let rows = unknown_set(found, path)
        .map(|unknown| {
            let near = nearest(unknown, &paths).map(|near| format!("did you mean {near}?"));
            (unknown.to_owned(), near)
        })
        .collect();
    listed("# In config.toml but not settings, so ignored:", rows)
}

/// `title` and a row for each path, its note in brackets after it, the
/// notes lined up; nothing when there are no rows.
fn listed(title: &str, rows: Vec<(String, Option<String>)>) -> Vec<String> {
    let width = rows.iter().map(|(path, _)| path.len()).max();
    let Some(width) = width else {
        return Vec::new();
    };
    let rows = rows.into_iter().map(|(path, note)| match note {
        Some(note) => format!("#   {path:width$}    ({note})"),
        None => format!("#   {path}"),
    });
    [title.to_owned()].into_iter().chain(rows).collect()
}

/// Since which release a setting is retired, and what replaced it.
pub(super) fn since(retired: &Retired) -> String {
    let replaced_by = retired.replaced_by.map(|replacement| match replacement {
        Replacement::Setting(text) | Replacement::Text(text) => text,
    });
    since_release(retired.retired_in, replaced_by)
}

/// [`since`], of anything retired in `release`.
pub(super) fn since_release(release: &str, replaced_by: Option<&str>) -> String {
    let replaced = replaced_by.map(|text| format!("; {text} replaced it"));
    format!("since climon2 {release}{}", replaced.unwrap_or_default())
}

/// What `c2 config` says of a retired setting named alone.
fn notice(retired: &Retired, found: &Found) -> Vec<String> {
    let line = format!("# {} is no longer used ({}).", retired.path, since(retired));
    let set = found.sets_retired(retired.path);
    let set = set.then(|| "# config.toml sets it, so it is ignored.".to_owned());
    [line].into_iter().chain(set).collect()
}

/// Each error a read found in the file, then the commands that refuse it;
/// nothing when every read accepts it.
fn refused(found: &Found) -> Vec<String> {
    let Some(refusal) = found.refusal() else {
        return Vec::new();
    };
    let errors = refusal.errors.iter();
    let errors = errors.map(|error| format!("# climon2: error: {error}"));
    let commands = &refusal.commands;
    let verb = ["refuses", "refuse"][usize::from(commands.len() > 1)];
    let listed = commands.join(", ");
    let named = match listed.rsplit_once(", ") {
        Some((rest, last)) => format!("{rest} and {last}"),
        None => listed,
    };
    errors
        .chain([format!("# {named} {verb} this file.")])
        .collect()
}

/// The refusal of a path that is no setting and no table, with the
/// nearest that is, if one is close.
pub(super) fn not_a_setting(path: &str) -> String {
    let mut tables: Vec<&str> = Vec::new();
    for setting in registry::settings() {
        let mut rest = setting.path;
        tables.push(rest);
        while let Some((table, _)) = rest.rsplit_once('.') {
            tables.push(table);
            rest = table;
        }
    }
    let near = nearest(path, &tables).map(|near| format!(" Did you mean {near}?"));
    format!("{path} is not a setting.{}", near.unwrap_or_default())
}

/// The candidate nearest `word`, if it is a few typing mistakes away.
fn nearest<'a>(word: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let most = (word.len() / 5).max(2);
    candidates
        .iter()
        .map(|candidate| (strsim::levenshtein(word, candidate), *candidate))
        .filter(|(distance, _)| *distance <= most)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate)
}

/// A default as `config.toml` writes it, for `c2 config set` and `unset`
/// (#1058).
pub(super) fn default_text(default: registry::Value) -> String {
    text::written(default)
}
