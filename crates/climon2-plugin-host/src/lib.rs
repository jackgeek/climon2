//! The host's side of transport plugins (spec #2370): what every climon2
//! program that names, lists or runs a plugin shares. So far it finds a
//! plugin by its name in one of two fixed places and reads its metadata
//! file (#2388), and holds the first exchange with a started one (#2391).
//! It starts nothing, creates nothing and prints nothing.
//!
//! [`Places::load`] is the way to a plugin that is to be started, and
//! [`Places::list`] what `c2 plugin list` and the transport choosers show.
//! [`Host`] talks to a started plugin through its [`Pipes`], on the time
//! its caller passes in. Whatever a plugin writes is untrusted: it is cut
//! into bounded lines by [`Lines`] and checked before it is used.
mod envelope;
mod hello;
mod host;
mod line;
mod metadata;
mod pipes;
mod places;
mod uses;

pub use envelope::{Code, Fault, Id};
pub use hello::{Refusal, Started};
pub use host::{Event, HELLO_WITHIN, Host, State};
pub use line::{LONGEST_LINE, Lines, Violation};
pub use metadata::{Metadata, Role};
pub use pipes::{Pipes, Read};
pub use places::{Files, Found, Listed, NeverRun, Origin, Places};
pub use uses::Uses;

use std::fmt;

/// Why the host does not start a plugin: the state `Not loaded`, always a
/// warning. Its text is the host's one sentence for the reason (#938).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotLoaded {
    /// There is no file at the one place its name may be.
    NotInstalled,
    MetadataMissing,
    /// Not a file, unreadable, over the size cap or not valid TOML.
    MetadataUnreadable,
    /// Its metadata file does not declare the role or end wanted, or its
    /// reply to `hello` lacks one that was wanted or that the file declares.
    Lacks(Role),
    /// It did not answer `hello` in time.
    NoAnswer,
    /// Its reply to `hello` names another plugin, or none.
    AnotherName,
    /// It picked no contract version the host offered.
    NoVersion,
    /// It answered `hello` with an error.
    Failed,
    /// It closed its output before it answered `hello`.
    Exited,
}

impl fmt::Display for NotLoaded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotInstalled => "not installed",
            Self::MetadataMissing => "its metadata file is missing",
            Self::MetadataUnreadable => "its metadata file cannot be read",
            Self::Lacks(role) => role.lacking(),
            Self::NoAnswer => "it did not answer within 10 seconds",
            Self::AnotherName => "it answered under another name",
            Self::NoVersion => "it speaks no contract version this climon2 speaks",
            Self::Failed => "the plugin failed",
            Self::Exited => "it exited unexpectedly",
        })
    }
}

impl std::error::Error for NotLoaded {}
