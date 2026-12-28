//! Network stand-ins and other helpers for tests, in a crate of their own
//! that depends on no workspace crate, so the tests of any package can use
//! them: the monitor library's and its terminal interface's too, which
//! `climon2-test-term` depends on (#1180).
//!
//! [`Refusing`] is an address nothing answers at, for a test of a dial
//! that reaches nothing (#1178). A port bound and let go is no such
//! address: a test running beside it can be given the port for its own
//! listener, and the dial then reaches that listener. So a socket holds
//! the port for as long as the test holds the address: a system that
//! picks a port for a socket passes over every port in use.
//!
//! The socket that holds it is connected. One that is only bound will not
//! do: macOS finds it for the dial's SYN, sees that it is closed, and drops
//! the SYN without an answer (`tcp_input` in XNU's
//! `bsd/netinet/tcp_input.c`), so the dial times out (#1188). A connected
//! socket is found only for its own peer's segments. Any other SYN to its
//! port finds no socket, which every system answers with a reset
//! (RFC 9293, 3.10.7.1).
//!
//! [`OwnPort`] is the other way round: an address a listener under test is
//! bound to and gone from, for a test that then checks nothing listens.
//!
//! [`release_timing`] marks the moments of a real-time bound for the
//! release-timing suite (#1820): a scenario's test and the fixture
//! programs it runs mark them alike.
//!
//! [`look`] finds what the monitor's terminal interface draws in a host's
//! screen text (#1920): here, so that the interface's own unit tests and
//! the suites that wait for it read it alike.

pub mod look;
mod own_port;
pub mod release_timing;

pub use own_port::{OwnPort, listens};

use socket2::{Domain, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};

/// A loopback port nothing answers at, held until it is dropped.
pub struct Refusing {
    _held: Socket,
    /// The other end of the connection. It stays in this listener's queue,
    /// never accepted, so nothing here has to tell it from a stray dial.
    _peer: TcpListener,
    address: SocketAddr,
}

impl Refusing {
    /// A loopback port of its own, held by a connected socket.
    ///
    /// # Panics
    ///
    /// When no loopback port can be bound or connected.
    pub fn bind() -> Self {
        let any_port = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let peer = TcpListener::bind(any_port).unwrap();
        let held = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        // Bound by itself, not by the connect: Linux can give a port that a
        // connect picked to another connect as well.
        held.bind(&any_port.into()).unwrap();
        held.connect(&peer.local_addr().unwrap().into()).unwrap();
        let address = held.local_addr().unwrap().as_socket().unwrap();
        Self {
            _held: held,
            _peer: peer,
            address,
        }
    }

    /// Its address.
    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::ErrorKind, net::TcpStream};

    /// A dial to it is refused.
    #[test]
    fn a_dial_is_refused() {
        let refusing = Refusing::bind();
        let error = TcpStream::connect(refusing.address()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ConnectionRefused);
    }

    /// While it is held, its port is in use, so no system gives it to a
    /// parallel test's relay, as one once did (#1178).
    ///
    /// The bind asks without `SO_REUSEADDR`, as a system does when it picks
    /// a port itself. A `TcpListener` sets that option on Unix, and macOS
    /// then lets it take a connected socket's port, but only by its number.
    #[test]
    fn its_port_is_in_use_while_it_is_held() {
        let refusing = Refusing::bind();
        let other = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        let error = other.bind(&refusing.address().into()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AddrInUse);
    }

    /// Two held at once are two addresses, and each refuses every dial.
    #[test]
    fn two_held_at_once_are_two_addresses_that_refuse_each_dial() {
        let held = [Refusing::bind(), Refusing::bind()];
        assert_ne!(held[0].address(), held[1].address());
        for refusing in held.iter().chain(&held) {
            let error = TcpStream::connect(refusing.address()).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::ConnectionRefused);
        }
    }
}
