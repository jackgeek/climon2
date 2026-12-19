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

/// One entry: an item and, if set, the exact width it takes, in the unit
/// `W` of its list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Listed<W> {
    pub item: StatusItemKind,
    pub width: Option<W>,
}

/// An entry of `tui.status_bar.items`: its width in cells.
pub type StatusItem = Listed<Width>;

impl<W: Copy> Listed<W> {
    /// The entry as the file writes it, its width as `width` writes it;
    /// `width` only when it is set.
    pub(in crate::config) fn report_with(
        &self,
        width: fn(W) -> serde_json::Value,
    ) -> serde_json::Value {
        let Self { item, width: set } = self;
        let mut entry = json!({ "item": named(&KINDS, *item) });
        if let Some(set) = set {
            entry["width"] = width(*set);
        }
        entry
    }
}

impl StatusItem {
    /// The entry as the file writes it; `width` only when it is set.
    pub(super) fn report(&self) -> serde_json::Value {
        self.report_with(Width::report)
    }
}

/// The entries `status_bar` lists, or `None` when it lists none.
pub(super) fn read(status_bar: &Section<'_>) -> Result<Option<Vec<StatusItem>>, String> {
    listed_items(status_bar, cells)
}

/// The `width` of the item `entry`, in cells.
fn cells(entry: &Section<'_>) -> Result<Width, String> {
    let width = entry.get("width").and_then(|value| Width::of(value, 1));
    width.ok_or_else(|| {
        let path = entry.path("width");
        format!("{path} must be 1 to 65535 cells or \"1%\" to \"100%\"")
    })
}

/// The entries the `items` of `section` lists, each width read by
/// `width`, or `None` when it lists none.
pub(in crate::config) fn listed_items<W>(
    section: &Section<'_>,
    width: fn(&Section<'_>) -> Result<W, String>,
) -> Result<Option<Vec<Listed<W>>>, String> {
    let items = section.get("items");
    items
        .map(|items| list(&section.path("items"), items, width))
        .transpose()
}

/// The items `items` at `path` lists.
fn list<W>(
    path: &str,
    items: &Value,
    width: fn(&Section<'_>) -> Result<W, String>,
) -> Result<Vec<Listed<W>>, String> {
    let entries = items
        .as_array()
        .ok_or_else(|| format!("{path} must be a list of tables"))?;
    let mut read: Vec<Listed<W>> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let entry = Section::root(&format!("{path}[{}]", index + 1), Some(entry))?;
        read.push(widened(&entry, &read, width)?);
    }
    Ok(read)
}

/// The entry `entry` lists, after the `earlier` ones, its width read by
/// `width`.
fn widened<W>(
    entry: &Section<'_>,
    earlier: &[Listed<W>],
    width: fn(&Section<'_>) -> Result<W, String>,
) -> Result<Listed<W>, String> {
    let item = listed(entry, earlier)?;
    let width = entry.get("width").map(|_| width(entry)).transpose()?;
    Ok(Listed { item, width })
}

/// The item `entry` lists, after the `earlier` ones.
fn listed<W>(entry: &Section<'_>, earlier: &[Listed<W>]) -> Result<StatusItemKind, String> {
    let item = kind(entry)?;
    if earlier.iter().any(|listed| listed.item == item) {
        let name = entry
            .get("item")
            .map(ToString::to_string)
            .unwrap_or_default();
        return Err(format!("{}: {name} is listed twice", entry.path("item")));
    }
    Ok(item)
}

fn kind(entry: &Section<'_>) -> Result<StatusItemKind, String> {
    let names: Vec<&str> = KINDS.iter().map(|(name, _)| *name).collect();
    let refusal = format!("must be one of {}", names.join(", "));
    let missing = || format!("{} {refusal}", entry.path("item"));
    entry.get("item").ok_or_else(missing)?;
    entry.choice("item", &KINDS, StatusItemKind::Status, &refusal)
}
