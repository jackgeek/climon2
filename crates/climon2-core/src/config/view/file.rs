//! What a `config.toml` holds, as `c2 config` shows it: the settings it
//! sets with the values it writes, the retired settings it sets, the paths
//! climon2 does not know, and how the limits it leaves unset gave way. The
//! real loader reads it first, so a file it refuses is refused here too.
use crate::config::{
    ExecConfig, Fitted, MonitorConfig, RelayConfig, document,
    registry::{self, Setting},
};
use std::collections::{BTreeMap, BTreeSet};
use toml::{Table, Value};

/// A file as `c2 config` shows it; the default is no file.
#[derive(Debug, Default)]
pub(super) struct Found {
    exists: bool,
    set: BTreeMap<&'static str, Value>,
    retired: BTreeSet<String>,
    unknown: Vec<String>,
    fitted: BTreeMap<String, Fitted>,
}

/// `text` as `c2 config` shows it, or the loader's refusal of it.
pub(super) fn read(text: Option<&[u8]>) -> Result<Found, String> {
    let Some(text) = text else {
        return Ok(Found::default());
    };
    let table = document(text).map_err(|error| error.to_string())?;
    let mut found = Found {
        exists: true,
        fitted: fitted(text)?,
        ..Found::default()
    };
    found.walk(&table, None);
    Ok(found)
}

/// Each limit `text` leaves unset that gave way, by its path, once every
/// read of the file accepts it.
fn fitted(text: &[u8]) -> Result<BTreeMap<String, Fitted>, String> {
    let refused = |error: crate::config::ConfigError| error.to_string();
    ExecConfig::parse(text).map_err(refused)?;
    let monitor = MonitorConfig::parse(text).map_err(refused)?;
    let relay = RelayConfig::parse(text).map_err(refused)?;
    let moves = monitor.settings().limits.fitted().into_iter();
    let moves = moves.chain(relay.limits.fitted());
    Ok(moves.map(|fitted| (fitted.path.clone(), fitted)).collect())
}

impl Found {
    /// Files every key of `table`, which is at `prefix`.
    fn walk(&mut self, table: &Table, prefix: Option<&str>) {
        for (key, value) in table {
            let path = prefix.map_or_else(|| key.clone(), |prefix| format!("{prefix}.{key}"));
            self.file(path, value);
        }
    }

    /// Files `value` at `path`: a setting, a retired setting, a table to
    /// walk into, or something climon2 does not know.
    fn file(&mut self, path: String, value: &Value) {
        if let Some(setting) = registry::find(&path) {
            self.set.insert(setting.path, value.clone());
        } else if registry::retired()
            .iter()
            .any(|retired| retired.path == path)
        {
            self.retired.insert(path);
        } else if let Some(table) = value.as_table().filter(|table| !table.is_empty()) {
            self.walk(table, Some(&path));
        } else {
            self.unknown.push(path);
        }
    }

    /// How many settings the file sets, or `None` when there is no file.
    pub(super) fn settings_set(&self) -> Option<usize> {
        self.exists.then_some(self.set.len())
    }

    pub(super) fn is_set(&self, path: &str) -> bool {
        self.set.contains_key(path)
    }

    /// The value the file writes for `setting`, if it sets it.
    pub(super) fn value(&self, setting: &Setting) -> Option<&Value> {
        self.set.get(setting.path)
    }

    pub(super) fn sets_retired(&self, path: &str) -> bool {
        self.retired.contains(path)
    }

    pub(super) fn unknown(&self) -> &[String] {
        &self.unknown
    }

    /// How the limit at `path` gave way, if it did.
    pub(super) fn fitted(&self, path: &str) -> Option<&Fitted> {
        self.fitted.get(path)
    }
}
