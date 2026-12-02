//! Key files on Windows (ADR 0013). Windows has no file modes and no
//! `O_NOFOLLOW`, so a key file is opened as itself, never through a reparse
//! point, and is sound only when it is a plain file holding exactly the
//! private descriptor. A replace is a POSIX-semantics rename, which goes
//! through while climon2's readers hold the file with delete sharing, and
//! falls back to `MoveFileExW` where the file system has no such rename. A
//! replace refused by a holder is retried for up to a second. Windows cannot
//! flush a folder, so nothing more makes the rename durable.

use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED,
        ERROR_SHARING_VIOLATION, FALSE, GENERIC_READ,
    },
    Storage::FileSystem::{
        DELETE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FileRenameInfoEx, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        MoveFileExW, READ_CONTROL, SetFileInformationByHandle,
    },
};

/// How long a replace that a holder refuses is retried, and how often.
const RETRY_FOR: Duration = Duration::from_secs(1);
const RETRY_EVERY: Duration = Duration::from_millis(10);
/// `FILE_RENAME_FLAG_REPLACE_IF_EXISTS | FILE_RENAME_FLAG_POSIX_SEMANTICS`.
const REPLACE_POSIX: u32 = 0x1 | 0x2;
/// Every holder may go on reading, writing or deleting.
const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

/// The key file at `path`, opened as itself, a folder or a reparse point
/// included, for reading its contents and its descriptor. Every other holder
/// keeps its access, and a replace can go through while this is open.
pub(super) fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(GENERIC_READ | READ_CONTROL)
        .share_mode(SHARE_ALL)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

/// What makes the opened key file damaged before it is read, if anything.
pub(super) fn problem(file: &File) -> io::Result<Option<&'static str>> {
    let kind = kind_problem(file.metadata()?.file_attributes());
    if kind.is_some() {
        return Ok(kind);
    }
    if !crate::private::native::has_private_descriptor(file)? {
        return Ok(Some("not exactly the private owner and DACL"));
    }
    Ok(None)
}

/// A folder or a reparse point of any tag is not a key file.
fn kind_problem(attributes: u32) -> Option<&'static str> {
    if attributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Some("not a regular file");
    }
    None
}

/// Replaces `path` with the written `temporary`, retrying while a holder
/// refuses it.
pub(super) fn replace(written: File, temporary: &Path, path: &Path) -> io::Result<()> {
    let renamer = OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(SHARE_ALL)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(temporary)?;
    drop(written);
    retry(Instant::now() + RETRY_FOR, || {
        fallback(posix_rename(&renamer, path), || move_file(temporary, path))
    })
}

/// Windows cannot flush a folder: the rename is as durable as it gets.
pub(super) fn sync_folder(_directory: &Path) -> io::Result<()> {
    Ok(())
}

/// Runs `attempt` until it succeeds, fails for a reason a holder does not
/// explain, or `deadline` passes.
fn retry(deadline: Instant, mut attempt: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    loop {
        match attempt() {
            Err(error) if held(&error) && before(deadline) => thread::sleep(RETRY_EVERY),
            outcome => return outcome,
        }
    }
}

/// Whether deadline has not passed yet.
fn before(deadline: Instant) -> bool {
    deadline.checked_duration_since(Instant::now()).is_some()
}

/// A sharing violation or access denied: what a scanner, an indexer or a
/// backup tool holding the file causes.
fn held(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error().map(|code| code as u32),
        Some(ERROR_SHARING_VIOLATION | ERROR_ACCESS_DENIED)
    )
}

/// `first`, or `second` when the file system refused `first` as unsupported.
fn fallback(first: io::Result<()>, second: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
    match first {
        Err(error) if unsupported(&error) => second(),
        outcome => outcome,
    }
}

/// How a file system without POSIX-semantics renames refuses one.
fn unsupported(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error().map(|code| code as u32),
        Some(ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION)
    )
}

/// Renames the file `renamer` holds over `path`, with POSIX semantics: the
/// old file's holders keep what they opened.
fn posix_rename(renamer: &File, path: &Path) -> io::Result<()> {
    let name: Vec<u16> = path.as_os_str().encode_wide().collect();
    let size = size_of::<FILE_RENAME_INFO>() + size_of_val(name.as_slice());
    // u64 units keep the structure aligned; the buffer covers `size` bytes.
    let mut buffer = vec![0u64; size.div_ceil(size_of::<u64>())];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // The buffer is large enough for the structure and the whole name.
    unsafe {
        (*info).Anonymous.Flags = REPLACE_POSIX;
        (*info).FileNameLength = size_of_val(name.as_slice()) as u32;
        std::ptr::copy_nonoverlapping(name.as_ptr(), (*info).FileName.as_mut_ptr(), name.len());
    }
    // The handle is open with DELETE access and the buffer outlives the call.
    let renamed = unsafe {
        SetFileInformationByHandle(
            renamer.as_raw_handle(),
            FileRenameInfoEx,
            buffer.as_ptr().cast(),
            size as u32,
        )
    };
    if renamed == FALSE {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Moves `temporary` over `path`, written through to disk.
fn move_file(temporary: &Path, path: &Path) -> io::Result<()> {
    let wide = |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
    let (from, to) = (wide(temporary), wide(path));
    // Both names are NUL-terminated and outlive the call.
    let moved = unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved == FALSE {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, fs};

    fn os(code: u32) -> io::Error {
        io::Error::from_raw_os_error(code as i32)
    }

    #[test]
    fn a_folder_or_a_reparse_point_is_not_a_key_file() {
        assert_eq!(
            kind_problem(FILE_ATTRIBUTE_DIRECTORY),
            Some("not a regular file")
        );
        assert_eq!(
            kind_problem(FILE_ATTRIBUTE_REPARSE_POINT),
            Some("not a regular file")
        );
        assert_eq!(kind_problem(0x80), None);
        assert_eq!(kind_problem(0x20), None);
    }

    #[test]
    fn only_a_sharing_violation_or_access_denied_is_a_holder() {
        assert!(held(&os(ERROR_SHARING_VIOLATION)));
        assert!(held(&os(ERROR_ACCESS_DENIED)));
        assert!(!held(&os(ERROR_NOT_SUPPORTED)));
        assert!(!held(&io::Error::other("no code")));
    }

    #[test]
    fn only_a_refusal_as_unsupported_falls_back() {
        for code in [
            ERROR_INVALID_PARAMETER,
            ERROR_NOT_SUPPORTED,
            ERROR_INVALID_FUNCTION,
        ] {
            let fell_back = Cell::new(false);
            let outcome = fallback(Err(os(code)), || {
                fell_back.set(true);
                Ok(())
            });
            assert!(outcome.is_ok() && fell_back.get(), "{code}");
        }
        for first in [Ok(()), Err(os(ERROR_ACCESS_DENIED))] {
            let expected = first.as_ref().map_err(io::Error::raw_os_error).copied();
            let outcome = fallback(first, || panic!("no fallback"));
            assert_eq!(outcome.map_err(|error| error.raw_os_error()), expected);
        }
    }

    #[test]
    fn a_held_file_is_retried_until_it_is_let_go() {
        let attempts = Cell::new(0);
        let outcome = retry(Instant::now() + Duration::from_secs(5), || {
            attempts.set(attempts.get() + 1);
            if attempts.get() < 3 {
                Err(os(ERROR_SHARING_VIOLATION))
            } else {
                Ok(())
            }
        });
        assert!(outcome.is_ok());
        assert_eq!(attempts.get(), 3);
    }

    #[test]
    fn a_held_file_is_retried_only_until_the_deadline() {
        let started = Instant::now();
        let attempts = Cell::new(0);
        let outcome = retry(started + Duration::from_millis(100), || {
            attempts.set(attempts.get() + 1);
            Err(os(ERROR_ACCESS_DENIED))
        });
        assert_eq!(outcome.unwrap_err().raw_os_error(), Some(5));
        // Every attempt fails, so a retry that ignored its deadline would never end.
        assert!(started.elapsed() >= Duration::from_millis(100));
        assert!(attempts.get() > 1);
    }

    #[test]
    fn any_other_failure_is_not_retried() {
        let attempts = Cell::new(0);
        let outcome = retry(Instant::now() + Duration::from_secs(5), || {
            attempts.set(attempts.get() + 1);
            Err(os(ERROR_NOT_SUPPORTED))
        });
        assert_eq!(outcome.unwrap_err().raw_os_error(), Some(50));
        assert_eq!(attempts.get(), 1);
    }

    /// The fallback the POSIX rename never needs on NTFS, run on its own.
    #[test]
    fn the_fallback_move_replaces_an_existing_file() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("new"), folder.path().join("key"));
        fs::write(&from, b"new key").unwrap();
        fs::write(&to, b"old key").unwrap();

        move_file(&from, &to).unwrap();

        assert_eq!(fs::read(&to).unwrap(), b"new key");
        assert!(!from.exists());
        assert!(move_file(&from, &to).is_err(), "a missing source fails");
    }
}
