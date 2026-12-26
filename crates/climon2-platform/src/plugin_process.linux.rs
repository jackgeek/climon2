//! Linux ends a plugin's group when its host is gone, by a guard: a
//! process forked from the host that leads the plugin's group and waits on
//! a pipe only the host holds the other end of. When the host is gone,
//! however it went, the pipe closes and the guard kills its own group, the
//! plugin and whatever it started with it.
//!
//! The kernel's own parent-death signal is not used: it ends one process,
//! not a group, and follows the thread that started the plugin, not the
//! host's process.
pub(super) use super::unix::{Process, start};
use crate::{process::unix::before_fork, syscall::checked};
use std::{
    io::{self, PipeWriter},
    os::fd::AsRawFd,
};

pub(super) const ENDS_WITH_HOST: bool = true;

/// The guard of one plugin, which leads the plugin's process group.
pub(super) struct Guard {
    pid: libc::pid_t,
    /// The host's end of the pipe the guard waits on: it closes when the
    /// host is gone, and no other process keeps it.
    _life: PipeWriter,
}

impl Guard {
    /// Forks the guard and makes it the leader of a new process group.
    pub(super) fn new() -> io::Result<Self> {
        let (gone, life) = io::pipe()?;
        before_fork();
        // The child calls only async-signal-safe functions and never
        // returns: `watch` ends in `_exit`.
        let pid = checked(unsafe { libc::fork() })?;
        if pid == 0 {
            watch(gone.as_raw_fd());
        }
        let mut guard = Self { pid, _life: life };
        // setpgid takes no pointers. The group exists from here, whether
        // or not the guard has run yet.
        if let Err(error) = checked(unsafe { libc::setpgid(pid, pid) }) {
            // Not a group yet: the guard alone is ended.
            unsafe { libc::kill(pid, libc::SIGKILL) };
            guard.reap();
            return Err(error);
        }
        Ok(guard)
    }

    /// The group the plugin joins.
    pub(super) fn group(&self) -> Option<libc::pid_t> {
        Some(self.pid)
    }

    /// Ends a guard whose plugin was never started.
    pub(super) fn dismiss(&mut self) {
        // killpg takes no pointers. The guard has not been waited for, so
        // the number is still its group's.
        unsafe { libc::killpg(self.pid, libc::SIGKILL) };
        self.reap();
    }

    /// Waits for the guard, which has been killed, to be gone.
    pub(super) fn reap(&mut self) {
        let mut status = 0;
        // waitpid writes one int to the pointer.
        while unsafe { libc::waitpid(self.pid, &raw mut status, 0) } == -1
            && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
        {}
    }
}

/// The guard itself, in the forked child. It is a copy of the host, so it
/// lets go of all of the host it can: it takes no signal, so no handler of
/// the host's runs in it, and it keeps no descriptor but the pipe's, so
/// nothing the host closes stays open in it. Then it waits for the pipe to
/// close and kills its own group. A guard that cannot let go of the
/// host's descriptors does not stay.
fn watch(gone: libc::c_int) -> ! {
    // Every call here is async-signal-safe, and the pointers are to this
    // function's own locals.
    unsafe {
        let mut all = std::mem::zeroed::<libc::sigset_t>();
        libc::sigfillset(&raw mut all);
        libc::sigprocmask(libc::SIG_BLOCK, &raw const all, std::ptr::null_mut());
        // Past stdio, so that the descriptors below it are a range even
        // in a host that has closed its own standard streams.
        let gone = libc::fcntl(gone, libc::F_DUPFD, 3);
        if libc::close_range(0, gone.cast_unsigned() - 1, 0) == -1
            || libc::close_range(gone.cast_unsigned() + 1, libc::c_uint::MAX, 0) == -1
        {
            libc::_exit(1);
        }
        let mut byte = 0_u8;
        // The host never writes: the read ends when the pipe closes. No
        // signal can interrupt it but the kill that ends the guard.
        libc::read(gone, (&raw mut byte).cast(), 1);
        libc::kill(-libc::getpid(), libc::SIGKILL);
        libc::_exit(0)
    }
}
