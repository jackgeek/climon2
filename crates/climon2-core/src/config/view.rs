//! What `c2 config` prints (#1055; resolution #969, with #970 and #973):
//! every setting as one commented `config.toml`, rendered from the config
//! registry in its order. A live line is a value the file sets, with its
//! default above it; a commented line is the default. A limit the file
//! leaves unset that gave way says the value in use and what it fits. The
//! retired settings the file sets, then the settings climon2 does not
//! know, are listed after the settings.
//!
//! Rendering is pure: the caller reads the file, or does not for
//! `--defaults`, and prints the text. The configuration guide's settings
//! block is the same text.
mod file;
mod text;

use super::registry::{self, Replacement, Retired, Setting};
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
}

/// The view `request` asks for of the file `text` (`None` when there is
/// none), or why it cannot be shown. `--defaults` never looks at `text`.
pub fn render(request: &Request<'_>, text: Option<&[u8]>) -> Result<String, String> {
    let found = match request.shown {
        Shown::Defaults => Found::default(),
        Shown::Every | Shown::Changed => file::read(text)?,
    };
    match request.path {
        Some(path) => narrowed(request, &found, path),
        None => Ok(page(request, &found, registry::settings().iter().collect())),
    }
}

/// The view of `path` alone: a retired setting's notice, or the settings
/// under it, or why there are none.
fn narrowed(request: &Request<'_>, found: &Found, path: &str) -> Result<String, String> {
    if let Some(retired) = registry::retired().iter().find(|r| r.path == path) {
        return Ok(notice(retired, found));
    }
    let chosen: Vec<&Setting> = registry::settings()
        .iter()
        .filter(|setting| within(setting.path, Some(path)))
        .collect();
    if chosen.is_empty() {
        return Err(not_a_setting(path));
    }
    Ok(page(request, found, chosen))
}

/// The header, the `chosen` settings `request` shows, and the lists after
/// them, a blank line between blocks.
fn page(request: &Request<'_>, found: &Found, chosen: Vec<&Setting>) -> String {
    let shown: Vec<&Setting> = chosen
        .into_iter()
        .filter(|setting| request.shown != Shown::Changed || found.is_set(setting.path))
        .collect();
    let blocks = [header(request, found)]
        .into_iter()
        .chain(text::blocks(&shown, found))
        .chain([
            retired_list(found, request.path),
            unknown_list(found, request.path),
        ]);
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
    let rows = registry::retired()
        .iter()
        .filter(|retired| found.sets_retired(retired.path) && within(retired.path, path))
        .map(|retired| (retired.path.to_owned(), Some(since(retired))))
        .collect();
    listed("# In config.toml but no longer used, so ignored:", rows)
}

/// The paths under `path` that the file has and climon2 does not know,
/// each with the nearest setting when one is close.
fn unknown_list(found: &Found, path: Option<&str>) -> Vec<String> {
    let paths = registry::settings().iter().map(|setting| setting.path);
    let paths: Vec<&str> = paths.collect();
    let rows = found
        .unknown()
        .iter()
        .filter(|unknown| within(unknown, path))
        .map(|unknown| {
            let near = nearest(unknown, &paths).map(|near| format!("did you mean {near}?"));
            (unknown.clone(), near)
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
fn since(retired: &Retired) -> String {
    let release = format!("since climon2 {}", retired.retired_in);
    match retired.replaced_by {
        Some(Replacement::Setting(text) | Replacement::Text(text)) => {
            format!("{release}; {text} replaced it")
        }
        None => release,
    }
}

/// What `c2 config` says of a retired setting named alone.
fn notice(retired: &Retired, found: &Found) -> String {
    let mut lines = format!(
        "# {} is no longer used ({}).\n",
        retired.path,
        since(retired)
    );
    if found.sets_retired(retired.path) {
        lines += "# config.toml sets it, so it is ignored.\n";
    }
    lines
}

/// The refusal of a path that is no setting and no table, with the
/// nearest that is, if one is close.
fn not_a_setting(path: &str) -> String {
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
