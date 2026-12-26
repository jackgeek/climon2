//! `c2 plugin options transport <name>` (#2390, PLG-09): the options file a
//! user could save for a plugin, every option commented out, made from the
//! plugin's metadata file alone. Like `c2 plugin list` it only reads: it
//! starts no plugin and creates nothing.
use super::places;
use crate::{Error, list::escaped};
use climon2_core::{
    exit::CLIMON2_ERROR,
    plugin::{PluginKind, PluginName},
};
use climon2_platform::home;
use climon2_plugin_host::Declared;
use std::path::Path;

/// Prints the options file of the plugin the two words name, as typed.
pub fn print(kind: &str, name: &str) -> Result<u32, Error> {
    let (kind, name) = named(kind, name)?;
    let home = home::named()?;
    let places = places(&home)?;
    let metadata = places
        .metadata(&name)
        .map_err(|why| failed(format!("{} {name} not loaded: {why}", kind.as_str())))?;
    let path = places.options_file(&name);
    print!("{}", file(kind, &name, &path, metadata.options()));
    Ok(0)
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

/// The whole file: where to save it, then each option, retired ones last.
fn file(kind: PluginKind, name: &PluginName, path: &Path, options: &[Declared]) -> String {
    let head = format!(
        "# Options for the {} plugin {name}. To set any, save this file as\n# {}\n\
         # and remove the \"# \" before each option you set.\n",
        kind.as_str(),
        escaped(&path.to_string_lossy()),
    );
    let none = options.is_empty();
    let none = none.then(|| "\n# This plugin declares no options.\n".to_owned());
    let entries = options.iter().map(entry).chain(none);
    entries.fold(head, |text, entry| text + &entry)
}

/// One option, after a blank line: what it does, then its setting. What the
/// metadata file should say and does not is said in its place.
fn entry(option: &Declared) -> String {
    let description = option.description.as_deref();
    let description = description.unwrap_or("The plugin does not describe this option.");
    let retired = ["", "Retired: "][usize::from(option.retired)];
    let setting = option.setting.clone();
    let setting = setting.unwrap_or_else(|| format!("{}: no default or example given", option.key));
    format!("\n# {retired}{description}\n# {setting}\n")
}
