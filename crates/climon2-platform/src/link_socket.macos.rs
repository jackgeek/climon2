//! macOS's numbers and readings for link sockets: its own
//! `TCP_NOTSENT_LOWAT`, and whether a handed-over socket listens, read from
//! its TCP connection's state.

use std::{io, net::TcpListener, os::fd::AsRawFd};

pub(super) use super::unix::{bind, firewall_may_block, limit_unsent, named, watch};

/// `TCP_NOTSENT_LOWAT` from macOS's `<netinet/tcp.h>`, which the `libc`
/// crate does not define for Apple targets.
pub(super) const NOTSENT_LOWAT: libc::c_int = 0x201;

/// The state of a TCP connection that is listening, `TCPS_LISTEN` in
/// macOS's `<netinet/tcp_fsm.h>`, which the `libc` crate does not define.
const TCPS_LISTEN: u8 = 1;

/// Whether `socket` is listening for connections: its TCP connection's
/// state says, as macOS's `getsockopt` has no `SO_ACCEPTCONN` and refuses
/// it with `ENOPROTOOPT` (#1076).
pub(super) fn listening(socket: &TcpListener) -> io::Result<bool> {
    let mut info = std::mem::MaybeUninit::<libc::tcp_connection_info>::zeroed();
    let mut length = size_of::<libc::tcp_connection_info>() as libc::socklen_t;
    // SAFETY: the option is a `tcp_connection_info`, written into `info`,
    // whose size `length` gives.
    let result = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::IPPROTO_TCP,
            libc::TCP_CONNECTION_INFO,
            info.as_mut_ptr().cast(),
            &raw mut length,
        )
    };
    crate::syscall::checked(result)?;
    // SAFETY: zeroed is a valid `tcp_connection_info`, and the call wrote
    // the rest.
    Ok(unsafe { info.assume_init() }.tcpi_state == TCPS_LISTEN)
}
