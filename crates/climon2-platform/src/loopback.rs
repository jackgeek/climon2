//! The loopback listener seam for the web monitor (ADR 0003, ADR 0017): a
//! TCP listener on one of this machine's two loopback addresses, or word
//! that the machine has no such address. The seam builds the address
//! itself, so its caller can ask for no other.
//!
//! - [`Loopback::address`] is the address a family's listener binds.
//! - [`Loopback::listen`] binds and listens there, on exactly the port
//!   given. A port another listener holds is an `AddrInUse` error: the seam
//!   tries no other.
//! - [`served`] says whether climon2 serves there on this system yet.
//!
//! The listener is bound as [`crate::link_socket`] binds one: on macOS and
//! Linux as the standard library does, and on Windows holding its port
//! exclusively (ADR 0013, decision 6; ADR 0025, decision 5). On Linux a
//! listener on every address at once also holds the port, and a start
//! finds it in use.

use crate::link_socket;
use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener},
};

/// Whether climon2 serves on loopback on this system yet. It does on macOS
/// and Linux. On Windows it does not until
/// [#1433](https://github.com/jackgeek/climon2/issues/1433) builds the web
/// monitor there, so a program that would serve refuses instead.
pub fn served() -> bool {
    os::SERVED
}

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
        let Some(listener) = present(link_socket::bind(self.address(port)))? else {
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
    error.kind() == io::ErrorKind::AddrNotAvailable
        || error.raw_os_error() == Some(os::NO_SUCH_FAMILY)
}

#[cfg(unix)]
#[path = "loopback.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "loopback.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the two failures that say the machine lacks the address read as
    /// no listener.
    #[test]
    fn only_a_missing_address_reads_as_no_listener() {
        for lacking in [
            io::Error::from_raw_os_error(os::NO_SUCH_FAMILY),
            io::Error::from(io::ErrorKind::AddrNotAvailable),
        ] {
            assert!(present(Err(lacking)).unwrap().is_none());
        }
        for failed in [io::ErrorKind::AddrInUse, io::ErrorKind::PermissionDenied] {
            let bound = present(Err(io::Error::from(failed)));
            assert_eq!(bound.unwrap_err().kind(), failed);
        }
        let other = present(Err(io::Error::other("no number")));
        assert_eq!(other.unwrap_err().to_string(), "no number");
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        assert!(present(Ok(listener)).unwrap().is_some());
    }
}
