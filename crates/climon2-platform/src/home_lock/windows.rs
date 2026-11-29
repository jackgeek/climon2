//! The home lock on Windows (ADR 0013). `LockFileEx` belongs to the process
//! that took it and cannot be handed to a restarted relay, so the lock is the
//! open itself: the holder opens the file for writing and lets others only
//! read it. Every other taker asks for write access and is refused with a
//! sharing violation, then opens the file to read the holder's note. Windows
//! closes the holder's handle however the holder ends, and the handle is
//! never inherited by a child. The file is created with the private
//! descriptor, opened as itself, never through a reparse point, and checked
//! as a key file is: a plain file holding exactly the private descriptor.

use super::Lock;
use crate::private::create_new_file;
use std::{
    fs::{File, OpenOptions},
    io,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, READ_CONTROL,
    },
};

/// Creates the lock file at `path` when missing, then takes the lock or
/// opens the file for the holder's note.
pub(super) fn lock(path: &Path) -> io::Result<Lock> {
    create(path)?;
    match open(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ) {
        Err(error) if busy(&error) => reader(path).map(Lock::Busy),
        opened => plain(opened?, path).map(Lock::Held),
    }
}

/// How long a waiting taker pauses before it tries the lock again: Windows
/// has no wait for another open to close.
const PAUSE: Duration = Duration::from_millis(10);

/// The lock file at `path`, taken as [`lock`] takes it, once this process
/// holds the lock: it tries again each [`PAUSE`] while another holder has it.
pub(super) fn wait(path: &Path) -> io::Result<File> {
    loop {
        if let Lock::Held(file) = lock(path)? {
            return Ok(file);
        }
        thread::sleep(PAUSE);
    }
}

/// The held lock file at `path`, opened to read the holder's note, which the
/// holder's sharing allows.
fn reader(path: &Path) -> io::Result<File> {
    let file = open(
        path,
        GENERIC_READ,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
    )?;
    plain(file, path)
}

/// A new, private lock file at `path`, unless something is there already.
fn create(path: &Path) -> io::Result<()> {
    match create_new_file(path) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => Ok(()),
    }
}

/// The file at `path` itself, a reparse point included, with `access`,
/// letting others `share` it.
fn open(path: &Path, access: u32, share: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access | READ_CONTROL)
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

/// `file`, unless it is a folder, a reparse point, or lacks exactly the
/// private descriptor.
fn plain(file: File, path: &Path) -> io::Result<File> {
    let kind = file.metadata()?.file_attributes()
        & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT);
    if kind != 0 {
        return Err(unsound(path, "not a plain file"));
    }
    if !crate::private::native::has_private_descriptor(&file)? {
        return Err(unsound(path, "not exactly the private owner and DACL"));
    }
    Ok(file)
}

fn unsound(path: &Path, problem: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("lock file {}: {problem}", path.display()),
    )
}

/// The refusal another holder's open causes.
fn busy(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sharing_violation_means_another_holder() {
        assert!(busy(&io::Error::from_raw_os_error(32)));
        assert!(!busy(&io::Error::from_raw_os_error(5)));
        assert!(!busy(&io::Error::other("no code")));
    }
}
