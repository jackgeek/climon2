//! Link listeners on Windows (ADR 0013). A listener sets
//! `SO_EXCLUSIVEADDRUSE` before it binds, so that while it listens no other
//! socket, of any account and with any option, binds its address and port,
//! and a port another socket already holds is a start failure. It is watched
//! through `WSAPoll`.

use crate::waiting::{Interest, Watch};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    os::windows::io::{AsRawSocket, AsSocket},
};
use windows_sys::Win32::Networking::WinSock::{
    SO_EXCLUSIVEADDRUSE, SOCKET, SOCKET_ERROR, SOL_SOCKET, WSAGetLastError, setsockopt,
};

/// How many connections may wait to be accepted, as the standard library's
/// own listeners allow.
const BACKLOG: i32 = 128;

/// A listener bound to `address` and listening, holding its port
/// exclusively.
pub(super) fn bind(address: SocketAddr) -> io::Result<TcpListener> {
    let socket = Socket::new(
        Domain::for_address(address),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    exclusive(socket.as_raw_socket() as SOCKET)
        .and_then(|()| socket.bind(&address.into()))
        .and_then(|()| socket.listen(BACKLOG))
        .map(|()| socket.into())
}

/// Sets `SO_EXCLUSIVEADDRUSE` on `socket`, which is not bound yet.
fn exclusive(socket: SOCKET) -> io::Result<()> {
    let on: i32 = 1;
    // The option value is a live i32 of the stated size.
    let status = unsafe {
        setsockopt(
            socket,
            SOL_SOCKET,
            SO_EXCLUSIVEADDRUSE,
            (&raw const on).cast(),
            size_of::<i32>() as i32,
        )
    };
    if status == SOCKET_ERROR {
        // Read at once: no other Winsock call comes between.
        return Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }));
    }
    Ok(())
}

/// A wait slot on `socket` for `interest`, watched through `WSAPoll`.
pub(super) fn watch(socket: &impl AsSocket, interest: Interest) -> Watch<'_> {
    Watch::new(socket.as_socket(), interest)
}

/// Windows has no `TCP_NOTSENT_LOWAT`, so nothing is set: the shared writes
/// no longer than the limit keep what Windows holds short (#548). Its
/// nearest, the ideal send backlog (`SIO_IDEAL_SEND_BACKLOG_QUERY` and
/// `_CHANGE`), only reports how much a sender should keep queued. A small
/// `SO_SNDBUF` would limit what is in flight too, slowing a fast peer, and
/// on loopback saved only 48 KiB of the 208 KiB a peer that reads nothing
/// takes in 16 KiB writes, most of which is that peer's receive window.
pub(super) fn limit_unsent(_stream: &TcpStream, _bytes: u32) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use windows_sys::Win32::Networking::WinSock::{INVALID_SOCKET, getsockopt};

    fn option(listener: &TcpListener) -> i32 {
        let mut value: i32 = 0;
        let mut length = size_of::<i32>() as i32;
        // The value and its length are live and writable.
        let status = unsafe {
            getsockopt(
                listener.as_raw_socket() as SOCKET,
                SOL_SOCKET,
                SO_EXCLUSIVEADDRUSE,
                (&raw mut value).cast(),
                &mut length,
            )
        };
        assert_ne!(status, SOCKET_ERROR);
        value
    }

    #[test]
    fn a_listener_holds_its_port_exclusively() {
        let listener = bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();

        assert_eq!(option(&listener), 1);
    }

    #[test]
    fn a_refused_option_is_the_sockets_error() {
        // Starts Winsock, so the refusal is about the socket.
        let _started = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        let error = exclusive(INVALID_SOCKET).unwrap_err();

        // WSAENOTSOCK: no such socket.
        assert_eq!(error.raw_os_error(), Some(10038));
    }
}
