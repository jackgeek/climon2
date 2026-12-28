//! Whether this process runs inside the session its environment names
//! (#681): the one check behind the monitor's hidden row, `c2 attach`'s
//! refusal of its own session, and `c2 exec`'s nesting.
//!
//! The daemon names the terminal it made in `CLIMON2_SESSION_TERMINAL`, and
//! this asks the system whether that terminal is this process's own. What
//! cannot be read is not proof, so the process then counts as outside.
//!
//! The daemon must still run: the same PID with the same start, in the unit
//! the platform tells processes apart by. Then each platform asks in its own
//! way. On Unix (`enclosing.unix.rs`) the named device is this process's
//! controlling terminal or the one its standard output goes to. On Windows
//! (`enclosing.windows.rs`) a child of the daemon is attached to this
//! process's console, and a process with no console is on none.
use climon2_core::enclosing::{Enclosing, SessionTerminal};
use std::{ffi::OsString, io};

/// The session this process runs inside, if any.
pub fn current() -> Option<Enclosing> {
    within(&std::env::vars_os().collect::<Vec<_>>())
}

/// [`current`], with `environment` as this process's.
pub fn within(environment: &[(OsString, OsString)]) -> Option<Enclosing> {
    Enclosing::read(environment, |terminal| {
        is_own(terminal).unwrap_or_else(|error| {
            tracing::warn!(%error, "cannot tell whether this is the session's terminal");
            false
        })
    })
}

/// This daemon's session's terminal, as its command's environment names it.
/// `device` is the terminal's on Unix, and 0 on Windows.
pub fn terminal(device: u32) -> io::Result<SessionTerminal> {
    let daemon_pid = std::process::id();
    let daemon_started = os::started(daemon_pid)?
        .ok_or_else(|| io::Error::other("daemon process identity unavailable"))?;
    Ok(SessionTerminal {
        daemon_pid,
        daemon_started,
        device,
    })
}

/// The daemon holds its session's terminal for as long as it runs, so a
/// terminal that only took over its number or PID is told apart by the
/// daemon being gone.
fn is_own(terminal: &SessionTerminal) -> io::Result<bool> {
    let running = os::started(terminal.daemon_pid)? == Some(terminal.daemon_started);
    Ok(running && os::is_on(terminal)?)
}

#[cfg(unix)]
#[path = "enclosing.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "enclosing.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;

#[cfg(test)]
mod tests {
    use super::within;
    use climon2_core::enclosing::{ID_VARIABLE, TERMINAL_VARIABLE};

    /// No process has PID 0, so asking the system about it fails.
    #[test]
    fn a_terminal_that_cannot_be_checked_is_not_this_processs_own() {
        let environment = [
            (ID_VARIABLE, "0d5c0000-0000-4000-8000-000000000001"),
            (TERMINAL_VARIABLE, "0:1:2"),
        ]
        .map(|(name, value)| (name.into(), value.into()));
        assert_eq!(within(&environment), None);
    }
}
