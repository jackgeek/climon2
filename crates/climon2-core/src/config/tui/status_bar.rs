//! `tui.status_bar.items`: what the status drawer and the status bar show,
//! in what order and how wide (docs/for-humans/behaviour/monitor/chrome.md,
//! "Choosing the items"). Entries are counted from 1 in its errors.
use super::{Section, Width, report::named};
use serde_json::json;
use toml::Value;

/// What a status bar entry shows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StatusItemKind {
    Status,
    Control,
    KeyMode,
    Error,
    Links,
    /// The session's name and title.
    Label,
    PaletteHint,
}

const KINDS: [(&str, StatusItemKind); 7] = [
    ("status", StatusItemKind::Status),
    ("control", StatusItemKind::Control),
    ("key_mode", StatusItemKind::KeyMode),
    ("error", StatusItemKind::Error),
    ("links", StatusItemKind::Links),
    ("label", StatusItemKind::Label),
    ("palette_hint", StatusItemKind::PaletteHint),
];

/// One entry: an item and, if set, the exact width it takes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StatusItem {
    pub item: StatusItemKind,
    pub width: Option<Width>,
}

impl StatusItem {
    /// The entry as the file writes it; `width` only when it is set.
    pub(super) fn report(&self) -> serde_json::Value {
        let Self { item, width } = self;
        let mut entry = json!({ "item": named(&KINDS, *item) });
        if let Some(width) = width {
            entry["width"] = width.report();
        }
        entry
    }
}

/// The entries `status_bar` lists, or `None` when it lists none.
pub(super) fn read(status_bar: &Section<'_>) -> Result<Option<Vec<StatusItem>>, String> {
    let items = status_bar.get("items");
    items
        .map(|items| list(&status_bar.path("items"), items))
        .transpose()
}

/// The items `items` at `path` lists.
fn list(path: &str, items: &Value) -> Result<Vec<StatusItem>, String> {
    let entries = items
        .as_array()
        .ok_or_else(|| format!("{path} must be a list of tables"))?;
    let mut read: Vec<StatusItem> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let entry = Section::root(&format!("{path}[{}]", index + 1), Some(entry))?;
        read.push(listed(&entry, &read)?);
    }
    Ok(read)
}

/// The item `entry` lists, after the `earlier` ones.
fn listed(entry: &Section<'_>, earlier: &[StatusItem]) -> Result<StatusItem, String> {
    let item = kind(entry)?;
    if earlier.iter().any(|listed| listed.item == item) {
        let name = entry
            .get("item")
            .map(ToString::to_string)
            .unwrap_or_default();
        return Err(format!("{}: {name} is listed twice", entry.path("item")));
    }
    let width = entry
        .get("width")
        .map(|_| Width::read(entry, "width", 1, Width::Cells(1)));
    Ok(StatusItem {
        item,
        width: width.transpose()?,
    })
}

fn kind(entry: &Section<'_>) -> Result<StatusItemKind, String> {
    let names: Vec<&str> = KINDS.iter().map(|(name, _)| *name).collect();
    let refusal = format!("must be one of {}", names.join(", "));
    let missing = || format!("{} {refusal}", entry.path("item"));
    entry.get("item").ok_or_else(missing)?;
    entry.choice("item", &KINDS, StatusItemKind::Status, &refusal)
}
