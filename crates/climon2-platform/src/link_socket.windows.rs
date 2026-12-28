//! Link listeners on Windows (ADR 0013). A listener sets
//! `SO_EXCLUSIVEADDRUSE` before it binds, so that while it listens no other
//! socket, of any account and with any option, binds its address and port,
//! and a port another socket already holds is a start failure. It is watched
//! through `WSAPoll`. Whether a handed socket listens is read through
//! `SO_ACCEPTCONN`.

use crate::waiting::{Interest, Watch};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    os::windows::io::{AsRawSocket, AsSocket},
};
use windows_sys::Win32::Networking::WinSock::{
    SO_ACCEPTCONN, SO_EXCLUSIVEADDRUSE, SOCKET, SOCKET_ERROR, SOL_SOCKET, WSAGetLastError,
    getsockopt, setsockopt,
};

/// How many connections may wait to be accepted, as the standard library's
/// own listeners allow.
const BACKLOG: i32 = 128;

/// Whether Windows Defender Firewall may block a listener on `address`:
/// loopback is never blocked (ADR 0013, decision 8; WLNK-05).
pub(super) fn firewall_may_block(address: SocketAddr) -> bool {
    !address.ip().is_loopback()
}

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

/// How a handed socket is named in an error: by its handle.
pub(super) fn named(socket: &TcpListener) -> String {
    format!("handle {}", socket.as_raw_socket())
}

/// Whether `socket` is listening for connections.
pub(super) fn listening(socket: &TcpListener) -> io::Result<bool> {
    // A placeholder: the call overwrites it before it is read.
    let mut accepting = i32::default();
    let mut length = size_of::<i32>() as i32;
    // The option is an i32, written into `accepting`, whose size `length`
    // gives.
    let status = unsafe {
        getsockopt(
            socket.as_raw_socket() as SOCKET,
            SOL_SOCKET,
            SO_ACCEPTCONN,
            (&raw mut accepting).cast(),
            &mut length,
        )
    };
    if status == SOCKET_ERROR {
        // Read at once: no other Winsock call comes between.
        return Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }));
    }
    Ok(accepting != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link_socket::LinkListener;
    use std::net::Ipv4Addr;
    use windows_sys::Win32::Networking::WinSock::INVALID_SOCKET;

    /// WLNK-05 (ADR 0013, decision 8): only a listener on an address that
    /// is not loopback may be blocked by Windows Defender Firewall.
    #[test]
    fn wlnk_05_only_a_listener_off_loopback_may_be_blocked() {
        let at = |ip: std::net::IpAddr| firewall_may_block(SocketAddr::new(ip, 7222));
        assert!(!at(Ipv4Addr::LOCALHOST.into()));
        assert!(!at(std::net::Ipv6Addr::LOCALHOST.into()));
        assert!(at(Ipv4Addr::new(10, 0, 0, 7).into()));
        assert!(at(Ipv4Addr::UNSPECIFIED.into()));
    }

    /// #1992: Windows discards what a connection had received once the
    /// connection is reset, so a read after a failed send is the reset's
    /// error and a link's end cannot read a Close the other end sent
    /// before it left. That link stays lost: a limit the Close page of
    /// the monitor-link protocol states.
    #[test]
    fn a_reset_discards_what_had_arrived() {
        let read = crate::link_socket::tests::read_after_a_failed_send();
        let kind = read.unwrap_err().kind();
        let reset = [
            io::ErrorKind::ConnectionAborted,
            io::ErrorKind::ConnectionReset,
        ];
        assert!(reset.contains(&kind), "{kind:?}");
    }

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

    /// REV-08-W (#551): a handed listener is checked before it is used, and
    /// once taken it never blocks, as a bound one does not.
    #[test]
    fn only_a_listening_socket_is_taken_as_a_handed_listener() {
        let listener = bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
        LinkListener::check_handed(&listener).unwrap();
        let taken = LinkListener::from_handed(listener).unwrap();
        let socket = taken.into_socket();
        let refused = socket.accept().unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::WouldBlock);

        let bound = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).unwrap();
        bound
            .bind(&SocketAddr::from((Ipv4Addr::LOCALHOST, 0)).into())
            .unwrap();
        let bound: TcpListener = bound.into();
        let error = LinkListener::check_handed(&bound).unwrap_err();
        assert!(
            error.to_string().contains("is not a listening TCP socket"),
            "{error}"
        );
    }

    /// A handle that is no socket is refused by the listening check.
    #[test]
    fn a_handle_that_is_no_socket_is_no_listener() {
        use std::os::windows::io::FromRawSocket;
        // Starts Winsock, as a relay that takes a hand-over has: a Winsock
        // call made while another thread first starts it can end the process
        // with an access violation.
        let _started = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        let file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        let raw = std::os::windows::io::AsRawHandle::as_raw_handle(&file) as u64;
        // A file handle, not a socket: nothing owns the listener made from
        // it, so dropping it closes nothing.
        let fake = std::mem::ManuallyDrop::new(unsafe { TcpListener::from_raw_socket(raw) });
        assert!(LinkListener::check_handed(&fake).is_err());
    }

    /// A handed socket is named by its handle.
    #[test]
    fn a_handed_socket_is_named_by_its_handle() {
        let listener = bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
        let expected = format!("handle {}", listener.as_raw_socket());
        assert_eq!(named(&listener), expected);
    }
}
