//! A plugin's options (#977): what its user wrote in its options file,
//! `transport-<name>.toml` in the climon2 home, handed to it in `start` as
//! one JSON object. A host reads every options file once, when it starts,
//! and opens none again. Nothing here creates or changes a file, and
//! nothing but an options file is ever read into a [`Snapshot`]: no part of
//! `config.toml` and nothing else of the home.
use crate::{NotLoaded, toml_file};
use climon2_core::{layout::HomeLayout, plugin::PluginName};
use serde::Serialize;
use serde_json::{Map, Number, Value};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs, io,
    path::Path,
};

const PREFIX: &str = "transport-";
const SUFFIX: &str = ".toml";

/// The largest whole number JSON carries exactly, either side of zero.
const LARGEST_WHOLE: u64 = 1 << 53;

/// The options file's name for the plugin `name` (#977, item 1).
pub(crate) fn file_name(name: &PluginName) -> String {
    format!("{PREFIX}{name}{SUFFIX}")
}

/// One plugin's options as `start` carries them: the whole of its options
/// file, and empty when there is none. The host never reads into them; the
/// plugin is their only judge.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Options(Map<String, Value>);

/// Every options file of a climon2 home as it was when a host started
/// (#977, items 7 and 8). Each start and restart of a plugin in that host
/// gets what is here, whatever has been written to the home since.
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// Each file that was there, by its plugin, or `None` for one that
    /// cannot be handed over. No map at all when the home could not be
    /// listed.
    files: Option<BTreeMap<PluginName, Option<Options>>>,
}

impl Snapshot {
    /// Reads the options files in `home`, each once.
    pub fn take(home: &HomeLayout) -> Self {
        let root = home.root();
        let read = |name: PluginName| {
            let options = read(&root.join(file_name(&name)));
            (name, options)
        };
        let named = named(root).ok();
        Self {
            files: named.map(|names| names.into_iter().map(read).collect()),
        }
    }

    /// The options to start the plugin `name` with. It is part of the
    /// check before every start, after [`crate::Places::load`]: a plugin
    /// whose options cannot be handed over whole and exact is not started.
    pub fn of(&self, name: &PluginName) -> Result<Options, NotLoaded> {
        let read = self.files.as_ref().map(|files| files.get(name));
        let options = match read {
            Some(None) => Some(Options::default()),
            Some(Some(file)) => file.clone(),
            None => None,
        };
        options.ok_or_else(|| NotLoaded::BadOptions(name.clone()))
    }
}

/// The plugins that may have an options file in the folder `root`. A file
/// system that does not tell upper case from lower finds a file whatever
/// the case of its name, so the case is not looked at here either: the
/// file itself is opened by its one name.
fn named(root: &Path) -> io::Result<Vec<PluginName>> {
    let files = listed(root)?;
    Ok(files.iter().filter_map(|file| owner(file)).collect())
}

/// The name of everything in the folder `root`. A folder that is not
/// there holds nothing.
fn listed(root: &Path) -> io::Result<Vec<OsString>> {
    match fs::read_dir(root) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        entries => entries?
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect(),
    }
}

/// The plugin whose options file a file called `file` may be.
fn owner(file: &OsStr) -> Option<PluginName> {
    let file = file.to_string_lossy().to_ascii_lowercase();
    let name = file.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    PluginName::parse(name)
}

/// What the options file at `path` says, with no file read as no options.
/// `None` is a file that cannot be handed over: unreadable, over its cap,
/// not valid TOML, or holding a value JSON cannot carry exactly.
fn read(path: &Path) -> Option<Options> {
    let Some(text) = toml_file::text(path).ok()? else {
        return Some(Options::default());
    };
    let table: toml::Table = toml::from_str(&text).ok()?;
    object(table).map(Options)
}

fn object(table: toml::Table) -> Option<Map<String, Value>> {
    let exact = |(key, value)| Some((key, exact(value)?));
    table.into_iter().map(exact).collect()
}

/// `value` in JSON, if JSON carries it exactly.
fn exact(value: toml::Value) -> Option<Value> {
    match value {
        toml::Value::Array(items) => {
            let items: Option<Vec<Value>> = items.into_iter().map(exact).collect();
            items.map(Value::Array)
        }
        toml::Value::Table(table) => object(table).map(Value::Object),
        single => plain(single),
    }
}

/// A value that holds no other. A date or a time has no JSON form.
fn plain(value: toml::Value) -> Option<Value> {
    match value {
        toml::Value::String(text) => Some(Value::String(text)),
        toml::Value::Boolean(flag) => Some(Value::Bool(flag)),
        number => exact_number(&number),
    }
}

/// A number JSON carries exactly: a whole one within 2^53 either side of
/// zero, or any other that is finite.
fn exact_number(value: &toml::Value) -> Option<Value> {
    match *value {
        toml::Value::Integer(whole) if whole.unsigned_abs() <= LARGEST_WHOLE => {
            Some(Value::from(whole))
        }
        toml::Value::Float(number) => Number::from_f64(number).map(Value::Number),
        _ => None,
    }
}
