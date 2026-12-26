//! The host's side of transport plugins (spec #2370): what every climon2
//! program that names, lists or runs a plugin shares. So far it finds a
//! plugin by its name in one of two fixed places and reads its metadata
//! file (#2388). It starts nothing, creates nothing and prints nothing.
//!
//! [`Places::load`] is the way to a plugin that is to be started, and
//! [`Places::list`] what `c2 plugin list` and the transport choosers show.
mod metadata;
mod places;
mod uses;

pub use metadata::{Metadata, Role};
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
    /// Its metadata file does not declare the role or end wanted.
    Lacks(Role),
}

impl fmt::Display for NotLoaded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotInstalled => "not installed",
            Self::MetadataMissing => "its metadata file is missing",
            Self::MetadataUnreadable => "its metadata file cannot be read",
            Self::Lacks(Role::Web) => "it has no web role",
            Self::Lacks(Role::Hub) => "it has no link role for a hub",
            Self::Lacks(Role::Relay) => "it has no link role for a relay",
        })
    }
}

impl std::error::Error for NotLoaded {}
