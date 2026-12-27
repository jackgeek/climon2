//! `c2 plugin`: its verb `list` is here, `options` and `check` below it.
//!
//! `c2 plugin list` (#2388): one row per reserved name and per file in the
//! home's `plugins` folder. It only reads, as `c2 config` does: it runs no
//! home owner check, starts no plugin, and creates neither the home, its
//! log nor the `plugins` folder.
pub mod check;
mod options;

use crate::{
    Error,
    list::{escaped, prefix, widths},
};
use climon2_core::{
    cli::PluginArgs,
    config::ConfigSource,
    exit::CLIMON2_ERROR,
    layout::HomeLayout,
    pairing::{self, Pairings, Relay},
    plugin::{PluginKind, PluginName},
};
use climon2_platform::{home, key_storage::KeyStore};
use climon2_plugin_host::{
    Found, Listed, Metadata, NeverRun, NotLoaded, Origin, Places, Role, Uses,
};
use serde_json::{Value, json};
use std::{io, path::PathBuf};

/// The kind of every plugin there is today (#977, item 25).
const KIND: &str = PluginKind::Transport.as_str();
const HEADERS: [&str; 7] = [
    "NAME", "KIND", "FROM", "SUPPORTS", "CHECK", "USED BY", "OPTIONS",
];

pub fn run(asked: &PluginArgs) -> Result<u32, Error> {
    match asked {
        PluginArgs::List { json } => list(*json),
        PluginArgs::Options { kind, name } => options::print(kind, name),
        PluginArgs::Check {
            kind,
            name,
            deadlines,
            live,
        } => check::run(kind, name, *deadlines, live.as_ref()),
    }
}

/// The kind and the name two words say, or which of them says none.
fn named(kind: &str, name: &str) -> Result<(PluginKind, PluginName), Error> {
    let kind = PluginKind::parse(kind).ok_or_else(|| unknown_kind(kind))?;
    let unnamed = || failed(format!("'{name}' is not a plugin name"));
    Ok((kind, PluginName::parse(name).ok_or_else(unnamed)?))
}

fn unknown_kind(word: &str) -> Error {
    let known = PluginKind::ALL.map(PluginKind::as_str).join(", ");
    failed(format!(
        "unknown plugin kind '{word}'; the known kinds are: {known}"
    ))
}

fn failed(sentence: String) -> Error {
    Error::new(CLIMON2_ERROR, sentence)
}

fn list(as_json: bool) -> Result<u32, Error> {
    let home = home::named()?;
    let uses = uses(&home)?;
    let listed = places(&home)?.list()?;
    let rows: Vec<Row> = listed.into_iter().map(|row| Row::of(row, &uses)).collect();
    print!("{}", [table, as_objects][usize::from(as_json)](&rows));
    Ok(0)
}

/// What names each plugin: the settings of `config.toml` and the records
/// of the relays the home's hub monitors remember. Those that cannot be read
/// cost the list nothing but their uses, which a warning says are missing.
fn uses(home: &HomeLayout) -> Result<Uses, Error> {
    let config = ConfigSource::read(home).and_then(|source| source.table());
    let uses = Uses::of_config(&config.map_err(|error| Error::new(CLIMON2_ERROR, error))?);
    let relays = relays(home).unwrap_or_else(|error| {
        eprintln!("climon2: warning: the relays that use a plugin are not shown: {error}");
        Pairings::default()
    });
    Ok(uses.and_relays(relays.records()))
}

/// The relays the home's hub monitors remember, whose records may each
/// name a plugin (#2399): none, and no `links/` folder made, in a home that
/// never paired.
fn relays(home: &HomeLayout) -> io::Result<Pairings<Relay>> {
    if !home.links().exists() {
        return Ok(Pairings::default());
    }
    KeyStore::open(&home.links()).and_then(|store| pairing::load_relays(&store))
}

/// Where the running climon2's plugins are.
fn places(home: &HomeLayout) -> Result<Places, Error> {
    let version_folder = crate::executable_layout()?.version_folder();
    Ok(Places::new(&version_folder, home))
}

/// What is shown of one plugin or file, in either form.
struct Row {
    name: Option<PluginName>,
    from: Origin,
    supports: Option<Metadata>,
    check: String,
    used_by: Vec<String>,
    options_file: bool,
    path: PathBuf,
}

impl Row {
    fn of(listed: Listed, uses: &Uses) -> Self {
        let Listed { from, path, found } = listed;
        match found {
            Found::Plugin {
                name,
                loaded,
                options_file,
            } => Self {
                check: checked(&loaded),
                supports: loaded.ok(),
                used_by: uses.of(&name).into_iter().map(str::to_owned).collect(),
                name: Some(name),
                from,
                options_file,
                path,
            },
            Found::NeverRun(why) => Self::never_run(from, path, why),
        }
    }

    /// A file no use can name: what the user wrote for a reserved name is
    /// the first-party plugin's.
    fn never_run(from: Origin, path: PathBuf, why: NeverRun) -> Self {
        let (name, check) = match why {
            NeverRun::Reserved(name) => (Some(name), "reserved name, never run"),
            NeverRun::Misnamed => (None, "not a plugin name"),
        };
        Self {
            name,
            from,
            supports: None,
            check: check.to_owned(),
            used_by: Vec::new(),
            options_file: false,
            path,
        }
    }

    /// The columns before PATH.
    fn cells(&self) -> [String; 7] {
        let roles = self.supports.iter().flat_map(Metadata::roles);
        [
            or_dash(self.name.iter().map(PluginName::to_string).collect()),
            KIND.to_owned(),
            origin(self.from).to_owned(),
            or_dash(roles.map(|role| role_text(role).to_owned()).collect()),
            self.check.clone(),
            or_dash(self.used_by.iter().map(|by| escaped(by)).collect()),
            ["-", "yes"][usize::from(self.options_file)].to_owned(),
        ]
    }

    fn object(&self) -> Value {
        json!({
            "name": self.name.as_ref().map(PluginName::as_str),
            "kind": KIND,
            "from": origin(self.from),
            "supports": self.supports.as_ref().map(supports),
            "check": self.check,
            "used_by": self.used_by,
            "options_file": self.options_file,
            "path": self.path.to_string_lossy(),
        })
    }
}

fn checked(loaded: &Result<Metadata, NotLoaded>) -> String {
    match loaded {
        Ok(_) => "ok".to_owned(),
        Err(why) => why.to_string(),
    }
}

fn origin(from: Origin) -> &'static str {
    match from {
        Origin::Climon2 => "climon2",
        Origin::Plugins => "plugins",
    }
}

fn role_text(role: Role) -> &'static str {
    match role {
        Role::Web => "web",
        Role::Hub => "link hub",
        Role::Relay => "link relay",
    }
}

/// The roles and ends in the metadata file's own shape.
fn supports(metadata: &Metadata) -> Value {
    let ends = metadata.roles().filter_map(|role| match role {
        Role::Web => None,
        Role::Hub => Some("hub"),
        Role::Relay => Some("relay"),
    });
    json!({
        "web": metadata.serves(Role::Web).is_ok(),
        "link": ends.collect::<Vec<_>>(),
    })
}

fn or_dash(words: Vec<String>) -> String {
    match words.as_slice() {
        [] => "-".to_owned(),
        words => words.join(", "),
    }
}

fn table(rows: &[Row]) -> String {
    let cells: Vec<_> = rows.iter().map(Row::cells).collect();
    let widths = widths(HEADERS, &cells);
    let mut text = prefix(&HEADERS, &widths) + "PATH\n";
    for (row, cells) in rows.iter().zip(&cells) {
        text += &prefix(cells, &widths);
        text += &escaped(&row.path.to_string_lossy());
        text.push('\n');
    }
    text
}

fn as_objects(rows: &[Row]) -> String {
    let objects: Vec<_> = rows.iter().map(Row::object).collect();
    format!("{}\n", Value::Array(objects))
}
