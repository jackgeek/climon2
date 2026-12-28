//! macOS's signal-free socket sends: macOS has no `MSG_NOSIGNAL`, so each
//! socket is made quiet once with `SO_NOSIGPIPE`.

use crate::runtime::SocketStream;
use std::{io, os::fd::AsRawFd};

/// Sets `SO_NOSIGPIPE`, so a closed peer fails a send with `EPIPE` instead
/// of raising `SIGPIPE`.
pub(super) fn quiet(socket: &SocketStream) -> io::Result<()> {
    let on: libc::c_int = 1;
    // SAFETY: the option value covers its length.
    let result = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_NOSIGPIPE,
            (&raw const on).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    crate::syscall::checked(result).map(drop)
}

/// Sends with no flag; `quiet` made the socket never raise `SIGPIPE`.
pub(super) fn send(socket: &SocketStream, bytes: &[u8]) -> io::Result<usize> {
    // SAFETY: the buffer covers its length.
    let sent = unsafe { libc::send(socket.as_raw_fd(), bytes.as_ptr().cast(), bytes.len(), 0) };
    usize::try_from(sent).map_err(|_| io::Error::last_os_error())
}
