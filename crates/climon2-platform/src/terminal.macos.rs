//! What macOS needs before a terminal is let go (#1120).
pub(super) use super::unix::{
    Bridged, LONE_ESCAPE, Prompt, RawModeGuard, STOPPING_SIGNALS, ScreenOutput, Signals,
    end_on_interrupt, hung_up, input, output, require_ttys, size,
};
use std::os::fd::{AsRawFd, BorrowedFd};

/// Waits until the terminal has taken everything written to it, when its
/// open file stays non-blocking after a client lets go of it. On the last
/// close of a non-blocking terminal, macOS throws away what the terminal
/// still holds unread, about a kilobyte, where a blocking close waits for
/// it to drain and Linux keeps it for the reader. A program on a terminal
/// it found non-blocking may be its last holder when it exits, so its last
/// frame would lose its tail. A signal ends the wait early.
pub(super) fn drain_unread(terminal: BorrowedFd<'_>, flags: i32) {
    if flags & libc::O_NONBLOCK != 0 {
        unsafe { libc::tcdrain(terminal.as_raw_fd()) };
    }
}
