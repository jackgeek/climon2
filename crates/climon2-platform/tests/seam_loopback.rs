//! The loopback seam's contract (spec #1300, R2 and R3), the same on every
//! platform: a listener is on one of the two loopback addresses, at the port
//! asked for and no other, and never waits for a connection.
use climon2_platform::loopback::Loopback;
use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr, TcpStream},
};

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

/// On a machine with an IPv6 loopback the IPv6 listener is on `::1`; on one
/// without, there is none and no error.
#[test]
fn the_ipv6_listener_is_on_its_loopback_where_the_machine_has_one() {
    if let Some(listener) = Loopback::V6.listen(0).unwrap() {
        assert_eq!(listener.local_addr().unwrap().ip(), Ipv6Addr::LOCALHOST);
    }
}
