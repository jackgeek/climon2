//! Link sockets on Unix: listeners bound as the standard library binds
//! them, sockets watched with `poll`, and unsent bytes limited with
//! `TCP_NOTSENT_LOWAT`.

use super::LinkListener;
use crate::waiting::{Interest, Watch};
use std::{
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    os::fd::{AsFd, AsRawFd},
};

/// A listener bound to `address` and listening.
pub(super) fn bind(address: SocketAddr) -> io::Result<TcpListener> {
    TcpListener::bind(address)
}

/// A wait slot on `socket` for `interest`.
pub(super) fn watch(socket: &impl AsFd, interest: Interest) -> Watch<'_> {
    Watch::new(socket.as_fd(), interest)
}

/// `TCP_NOTSENT_LOWAT` from macOS's `<netinet/tcp.h>`, which the `libc`
/// crate does not define for Apple targets.
#[cfg(target_os = "macos")]
const NOTSENT_LOWAT: libc::c_int = 0x201;
#[cfg(not(target_os = "macos"))]
const NOTSENT_LOWAT: libc::c_int = libc::TCP_NOTSENT_LOWAT;

/// Keeps at most about `bytes` of `stream`'s written but not yet sent bytes
/// in the system's buffer.
pub(super) fn limit_unsent(stream: &TcpStream, bytes: u32) -> io::Result<()> {
    let value = libc::c_int::try_from(bytes).unwrap_or(libc::c_int::MAX);
    // SAFETY: the option is an int, read from `value`, whose size is
    // given.
    let result = unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::IPPROTO_TCP,
            NOTSENT_LOWAT,
            (&raw const value).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    crate::syscall::checked(result).map(|_| ())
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

/// macOS reads whether a socket listens its own way (#1076).
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos::listening;

/// Whether `socket` is listening for connections.
#[cfg(not(target_os = "macos"))]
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A listener is listening; neither end of a connection it accepted is
    /// (#1076: read on macOS without `SO_ACCEPTCONN`).
    #[test]
    fn only_a_listener_is_listening() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let dialled = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (accepted, _) = listener.accept().unwrap();
        assert!(listening(&listener).unwrap());
        for stream in [dialled, accepted] {
            let socket = TcpListener::from(std::os::fd::OwnedFd::from(stream));
            assert!(!listening(&socket).unwrap());
        }
    }
}
