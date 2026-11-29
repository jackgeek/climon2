//! The home lock on Unix: `flock` on an owner-only file, never opened
//! through a link.

use super::Lock;
use std::{
    fs::{File, OpenOptions},
    io,
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
};

/// Opens the lock file at `path`, creating it owner-only when missing, and
/// tries the lock on it.
pub(super) fn lock(path: &Path) -> io::Result<Lock> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    match locked(&file)? {
        true => Ok(Lock::Held(file)),
        false => Ok(Lock::Busy(file)),
    }
}

/// Whether `file` is now locked by this open of it; false when another
/// holder has the lock.
fn locked(file: &File) -> io::Result<bool> {
    loop {
        if let Some(locked) = try_lock(file)? {
            return Ok(locked);
        }
    }
}

/// One attempt at the lock: whether this open of `file` now holds it, or
/// `None` when a signal interrupted the attempt.
fn try_lock(file: &File) -> io::Result<Option<bool>> {
    // flock only reads the descriptor `file` owns.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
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
