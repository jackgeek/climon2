//! Handing this process's place to another program (ADR 0003): the CLI's
//! hand-offs to its client, to the monitor and to the relay. After a
//! hand-off that succeeds the caller never runs again, on any platform.
//!
//! Unix replaces the process (`handoff.unix.rs`): the program runs under
//! the same process ID, with the same terminal, and its end is this
//! process's end. Windows cannot replace a running process
//! (`handoff.windows.rs`; docs/for-humans/windows/lifecycle.md,
//! "Hand-offs"): this process starts the program, waits for it and exits
//! with its raw 32-bit status. While it waits it shares the program's
//! console: Ctrl+C and Ctrl+Break are the program's, and on close, logoff or
//! shutdown this process gives the program three seconds to end before it
//! exits 129.

use crate::descriptor_limit;
use std::{io, process::Command};

/// Hands this process's place to `command`'s program, which gets this
/// process's terminal or console and its standard streams. On Unix the
/// program replaces this process; on Windows this process waits for it and
/// exits with its status. A descriptor limit this process raised is put
/// back first ([`descriptor_limit::restore`]), so the program has the
/// user's own. On success the caller never runs again. Returns only the
/// reason the hand-off could not be made: the limit could not be put back,
/// and then the program was not started, or the program could not be
/// started.
pub fn replace(command: Command) -> io::Error {
    match descriptor_limit::restore() {
        Ok(()) => os::replace(command),
        Err(error) => error,
    }
}

/// Keeps this process waiting through the console events of a program it
/// starts and waits for, as [`replace`] does for its own: Ctrl+C and
/// Ctrl+Break are the program's, and a close, logoff or shutdown gives it
/// three seconds before this process exits 129. It lasts for the rest of
/// the process. On Unix, where the terminal signals a waiting process
/// itself, it does nothing and succeeds.
pub fn wait_through_console_events() -> io::Result<()> {
    os::wait_through_console_events()
}

#[cfg(unix)]
#[path = "handoff.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "handoff.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
