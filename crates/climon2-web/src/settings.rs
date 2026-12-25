//! The effective settings that the start record holds (spec #1300, Records;
//! D2, M37): each one the config registry hands to the web monitor, and no
//! other.
use climon2_core::config::{
    registry::{self, Artefact, Setting},
    web::WebConfig,
};
use serde_json::{Map, Value, json};

/// The setting whose value is the user's own folder: the record says only
/// whether it is set.
const FOLDER: &str = "runtime.directory";

/// Every setting the web monitor is handed, by its full path, with its value
/// in `config`: the limits as they were fitted to hold a session, and null
/// for one that is unset and has no single default.
pub(crate) fn effective(config: &WebConfig) -> serde_json::Result<Value> {
    let monitor = config.monitor();
    let mut file = serde_json::to_value(monitor)?;
    file["runtime"] = serde_json::to_value(monitor.runtime())?;
    file["tui"] = serde_json::to_value(monitor.tui())?;
    file["web"] = serde_json::to_value(config.web())?;
    let handed = handed().map(|setting| (setting.path.to_owned(), recorded(&file, setting.path)));
    Ok(Value::Object(handed.collect::<Map<_, _>>()))
}

fn handed() -> impl Iterator<Item = &'static Setting> {
    let settings = registry::settings().iter();
    settings.filter(|setting| setting.given_to.contains(&Artefact::WebMonitor))
}

/// The value at `path` in `file`, as it is recorded.
fn recorded(file: &Value, path: &str) -> Value {
    let value = path
        .split('.')
        .try_fold(file, |table, name| table.get(name));
    match value {
        Some(value) if path == FOLDER && !value.is_null() => json!("set"),
        Some(value) => value.clone(),
        None => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::config::registry::SettingDefault;

    fn of(text: &str) -> Value {
        effective(&WebConfig::parse(text.as_bytes()).unwrap()).unwrap()
    }

    /// D2, M37: with no `config.toml` the record holds every setting that
    /// the registry hands to the web monitor, each with the registry's
    /// default, and no other setting.
    #[test]
    fn every_setting_the_registry_hands_to_the_web_monitor_is_recorded() {
        let expected: Map<String, Value> = registry::settings()
            .iter()
            .filter(|setting| setting.given_to.contains(&Artefact::WebMonitor))
            .map(|setting| {
                let default = match &setting.default {
                    SettingDefault::Value(value) => json!(value),
                    SettingDefault::Unset { .. } => Value::Null,
                };
                (setting.path.to_owned(), default)
            })
            .collect();
        for path in [
            "client.escape_prefix",
            "monitor.limits.memory.total_bytes",
            "monitor.limits.payload.clipboard_kib",
            "tui.keys.mode",
            "web.port",
            "web.limits.show_bytes",
        ] {
            assert!(!expected[path].is_null(), "{path}");
        }
        assert!(!expected.contains_key("relay.limits.memory.total_bytes"));
        assert_eq!(of(""), Value::Object(expected));
    }

    /// A value that `config.toml` sets is the one recorded, from each table
    /// the web monitor is handed settings of.
    #[test]
    fn a_configured_value_is_the_one_recorded() {
        let settings = of("client.escape_prefix = \"Ctrl+B\"\n\
             monitor.limits.memory.total_bytes = 536870912\n\
             tui.show_key_hints = false\n\
             web.addresses = [\"https://web.example.com\"]\n\
             web.transport = \"tailscale\"\n\
             web.header.items = [{ item = \"label\", width = 240 }]\n\
             web.notifications.extra_push_hosts = [\"push.example.com\"]\n\
             web.limits.show_bytes = 1048576\n");
        for (path, value) in [
            ("client.escape_prefix", json!("Ctrl+B")),
            ("monitor.limits.memory.total_bytes", json!(536_870_912)),
            ("tui.show_key_hints", json!(false)),
            ("web.addresses", json!(["https://web.example.com"])),
            ("web.transport", json!("tailscale")),
            (
                "web.header.items",
                json!([{ "item": "label", "width": 240 }]),
            ),
            (
                "web.notifications.extra_push_hosts",
                json!(["push.example.com"]),
            ),
            ("web.limits.show_bytes", json!(1_048_576)),
            ("web.port", json!(7280)),
        ] {
            assert_eq!(settings[path], value, "{path}");
        }
    }

    /// The runtime folder is the user's own path, so the record says only
    /// that one is set.
    #[test]
    fn the_runtime_folder_is_recorded_as_set_and_not_named() {
        let file = json!({ "runtime": { "directory": "/run/someone" }, "web": { "port": 1 } });
        assert_eq!(recorded(&file, FOLDER), json!("set"));
        assert_eq!(recorded(&file, "web.port"), json!(1));
        assert_eq!(recorded(&file, "web.nothing"), Value::Null);
        let unset = json!({ "runtime": { "directory": null } });
        assert_eq!(recorded(&unset, FOLDER), Value::Null);
    }
}
