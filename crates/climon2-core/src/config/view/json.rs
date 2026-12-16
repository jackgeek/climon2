//! `c2 config --json` (#1056; resolutions #969, #970 and #973): the view as
//! one object for programs. Each setting has the value in use and where it
//! comes from: `config.toml`, the default, or `fitted` when a limit the
//! file leaves unset gave way.
use super::{Found, Replacement, Request, Retired, retired_set, text, unknown_set};
use crate::config::registry::{Setting, SettingDefault};
use serde::Serialize;
use serde_json::Value as Json;

#[derive(Serialize)]
struct Object<'a> {
    version: &'a str,
    /// The file's path, or null when there is none or it was not read.
    config: Option<&'a str>,
    settings: Vec<Entry<'a>>,
    unknown: Vec<&'a str>,
    retired: Vec<RetiredEntry>,
    /// Each error a read found in the whole file.
    errors: &'a [String],
    /// The commands whose reads refuse the file.
    refused_by: &'a [&'static str],
}

#[derive(Serialize)]
struct Entry<'a> {
    path: &'static str,
    value: Json,
    from: &'static str,
    default: Json,
    allowed: Option<String>,
    description: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fitted_to: Option<&'a str>,
}

#[derive(Serialize)]
struct RetiredEntry {
    path: &'static str,
    since: &'static str,
    replaced_by: Option<&'static str>,
    note: Option<&'static str>,
}

/// The object of `shown`, and of the retired and unknown paths under the
/// request's path, as pretty JSON.
pub(super) fn object(request: &Request<'_>, found: &Found, shown: Vec<&'static Setting>) -> String {
    let refusal = found.refusal();
    let object = Object {
        version: request.version,
        config: found.settings_set().map(|_| request.file),
        settings: shown
            .into_iter()
            .map(|setting| entry(setting, found))
            .collect(),
        unknown: unknown_set(found, request.path).collect(),
        retired: retired_set(found, request.path).map(retired).collect(),
        errors: refusal.map_or(&[], |refusal| &refusal.errors),
        refused_by: refusal.map_or(&[], |refusal| &refusal.commands),
    };
    serde_json::to_string_pretty(&object).expect("the view is JSON") + "\n"
}

fn entry<'a>(setting: &'static Setting, found: &'a Found) -> Entry<'a> {
    let default = default(setting);
    let fitted = found.fitted(setting.path);
    let (value, from) = match (found.value(setting), fitted) {
        (Some(value), _) => (json(value), "config.toml"),
        (None, Some(fitted)) => (Json::from(fitted.value), "fitted"),
        (None, None) => (default.clone(), "default"),
    };
    Entry {
        path: setting.path,
        value,
        from,
        default,
        allowed: text::allowed(setting.kind),
        description: setting.description,
        error: found.invalid_reason(setting),
        fitted_to: fitted.map(|fitted| fitted.fits.as_str()),
    }
}

/// `setting`'s default, or null when it has none.
fn default(setting: &Setting) -> Json {
    match setting.default {
        SettingDefault::Value(value) => serde_json::to_value(value).expect("a default is JSON"),
        SettingDefault::Unset { .. } => Json::Null,
    }
}

fn retired(retired: &'static Retired) -> RetiredEntry {
    let (replaced_by, note) = match retired.replaced_by {
        Some(Replacement::Setting(path)) => (Some(path), None),
        Some(Replacement::Text(text)) => (None, Some(text)),
        None => (None, None),
    };
    RetiredEntry {
        path: retired.path,
        since: retired.retired_in,
        replaced_by,
        note,
    }
}

/// A value the file writes, as JSON: a date or time as its TOML text.
fn json(value: &toml::Value) -> Json {
    match value {
        toml::Value::Datetime(datetime) => Json::String(datetime.to_string()),
        toml::Value::Array(items) => items.iter().map(json).collect(),
        toml::Value::Table(table) => {
            let members = table.iter().map(|(key, value)| (key.clone(), json(value)));
            Json::Object(members.collect())
        }
        plain => serde_json::to_value(plain).expect("a plain TOML value is JSON"),
    }
}
