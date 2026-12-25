//! `<home>/config.toml` (plan 1.3; TOML since #644). The `toml` crate reads
//! the whole file into a table first, so bad TOML and repeated keys are
//! malformed wherever they are; then serde reads operation-specific structs
//! from it, so attach never validates scrollback it ignores. An invalid
//! setting is reported by its full dotted path.
pub mod edit;
mod limits;
pub mod registry;
pub mod tui;
pub mod view;
pub mod web;

use crate::{
    keys::{ClientSettings, ControlKey, TakeControlKey},
    layout::{HomeLayout, RuntimeLayout},
};
pub use limits::{
    Admission, Assembly, Backoff, Cadence, ClipboardLimit, DiscoveryLimits, Fitted, Lanes, Limits,
    MandatoryAllocation, MemoryLimits, ModelLimits, RelayLimits,
};
use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{DeserializeOwned, Error as _, MapAccess, Visitor, value::MapAccessDeserializer},
};
use std::{fmt, io, marker::PhantomData, path::Path};
use tui::TuiSettings;
use web::{WebConfig, WebSettings};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConfigError {
    /// The file exists but cannot be read.
    Unreadable(String),
    /// Not TOML, including a key given twice.
    Malformed(String),
    /// Wrong types, bad keys, conflicts or ranges.
    Invalid(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(detail) => write!(formatter, "cannot read config.toml: {detail}"),
            Self::Malformed(detail) => write!(formatter, "config.toml is malformed: {detail}"),
            Self::Invalid(detail) => write!(formatter, "config.toml is invalid: {detail}"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// The integers a setting accepts, `min` through `max`. `scrollback.max_rows`
/// and every `monitor.limits` setting check their ranges here, so a refusal
/// always has one shape and names its setting.
#[derive(Clone, Copy)]
struct Range {
    min: u64,
    max: u64,
}

impl Range {
    /// Why `setting` may not hold `value`, if it may not.
    fn refusal(self, setting: &str, value: u64) -> Option<String> {
        let Self { min, max } = self;
        (!self.contains(value)).then(|| format!("{setting} must be an integer from {min} to {max}"))
    }

    fn contains(self, value: u64) -> bool {
        (self.min..=self.max).contains(&value)
    }
}

const MAX_ROWS: &str = "scrollback.max_rows";
const MAX_ROWS_RANGE: Range = Range {
    min: 0,
    max: 100_000,
};

/// Retained history rows, 0..=100000; zero disables retained history only.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct MaxRows(u32);

impl MaxRows {
    pub fn new(rows: u32) -> Option<Self> {
        Self::refusal(rows).is_none().then_some(Self(rows))
    }

    pub fn get(self) -> u32 {
        self.0
    }

    fn refusal(rows: u32) -> Option<String> {
        MAX_ROWS_RANGE.refusal(MAX_ROWS, rows.into())
    }
}

impl Default for MaxRows {
    fn default() -> Self {
        Self(10_000)
    }
}

impl<'de> Deserialize<'de> for MaxRows {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let rows = u32::deserialize(deserializer)?;
        Self::refusal(rows).map_or(Ok(Self(rows)), |error| Err(D::Error::custom(error)))
    }
}

/// `scrollback`. It serializes to its effective values in the file's own
/// shape.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct ScrollbackSettings {
    #[serde(default)]
    pub max_rows: MaxRows,
}

/// `runtime`. It serializes to its effective values in the file's own shape.
/// `attach`, `list` and `kill` never read it: they reach a session through
/// the socket path in its metadata.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct RuntimeSettings {
    /// The folder session sockets are made in, or `None` for the one climon2
    /// derives from the climon2 home.
    #[serde(default, deserialize_with = "chosen_directory")]
    pub directory: Option<RuntimeLayout>,
}

fn chosen_directory<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<RuntimeLayout>, D::Error> {
    let path = String::deserialize(deserializer)?;
    RuntimeLayout::chosen(Path::new(&path))
        .map(Some)
        .map_err(|error| D::Error::custom(format!("runtime.directory {error}")))
}

/// Everything `exec` validates before starting the daemon, and what it
/// passes on: the client bindings, the daemon's retained history, its
/// notification assembly limits and its largest clipboard copy, and where
/// the session's socket goes. It checks the `tui` and `web` sections too, so
/// a mistake there shows at the first command that starts a session.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExecConfig {
    pub client: ClientSettings,
    pub scrollback: ScrollbackSettings,
    pub runtime: RuntimeSettings,
    pub assembly: Assembly,
    pub clipboard: ClipboardLimit,
}

/// Everything `attach` validates: the client bindings only.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AttachConfig {
    pub client: ClientSettings,
}

impl ExecConfig {
    pub fn parse(text: &[u8]) -> Result<Self, ConfigError> {
        let file = parse::<ExecFile>(text)?;
        TuiSettings::parse(file.tui.as_ref())?;
        WebSettings::parse(file.web.as_ref())?;
        Ok(Self {
            client: file.client.settings(),
            scrollback: file.scrollback,
            runtime: file.runtime,
            assembly: file.monitor.limits.assembly(),
            clipboard: file.monitor.limits.clipboard(),
        })
    }
}

impl AttachConfig {
    pub fn parse(text: &[u8]) -> Result<Self, ConfigError> {
        parse::<AttachFile>(text).map(|file| Self {
            client: file.client.settings(),
        })
    }
}

/// The `monitor` section, which `exec` validates too.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct MonitorSettings {
    #[serde(deserialize_with = "table")]
    pub limits: Limits,
}

/// Everything the monitor validates before it changes the host terminal (spec
/// #73): the client bindings and the `monitor`, `runtime` and `tui` sections.
/// It is read once; nothing reloads it. `Display` writes the effective
/// `client` and `monitor` values as JSON in the file's own shape.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct MonitorConfig {
    client: MonitorKeys,
    monitor: MonitorSettings,
    #[serde(skip)]
    runtime: RuntimeSettings,
    #[serde(skip)]
    tui: TuiSettings,
    /// What a web view reserves, while the limits of a web monitor are
    /// checked ([`MonitorConfig::hold`]).
    #[serde(skip)]
    web_view: Option<u64>,
}

/// The client bindings as the monitor reports them. Neither can be turned
/// off.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
struct MonitorKeys {
    #[serde(serialize_with = "key_name")]
    escape_prefix: ControlKey,
    #[serde(serialize_with = "key_name")]
    take_control_key: TakeControlKey,
}

impl MonitorConfig {
    pub fn parse(text: &[u8]) -> Result<Self, ConfigError> {
        let file = parse::<MonitorFile>(text)?;
        let tui = TuiSettings::parse(file.tui.as_ref())?;
        Ok(Self {
            client: MonitorKeys {
                escape_prefix: file.client.escape_prefix,
                take_control_key: file.client.take_control_key,
            },
            monitor: file.monitor,
            runtime: file.runtime,
            tui,
            web_view: None,
        })
    }

    pub fn escape_prefix(&self) -> ControlKey {
        self.client.escape_prefix
    }

    /// The take-control key every library instance receives.
    pub fn take_control_key(&self) -> TakeControlKey {
        self.client.take_control_key
    }

    pub fn settings(&self) -> &MonitorSettings {
        &self.monitor
    }

    /// This snapshot with its limits fitted to hold one session's
    /// `mandatory` allocation and an event queue of at least
    /// `least_event_bytes`, as [`Limits::hold`] says, and, in a web
    /// monitor, one web view beside that ([`Limits::hold_web_view`]).
    pub fn hold(
        mut self,
        mandatory: MandatoryAllocation,
        least_event_bytes: u64,
    ) -> Result<Self, ConfigError> {
        self.monitor.limits = self.monitor.limits.hold(mandatory, least_event_bytes)?;
        if let Some(web_view) = self.web_view {
            self.monitor.limits = self.monitor.limits.hold_web_view(mandatory, web_view)?;
        }
        Ok(self)
    }

    /// The `runtime` section, which every session's client is started with.
    pub fn runtime(&self) -> &RuntimeSettings {
        &self.runtime
    }

    /// The `tui` section: only the terminal interface reads it.
    pub fn tui(&self) -> &TuiSettings {
        &self.tui
    }
}

impl fmt::Display for MonitorConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let json = serde_json::to_string(self).map_err(|_| fmt::Error)?;
        formatter.write_str(&json)
    }
}

fn key_name<S: Serializer>(key: &impl fmt::Display, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(key)
}

/// Everything the relay validates before it starts (spec #488): the `relay`
/// and `runtime` sections. It is read once; nothing reloads it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RelayConfig {
    /// `relay.limits`.
    pub limits: RelayLimits,
    pub runtime: RuntimeSettings,
}

/// The least record ceiling link revision 1 allows a Hello to state
/// (#514): the relay's `payload.wire_frame_bytes` is the largest record its
/// Hello says it accepts. `climon2-link` holds the rule; the relay's tests
/// hold this copy to it.
pub const LINK_RECORD_LEAST: u32 = 16_384;

/// The least first credit link revision 1 allows an Open stream to give
/// (#862): a remote session's stream is credited its whole event queue.
/// `climon2-link` holds the rule; the monitor library's tests hold this
/// copy to it.
pub const LINK_CREDIT_LEAST: u64 = 16_384;

impl RelayConfig {
    /// The `relay` and `runtime` sections, refused when the relay's record
    /// ceiling is one a link's Hello may not state, so every read of it,
    /// `c2 config`'s too, refuses what the relay refuses (#1056).
    pub fn parse(text: &[u8]) -> Result<Self, ConfigError> {
        let file = parse::<RelayFile>(text)?;
        let limits = file.relay.limits;
        let largest = limits.library().wire_frame_bytes;
        if largest < LINK_RECORD_LEAST {
            return Err(ConfigError::Invalid(format!(
                "relay.limits.payload.wire_frame_bytes ({largest}) must be at least \
                 {LINK_RECORD_LEAST}, the least record ceiling a link allows"
            )));
        }
        Ok(Self {
            limits,
            runtime: file.runtime,
        })
    }
}

/// The configuration file's bytes, read once per operation; `None` if absent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigSource(Option<Vec<u8>>);

impl ConfigSource {
    pub fn read(home: &HomeLayout) -> Result<Self, ConfigError> {
        match std::fs::read(home.config()) {
            Ok(text) => Ok(Self(Some(text))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self(None)),
            Err(error) => Err(ConfigError::Unreadable(error.to_string())),
        }
    }

    pub fn exec(&self) -> Result<ExecConfig, ConfigError> {
        self.parse(ExecConfig::parse)
    }

    pub fn attach(&self) -> Result<AttachConfig, ConfigError> {
        self.parse(AttachConfig::parse)
    }

    pub fn monitor(&self) -> Result<MonitorConfig, ConfigError> {
        self.parse(MonitorConfig::parse)
    }

    pub fn relay(&self) -> Result<RelayConfig, ConfigError> {
        self.parse(RelayConfig::parse)
    }

    pub fn web(&self) -> Result<WebConfig, ConfigError> {
        self.parse(WebConfig::parse)
    }

    /// The file's bytes, or `None` when there is no file.
    pub fn text(&self) -> Option<&[u8]> {
        self.0.as_deref()
    }

    /// A missing file reads as an empty one: every setting its default.
    fn parse<T>(&self, parse: fn(&[u8]) -> Result<T, ConfigError>) -> Result<T, ConfigError> {
        parse(self.0.as_deref().unwrap_or_default())
    }
}

/// Exec validates the `monitor`, `tui` and `web` sections and passes on
/// only the daemon's notification assembly limits.
#[derive(Deserialize)]
struct ExecFile {
    #[serde(default, deserialize_with = "table")]
    client: RawClient,
    #[serde(default, deserialize_with = "table")]
    scrollback: ScrollbackSettings,
    #[serde(default, deserialize_with = "table")]
    runtime: RuntimeSettings,
    #[serde(default, deserialize_with = "table")]
    monitor: MonitorSettings,
    #[serde(default)]
    tui: Option<toml::Value>,
    #[serde(default)]
    web: Option<toml::Value>,
}

/// Unnamed `scrollback`, `runtime`, `monitor`, `tui` and `web` are unknown here, so
/// serde ignores them entirely.
#[derive(Deserialize)]
struct AttachFile {
    #[serde(default, deserialize_with = "table")]
    client: RawClient,
}

/// Unnamed `scrollback` and `web` are unknown here: the monitor never
/// changes them.
#[derive(Deserialize)]
struct MonitorFile {
    #[serde(default, deserialize_with = "table")]
    client: RawClient,
    #[serde(default, deserialize_with = "table")]
    runtime: RuntimeSettings,
    #[serde(default, deserialize_with = "table")]
    monitor: MonitorSettings,
    #[serde(default)]
    tui: Option<toml::Value>,
}

/// Every other section is unknown here, so serde ignores it entirely.
#[derive(Deserialize)]
struct RelayFile {
    #[serde(default, deserialize_with = "table")]
    runtime: RuntimeSettings,
    #[serde(default, deserialize_with = "table")]
    relay: RelaySettings,
}

#[derive(Default, Deserialize)]
struct RelaySettings {
    #[serde(default, deserialize_with = "table")]
    limits: RelayLimits,
}

/// The `client` section: both keys, checked against each other once read.
/// A key left out takes its default; neither can be turned off.
#[derive(Clone, Copy)]
struct RawClient {
    escape_prefix: ControlKey,
    take_control_key: TakeControlKey,
}

impl Default for RawClient {
    fn default() -> Self {
        let defaults = ClientSettings::default();
        Self {
            escape_prefix: defaults.escape_prefix().expect("the default escape prefix"),
            take_control_key: defaults
                .take_control_key()
                .expect("the default take-control key"),
        }
    }
}

impl RawClient {
    fn settings(self) -> ClientSettings {
        ClientSettings::new(Some(self.escape_prefix), Some(self.take_control_key))
            .expect("keys checked as they were read")
    }
}

impl<'de> Deserialize<'de> for RawClient {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Fields {
            escape_prefix: Option<KeyName>,
            take_control_key: Option<TakeControlName>,
        }
        let fields = Fields::deserialize(deserializer)?;
        let defaults = Self::default();
        let escape_prefix = fields.escape_prefix.map_or(defaults.escape_prefix, |k| k.0);
        let take_control_key = fields
            .take_control_key
            .map_or(defaults.take_control_key, |k| k.0);
        ClientSettings::new(Some(escape_prefix), Some(take_control_key))
            .map_err(D::Error::custom)?;
        Ok(Self {
            escape_prefix,
            take_control_key,
        })
    }
}

struct KeyName(ControlKey);

/// The take-control key's name, which any key one byte sends may have.
struct TakeControlName(TakeControlKey);

impl<'de> Deserialize<'de> for TakeControlName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        TakeControlKey::from_name(&name)
            .map(Self)
            .ok_or_else(|| D::Error::custom(format!("invalid key string \"{name}\"")))
    }
}

impl<'de> Deserialize<'de> for KeyName {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        ControlKey::from_name(&name)
            .map(Self)
            .ok_or_else(|| D::Error::custom(format!("invalid key string \"{name}\"")))
    }
}

/// A known section accepted only as a table. Derived structs would also
/// accept a positional array, which is the wrong type for a named section.
fn table<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<T, D::Error> {
    deserializer.deserialize_map(TableVisitor(PhantomData))
}

struct TableVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for TableVisitor<T> {
    type Value = T;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a table")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map))
    }
}

/// Reads the whole file as TOML, then `T` from it, naming any setting serde
/// refuses by its full path.
fn parse<T: DeserializeOwned>(text: &[u8]) -> Result<T, ConfigError> {
    let document = document(text)?;
    serde_path_to_error::deserialize(toml::Value::Table(document)).map_err(|error| {
        let path = error.path().to_string();
        ConfigError::Invalid(named(&path, error.inner().message()))
    })
}

/// The file as one TOML table, or why it is not TOML, with where.
fn document(text: &[u8]) -> Result<toml::Table, ConfigError> {
    let text = std::str::from_utf8(text).map_err(|error| {
        let valid = &text[..error.valid_up_to()];
        malformed(
            "invalid UTF-8",
            std::str::from_utf8(valid).unwrap_or_default(),
        )
    })?;
    text.parse::<toml::Table>().map_err(|error| {
        let at = error.span().map_or(text.len(), |span| span.start);
        malformed(error.message(), &text[..at])
    })
}

/// `reason` at the position just after `before`, counting lines and
/// characters from 1.
fn malformed(reason: &str, before: &str) -> ConfigError {
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .chars()
        .count()
        + 1;
    let reason = reason.trim_end().replace('\n', "; ");
    ConfigError::Malformed(format!("{reason} at line {line}, column {column}"))
}

/// `message` naming the setting at `path`: as it is when it already names
/// one of the path's section, after the path otherwise.
fn named(path: &str, message: &str) -> String {
    let section = path.split(['.', '[']).next().unwrap_or_default();
    if message.contains(&format!("{section}.")) {
        message.to_owned()
    } else {
        format!("{path}: {message}")
    }
}
