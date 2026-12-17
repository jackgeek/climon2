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
    /// Runs `attempt`, which reads or replaces the file at `path`, again
    /// while a holder refuses it and this patience lasts. Then the last
    /// attempt's own error stands. With none left it is still tried once.
    pub fn attempt<T>(
        &mut self,
        path: &Path,
        attempt: impl FnMut() -> io::Result<T>,
    ) -> io::Result<T> {
        native::patiently(path, &mut self.spent, attempt)
    }
}

#[cfg(unix)]
mod native {
    use std::{io, path::Path, time::Duration};

    pub(super) fn patiently<T>(
        _path: &Path,
        _spent: &mut Duration,
        mut attempt: impl FnMut() -> io::Result<T>,
    ) -> io::Result<T> {
        attempt()
    }

    #[cfg(test)]
    mod tests {
        use super::super::*;

        /// The Windows codes of a holder are other errors here: 5 is a
        /// failing disk.
        #[test]
        fn nothing_is_tried_again_on_unix() {
            for code in [5, 32, 33] {
                let mut tries = 0;
                let refused = Patience::default().attempt(Path::new("file"), || {
                    tries += 1;
                    Err::<(), _>(io::Error::from_raw_os_error(code))
                });
                assert_eq!(refused.unwrap_err().raw_os_error(), Some(code));
                assert_eq!(tries, 1);
            }
            let read = Patience::default().attempt(Path::new("file"), || Ok("read"));
            assert_eq!(read.unwrap(), "read");
        }
    }
}

#[cfg(windows)]
#[path = "patience/windows.rs"]
mod native;
