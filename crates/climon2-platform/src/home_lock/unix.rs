//! The home lock on Unix: `flock` on an owner-only file, never opened
//! through a link.

use super::{Held, Lock};
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::Path,
};

/// The lock file, open.
pub(super) type Opened = File;

/// Opens the lock file at `path`, creating it owner-only when missing.
pub(super) fn opened(path: &Path) -> io::Result<File> {
    open(path)
}

/// Tries the lock on `file`.
pub(super) fn tried(file: File) -> io::Result<Lock> {
    match locked(&file)? {
        true => Ok(Lock::Held(file)),
        false => Ok(Lock::Busy(file)),
    }
}

/// The lock file at `path`, never opened through a link, with its lock
/// shared: none when another holds it alone.
pub(super) fn shared(path: &Path) -> io::Result<Option<File>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    Ok(tried_as(&file, libc::LOCK_SH)?.then_some(file))
}

/// Whether `file` is open on the file at `path`: not when there is none.
pub(super) fn names(file: &File, path: &Path) -> io::Result<bool> {
    match same_file(file, path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        named => named,
    }
}

/// Deletes the file at `path` while `file` holds its lock, then lets the
/// lock go.
pub(super) fn remove(file: File, path: &Path) -> io::Result<()> {
    let removed = fs::remove_file(path);
    drop(file);
    removed
}

/// The lock file at `path`, opened as [`lock`] opens it, once this process
/// holds its lock.
pub(super) fn wait(path: &Path) -> io::Result<File> {
    let file = open(path)?;
    // flock only reads the descriptor `file` owns.
    while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
        crate::syscall::retry_if_interrupted(io::Error::last_os_error())?;
    }
    Ok(file)
}

/// The lock file at `path`, created owner-only when it is missing and
/// never opened through a link.
fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

/// A held lock can be handed to the program this process becomes by exec
/// (`handover.rs`, #509): the lock stays with the open file across it.
impl Held {
    /// The open file that holds the lock, which keeps it for as long as it
    /// stays open, in this process or in the one it becomes by exec.
    pub(crate) fn into_file(self) -> File {
        self.0
    }

    pub(crate) fn descriptor(&self) -> std::os::fd::RawFd {
        self.0.as_raw_fd()
    }

    /// Whether `file`, a descriptor this process was handed, is open on the
    /// file at `path` and holds its lock; it takes the lock when nobody
    /// holds it. Nothing else about it is changed.
    pub(crate) fn check_handed(file: &File, path: &Path) -> io::Result<()> {
        if !same_file(file, path)? || !locked(file)? {
            return Err(io::Error::other(format!(
                "descriptor {} does not hold the lock on {}",
                file.as_raw_fd(),
                path.display()
            )));
        }
        Ok(())
    }

    /// The lock `file` holds, once it has passed [`Self::check_handed`].
    pub(crate) fn from_handed(file: File) -> Self {
        Self(file)
    }
}

/// Whether `file` is open on the file at `path`, which is never followed
/// through a link.
fn same_file(file: &File, path: &Path) -> io::Result<bool> {
    let (open, named) = (file.metadata()?, fs::symlink_metadata(path)?);
    Ok(open.dev() == named.dev() && open.ino() == named.ino())
}

/// Whether `file` is now locked by this open of it; false when another
/// holder has the lock.
fn locked(file: &File) -> io::Result<bool> {
    tried_as(file, libc::LOCK_EX)
}

/// Whether this open of `file` now holds its lock in `mode`, exclusive or
/// shared; false when another holder's lock bars it.
fn tried_as(file: &File, mode: libc::c_int) -> io::Result<bool> {
    loop {
        if let Some(locked) = try_lock(file, mode)? {
            return Ok(locked);
        }
    }
}

/// One attempt at the lock in `mode`: whether this open of `file` now
/// holds it, or `None` when a signal interrupted the attempt.
fn try_lock(file: &File, mode: libc::c_int) -> io::Result<Option<bool>> {
    // flock only reads the descriptor `file` owns.
    if unsafe { libc::flock(file.as_raw_fd(), mode | libc::LOCK_NB) } == 0 {
        return Ok(Some(true));
    }
    refused(io::Error::last_os_error())
}

/// What a refused attempt means: another holder has the lock, the attempt
/// was interrupted, or it failed.
fn refused(error: io::Error) -> io::Result<Option<bool>> {
    if error.kind() == io::ErrorKind::WouldBlock {
        return Ok(Some(false));
    }
    crate::syscall::retry_if_interrupted(error).map(|()| None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_busy_interrupted_or_a_failure() {
        let busy = io::Error::from(io::ErrorKind::WouldBlock);
        assert_eq!(refused(busy).unwrap(), Some(false));
        let interrupted = io::Error::from(io::ErrorKind::Interrupted);
        assert_eq!(refused(interrupted).unwrap(), None);
        let failed = io::Error::from_raw_os_error(libc::EBADF);
        assert_eq!(
            refused(failed).unwrap_err().raw_os_error(),
            Some(libc::EBADF)
        );
    }
}
