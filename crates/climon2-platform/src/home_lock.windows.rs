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
    fs::{self, File, OpenOptions},
    io,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_SHARING_VIOLATION, GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFileInformationByHandle, READ_CONTROL,
    },
};

/// Creates the lock file at `path` when missing, then takes the lock or
/// opens the file for the holder's note.
pub(super) fn lock(path: &Path) -> io::Result<Lock> {
    tried(opened(path)?)
}

/// The lock file, made: Windows holds the lock by the open itself.
pub(super) type Opened = PathBuf;

/// Creates the lock file at `path` when missing.
pub(super) fn opened(path: &Path) -> io::Result<PathBuf> {
    create(path)?;
    Ok(path.to_owned())
}

/// Takes the lock on the file at `path`, or opens it for the holder's
/// note; an error of kind `NotFound` when it is gone.
pub(super) fn tried(path: PathBuf) -> io::Result<Lock> {
    match open(&path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ) {
        Err(error) if busy(&error) => reader(&path).map(Lock::Busy),
        opened => plain(opened?, &path).map(Lock::Held),
    }
}

/// The lock file at `path`, opened to read while letting no one write it:
/// none when its holder's open, which writes, bars that. Any number of such
/// opens share it, and while one lasts a taker's open, which writes, is
/// refused as busy. Deleting it stays allowed, so that a monitor ending
/// cleanly can remove its lock file meanwhile.
pub(super) fn shared(path: &Path) -> io::Result<Option<File>> {
    match open(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE) {
        Err(error) if busy(&error) => Ok(None),
        opened => plain(opened?, path).map(Some),
    }
}

/// Always: the holder's open shares no delete, so while it lasts nothing
/// deletes the file at `path` or gives another file its name, and the open
/// was made by that name.
pub(super) fn names(_file: &File, _path: &Path) -> io::Result<bool> {
    Ok(true)
}

/// Lets the lock go, then deletes the file at `path`: Windows deletes no
/// file its holder has open. A taker that opened it meanwhile holds it, and
/// the file stays, with an error.
pub(super) fn remove(file: File, path: &Path) -> io::Result<()> {
    drop(file);
    fs::remove_file(path)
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

/// Whether `file`, a handle this process was handed, is open on the lock
/// file at `path` while the lock is held (the hand-over seam, #551; ADR
/// 0013, decision 5). Nothing about it is changed.
pub(super) fn check_handed(file: &File, path: &Path) -> io::Result<()> {
    if !holds(file, path)? {
        return Err(io::Error::other(format!(
            "handle {} does not hold the lock on {}",
            file.as_raw_handle() as usize,
            path.display()
        )));
    }
    Ok(())
}

/// Whether `file` is open on the lock file at `path` while its lock is
/// held. The file stays open by name while the lock is tried, as it was
/// when the lock was taken.
fn holds(file: &File, path: &Path) -> io::Result<bool> {
    let named = reader(path)?;
    Ok(held(path)? && same_file(file, &named)?)
}

/// Whether `one` and `other` are open on the same file.
fn same_file(one: &File, other: &File) -> io::Result<bool> {
    Ok(identity(one)? == identity(other)?)
}

/// Whether someone holds the lock on the lock file at `path`.
fn held(path: &Path) -> io::Result<bool> {
    Ok(matches!(lock(path)?, Lock::Busy(_)))
}

/// The volume and the file index `file` is open on: the same for every open
/// of one file.
fn identity(file: &File) -> io::Result<(u32, u32, u32)> {
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    // The handle is open; the call fills the one structure it is given.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut information) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        information.dwVolumeSerialNumber,
        information.nFileIndexHigh,
        information.nFileIndexLow,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lock file `name` in a new private folder, and that folder.
    fn lock_file(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let links = folder.path().join("links");
        crate::private::private_directory(&links).unwrap();
        let path = links.join(name);
        (folder, path)
    }

    /// REV-08-W (#551; ADR 0013, decision 5): the holder's own open of the
    /// lock file is a handed lock; an open of another file, or of the file
    /// while nobody holds it, is not.
    #[test]
    fn only_an_open_of_the_held_lock_file_is_a_handed_lock() {
        let (_folder, path) = lock_file("relay.lock");
        let Lock::Held(held) = lock(&path).unwrap() else {
            panic!("the lock was free");
        };
        super::super::Held::check_handed(&held, &path).unwrap();
        let (_other_folder, other) = lock_file("other.lock");
        let Lock::Held(elsewhere) = lock(&other).unwrap() else {
            panic!("the other lock was free");
        };
        let error = super::super::Held::check_handed(&elsewhere, &path).unwrap_err();
        assert!(
            error.to_string().contains("does not hold the lock"),
            "{error}"
        );
        let taken = super::super::Held::from_handed(held).into_file();
        drop(taken);
        let note = reader(&path).unwrap();
        let error = super::super::Held::check_handed(&note, &path).unwrap_err();
        assert!(
            error.to_string().contains("does not hold the lock"),
            "{error}"
        );
    }

    #[test]
    fn only_a_sharing_violation_means_another_holder() {
        assert!(busy(&io::Error::from_raw_os_error(32)));
        assert!(!busy(&io::Error::from_raw_os_error(5)));
        assert!(!busy(&io::Error::other("no code")));
    }

    /// #712: a lock file deleted between the two steps is not found when
    /// its lock is tried.
    #[test]
    fn a_lock_file_deleted_before_it_is_locked_is_not_found() {
        let (_folder, path) = lock_file("one.lock");
        let opened = super::super::open(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let error = opened.take().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    /// #1633: no one deletes or replaces a held lock file, so the path that
    /// named it always names it while the lock is held.
    #[test]
    fn a_held_lock_file_cannot_be_deleted_or_replaced() {
        let (_folder, path) = lock_file("one.lock");
        let Lock::Held(file) = lock(&path).unwrap() else {
            panic!("the lock was free");
        };
        assert!(std::fs::remove_file(&path).is_err());
        let (_other_folder, other) = lock_file("other.lock");
        std::fs::write(&other, "other").unwrap();
        assert!(std::fs::rename(&other, &path).is_err());
        assert!(names(&file, &path).unwrap());
        remove(file, &path).unwrap();
        assert!(!path.exists());
    }
}
