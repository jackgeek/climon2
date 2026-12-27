//! Whether a program of this machine listens at an address. The contract
//! gives a plugin its relay's port and not the address it listens on, so
//! the relay end finds out here. It asks the system for the place and gives
//! it back at once: it listens on nothing, dials nothing and sends nothing.
use socket2::{Domain, Socket, Type};
use std::{
    env::consts::OS,
    io::{self, ErrorKind},
    net::SocketAddr,
};

/// Whether something listens at `address`, by itself or with every address
/// of this machine. An address that is not this machine's is not listened
/// at.
pub fn listened_at(address: SocketAddr) -> bool {
    bound(address).is_err_and(|error| is_taken(error.kind(), OS))
}

fn bound(address: SocketAddr) -> io::Result<()> {
    let socket = Socket::new(Domain::for_address(address), Type::STREAM, None)?;
    if shares(OS) {
        socket.set_reuse_address(true)?;
    }
    socket.bind(&address.into())
}

/// Whether `system` is asked to look past connections that are over and
/// still hold the port for a while. Linux does, and still tells of every
/// listener. macOS would no longer tell of one at every address, and
/// Windows would take a listener's place.
fn shares(system: &str) -> bool {
    system == "linux"
}

/// Whether `kind` is how `system` says that a place is taken. Windows
/// refuses the place of a listener at every address that shares with nobody,
/// as climon2's relay does, in the words of a missing permission.
fn is_taken(kind: ErrorKind, system: &str) -> bool {
    kind == ErrorKind::AddrInUse || (kind == ErrorKind::PermissionDenied && system == "windows")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Read,
        net::{Ipv4Addr, TcpListener, TcpStream},
    };

    const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;

    fn port(listener: &TcpListener) -> u16 {
        listener.local_addr().unwrap().port()
    }

    #[test]
    fn a_listener_is_found_at_its_address_and_not_at_another() {
        let listener = TcpListener::bind((HERE, 0)).unwrap();
        let port = port(&listener);
        assert!(listened_at((HERE, port).into()));
        // An address for documents, which no machine has.
        assert!(!listened_at((Ipv4Addr::new(192, 0, 2, 7), port).into()));
        // It was only asked for: the listener still has its place.
        let mut dialled = TcpStream::connect((HERE, port)).unwrap();
        drop(listener.accept().unwrap());
        assert_eq!(dialled.read(&mut [0]).unwrap(), 0);
    }

    /// The test's listener is bound as the relay's is on Linux and macOS.
    #[test]
    fn a_listener_at_every_address_is_found_at_each() {
        if OS == "windows" {
            return;
        }
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        assert!(listened_at((HERE, port(&listener)).into()));
    }

    /// The end that closes first keeps the port for a while after. That is
    /// no listener.
    #[test]
    fn a_connection_that_is_over_is_no_listener() {
        if !shares(OS) {
            return;
        }
        let listener = TcpListener::bind((HERE, 0)).unwrap();
        let port = port(&listener);
        let mut dialled = TcpStream::connect((HERE, port)).unwrap();
        drop(listener.accept().unwrap());
        assert_eq!(dialled.read(&mut [0]).unwrap(), 0);
        drop((dialled, listener));
        assert!(!listened_at((HERE, port).into()));
    }

    #[test]
    fn each_system_says_that_a_place_is_taken_in_its_own_words() {
        for (system, denied) in [("linux", false), ("macos", false), ("windows", true)] {
            assert!(is_taken(ErrorKind::AddrInUse, system));
            assert_eq!(is_taken(ErrorKind::PermissionDenied, system), denied);
            assert!(!is_taken(ErrorKind::AddrNotAvailable, system));
            assert_eq!(shares(system), system == "linux");
        }
    }
}
