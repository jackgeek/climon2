//! Raising this process's own soft limit on open descriptors (#1256), for
//! the monitor and the relay alone: a library never changes its host's
//! limit. Every program a process starts or becomes inherits its limit, and
//! one that uses `select()` breaks above 1,024, so a process that raised
//! its limit puts back the one it had, with [`restore`], before it starts or
//! becomes another program. The work is shared Unix code
//! (`descriptor_limit.unix.rs`); Linux bounds a raise by the hard limit
//! alone (`descriptor_limit.linux.rs`), macOS also by
//! `kern.maxfilesperproc` (`descriptor_limit.macos.rs`). Windows has no
//! soft limit, so nothing is raised or put back there
//! (`descriptor_limit.windows.rs`).

use std::io;

/// Raises this process's soft limit to `needed` descriptors, or as far as
/// the hard limit and, on macOS, `kern.maxfilesperproc` allow, and logs it.
/// A limit already that high stays, and one that cannot be raised is
/// logged as a warning and stays. On Windows it does nothing.
pub fn raise(needed: u64) {
    os::raise(needed);
}

/// Puts back the soft limit this process had before it first raised it,
/// if it did, for the program it is about to start or become. On Windows,
/// where nothing was raised, it does nothing and succeeds.
pub fn restore() -> io::Result<()> {
    os::restore()
}

#[cfg(target_os = "linux")]
#[path = "descriptor_limit.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "descriptor_limit.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "descriptor_limit.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "descriptor_limit.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
