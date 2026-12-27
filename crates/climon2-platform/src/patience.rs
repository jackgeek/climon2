//! Waiting out another program that has a file open (#1259): on Windows an
//! antivirus scanner, an indexer or a backup tool can refuse a read or a
//! replace of a file for as long as it holds it. A key file is waited for
//! for up to a second (ADR 0013, decisions 3 and 4), and so is every file
//! climon2 reads or replaces through a [`Patience`]: the same retry, on the
//! same three error codes. On Unix nothing holds a file against a reader, so
//! each attempt is made once.

use std::{io, path::Path, time::Duration};

/// One second of waiting, shared by everything done with it: three files
/// refused in a row cost a start one second, not three.
#[derive(Debug, Default)]
pub struct Patience {
    /// How much of the second has gone.
    spent: Duration,
}

impl Patience {
    /// Runs `attempt`, which reads, replaces or removes the file at `path`, again
    /// while a holder refuses it and this patience lasts. Then the last
    /// attempt's own error stands. With none left it is still tried once.
    pub fn attempt<T>(
        &mut self,
        path: &Path,
        attempt: impl FnMut() -> io::Result<T>,
    ) -> io::Result<T> {
        os::patiently(path, &mut self.spent, attempt)
    }
}

#[cfg(unix)]
#[path = "patience.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "patience.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
