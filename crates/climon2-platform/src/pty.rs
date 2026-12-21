//! The session's terminal. On Unix it is a pseudo-terminal pair, whose
//! allocation every climon2 process (and test harness) serializes with a
//! per-user lock, because concurrent `posix_openpt` calls on Darwin can fail
//! with the kernel-internal EREDRIVEOPEN (-6); the lock is shared Unix code
//! (`pty.unix.rs`). On Windows it is a pseudoconsole of the bundled ConPTY
//! (`pty.windows.rs`; #317; ADR 0003, "Windows I/O and transport").
use std::io;

/// Whether a failed read of the command's output is the end of that output:
/// the command's side of the terminal is gone. That is `EIO` on Unix and a
/// broken pipe on Windows, and it repeats on every later read. A read that
/// would block, or any other error, is not the end.
pub fn output_ended(error: &io::Error) -> bool {
    os::output_ended(error)
}

// The items only one platform has: on Unix `Allocation`, `allocation` and
// `set_nonblocking`; on Windows `ConPty`, `open`, `Opened`, `Hosted` and
// `break_console`, and the process-start helpers the other Windows seams
// share. They become one neutral `Hosted`, and the rest private, when the
// session daemon's PTY mechanism moves into this seam (#1659); until then
// the `platform_files` baseline counts this re-export.
pub use os::*;

#[cfg(unix)]
#[path = "pty.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "pty.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
