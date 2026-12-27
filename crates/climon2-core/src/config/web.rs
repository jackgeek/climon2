//! The `web` section of `config.toml` (#1323; resolution #1142, items 17
//! to 22): the web monitor's own settings, as a typed value that `exec`
//! checks and only the web monitor reads. As in `tui`, a missing field
//! takes its default and a name climon2 does not know is ignored; anything
//! else wrong is refused naming the setting by its full path, the first
//! error only.
//!
//! [`WebConfig`] is the web monitor's read of the file. It checks every
//! table, so a mistake anywhere stops `c2 web` at start (user story 13 of
//! #1300; WCMD-08), and keeps `client`, `runtime` and `monitor` as the
//! monitor reads them, the two settings of `tui` that both use, and `web`.
mod names;

pub use names::{HostName, Origin, PluginName, Transport, is_localhost, port};

use super::{
    ConfigError, ExecConfig, MonitorConfig, Range, RelayConfig,
    tui::{Listed, Section, Width, built, listed_items},
};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Value as Json, json};
use std::fmt;
use toml::Value;

/// The web monitor's read of `config.toml`: what the monitor reads, but of
/// `tui` only what the two share, and the `web` section. It is read once, at
/// start.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebConfig {
    monitor: MonitorConfig,
    web: WebSettings,
}

impl WebConfig {
    /// The file's settings, or the first mistake in any table: `exec`'s
    /// tables first, then `relay`.
    pub fn parse(text: &[u8]) -> Result<Self, ConfigError> {
        ExecConfig::parse(text).and_then(|_| RelayConfig::parse(text))?;
        let read = MonitorConfig::parse(text)?;
        let monitor = MonitorConfig {
            tui: read.tui.shared(),
            ..read
        };
        let file = super::parse::<WebFile>(text)?;
        WebSettings::parse(file.web.as_ref()).map(|web| Self { monitor, web })
    }

    /// What the monitor library is given: `client`, `runtime`, `monitor`
    /// and `tui`. Of `tui` it holds the starting key mode and the key hints;
    /// every other setting there is at its default.
    pub fn monitor(&self) -> &MonitorConfig {
        &self.monitor
    }

    pub fn web(&self) -> &WebSettings {
        &self.web
    }

    /// This read with `web` as its `web` section: what the flags of
    /// `c2 web` make of it for one run. The file is not touched.
    pub fn with_web(self, web: WebSettings) -> Self {
        Self { web, ..self }
    }

    /// This read with its monitor configuration passed through `admit`,
    /// the monitor library's check that its limits hold a session, which
    /// here has a web view beside it.
    pub fn admitted(
        self,
        admit: impl FnOnce(MonitorConfig) -> Result<MonitorConfig, ConfigError>,
    ) -> Result<Self, ConfigError> {
        let checked = MonitorConfig {
            web_view: Some(self.web.limits.web_view_bytes()),
            ..self.monitor
        };
        let monitor = MonitorConfig {
            web_view: None,
            ..admit(checked)?
        };
        Ok(Self { monitor, ..self })
    }
}

/// Every other section is read by the other reads.
#[derive(Deserialize)]
struct WebFile {
    #[serde(default)]
    web: Option<Value>,
}

pub(super) const PORT: Range = Range { min: 1, max: 65535 };
/// The most public addresses `web.addresses` may list.
pub const MOST_ADDRESSES: u16 = 16;
pub(super) const PAIRING_DAYS: Range = Range { min: 1, max: 365 };
pub(super) const WIDE_FROM_PX: Range = Range {
    min: 320,
    max: 4096,
};
pub(super) const HOLD_SECONDS: Range = Range { min: 0, max: 300 };
pub(super) const SHOW_BYTES: Range = Range {
    min: 1_048_576,
    max: 67_108_864,
};

/// Everything under `web`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebSettings {
    /// The TCP port served on loopback.
    pub port: u16,
    /// The public addresses served besides `localhost`.
    pub addresses: Vec<Origin>,
    pub transport: Transport,
    /// Days without use after which a pairing ends.
    pub pairing_days: u16,
    /// The window width, in CSS pixels, from which the wide layout is used.
    pub wide_from_px: u16,
    /// `header.items`, or `None` for the wide header's default items.
    pub header: Option<Vec<WebItem>>,
    /// `strip.items`, or `None` for the phone strip's default items.
    pub strip: Option<Vec<WebItem>>,
    pub notifications: NotificationSettings,
    pub limits: WebLimits,
}

impl Default for WebSettings {
    fn default() -> Self {
        Self {
            port: 7280,
            addresses: Vec::new(),
            transport: Transport::None,
            pairing_days: 30,
            wide_from_px: 700,
            header: None,
            strip: None,
            notifications: NotificationSettings::default(),
            limits: WebLimits::default(),
        }
    }
}

/// `web.notifications`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationSettings {
    /// Whether a paired browser may turn notifications on.
    pub enabled: bool,
    /// Seconds a notification waits while a web view is focused in any
    /// browser.
    pub hold_seconds: u16,
    /// Push service hosts allowed besides the known ones.
    pub extra_push_hosts: Vec<HostName>,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hold_seconds: 15,
            extra_push_hosts: Vec::new(),
        }
    }
}

/// `web.limits`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WebLimits {
    /// The most bytes one `show` restoration or copy panel snapshot sends.
    pub show_bytes: u32,
}

impl Default for WebLimits {
    fn default() -> Self {
        Self {
            show_bytes: 4_194_304,
        }
    }
}

/// An entry of `web.header.items` or `web.strip.items`.
pub type WebItem = Listed<PixelWidth>;

/// A width in a web view: whole CSS pixels, or a percentage of the row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PixelWidth {
    Pixels(u16),
    Percent(u8),
}

impl PixelWidth {
    /// The `width` of the item `entry`.
    fn read(entry: &Section<'_>) -> Result<Self, String> {
        match entry.get("width").and_then(|value| Width::of(value, 1)) {
            Some(Width::Cells(pixels)) => Ok(Self::Pixels(pixels)),
            Some(Width::Percent(percent)) => Ok(Self::Percent(percent)),
            None => Err(format!(
                "{} must be 1 to 65535 pixels or \"1%\" to \"100%\"",
                entry.path("width")
            )),
        }
    }

    fn report(self) -> Json {
        match self {
            Self::Pixels(pixels) => json!(pixels),
            Self::Percent(percent) => json!(format!("{percent}%")),
        }
    }
}

impl WebSettings {
    /// The section `value` holds, if any.
    pub fn parse(value: Option<&Value>) -> Result<Self, ConfigError> {
        Section::root("web", value)
            .and_then(|web| Self::read(&web))
            .map_err(ConfigError::Invalid)
    }

    fn read(web: &Section<'_>) -> Result<Self, String> {
        built(
            Self::default(),
            &[
                &|s| integer(web, "port", s.port, PORT).map(|port| s.port = port),
                &|s| addresses(web).map(|addresses| s.addresses = addresses),
                &|s| transport(web).map(|transport| s.transport = transport),
                &|s| {
                    let days = integer(web, "pairing_days", s.pairing_days, PAIRING_DAYS);
                    days.map(|days| s.pairing_days = days)
                },
                &|s| {
                    let wide = integer(web, "wide_from_px", s.wide_from_px, WIDE_FROM_PX);
                    wide.map(|wide| s.wide_from_px = wide)
                },
                &|s| web.within("header", items).map(|items| s.header = items),
                &|s| web.within("strip", items).map(|items| s.strip = items),
                &|s| {
                    let notifications = web.within("notifications", NotificationSettings::read);
                    notifications.map(|notifications| s.notifications = notifications)
                },
                &|s| {
                    let limits = web.within("limits", WebLimits::read);
                    limits.map(|limits| s.limits = limits)
                },
            ],
        )
    }
}

impl NotificationSettings {
    fn read(notifications: &Section<'_>) -> Result<Self, String> {
        let defaults = Self::default();
        Ok(Self {
            enabled: notifications.boolean("enabled", defaults.enabled)?,
            hold_seconds: integer(
                notifications,
                "hold_seconds",
                defaults.hold_seconds,
                HOLD_SECONDS,
            )?,
            extra_push_hosts: hosts(notifications)?,
        })
    }
}

/// The most bytes that wait for a web view behind its restoration
/// (resolution #1134, item 18).
const LIVE_BYTES: u64 = 1_048_576;
/// The most bytes of one message of a web view, either way, and of what its
/// socket holds beside it.
const MESSAGE_BYTES: u64 = 65_536;
const SOCKET_BYTES: u64 = 4096;
/// The most bytes of one paste, which comes in parts and is kept until it is
/// whole.
const PASTE_BYTES: u64 = 1_048_576;
/// The most messages of a web view that wait for the monitor.
const ASKS: u64 = 16;
/// The state messages of which a web view's last is kept: `monitor`,
/// `relays`, `selection`, `bindings`, `availability`, `preferences`,
/// `browsers` and `toast`.
pub const WEB_VIEW_STATES: u64 = 8;
/// What a web view reserves beside its largest `show`: none of it is a
/// setting. The web monitor holds its own limits to this.
pub const WEB_VIEW_BESIDE_SHOW: u64 = LIVE_BYTES
    + 2 * (MESSAGE_BYTES + SOCKET_BYTES)
    + PASTE_BYTES
    + (ASKS + WEB_VIEW_STATES) * MESSAGE_BYTES;

impl WebLimits {
    /// What one web view reserves of `monitor.limits.memory.total_bytes`
    /// while it is connected (resolution #1134, item 4): the most that the
    /// web monitor ever holds for it. That is one `show`, the bytes that
    /// wait behind it, a message each way at its socket, a paste, the
    /// messages that wait for the monitor and the state it was last told.
    pub fn web_view_bytes(&self) -> u64 {
        u64::from(self.show_bytes) + WEB_VIEW_BESIDE_SHOW
    }

    fn read(limits: &Section<'_>) -> Result<Self, String> {
        let default = Self::default().show_bytes;
        let show_bytes = integer(limits, "show_bytes", default, SHOW_BYTES)?;
        Ok(Self { show_bytes })
    }
}

/// The whole number at `name` in `section` within `range`, `default` when
/// it is missing.
fn integer<T: TryFrom<u64>>(
    section: &Section<'_>,
    name: &str,
    default: T,
    range: Range,
) -> Result<T, String> {
    let Some(value) = section.get(name) else {
        return Ok(default);
    };
    let Range { min, max } = range;
    let number = value.as_integer().and_then(|n| u64::try_from(n).ok());
    let number = number.filter(|number| range.contains(*number));
    number
        .and_then(|number| T::try_from(number).ok())
        .ok_or_else(|| {
            let path = section.path(name);
            format!("{path} must be an integer from {min} to {max}")
        })
}

fn items(section: &Section<'_>) -> Result<Option<Vec<WebItem>>, String> {
    listed_items(section, PixelWidth::read)
}

fn transport(web: &Section<'_>) -> Result<Transport, String> {
    let Some(value) = web.get("transport") else {
        return Ok(Transport::None);
    };
    let text = value.as_str().unwrap_or_default();
    Transport::parse(text).ok_or_else(|| {
        format!(
            "{} must be \"none\" or a transport plugin's name: 1 to 32 of a-z, 0-9 and -, \
             starting with a letter",
            web.path("transport")
        )
    })
}

fn addresses(web: &Section<'_>) -> Result<Vec<Origin>, String> {
    let path = web.path("addresses");
    let refusal = "must be an \"https://\" origin: a host name and an optional port, with no path";
    let origins = list(&path, web.get("addresses"), Origin::parse, refusal)?;
    if origins.len() > usize::from(MOST_ADDRESSES) {
        return Err(format!("{path} may list at most {MOST_ADDRESSES} origins"));
    }
    Ok(origins)
}

fn hosts(notifications: &Section<'_>) -> Result<Vec<HostName>, String> {
    let path = notifications.path("extra_push_hosts");
    let refusal = "must be an exact host name, with no wildcard, scheme or port";
    list(
        &path,
        notifications.get("extra_push_hosts"),
        HostName::parse,
        refusal,
    )
}

/// The list of text values at `path`, each read by `read`; `refusal`
/// follows an entry's path when `read` refuses it. An entry read the same
/// as an earlier one is refused.
fn list<T: PartialEq + fmt::Display>(
    path: &str,
    value: Option<&Value>,
    read: fn(&str) -> Option<T>,
    refusal: &str,
) -> Result<Vec<T>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let entries = value
        .as_array()
        .ok_or_else(|| format!("{path} must be a list of strings"))?;
    let mut listed: Vec<T> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let at = format!("{path}[{}]", index + 1);
        let text = entry.as_str().unwrap_or_default();
        let read = read(text).ok_or_else(|| format!("{at} {refusal}"))?;
        if listed.contains(&read) {
            return Err(format!("{at}: \"{read}\" is listed twice"));
        }
        listed.push(read);
    }
    Ok(listed)
}

/// The section's effective values in the file's own shape (#968): what
/// the config registry is held to. A list with no default reports null
/// while it is unset.
impl Serialize for WebSettings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.report().serialize(serializer)
    }
}

impl WebSettings {
    fn report(&self) -> Json {
        let Self {
            port,
            addresses,
            transport,
            pairing_days,
            wide_from_px,
            header,
            strip,
            notifications,
            limits,
        } = self;
        let items = |items: &Option<Vec<WebItem>>| -> Option<Vec<Json>> {
            let report = |item: &WebItem| item.report_with(PixelWidth::report);
            items
                .as_ref()
                .map(|items| items.iter().map(report).collect())
        };
        let NotificationSettings {
            enabled,
            hold_seconds,
            extra_push_hosts,
        } = notifications;
        let WebLimits { show_bytes } = limits;
        json!({
            "port": port,
            "addresses": texts(addresses),
            "transport": transport.name(),
            "pairing_days": pairing_days,
            "wide_from_px": wide_from_px,
            "header": { "items": items(header) },
            "strip": { "items": items(strip) },
            "notifications": {
                "enabled": enabled,
                "hold_seconds": hold_seconds,
                "extra_push_hosts": texts(extra_push_hosts),
            },
            "limits": { "show_bytes": show_bytes },
        })
    }
}

fn texts<T: ToString>(values: &[T]) -> Vec<String> {
    values.iter().map(ToString::to_string).collect()
}
