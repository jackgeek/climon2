//! Which of the user's uses name each plugin (#902, item 7).
use climon2_core::plugin::PluginName;
use toml::Table;

/// The tables of `config.toml` whose `transport` names a plugin. Each is
/// also how its use is shown.
const TABLES: [&str; 2] = ["web", "relay"];

/// Every use that names a plugin, in the order they were added.
#[derive(Clone, Debug, Default)]
pub struct Uses(Vec<(PluginName, String)>);

impl Uses {
    /// The uses `config` names. A value that names no plugin, `"none"`
    /// among them, is no use: the program whose setting it is refuses a
    /// wrong one.
    pub fn of_config(config: &Table) -> Self {
        let named = |table: &str| {
            let value = config.get(table)?.get("transport")?.as_str()?;
            Some((PluginName::parse(value)?, table.to_owned()))
        };
        Self(TABLES.into_iter().filter_map(named).collect())
    }

    /// The uses that name `plugin`.
    pub fn of(&self, plugin: &PluginName) -> Vec<&str> {
        let naming = self.0.iter().filter(|(named, _)| named == plugin);
        naming.map(|(_, by)| by.as_str()).collect()
    }
}
