//! `tui.status_bar.items`: what the status drawer and the status bar show,
//! in what order and how wide (docs/for-humans/behaviour/monitor/chrome.md,
//! "Choosing the items"). Entries are counted from 1 in its errors.
use super::{Section, Width};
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

/// The entries `status_bar` lists, or `None` when it lists none.
pub(super) fn read(status_bar: &Section<'_>) -> Result<Option<Vec<StatusItem>>, String> {
    let Some(items) = status_bar.get("items") else {
        return Ok(None);
    };
    let path = status_bar.path("items");
    let Value::Array(entries) = items else {
        return Err(format!("{path} must be a list of tables"));
    };
    let mut read: Vec<StatusItem> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let entry = Section::root(&format!("{path}[{}]", index + 1), Some(entry))?;
        let item = kind(&entry)?;
        if read.iter().any(|earlier| earlier.item == item) {
            let name = entry
                .get("item")
                .map(ToString::to_string)
                .unwrap_or_default();
            return Err(format!("{}: {name} is listed twice", entry.path("item")));
        }
        let width = match entry.get("width") {
            Some(_) => Some(Width::read(&entry, "width", 1, Width::Cells(1))?),
            None => None,
        };
        read.push(StatusItem { item, width });
    }
    Ok(Some(read))
}

fn kind(entry: &Section<'_>) -> Result<StatusItemKind, String> {
    let names: Vec<&str> = KINDS.iter().map(|(name, _)| *name).collect();
    let refusal = format!("must be one of {}", names.join(", "));
    let missing = || format!("{} {refusal}", entry.path("item"));
    entry.get("item").ok_or_else(missing)?;
    entry.choice("item", &KINDS, StatusItemKind::Status, &refusal)
}
