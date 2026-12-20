//! Unix makes each attempt once: nothing holds a file against a reader.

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
