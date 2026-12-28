//! Spec #488, WLNK-03 (Contract; ADR 0013): while a link listener listens,
//! no other socket of this account binds its address and port, whatever
//! option it sets, and dials still reach the listener. A port another socket
//! already holds is a start failure. Loopback only: a test that listened on
//! another address would raise the firewall's prompt on a desktop. #545
//! measured the wildcard address and a second account.
//!
//! Windows has no limit on unsent bytes (#548): its short writes alone keep
//! what a limited stream takes short.
#![cfg(windows)]

#[path = "support/unread_peer.rs"]
mod unread_peer;

use climon2_platform::link_socket;
use socket2::{Domain, Socket, Type};
use std::{
    io,
    net::{Ipv4Addr, SocketAddr},
    os::windows::io::AsRawSocket,
    time::Duration,
};
use windows_sys::Win32::Networking::WinSock::{
    SO_EXCLUSIVEADDRUSE, SO_REUSEADDR, SOCKET, SOL_SOCKET, setsockopt,
};

fn socket_with(option: Option<i32>) -> Socket {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    if let Some(option) = option {
        let on: i32 = 1;
        // The option value is a live i32 of the stated size.
        let status = unsafe {
            setsockopt(
                socket.as_raw_socket() as SOCKET,
                SOL_SOCKET,
                option,
                (&raw const on).cast(),
                size_of::<i32>() as i32,
            )
        };
        assert_eq!(status, 0);
    }
    socket
}

#[test]
fn wlnk03_no_other_socket_binds_a_listening_relays_address() {
    let listener =
        link_socket::listen(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).expect("it listens");
    let address = listener.local_address().unwrap();

    for (name, option) in [
        ("plain", None),
        ("SO_REUSEADDR", Some(SO_REUSEADDR)),
        ("SO_EXCLUSIVEADDRUSE", Some(SO_EXCLUSIVEADDRUSE)),
    ] {
        let error = socket_with(option).bind(&address.into()).expect_err(name);
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
            ),
            "{name}: {error}"
        );
    }

    let _dialled = link_socket::dial(address, Duration::from_secs(300)).expect("the dial connects");
    listener
        .accept(Duration::from_secs(300))
        .expect("the relay still accepts it");
}

#[test]
fn wlnk03_a_port_another_socket_holds_is_a_start_failure() {
    let other = socket_with(None);
    other
        .bind(&SocketAddr::from((Ipv4Addr::LOCALHOST, 0)).into())
        .unwrap();
    let address = other.local_addr().unwrap().as_socket().unwrap();

    let error = link_socket::listen(address).expect_err("the port is taken");

    assert_eq!(error.kind(), io::ErrorKind::AddrInUse, "{error}");
}

/// A stream whose unsent bytes are limited takes little, though Windows
/// would buffer megabytes for it: Windows has no `TCP_NOTSENT_LOWAT`
/// (#548), so its short writes alone keep what it takes short, and it is
/// the whole that is bounded.
#[test]
fn a_stream_with_a_limit_on_unsent_bytes_takes_little() {
    let (mut limited, peer) = unread_peer::pair_with_a_plain_peer();
    limited
        .limit_unsent(16_384)
        .expect("the system limits unsent bytes");
    let taken = unread_peer::taken_unread(&mut limited);
    assert!(taken > 0);
    drop(peer);
    assert!(taken < 1 << 20, "took {taken} bytes");
}
