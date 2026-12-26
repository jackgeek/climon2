//! The host's side of transport plugins (spec #2370): what every climon2
//! program that names, lists or runs a plugin shares. So far it finds a
//! plugin by its name in one of two fixed places (#2388), checks that its
//! files are the ones their user installed (#2389) and reads its metadata
//! file. It starts nothing, creates nothing and prints nothing.
//!
//! [`Places::load`] is the way to a plugin that is to be started, and
//! [`Places::list`] what `c2 plugin list` and the transport choosers show.
mod metadata;
mod places;
mod uses;

pub use metadata::{Metadata, Role};
pub use places::{Files, Found, Listed, NeverRun, Origin, Places};
pub use uses::Uses;

/// The platform seam's plugin file check, and the part of a plugin it
/// finds fault with.
pub use climon2_platform::plugin_file::{Check, Part};

use climon2_platform::plugin_file::{File, Refusal};
use std::fmt;

/// Why the host does not start a plugin: the state `Not loaded`, always a
/// warning. Its text is the host's one sentence for the reason (#938).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotLoaded {
    /// There is no file at the one place its name may be.
    NotInstalled,
    /// Its executable is no regular file, or nobody may run it.
    NotExecutable,
    MetadataMissing,
    /// Not a file, unreadable, over the size cap or not valid TOML.
    MetadataUnreadable,
    /// A file or their folder is owned by neither the user nor root.
    OwnedByAnother(Part),
    /// Group or others may write a file or their folder.
    Writable(Part),
    /// A file or their folder could not be examined.
    Unchecked,
    /// Windows has no file check yet (#2440), so no plugin starts there.
    NoWindowsCheck,
    /// Its metadata file does not declare the role or end wanted.
    Lacks(Role),
}

impl fmt::Display for NotLoaded {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotInstalled => "not installed",
            Self::NotExecutable => "not a regular executable file",
            Self::MetadataMissing => "its metadata file is missing",
            Self::MetadataUnreadable => "its metadata file cannot be read",
            Self::OwnedByAnother(Part::Executable) => "owned by another user",
            Self::OwnedByAnother(Part::Metadata) => "its metadata file is owned by another user",
            Self::OwnedByAnother(Part::Folder) => "in a directory owned by another user",
            Self::Writable(Part::Executable) => "writable by group or others",
            Self::Writable(Part::Metadata) => "its metadata file is writable by group or others",
            Self::Writable(Part::Folder) => "in a directory writable by group or others",
            Self::Unchecked => "its files cannot be checked",
            Self::NoWindowsCheck => "its files cannot be checked on Windows yet",
            Self::Lacks(role) => role.lacking(),
        })
    }
}

impl std::error::Error for NotLoaded {}

impl From<Refusal> for NotLoaded {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Missing(File::Executable) => Self::NotInstalled,
            Refusal::Missing(File::Metadata) => Self::MetadataMissing,
            Refusal::NotRegular(File::Executable) => Self::NotExecutable,
            Refusal::NotRegular(File::Metadata) => Self::MetadataUnreadable,
            Refusal::OwnedByAnother(part) => Self::OwnedByAnother(part),
            Refusal::Writable(part) => Self::Writable(part),
            Refusal::Unreadable => Self::Unchecked,
            Refusal::NoCheck => Self::NoWindowsCheck,
        }
    }
}
