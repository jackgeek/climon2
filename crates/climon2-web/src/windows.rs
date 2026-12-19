//! The web monitor on Windows. Until
//! [#1433](https://github.com/jackgeek/climon2/issues/1433) builds it
//! there, the executable only says that it is not available yet.
use crate::Error;
use std::ffi::OsString;

/// Refuses, whatever the arguments, with the climon2 error code.
pub fn run(_arguments: impl IntoIterator<Item = OsString>) -> Result<u32, Error> {
    Err(Error::new(
        climon2_core::exit::CLIMON2_ERROR,
        "the web monitor is not yet available on Windows",
    ))
}
