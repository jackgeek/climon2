//! macOS has no close_range, so the starter's descriptors are marked one
//! by one.
pub(super) use super::unix::{PendingDaemon, inherited, pipe, spawn, stop};

/// Marks every descriptor past stdio close-on-exec, in the forked child. A
/// descriptor that another thread made just as this process forked may not
/// be marked yet: macOS has no atomic close-on-exec pipe, and such a
/// descriptor would otherwise live as long as the daemon (#158).
///
/// Each descriptor the process could hold is marked: getdtablesize is the
/// soft limit, capped by the kernel's per-process maximum. One that is not
/// open is skipped.
pub(super) fn close_all_on_exec() {
    // getdtablesize takes no arguments.
    (3..unsafe { libc::getdtablesize() }).for_each(|fd| {
        // fcntl takes no pointers.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    });
}
