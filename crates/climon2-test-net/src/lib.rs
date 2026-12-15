//! Network stand-ins for tests, in a crate of their own that depends on
//! no workspace crate, so the tests of any package can use them: the
//! monitor library's and its terminal interface's too, which
//! `climon2-test-term` depends on (#1180).
//!
//! [`Refusing`] is an address nothing answers at, for a test of a dial
//! that reaches nothing (#1178). A port bound and let go is no such
//! address: a test running beside it can be given the port for its own
//! listener, and the dial then reaches that listener. So the port stays
//! bound, by a socket that never listens, for as long as the test holds
//! it: a dial to it is refused, and no other socket is given it.

use socket2::{Domain, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr};

/// A loopback port nothing answers at, held until it is dropped.
pub struct Refusing {
    _held: Socket,
    address: SocketAddr,
}

impl Refusing {
    /// A loopback port of its own, bound by a socket that never listens.
    ///
    /// # Panics
    ///
    /// When no loopback port can be bound.
    pub fn bind() -> Self {
        let held = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
        held.bind(&SocketAddr::from((Ipv4Addr::LOCALHOST, 0)).into())
            .unwrap();
        let address = held.local_addr().unwrap().as_socket().unwrap();
        Self {
            _held: held,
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
    use std::{
        io::ErrorKind,
        net::{TcpListener, TcpStream},
    };

    /// A dial to it is refused.
    #[test]
    fn a_dial_is_refused() {
        let refusing = Refusing::bind();
        let error = TcpStream::connect(refusing.address()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ConnectionRefused);
    }

    /// While it is held, no listener can take its port, as a parallel
    /// test's relay once did (#1178).
    #[test]
    fn no_listener_takes_its_port_while_it_is_held() {
        let refusing = Refusing::bind();
        let error = TcpListener::bind(refusing.address()).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AddrInUse);
        drop(refusing);
    }
}
