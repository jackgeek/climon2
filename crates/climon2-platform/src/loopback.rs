//! The loopback listener seam for the web monitor (ADR 0003, ADR 0017): a
//! TCP listener on one of this machine's two loopback addresses, or word
//! that the machine has no such address. The seam builds the address
//! itself, so its caller can ask for no other.
//!
//! - [`Loopback::address`] is the address a family's listener binds.
//! - [`Loopback::listen`] binds and listens there, on exactly the port
//!   given. A port another listener holds is an `AddrInUse` error: the seam
//!   tries no other.
//!
//! The listener is bound as the standard library binds one. On Linux a
//! listener on every address at once also holds the port, and a start
//! finds it in use. Windows binds its own way with
//! [#1433](https://github.com/jackgeek/climon2/issues/1433).

use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener},
};

/// One of the two loopback addresses: `127.0.0.1` or `::1`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Loopback {
    V4,
    V6,
}

impl Loopback {
    /// Both, in the order a web monitor binds them.
    pub const BOTH: [Self; 2] = [Self::V4, Self::V6];

    /// This loopback address with `port`.
    pub fn address(self, port: u16) -> SocketAddr {
        match self {
            Self::V4 => SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
            Self::V6 => SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
        }
    }

    /// Listens on this address at `port`, with an `accept` that never
    /// waits. `None` when the machine has no such address: it lacks the
    /// address family, or its loopback interface lacks the address. Port 0
    /// takes any free port.
    pub fn listen(self, port: u16) -> io::Result<Option<TcpListener>> {
        let Some(listener) = present(TcpListener::bind(self.address(port)))? else {
            return Ok(None);
        };
        listener.set_nonblocking(true)?;
        Ok(Some(listener))
    }
}

/// `bound`, with the failure that says the machine lacks the address read
/// as no listener; every other failure stays one.
fn present(bound: io::Result<TcpListener>) -> io::Result<Option<TcpListener>> {
    match bound {
        Ok(listener) => Ok(Some(listener)),
        Err(error) if missing(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether `error` says that this machine has no such address at all: no
/// support for its family, or no interface that holds it.
fn missing(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::EAFNOSUPPORT | libc::EADDRNOTAVAIL)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    /// R2: the two addresses are the loopback addresses and no other.
    #[test]
    fn the_two_addresses_are_the_loopback_addresses() {
        assert_eq!(Loopback::V4.address(7280).to_string(), "127.0.0.1:7280");
        assert_eq!(Loopback::V6.address(7280).to_string(), "[::1]:7280");
        assert_eq!(Loopback::BOTH, [Loopback::V4, Loopback::V6]);
    }

    /// A listener is bound to the loopback address, takes a connection and
    /// never waits for one.
    #[test]
    fn a_listener_is_on_loopback_and_never_waits() {
        let listener = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let address = listener.local_addr().unwrap();
        assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
        assert_ne!(address.port(), 0);
        let waited = listener.accept().unwrap_err();
        assert_eq!(waited.kind(), io::ErrorKind::WouldBlock);
        TcpStream::connect(address).expect("the listener takes a connection");
    }

    /// R3: a port another listener holds is in use, and no other is tried.
    #[test]
    fn a_port_in_use_is_an_error() {
        let holder = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let port = holder.local_addr().unwrap().port();
        let refused = Loopback::V4.listen(port).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AddrInUse);
    }

    /// On a machine with an IPv6 loopback the IPv6 listener is on `::1`;
    /// on one without, there is none and no error.
    #[test]
    fn the_ipv6_listener_is_on_its_loopback_where_the_machine_has_one() {
        if let Some(listener) = Loopback::V6.listen(0).unwrap() {
            assert_eq!(listener.local_addr().unwrap().ip(), Ipv6Addr::LOCALHOST);
        }
    }

    /// Only the two failures that say the machine lacks the address read as
    /// no listener.
    #[test]
    fn only_a_missing_address_reads_as_no_listener() {
        for lacking in [libc::EAFNOSUPPORT, libc::EADDRNOTAVAIL] {
            let bound = present(Err(io::Error::from_raw_os_error(lacking)));
            assert!(bound.unwrap().is_none(), "{lacking}");
        }
        for failed in [libc::EADDRINUSE, libc::EACCES, libc::EMFILE] {
            let bound = present(Err(io::Error::from_raw_os_error(failed)));
            assert_eq!(bound.unwrap_err().raw_os_error(), Some(failed));
        }
        let other = present(Err(io::Error::other("no number")));
        assert_eq!(other.unwrap_err().to_string(), "no number");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        assert!(present(Ok(listener)).unwrap().is_some());
    }
}
