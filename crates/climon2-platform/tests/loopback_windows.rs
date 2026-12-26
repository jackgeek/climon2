//! ADR 0025, decision 5 (Contract; spec #1300, WREQ-01-W): while the web
//! monitor's two loopback listeners have their port, no other socket of
//! this account binds either address there, whatever option it sets, and
//! every dial still reaches the listener. An address that another socket
//! holds refuses the start of that listener. `link_socket_windows.rs` shows
//! the same of a relay's one address. The packaged web monitor and a second
//! account are `climon2-e2e/tests/web_windows.rs`.
#![cfg(windows)]

use climon2_platform::loopback::Loopback;
use socket2::{Domain, Socket, Type};
use std::{
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    os::windows::io::AsRawSocket,
};
use windows_sys::Win32::Networking::WinSock::{
    SO_EXCLUSIVEADDRUSE, SO_REUSEADDR, SOCKET, SOL_SOCKET, setsockopt,
};

/// Binds a new socket to `address`, with `option` set on it first.
fn bound(address: SocketAddr, option: Option<i32>) -> io::Result<Socket> {
    let socket = Socket::new(Domain::for_address(address), Type::STREAM, None)?;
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
    socket.bind(&address.into())?;
    Ok(socket)
}

/// Both loopback listeners at one port. The port that Windows picks for the
/// first may be another program's on the second address, and then another
/// is picked.
fn both() -> [TcpListener; 2] {
    climon2_test_term::give_up::wait_for("a port on both loopback addresses", || {
        let fourth = Loopback::V4.listen(0).unwrap().expect("IPv4 loopback");
        let port = fourth.local_addr().unwrap().port();
        let sixth = Loopback::V6.listen(port).ok()?.expect("IPv6 loopback");
        Some([fourth, sixth])
    })
}

#[test]
fn wreq_01_w_no_other_socket_binds_either_loopback_address() {
    for listener in both() {
        let address = listener.local_addr().unwrap();
        for (name, option) in [
            ("plain", None),
            ("SO_REUSEADDR", Some(SO_REUSEADDR)),
            ("SO_EXCLUSIVEADDRUSE", Some(SO_EXCLUSIVEADDRUSE)),
        ] {
            let error = bound(address, option).expect_err(name);
            assert!(
                matches!(
                    error.kind(),
                    io::ErrorKind::AddrInUse | io::ErrorKind::PermissionDenied
                ),
                "{address} {name}: {error}"
            );
        }
        let dialled = TcpStream::connect(address).expect("the dial connects");
        let accepted = climon2_test_term::give_up::wait_for("the dial to arrive", || {
            listener.accept().ok().map(|(_, from)| from)
        });
        assert_eq!(accepted, dialled.local_addr().unwrap());
    }
}

#[test]
fn wreq_01_w_an_address_another_socket_holds_refuses_the_listener() {
    for family in Loopback::BOTH {
        for option in [None, Some(SO_EXCLUSIVEADDRUSE)] {
            let other = bound(family.address(0), option).unwrap();
            let port = other.local_addr().unwrap().as_socket().unwrap().port();
            let error = family.listen(port).expect_err("the port is taken");
            assert_eq!(
                error.kind(),
                io::ErrorKind::AddrInUse,
                "{family:?}: {error}"
            );
        }
    }
}
