//! Link sockets on Unix: listeners bound as the standard library binds
//! them, sockets watched with `poll`, and unsent bytes limited with
//! `TCP_NOTSENT_LOWAT`. Linux and macOS give that option its number and read
//! whether a socket listens each its own way (`super::os`).

use crate::waiting::{Interest, Watch};
use std::{
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    os::fd::{AsFd, AsRawFd},
};

/// No firewall climon2 knows of blocks a listener on macOS or Linux by
/// default.
pub(super) fn firewall_may_block(_address: SocketAddr) -> bool {
    false
}

/// A listener bound to `address` and listening.
pub(super) fn bind(address: SocketAddr) -> io::Result<TcpListener> {
    TcpListener::bind(address)
}

/// A wait slot on `socket` for `interest`.
pub(super) fn watch(socket: &impl AsFd, interest: Interest) -> Watch<'_> {
    Watch::new(socket.as_fd(), interest)
}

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
            super::os::NOTSENT_LOWAT,
            (&raw const value).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    crate::syscall::checked(result).map(|_| ())
}

/// How a handed socket is named in an error: by its descriptor.
pub(super) fn named(socket: &TcpListener) -> String {
    format!("descriptor {}", socket.as_raw_fd())
}

#[cfg(test)]
mod tests {
    use super::super::os;
    use super::*;

    /// No firewall climon2 knows of blocks a listener, on any address.
    #[test]
    fn no_listener_may_be_blocked() {
        for address in [
            "127.0.0.1:7222",
            "[::1]:7222",
            "10.0.0.7:7222",
            "0.0.0.0:7222",
        ] {
            assert!(!firewall_may_block(address.parse().unwrap()), "{address}");
        }
    }

    /// A listener is listening; neither end of a connection it accepted is
    /// (#1076: read on macOS without `SO_ACCEPTCONN`).
    #[test]
    fn only_a_listener_is_listening() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let dialled = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (accepted, _) = listener.accept().unwrap();
        assert!(os::listening(&listener).unwrap());
        for stream in [dialled, accepted] {
            let socket = TcpListener::from(std::os::fd::OwnedFd::from(stream));
            assert!(!os::listening(&socket).unwrap());
        }
    }

    /// The limit is the one `TCP_NOTSENT_LOWAT` a stream then reads back.
    #[test]
    fn a_limit_on_unsent_bytes_is_the_sockets_low_water_mark() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        limit_unsent(&stream, 16_384).unwrap();
        let mut value = libc::c_int::default();
        let mut length = size_of::<libc::c_int>() as libc::socklen_t;
        // SAFETY: the option is an int, written into `value`, whose size
        // `length` gives.
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::IPPROTO_TCP,
                os::NOTSENT_LOWAT,
                (&raw mut value).cast(),
                &raw mut length,
            )
        };
        crate::syscall::checked(result).unwrap();
        assert_eq!(value, 16_384);
    }

    /// #1992: what a connection had received is still read once the
    /// connection is reset and a send on it has failed, so a link's end
    /// can read the Close the other end sent before it left.
    #[test]
    fn what_had_arrived_is_still_read_after_a_reset() {
        let read = crate::link_socket::tests::read_after_a_failed_send();
        assert_eq!(read.unwrap(), b"bye");
    }

    /// A handed socket is named by its descriptor.
    #[test]
    fn a_handed_socket_is_named_by_its_descriptor() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let expected = format!("descriptor {}", listener.as_raw_fd());
        assert_eq!(named(&listener), expected);
    }
}
