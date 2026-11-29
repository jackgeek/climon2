//! Link listeners on Unix: bound as the standard library binds them, and
//! watched with `poll`.

use super::LinkListener;
use crate::waiting::{Interest, Watch};
use std::{
    io,
    net::{SocketAddr, TcpListener},
    os::fd::{AsFd, AsRawFd},
};

/// A listener bound to `address` and listening.
pub(super) fn bind(address: SocketAddr) -> io::Result<TcpListener> {
    TcpListener::bind(address)
}

/// A wait slot that is ready when a connection arrives.
pub(super) fn watch(listener: &TcpListener) -> Watch<'_> {
    Watch::new(listener.as_fd(), Interest::Read)
}

/// A listener can be handed to the program this process becomes by exec
/// (`handover.rs`, #509): it stays bound across it.
impl LinkListener {
    /// The listening socket, which stays bound for as long as it stays
    /// open, in this process or in the one it becomes by exec.
    pub(crate) fn into_socket(self) -> TcpListener {
        self.0
    }

    pub(crate) fn descriptor(&self) -> std::os::fd::RawFd {
        self.0.as_raw_fd()
    }

    /// Whether `socket`, a descriptor this process was handed, is a bound,
    /// listening TCP socket. Nothing about it is changed.
    pub(crate) fn check_handed(socket: &TcpListener) -> io::Result<()> {
        if socket.local_addr().is_err() || !listening(socket)? {
            return Err(io::Error::other(format!(
                "descriptor {} is not a listening TCP socket",
                socket.as_raw_fd()
            )));
        }
        Ok(())
    }

    /// The listener `socket` is, once it has passed [`Self::check_handed`].
    pub(crate) fn from_handed(socket: TcpListener) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        Ok(Self(socket))
    }
}

/// Whether `socket` is listening for connections.
fn listening(socket: &TcpListener) -> io::Result<bool> {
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
