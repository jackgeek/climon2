//! The hand-off on Windows (#321; docs/for-humans/windows/lifecycle.md,
//! "Hand-offs"), by the launcher's rules. Windows cannot replace a running
//! process, so this process starts the program, waits for it and exits with
//! its raw 32-bit status. While it waits it shares the program's console:
//! Ctrl+C and Ctrl+Break are the program's, and on close, logoff or shutdown
//! this process gives the program three seconds to end before it exits 129.
use std::{io, process::Command, time::Duration};
use windows_sys::Win32::System::{
    Console::{CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler},
    Threading::{GetCurrentProcess, TerminateProcess},
};

/// How long a close, logoff or shutdown waits for the child to end.
const CLOSE_WAIT: Duration = Duration::from_secs(3);
/// The status when the child outlasts that wait, as on Unix for a hang-up.
const HANGUP: u32 = 129;

/// Runs `command`, which inherits this process's console and standard
/// handles, and exits with its status. Returns only the reason it could not.
pub(super) fn replace(mut command: Command) -> io::Error {
    if let Err(error) = wait_through_console_events() {
        return error;
    }
    match command.status() {
        // A Windows status always has a code, all 32 bits of it.
        Ok(status) => exit(status.code().map_or(HANGUP, |code| code as u32)),
        Err(error) => error,
    }
}

/// Keeps this process waiting through its child's console events, with a
/// handler routine, never the ignore flag, which the child would inherit.
pub(super) fn wait_through_console_events() -> io::Result<()> {
    // SAFETY: a handler routine that lives as long as the process.
    if unsafe { SetConsoleCtrlHandler(Some(console_event), 1) } == 0 {
        let error = io::Error::last_os_error();
        return Err(io::Error::new(
            error.kind(),
            format!("cannot handle console events: {error}"),
        ));
    }
    Ok(())
}

/// Ctrl+C and Ctrl+Break are the child's to handle. Any other event ends the
/// console session: if the child ends within the wait, the waiting thread
/// exits with its status first; otherwise this exits 129.
unsafe extern "system" fn console_event(event: u32) -> i32 {
    match closing_status(event, &System) {
        None => 1,
        Some(status) => exit(status),
    }
}

/// The status this process ends with on `event`, after waiting on `clock`
/// for the child to end first; none for Ctrl+C and Ctrl+Break, which this
/// process survives.
fn closing_status(event: u32, clock: &impl Clock) -> Option<u32> {
    match event {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => None,
        _ => {
            clock.pause(CLOSE_WAIT);
            Some(HANGUP)
        }
    }
}

/// The time the close wait passes on: [`System`], or a test's own.
trait Clock {
    fn pause(&self, period: Duration);
}

/// The real clock, the one place the hand-off uses real time.
struct System;

impl Clock for System {
    fn pause(&self, period: Duration) {
        std::thread::sleep(period);
    }
}

/// Ends this process with `status` at once. `std::process::exit` sets the
/// status only after unloading the process's libraries, and a close event
/// arriving meanwhile replaces it with `STATUS_CONTROL_C_EXIT`.
fn exit(status: u32) -> ! {
    // SAFETY: this process's own pseudo-handle.
    unsafe { TerminateProcess(GetCurrentProcess(), status) };
    std::process::exit(status as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use windows_sys::Win32::System::Console::{
        CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT,
    };

    /// A clock that records each pause and makes none.
    #[derive(Default)]
    struct Fake(RefCell<Vec<Duration>>);

    impl Clock for Fake {
        fn pause(&self, period: Duration) {
            self.0.borrow_mut().push(period);
        }
    }

    #[test]
    fn ctrl_c_and_ctrl_break_are_survived_without_waiting() {
        for event in [CTRL_C_EVENT, CTRL_BREAK_EVENT] {
            let clock = Fake::default();
            assert_eq!(closing_status(event, &clock), None);
            assert!(clock.0.into_inner().is_empty());
        }
    }

    /// docs/for-humans/windows/lifecycle.md: on close, logoff or shutdown
    /// the waiter gives the child three seconds to end, then exits 129.
    #[test]
    fn close_logoff_and_shutdown_wait_three_seconds_then_end_129() {
        for event in [CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT] {
            let clock = Fake::default();
            assert_eq!(closing_status(event, &clock), Some(129));
            assert_eq!(clock.0.into_inner(), [Duration::from_secs(3)]);
        }
    }
}
