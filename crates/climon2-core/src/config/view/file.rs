//! What a `config.toml` holds, as `c2 config` shows it: the settings it
//! sets with the values it writes, the retired settings it sets, the paths
//! climon2 does not know, and how the limits it leaves unset gave way;
//! and, when a read refuses it, why, and which settings are wrong on their
//! own.
use super::{
    Held,
    check::{self, Refusal},
};
use crate::{
    config::{
        Fitted, document,
        registry::{self, Setting},
    },
    exit::CLIMON2_ERROR,
    failure::{Failure, Hint},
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
    refusal: Option<Refusal>,
    /// Why each setting wrong on its own is, by its path.
    invalid: BTreeMap<&'static str, String>,
}

/// What a file that is not TOML says after its error.
const UNSHOWN: &str =
    "Its settings cannot be shown. 'c2 config --defaults' still prints every default.";

/// `text` as `c2 config` shows it, or why it is not TOML.
pub(super) fn read(text: Option<&[u8]>, held: Held) -> Result<Found, Failure> {
    let Some(text) = text else {
        return Ok(Found::default());
    };
    let table = document(text).map_err(|error| {
        Failure::new(CLIMON2_ERROR, error).hinted(Hint::new(UNSHOWN.to_owned()))
    })?;
    let reads = check::reads(text, held);
    let fitted = reads.fitted.into_iter();
    let mut found = Found {
        exists: true,
        fitted: fitted.map(|fitted| (fitted.path.clone(), fitted)).collect(),
        refusal: reads.refusal,
        ..Found::default()
    };
    found.walk(&table, None);
    if found.refusal.is_some() {
        found.invalid = found.invalid(held);
    }
    Ok(found)
}

impl Found {
    /// Each setting the file sets that is wrong on its own, with why.
    fn invalid(&self, held: Held) -> BTreeMap<&'static str, String> {
        let set = self.set.iter();
        let wrong = set.filter_map(|(path, value)| Some((*path, check::alone(path, value, held)?)));
        wrong.collect()
    }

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

    /// Why some reads refuse the file, if any do.
    pub(super) fn refusal(&self) -> Option<&Refusal> {
        self.refusal.as_ref()
    }

    /// Why `setting`'s value is wrong on its own, if it is.
    pub(super) fn invalid_reason(&self, setting: &Setting) -> Option<&str> {
        self.invalid.get(setting.path).map(String::as_str)
    }

    /// How the limit at `path` gave way, if it did.
    pub(super) fn fitted(&self, path: &str) -> Option<&Fitted> {
        self.fitted.get(path)
    }
}
