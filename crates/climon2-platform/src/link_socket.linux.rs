//! Linux's numbers and readings for link sockets: its own
//! `TCP_NOTSENT_LOWAT`, and whether a socket listens read through
//! `SO_ACCEPTCONN`.

use std::{io, net::TcpListener, os::fd::AsRawFd};

pub(super) use super::unix::{bind, firewall_may_block, limit_unsent, named, watch};

/// `TCP_NOTSENT_LOWAT`, as the `libc` crate defines it for Linux.
pub(super) const NOTSENT_LOWAT: libc::c_int = libc::TCP_NOTSENT_LOWAT;

/// Whether `socket` is listening for connections.
pub(super) fn listening(socket: &TcpListener) -> io::Result<bool> {
    let mut accepting = libc::c_int::default();
    let mut length = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: the option is an int, written into `accepting`, whose size
    // `length` gives.
    let result = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_ACCEPTCONN,
            (&raw mut accepting).cast(),
            &raw mut length,
        )
    };
    crate::syscall::checked(result).map(|_| accepting != 0)
}
