//! The Unix terminal pair: the per-user lock around its allocation, and its
//! master's I/O. The lock exists for Darwin, where concurrent `posix_openpt`
//! calls can fail, but Linux takes it too: a test holds it to keep a daemon
//! from starting its command until the test is ready.
use std::{
    fs::{File, OpenOptions},
    io,
    os::{
        fd::{AsRawFd, BorrowedFd},
        unix::fs::OpenOptionsExt,
    },
    path::{Path, PathBuf},
};

/// Held only while a PTY pair is being allocated; dropping releases the lock.
pub struct Allocation(File);

impl Drop for Allocation {
    fn drop(&mut self) {
        // Unlocking releases the lock even while a process forked meanwhile
        // still holds a copy of the descriptor; closing alone would not.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

fn lock_path() -> io::Result<PathBuf> {
    let directory = PathBuf::from(format!("/tmp/climon2-{}-pty", crate::unix::effective_uid()));
    crate::private::private_directory(&directory)?;
    Ok(directory.join("allocation.lock"))
}

fn lock(file: &File) -> io::Result<()> {
    // flock only reads the descriptor owned by `file`.
    while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
        crate::syscall::retry_if_interrupted(io::Error::last_os_error())?;
    }
    Ok(())
}

/// Takes this user's PTY allocation lock, waiting while another process
/// holds it.
pub fn allocation() -> io::Result<Allocation> {
    locked(&lock_path()?)
}

/// The first allocation after boot creates the lock file; nothing is ever written to it.
fn locked(path: &Path) -> io::Result<Allocation> {
    let file = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    lock(&file)?;
    Ok(Allocation(file))
}

/// Makes a PTY master's reads and writes nonblocking, keeping its other status flags.
pub fn set_nonblocking(master: BorrowedFd<'_>) -> io::Result<()> {
    let fd = master.as_raw_fd();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A master read failing because the command's side of the terminal is
/// gone (EIO): the end of its output.
pub(super) fn output_ended(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::EIO)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        os::fd::{AsFd, AsRawFd},
        path::PathBuf,
    };

    #[test]
    fn the_first_allocation_creates_its_lock_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("allocation.lock");
        drop(super::locked(&path).unwrap());
        assert!(path.is_file());
    }

    /// Whether `file` takes the lock at once; it keeps it if so.
    fn takes_the_lock(file: &File) -> bool {
        // flock only reads the descriptor owned by `file`.
        unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
    }

    /// The lock is the file's, so another open of it is refused while an
    /// allocation holds it, even after the allocation's descriptor was
    /// copied, and taken once the allocation is dropped.
    #[test]
    fn an_allocation_holds_the_lock_until_it_is_dropped() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("allocation.lock");
        let allocation = super::locked(&path).unwrap();
        let copy = allocation.0.try_clone().unwrap();
        let other = File::open(&path).unwrap();
        assert!(!takes_the_lock(&other));
        drop(allocation);
        assert!(takes_the_lock(&other));
        drop(copy);
    }

    #[test]
    fn the_lock_is_in_this_users_private_folder_under_tmp() {
        let uid = crate::unix::effective_uid();
        let folder = PathBuf::from(format!("/tmp/climon2-{uid}-pty"));
        assert_eq!(super::lock_path().unwrap(), folder.join("allocation.lock"));
        let mode = std::fs::metadata(&folder).unwrap();
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o777,
            0o700
        );
    }

    /// A read-only descriptor's status flags read as zero, which is not a
    /// failure; making it nonblocking again keeps it so.
    #[test]
    fn a_read_only_descriptor_becomes_nonblocking() {
        let (reader, _writer) = std::io::pipe().unwrap();
        let fd = reader.as_raw_fd();
        assert_eq!(unsafe { libc::fcntl(fd, libc::F_GETFL) }, libc::O_RDONLY);
        super::set_nonblocking(reader.as_fd()).unwrap();
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_GETFL) },
            libc::O_RDONLY | libc::O_NONBLOCK
        );
        super::set_nonblocking(reader.as_fd()).unwrap();
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_GETFL) },
            libc::O_RDONLY | libc::O_NONBLOCK
        );
    }

    #[test]
    fn only_a_lost_terminal_ends_the_output() {
        assert!(super::output_ended(&std::io::Error::from_raw_os_error(
            libc::EIO
        )));
        assert!(!super::output_ended(&std::io::ErrorKind::WouldBlock.into()));
        assert!(!super::output_ended(&std::io::Error::other("bad")));
    }
}
