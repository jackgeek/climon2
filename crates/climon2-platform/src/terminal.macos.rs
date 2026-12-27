//! What macOS needs before a terminal is let go (#1120).
pub(super) use super::unix::{
    Bridged, LONE_ESCAPE, LineInput, Prompt, RawModeGuard, STOPPING_SIGNALS, ScreenOutput, Signals,
    Utf8Output, discard_input, end_on_interrupt, hung_up, input, output, require_ttys, size,
    takes_output,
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
    if needs_drain(flags) {
        unsafe { libc::tcdrain(terminal.as_raw_fd()) };
    }
}

/// Whether a terminal opened with `flags` loses what it holds unread on its
/// last close: only a non-blocking one does.
fn needs_drain(flags: i32) -> bool {
    flags & libc::O_NONBLOCK != 0
}

#[cfg(test)]
mod tests {
    use super::needs_drain;

    #[test]
    fn only_a_non_blocking_terminal_is_drained_before_it_is_let_go() {
        assert!(needs_drain(libc::O_NONBLOCK));
        assert!(needs_drain(libc::O_RDWR | libc::O_NONBLOCK));
        assert!(!needs_drain(0));
        assert!(!needs_drain(libc::O_RDWR));
    }
}
