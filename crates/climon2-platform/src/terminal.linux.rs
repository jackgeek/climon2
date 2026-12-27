//! What Linux needs before a terminal is let go: nothing (#1120).
pub(super) use super::unix::{
    Bridged, LONE_ESCAPE, LineInput, Prompt, RawModeGuard, STOPPING_SIGNALS, ScreenOutput, Signals,
    Utf8Output, discard_input, end_on_interrupt, hung_up, input, output, require_ttys, size,
    takes_output,
};
use std::os::fd::BorrowedFd;

/// Linux keeps a terminal's unread output for its reader on the last
/// close, blocking or not, so letting go of a terminal waits for nothing.
pub(super) fn drain_unread(_terminal: BorrowedFd<'_>, _flags: i32) {}

#[cfg(test)]
mod tests {
    use super::super::unix::tests::pty;
    use std::{
        io::{Read, Write},
        os::fd::{AsFd, AsRawFd},
    };

    /// #1120: Linux keeps what a terminal holds unread for its reader past
    /// the last close of a non-blocking terminal, so letting go of one
    /// waits for nothing and its output still arrives.
    #[test]
    fn linux_keeps_unread_output_past_the_last_close_of_a_non_blocking_terminal() {
        let (mut master, mut slave) = pty();
        // SAFETY: a descriptor the slave owns; F_GETFL and F_SETFL only.
        let flags = unsafe {
            let flags = libc::fcntl(slave.as_raw_fd(), libc::F_GETFL) | libc::O_NONBLOCK;
            assert_eq!(libc::fcntl(slave.as_raw_fd(), libc::F_SETFL, flags), 0);
            flags
        };
        slave.write_all(b"last frame").unwrap();
        super::drain_unread(slave.as_fd(), flags);
        drop(slave);
        let mut read = [0u8; 10];
        master.read_exact(&mut read).unwrap();
        assert_eq!(&read, b"last frame");
    }
}
