//! A loopback port for a test that dials it after its listener has gone.
use std::{
    hash::{BuildHasher, RandomState},
    io::{self, ErrorKind},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
};

/// The even ports that can be a claim. All lie below the ports the systems
/// pick from when a program asks for port 0, unless they are set otherwise:
/// 32768 and up on Linux, 49152 and up on macOS and Windows.
const FIRST: u16 = 20_000;
const CLAIMS: u16 = (32_768 - FIRST) / 2;

/// A loopback port that no other test's listener takes, for as long as this
/// is held.
///
/// A test that asks its listener's port 0 and dials it again once the
/// listener is closed can reach a parallel test's listener, which the system
/// gave the same port (#2562). It cannot give this one: the port is below
/// those a system picks. Nor can another `OwnPort` be the same: ports go in
/// fixed pairs, the even one bound here as the claim to the odd one after
/// it, which is the test's.
///
/// Two things are outside this. A program that asks for this very number by
/// itself can still take it, and a system set to pick from lower ports can
/// still give it away.
pub struct OwnPort {
    _claim: TcpListener,
    address: SocketAddr,
}

impl OwnPort {
    /// A port of its own, which nothing listens on.
    ///
    /// # Panics
    ///
    /// When no port is left.
    pub fn claim() -> Self {
        let start = RandomState::new().hash_one(0) % u64::from(CLAIMS);
        let start = u16::try_from(start).unwrap();
        (0..CLAIMS)
            .find_map(|step| Self::at(FIRST + (start + step) % CLAIMS * 2))
            .expect("a loopback port is free")
    }

    /// The pair of the port `claim`, if both can be bound: another test may
    /// hold it, a program may use it, and Windows keeps ranges for itself.
    fn at(claim: u16) -> Option<Self> {
        let loopback = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let held = TcpListener::bind(loopback(claim)).ok()?;
        let address = loopback(claim + 1);
        TcpListener::bind(address).ok()?;
        Some(Self {
            _claim: held,
            address,
        })
    }

    /// The port's address, for the listener under test.
    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

/// Whether anything listens on `address`, which is an [`OwnPort`]'s: there
/// it is the listener under test and no other.
///
/// # Errors
///
/// When the dial neither connects nor is refused, which answers nothing.
pub fn listens(address: SocketAddr) -> io::Result<bool> {
    match TcpStream::connect(address) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == ErrorKind::ConnectionRefused => Ok(false),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A listener left open is seen, whether or not it accepts, and one
    /// that is closed is not.
    #[test]
    fn a_port_listens_until_its_listener_is_closed() {
        let port = OwnPort::claim();
        assert!(!listens(port.address()).unwrap());
        let listener = TcpListener::bind(port.address()).unwrap();
        assert!(listens(port.address()).unwrap());
        drop(listener);
        assert!(!listens(port.address()).unwrap());
    }

    /// The pair is the claimant's until it lets go, listener or none.
    #[test]
    fn a_claimed_port_is_given_to_nobody_else() {
        let port = OwnPort::claim();
        let claim = port.address().port() - 1;
        assert!(OwnPort::at(claim).is_none());
        drop(port);
        assert!(OwnPort::at(claim).is_some());
    }

    /// A port in use is passed over, though its claim is free.
    #[test]
    fn a_port_in_use_is_not_given() {
        let port = OwnPort::claim();
        let address = port.address();
        let user = TcpListener::bind(address).unwrap();
        drop(port);
        assert!(OwnPort::at(address.port() - 1).is_none());
        drop(user);
    }

    /// The listener that failed #2562's test: one that asks for port 0
    /// while the port is free. No system picks from the claimed ports.
    #[test]
    fn a_listener_that_asks_for_any_port_gets_none_of_these() {
        let last = FIRST + 2 * CLAIMS - 1;
        assert_eq!(last, 32_767);
        let port = OwnPort::claim().address().port();
        assert!((FIRST..=last).contains(&port));
        assert_eq!(port % 2, 1, "an odd port is never a claim");
        let any = SocketAddr::from((Ipv4Addr::LOCALHOST, 0));
        let others: Vec<_> = (0..100).map(|_| TcpListener::bind(any).unwrap()).collect();
        for other in &others {
            assert!(other.local_addr().unwrap().port() > last);
        }
    }
}
