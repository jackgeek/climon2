//! The host's side of transport plugins (spec #2370): what every climon2
//! program that names, lists or runs a plugin shares. It finds a plugin by
//! its name in one of two fixed places (#2388), checks that its files are
//! the ones their user installed (#2389) and reads its metadata file, reads
//! the options files of a home once (#2392), and talks to a started plugin:
//! `hello` (#2391), then `start` and the plugin's `state` notices (#2392),
//! and at the hub end `resolve`, `release` and `ready` (#2395). It holds the
//! one prompt a plugin has open, `show` or `ask`, until its user replies or
//! the plugin withdraws it with `prompt-done` (#2394), and lays out the box
//! a screen draws it in ([`PromptBox`], #2406). It stops a plugin,
//! kills one that breaks the contract and restarts one that crashed
//! (#2393). The plugin's program is run as a process of the host's (#2396).
//! It creates nothing and prints nothing.
//!
//! [`Places::load`] and then [`Snapshot::of`] are the way to a plugin that
//! is to be started, and [`Places::list`] what `c2 plugin list` and the
//! transport choosers show. [`Host`] talks to a started plugin through its
//! [`Pipes`], on the time its caller passes in, and [`Plugin`] keeps one
//! named plugin checked, started and restarted through a [`Launch`]:
//! [`Programs`] is the one that runs the plugin's file, and a test hands
//! in one that starts nothing. Whatever a plugin writes is
//! untrusted: it is cut into bounded lines by [`Lines`] and checked before
//! it is used, and its addresses are kept only in the shapes of
//! [`Address`].
// The unit tests share their prompts with other crates' tests, which name
// this crate.
#[cfg(test)]
extern crate self as climon2_plugin_host;

mod address;
mod condition;
mod declared;
mod diagnostics;
mod entry;
mod envelope;
mod facts;
mod file_check;
mod hello;
mod host;
mod line;
mod metadata;
mod options;
mod pipes;
mod places;
mod plain;
mod program;
mod prompt_box;
mod report;
mod restart;
mod sentence;
mod start;
mod toml_file;
mod uses;

pub use address::{Address, HostPort, TransportAddress, WebAddress};
pub use declared::Declared;
pub use diagnostics::{LONGEST_DIAGNOSTIC, MOST_DIAGNOSTICS};
pub use entry::Entry;
pub use envelope::{Code, Fault, Id};
pub use facts::{Facts, LONGEST_PROVIDER, Reach, Reads};
pub use hello::{Started, Unloaded};
pub use host::{
    Answer, LONGEST_ANSWER, LONGEST_PROMPT_CODE, LONGEST_PROMPT_TEXT, LONGEST_PROMPT_URL, Prompt,
    PromptKind, PromptNumber, Reply,
};
pub use host::{Candidates, MOST_CANDIDATES, RESOLVE_WITHIN, RelayNumber, Unresolved};
pub use host::{Event, HELLO_WITHIN, Host, START_WITHIN, STOP_WITHIN, State};
pub use line::{LONGEST_LINE, Lines, Violation};
pub use metadata::{Metadata, Role};
pub use options::{Options, Snapshot};
pub use pipes::{MOST_UNWRITTEN, Pipes, Read};
pub use places::{Files, Found, Listed, NeverRun, Origin, Places};
pub use program::{Program, Programs};
pub use prompt_box::{PromptBox, Replied, Room, Stroke};
pub use report::{MOST_ADDRESSES, Report, Up};
pub use restart::{
    Crash, FIRST_DELAY, LONGEST_DELAY, Launch, Plugin, STEADY_AFTER, Standing, TURN_EVERY, Talking,
};
pub use sentence::UNUSABLE_ADDRESS;
pub use start::{AtStart, Serving};
pub use uses::Uses;

/// The platform seam's plugin file check and what it refuses a plugin for.
pub use climon2_platform::plugin_file::{Check, Checked, File, How, Part, Refusal, Unchecked};

use climon2_core::plugin::PluginName;

use std::fmt;

/// Why the host does not start a plugin: the state `Not loaded`, always a
/// warning. Its text is the host's one sentence for the reason (#938).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NotLoaded {
    /// Its files fail the check before every start (#2389): it is not
    /// installed, or a file or their folder is not as the check wants it.
    Files(Refusal),
    /// Its metadata file is unreadable, over the size cap or not valid TOML.
    MetadataUnreadable,
    /// Its metadata file does not declare the role or end wanted, or its
    /// reply to `hello` lacks one that was wanted or that the file declares.
    Lacks(Role),
    /// It was started and then stopped at the first exchange.
    AtHello(AtHello),
    /// Its options file cannot be handed to it whole and exact (#977, item
    /// 13), so it was not started.
    BadOptions(PluginName),
    /// It was started and then stopped before it acknowledged `start`.
    AtStart(AtStart),
    /// It was started and broke the contract before it acknowledged
    /// `start`, so it was killed.
    BrokeContract(Violation),
    /// This platform has no way to start a plugin yet (#2441), so it was
    /// not started.
    NoStart,
}

/// Why a started plugin was stopped at the first exchange (#905, item 11).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AtHello {
    /// It did not answer `hello` in time.
    NoAnswer,
    /// Its reply names another plugin, or none.
    AnotherName,
    /// It picked no contract version the host offered.
    NoVersion,
    /// It answered with an error other than `unsupported-version`.
    Failed,
    /// It closed its output before it answered.
    Exited,
}

impl From<AtHello> for NotLoaded {
    fn from(why: AtHello) -> Self {
        Self::AtHello(why)
    }
}

/// The host's sentence for each [`AtHello`], in the order of its variants.
const AT_HELLO: [&str; 5] = [
    sentence::NO_ANSWER,
    "it answered under another name",
    "it speaks no contract version this climon2 speaks",
    "the plugin failed",
    sentence::EXITED,
];

impl fmt::Display for AtHello {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sentence = AT_HELLO[*self as usize];
        formatter.write_str(&sentence::timed(sentence, HELLO_WITHIN))
    }
}

impl NotLoaded {
    /// There is no file at the one place its name may be.
    pub const NOT_INSTALLED: Self = Self::Files(Refusal::Missing(File::Executable));
    pub const METADATA_MISSING: Self = Self::Files(Refusal::Missing(File::Metadata));
}

impl fmt::Display for NotLoaded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AtHello(why) => why.fmt(formatter),
            Self::AtStart(why) => why.fmt(formatter),
            Self::BrokeContract(violation) => violation.fmt(formatter),
            unstarted => formatter.write_str(&unstarted.kept_from_start()),
        }
    }
}

impl NotLoaded {
    /// The sentence for a plugin that was never started.
    fn kept_from_start(&self) -> String {
        let sentence = match self {
            Self::BadOptions(name) => return Code::BadOptions.sentence(name),
            Self::Files(refusal) => file_check::sentence(*refusal),
            Self::Lacks(role) => role.lacking(),
            other => other.unusable(),
        };
        sentence.to_owned()
    }

    /// The sentence for a plugin that nothing of its own files or options
    /// can be done with: its metadata file, or this platform.
    fn unusable(&self) -> &'static str {
        match self {
            Self::NoStart => "it cannot be started on Windows yet",
            _ => "its metadata file cannot be read",
        }
    }
}

impl std::error::Error for NotLoaded {}

impl From<Refusal> for NotLoaded {
    fn from(refusal: Refusal) -> Self {
        Self::Files(refusal)
    }
}
