//! The config registry (#968): one ordered list of every setting climon2
//! reads from `config.toml`, each with its full path, its type with its
//! range or allowed values, its default, a one-line description, which reads
//! of the file check it and which artefacts are given its value (#1054).
//! The order is the order of the commented `config.toml`.
//!
//! The loader keeps its own typed structures and defaults; tests hold it to
//! this list (`tests/config_registry.rs`), and a committed list of every
//! setting ever added holds this list to its own past. Nothing in an entry
//! is computed. Rules between settings stay in the loader.
//!
//! A setting climon2 no longer uses is retired, never dropped (#973): its
//! entry moves to a separate list, [`retired`], and the loader ignores it
//! like a setting it does not know.
mod limits;
mod retired;
mod tui;
mod web;

pub use retired::{Replacement, Retired, retired};

use serde::Serialize;
use std::sync::LazyLock;

/// One setting: a named value identified by its full path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Setting {
    pub path: &'static str,
    pub kind: Kind,
    pub default: SettingDefault,
    /// One line.
    pub description: &'static str,
    /// The reads of the file that refuse a wrong value of it. Each read
    /// checks whole tables, so every setting of a table has the same reads.
    pub checked_by: &'static [Read],
    /// The artefacts handed its value.
    pub given_to: Given,
}

/// The artefacts a setting's value is handed to: at least one, so a setting
/// that nothing uses cannot be added (#1283).
pub type Given = &'static [Artefact];

/// One of the five reads of `config.toml`, each by the program that
/// performs it.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Read {
    /// `c2 exec`, before it starts a session.
    Exec,
    /// `c2 attach`, before it starts the client.
    Attach,
    /// The monitor, before it changes the terminal.
    Monitor,
    /// The relay, before it starts.
    Relay,
    /// The web monitor, before it starts serving.
    Web,
}

/// A program or library handed a setting's value (#968, "Given to"). That
/// proves it is handed the value, not that its code uses it.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Artefact {
    /// The CLI: the configuration `exec` and `attach` read.
    Cli,
    /// The client: the settings in its startup envelope.
    Client,
    /// The client library: `cm1_limits` and the take-control key.
    ClientLibrary,
    /// The session daemon: its start arguments.
    SessionDaemon,
    /// The monitor: its configuration and what its limits return.
    Monitor,
    /// The relay: its limits.
    Relay,
    /// The web monitor: its configuration, the shared settings it reads
    /// and what its limits return.
    WebMonitor,
}

/// A setting's type, with its range or allowed values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// A whole number from `min` to `max`.
    Integer {
        min: u64,
        max: u64,
    },
    Boolean,
    /// One of these strings.
    Choice(&'static [&'static str]),
    /// `Ctrl+A` to `Ctrl+Z`, `Ctrl+[`, `Ctrl+\`, `Ctrl+]`, `Ctrl+^`,
    /// `Ctrl+_` or `Ctrl+Space`.
    ControlKey,
    /// A control key, or any key that sends one printable byte.
    TakeControlKey,
    /// At least `least` whole cells, or `"1%"` to `"100%"`.
    Width {
        least: u16,
    },
    /// A colour name, `"color(N)"` or `"#rrggbb"`.
    Color,
    /// `"auto"` or a colour.
    Background,
    /// An inline table of `color`, `bold`, `inverted`, `italic`,
    /// `fill` and `brighten`, each optional.
    Style,
    /// An inline table holding a border `color`.
    Border,
    /// A list of tables, each an `item` and an optional `width`.
    StatusItems,
    /// An absolute path a session's socket fits under.
    Directory,
    /// A list of at most `most` `https` origins: a host name and an
    /// optional port, no path.
    Origins {
        most: u16,
    },
    /// A list of exact host names, with no wildcard.
    Hosts,
    /// `"none"` or a transport plugin's name.
    Plugin,
    /// A list of tables, each an `item` and an optional `width` in CSS
    /// pixels or a percentage.
    WebItems,
}

/// What a setting is when the file leaves it out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingDefault {
    /// A constant, as written.
    Value(Value),
    /// No single default: what leaving it unset does, and an example value.
    Unset {
        meaning: &'static str,
        example: Example,
    },
}

/// An example of a setting with no single default.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Example {
    /// A value, written as TOML.
    Toml(&'static str),
    /// The platform's example runtime folder, which the caller of
    /// [`view::render`](super::view::render) names in its request.
    Folder,
}

/// A default value, in the shape the file writes it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Value {
    Integer(u64),
    Boolean(bool),
    Text(&'static str),
    Style {
        color: &'static str,
        bold: bool,
        inverted: bool,
        italic: bool,
        fill: bool,
        brighten: bool,
    },
    Border {
        color: &'static str,
    },
    /// A list of text values.
    List(&'static [&'static str]),
}

impl Setting {
    const fn new(
        path: &'static str,
        kind: Kind,
        default: Value,
        description: &'static str,
    ) -> Self {
        Self {
            path,
            kind,
            default: SettingDefault::Value(default),
            description,
            checked_by: &[],
            given_to: &[],
        }
    }

    /// This setting, handed as `given_to` says.
    const fn to(self, given_to: Given) -> Self {
        Self { given_to, ..self }
    }

    /// A whole number within `range`.
    const fn integer(
        path: &'static str,
        range: super::Range,
        default: u64,
        description: &'static str,
    ) -> Self {
        let kind = Kind::Integer {
            min: range.min,
            max: range.max,
        };
        Self::new(path, kind, Value::Integer(default), description)
    }
}

/// The reads of a table the monitor and the web monitor both read. The web
/// monitor checks every table (#1300, user story 13).
const MONITORS: &[Read] = &[Read::Exec, Read::Monitor, Read::Web];
const RELAY: &[Read] = &[Read::Relay, Read::Web];

/// Every table's settings with the reads that check that table.
static SETTINGS: LazyLock<Vec<Setting>> = LazyLock::new(|| {
    let tables: [(&'static [Read], &[Setting]); 12] = [
        (
            &[Read::Exec, Read::Attach, Read::Monitor, Read::Web],
            &CLIENT,
        ),
        (&[Read::Exec, Read::Web], &SCROLLBACK),
        (
            &[Read::Exec, Read::Monitor, Read::Relay, Read::Web],
            &RUNTIME,
        ),
        (MONITORS, &limits::MONITOR_FIRST),
        (MONITORS, &limits::MONITOR_SHARED),
        (MONITORS, &limits::MONITOR_LAST),
        (RELAY, &limits::RELAY_MEMORY),
        (RELAY, &limits::RELAY_SHARED),
        (MONITORS, &tui::TUI),
        (MONITORS, &tui::THEME),
        (MONITORS, &tui::KEYS),
        (&[Read::Exec, Read::Web], &web::WEB),
    ];
    let checked = |(checked_by, settings): (&'static [Read], &[Setting])| {
        let checked = move |setting: &Setting| Setting {
            checked_by,
            ..*setting
        };
        settings.iter().map(checked).collect::<Vec<_>>()
    };
    tables.into_iter().flat_map(checked).collect()
});

const CLIENT: [Setting; 2] = [
    Setting::new(
        "client.escape_prefix",
        Kind::ControlKey,
        Value::Text("Ctrl+]"),
        "The key that starts a command in an attached session.",
    )
    .to(&[
        Artefact::Cli,
        Artefact::Client,
        Artefact::Monitor,
        Artefact::WebMonitor,
    ]),
    Setting::new(
        "client.take_control_key",
        Kind::TakeControlKey,
        Value::Text("T"),
        "The key that takes control of a session shown elsewhere; not the escape prefix.",
    )
    .to(&[
        Artefact::Cli,
        Artefact::Client,
        Artefact::ClientLibrary,
        Artefact::Monitor,
        Artefact::WebMonitor,
    ]),
];

const SCROLLBACK: [Setting; 1] = [Setting::integer(
    "scrollback.max_rows",
    super::MAX_ROWS_RANGE,
    10_000,
    "Rows of history a session keeps for redrawing; 0 keeps none.",
)
.to(&[Artefact::Cli, Artefact::SessionDaemon])];

/// The example is the platform's folder, so `c2 config` shows one the
/// loader accepts.
const RUNTIME: [Setting; 1] = [Setting {
    path: "runtime.directory",
    kind: Kind::Directory,
    default: SettingDefault::Unset {
        meaning: "climon2 makes a folder for each climon2 home.",
        example: Example::Folder,
    },
    description: "The folder session sockets are made in, as an absolute path; only you may have access to it.",
    checked_by: &[],
    given_to: &[
        Artefact::Cli,
        Artefact::ClientLibrary,
        Artefact::SessionDaemon,
        Artefact::Monitor,
        Artefact::Relay,
        Artefact::WebMonitor,
    ],
}];

/// Every setting, in the order of the commented `config.toml`.
pub fn settings() -> &'static [Setting] {
    &SETTINGS
}

/// The setting at `path`, if there is one.
pub fn find(path: &str) -> Option<&'static Setting> {
    settings().iter().find(|setting| setting.path == path)
}
