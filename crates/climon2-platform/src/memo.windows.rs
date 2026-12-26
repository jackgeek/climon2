//! The memo on Windows: none yet. The web monitor, the one program that
//! gives a memo, does not run on Windows
//! ([#1433](https://github.com/jackgeek/climon2/issues/1433)), and its
//! upgrade restart there is
//! [#1438](https://github.com/jackgeek/climon2/issues/1438)'s to build.
//! Until then nothing is held, passed or taken, and each says so.

use super::VARIABLE;
use std::{ffi::OsStr, io, process::Command};

/// No memo is ever made here.
#[derive(Debug)]
pub(super) struct Memo;

/// Why there is no memo.
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "a restart passes no memo on Windows yet",
    )
}

pub(super) fn holding(_parts: &[&[u8]]) -> io::Result<(Memo, usize)> {
    Err(unsupported())
}

pub(super) fn pass(_memo: Memo, _command: &mut Command) -> io::Result<()> {
    Err(unsupported())
}

pub(super) fn take(_value: &OsStr) -> io::Result<Vec<u8>> {
    Err(unsupported())
}

/// Whether `name` is [`VARIABLE`]'s: in any case, as Windows names
/// variables.
pub(super) fn names_variable(name: &OsStr) -> bool {
    name.eq_ignore_ascii_case(VARIABLE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is held, passed or taken, and each says that it is not
    /// supported.
    #[test]
    fn a_memo_is_not_supported_yet() {
        let unsupported = |error: io::Error| error.kind() == io::ErrorKind::Unsupported;
        assert!(unsupported(holding(&[b"a"]).unwrap_err()));
        assert!(unsupported(pass(Memo, &mut Command::new("x")).unwrap_err()));
        assert!(unsupported(take(OsStr::new("3")).unwrap_err()));
    }

    /// The variable is named in any case, and no other name is its.
    #[test]
    fn the_variable_is_named_in_any_case() {
        assert!(names_variable(OsStr::new(VARIABLE)));
        assert!(names_variable(OsStr::new("climon2_web_memo")));
        assert!(!names_variable(OsStr::new("CLIMON2_WEB_MEMO2")));
        assert!(!names_variable(OsStr::new("")));
    }
}
