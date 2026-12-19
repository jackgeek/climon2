//! What `c2 web` is told (spec #1300; resolution #1142, items 1 and 6).
//! Pure data: nothing here opens a socket or reads a file.
use crate::cli::UsageError;
use std::ffi::OsString;

/// The arguments of `c2 web`, and of the web monitor's executable the CLI
/// hands them to. It takes none yet: the flags that replace a setting for
/// one run arrive with their own tickets.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WebArgs;

impl WebArgs {
    /// Nothing. Anything else is a usage error.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, UsageError> {
        match arguments.into_iter().next() {
            None => Ok(Self),
            Some(_) => Err(UsageError),
        }
    }

    /// These arguments as [`WebArgs::parse`] reads them back.
    pub fn arguments(&self) -> Vec<OsString> {
        Vec::new()
    }
}
