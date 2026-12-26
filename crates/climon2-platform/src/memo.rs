//! The memo seam (ADR 0003; spec #1300, resolution #915, item 9): what a
//! program that restarts in place for an upgrade remembers, on its way to
//! the program of the new version that takes its place. It goes through the
//! restart itself: it is held in memory that only the two programs can
//! reach, and never written to an argument, to the environment or to a
//! file. The environment names only where it is held, as [`VARIABLE`].
//!
//! - [`Memo::holding`] holds parts, each whole or not at all, for as long as
//!   there is room for the next.
//! - [`Memo::pass`] gives it up to the program a command runs, and to no
//!   other, and names it in that program's environment.
//! - [`handed`] finds that value in the new program's environment, and
//!   [`Memo::take`] takes the memo there, once, and leaves nothing of it
//!   behind.
//!
//! A memo is small: [`MOST`] bytes at most, in parts of [`PART_MOST`] at
//! most. What does not fit is not held, and the program that gives it says
//! what it leaves out.
//!
//! What differs. On macOS and Linux (`memo.unix.rs`) the memo is in a pipe
//! that nobody writes to any more, and the value is the number of the
//! descriptor that reads it, which stays open across the exec that makes
//! this process the new program and closes on every other. Windows
//! (`memo.windows.rs`) has no memo yet: the upgrade restart of the web
//! monitor, the one program that gives one, is
//! [#1438](https://github.com/jackgeek/climon2/issues/1438)'s to build there.

use std::{
    ffi::{OsStr, OsString},
    io,
    process::Command,
};

/// The environment variable that names the memo. On macOS and Linux its
/// value is the descriptor that reads it, in decimal.
pub const VARIABLE: &str = "CLIMON2_WEB_MEMO";

/// The most bytes a memo holds.
pub const MOST: usize = 16 * 1024;

/// The most bytes one part of a memo has.
pub const PART_MOST: usize = 512;

/// What a program remembers, on its way to the program that takes its
/// place.
#[derive(Debug)]
pub struct Memo(os::Memo);

impl Memo {
    /// A memo that holds the first of `parts`, each whole and in order, and
    /// how many: all of them, or as many as there is room for, which is
    /// [`MOST`] bytes or what the system has, if that is less. A part
    /// longer than [`PART_MOST`] is an error.
    pub fn holding(parts: &[&[u8]]) -> io::Result<(Self, usize)> {
        let (memo, held) = os::holding(parts)?;
        Ok((Self(memo), held))
    }

    /// Gives the memo up to the program `command` runs, and to no other:
    /// `command`'s environment names it as [`VARIABLE`], over this
    /// process's own. This process no longer owns it.
    pub fn pass(self, command: &mut Command) -> io::Result<()> {
        os::pass(self.0, command)
    }

    /// The bytes of the memo that `value`, [`VARIABLE`]'s value, names.
    /// Nothing of it is left: it can be taken once. A value that names
    /// anything else is an error, and what it named is left open and
    /// untouched; a memo of more than [`MOST`] bytes is an error too.
    pub fn take(value: &OsStr) -> io::Result<Vec<u8>> {
        os::take(value)
    }
}

/// The memo `environment` names, if a program restarting for an upgrade
/// started this one: the value of its last variable named [`VARIABLE`]. On
/// macOS and Linux a name matches exactly; on Windows, as Windows names
/// variables, in any case.
pub fn handed(environment: &[(OsString, OsString)]) -> Option<&OsString> {
    let (_, value) = environment
        .iter()
        .rev()
        .find(|(name, _)| os::names_variable(name))?;
    Some(value)
}

#[cfg(unix)]
#[path = "memo.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "memo.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
