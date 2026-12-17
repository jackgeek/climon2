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
    /// The artefacts handed its value, or that none is yet.
    pub given_to: Given,
}

/// Which artefacts a setting's value is handed to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Given {
    /// These artefacts, at least one.
    To(&'static [Artefact]),
    /// None yet: the reads that check it accept and validate it, but no
    /// artefact is handed it (owner decision on #1054). A setting whose
    /// value starts reaching an artefact must say which.
    NotYetUsed,
}

/// One of the four reads of `config.toml`, each by the program that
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
    /// An inline table of `color`, `bold`, `inverted` and `italic`, each
    /// optional.
    Style,
    /// An inline table holding a border `color`.
    Border,
    /// A list of tables, each an `item` and an optional `width`.
    StatusItems,
    /// An absolute path a session's socket fits under.
    Directory,
    /// A table from command ID to a key, a list of up to two keys, or `[]`.
    KeyBindings,
}

/// What a setting is when the file leaves it out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingDefault {
    /// A constant, as written.
    Value(Value),
    /// No single default: what leaving it unset does, and an example value
    /// written as TOML.
    Unset {
        meaning: &'static str,
        example: &'static str,
    },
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
    },
    Border {
        color: &'static str,
    },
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
            given_to: Given::To(&[]),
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

const EXEC_AND_MONITOR: &[Read] = &[Read::Exec, Read::Monitor];

/// Every table's settings with the reads that check that table.
static SETTINGS: LazyLock<Vec<Setting>> = LazyLock::new(|| {
    let tables: [(&'static [Read], &[Setting]); 11] = [
        (&[Read::Exec, Read::Attach, Read::Monitor], &CLIENT),
        (&[Read::Exec], &SCROLLBACK),
        (&[Read::Exec, Read::Monitor, Read::Relay], &RUNTIME),
        (EXEC_AND_MONITOR, &limits::MONITOR_FIRST),
        (EXEC_AND_MONITOR, &limits::MONITOR_SHARED),
        (EXEC_AND_MONITOR, &limits::MONITOR_LAST),
        (&[Read::Relay], &limits::RELAY_MEMORY),
        (&[Read::Relay], &limits::RELAY_SHARED),
        (EXEC_AND_MONITOR, &tui::TUI),
        (EXEC_AND_MONITOR, &tui::THEME),
        (EXEC_AND_MONITOR, &tui::KEYS),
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
    .to(Given::To(&[
        Artefact::Cli,
        Artefact::Client,
        Artefact::Monitor,
    ])),
    Setting::new(
        "client.take_control_key",
        Kind::TakeControlKey,
        Value::Text("T"),
        "The key that takes control of a session shown elsewhere; not the escape prefix.",
    )
    .to(Given::To(&[
        Artefact::Cli,
        Artefact::Client,
        Artefact::ClientLibrary,
        Artefact::Monitor,
    ])),
];

const SCROLLBACK: [Setting; 1] = [Setting::integer(
    "scrollback.max_rows",
    super::MAX_ROWS_RANGE,
    10_000,
    "Rows of history a session keeps for redrawing; 0 keeps none.",
)
.to(Given::To(&[Artefact::Cli, Artefact::SessionDaemon]))];

/// The example is a path of this platform's, so `c2 config` shows one the
/// loader accepts.
const RUNTIME: [Setting; 1] = [Setting {
    path: "runtime.directory",
    kind: Kind::Directory,
    default: SettingDefault::Unset {
        meaning: "climon2 makes a folder for each climon2 home.",
        example: crate::layout::EXAMPLE_DIRECTORY,
    },
    description: "The folder session sockets are made in, as an absolute path; only you may have access to it.",
    checked_by: &[],
    given_to: Given::To(&[
        Artefact::Cli,
        Artefact::ClientLibrary,
        Artefact::SessionDaemon,
        Artefact::Monitor,
        Artefact::Relay,
    ]),
}];

/// Every setting, in the order of the commented `config.toml`.
pub fn settings() -> &'static [Setting] {
    &SETTINGS
}

/// The setting at `path`, if there is one.
pub fn find(path: &str) -> Option<&'static Setting> {
    settings().iter().find(|setting| setting.path == path)
}
