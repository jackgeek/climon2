//! Linux closes the starter's descriptors in one call.
pub(super) use super::unix::{PendingDaemon, inherited, pipe, spawn, stop};

/// Marks every descriptor past stdio close-on-exec, in the forked child.
/// Linux std already makes its descriptors close-on-exec atomically, so a
/// kernel or sandbox without close_range starts the daemon as before.
pub(super) fn close_all_on_exec() {
    let flags = libc::CLOSE_RANGE_CLOEXEC as libc::c_int;
    // close_range takes no pointers.
    unsafe { libc::close_range(3, libc::c_uint::MAX, flags) };
}
