//! The host's side of transport plugins (spec #2370): what every climon2
//! program that names, lists or runs a plugin shares. So far it finds a
//! plugin by its name in one of two fixed places (#2388), checks that its
//! files are the ones their user installed (#2389) and reads its metadata
//! file. It starts nothing, creates nothing and prints nothing.
//!
//! [`Places::load`] is the way to a plugin that is to be started, and
//! [`Places::list`] what `c2 plugin list` and the transport choosers show.
mod file_check;
mod metadata;
mod places;
mod uses;

pub use metadata::{Metadata, Role};
pub use places::{Files, Found, Listed, NeverRun, Origin, Places};
pub use uses::Uses;

/// The platform seam's plugin file check and what it refuses a plugin for.
pub use climon2_platform::plugin_file::{Check, File, How, Part, Refusal, Unchecked};

use std::fmt;

/// Why the host does not start a plugin: the state `Not loaded`, always a
/// warning. Its text is the host's one sentence for the reason (#938).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotLoaded {
    /// Its files fail the check before every start (#2389): it is not
    /// installed, or a file or their folder is not as the check wants it.
    Files(Refusal),
    /// Its metadata file is unreadable, over the size cap or not valid TOML.
    MetadataUnreadable,
    /// Its metadata file does not declare the role or end wanted.
    Lacks(Role),
}

impl NotLoaded {
    /// There is no file at the one place its name may be.
    pub const NOT_INSTALLED: Self = Self::Files(Refusal::Missing(File::Executable));
    pub const METADATA_MISSING: Self = Self::Files(Refusal::Missing(File::Metadata));
}

impl fmt::Display for NotLoaded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Files(refusal) => file_check::sentence(*refusal),
            Self::MetadataUnreadable => "its metadata file cannot be read",
            Self::Lacks(role) => role.lacking(),
        })
    }
}

impl std::error::Error for NotLoaded {}

impl From<Refusal> for NotLoaded {
    fn from(refusal: Refusal) -> Self {
        Self::Files(refusal)
    }
}
