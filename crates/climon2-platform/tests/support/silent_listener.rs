//! A listener that never answers a dial, so a dial to it can only expire:
//! the one fixture the socket seam's suite needs each platform to make its
//! own way.

use std::net::{Ipv4Addr, SocketAddr};

/// Whatever must stay alive for the listener to stay silent, and its
/// address.
pub fn silent_listener() -> (Vec<socket2::Socket>, SocketAddr) {
    native::silent_listener()
}

fn loopback() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
}

fn address(socket: &socket2::Socket) -> SocketAddr {
    socket
        .local_addr()
        .expect("a bound socket has an address")
        .as_socket()
        .expect("an internet address")
}

/// A listener whose queue of unaccepted connections is full answers no
/// further dial, on Linux and macOS alike. Its queue is one connection
/// long, which Linux and macOS both take as one or two: a queue of zero
/// is the system's longest on macOS, which takes a backlog of 0 as
/// `somaxconn` (128) (#1091), so eight dials never filled it.
#[cfg(unix)]
mod native {
    use socket2::{Domain, Socket, Type};
    use std::{net::SocketAddr, thread, time::Duration};

    pub fn silent_listener() -> (Vec<Socket>, SocketAddr) {
        let silent = Socket::new(Domain::IPV4, Type::STREAM, None).expect("a socket");
        silent
            .bind(&super::loopback().into())
            .expect("loopback binds");
        silent.listen(1).expect("it listens with a short queue");
        let address = super::address(&silent);
        let mut held: Vec<Socket> = (0..8)
            .map(|_| {
                let filler = Socket::new(Domain::IPV4, Type::STREAM, None).expect("a socket");
                filler
                    .set_nonblocking(true)
                    .expect("a dial that does not wait");
                let _ = filler.connect(&address.into());
                filler
            })
            .collect();
        thread::sleep(Duration::from_millis(100));
        held.push(silent);
        (held, address)
    }
}

/// Windows refuses a dial to a full queue at once, so the silent listener
/// accepts conditionally: Windows completes no handshake until the program
/// accepts with `WSAAccept`, which this one never does.
#[cfg(windows)]
mod native {
    use socket2::{Domain, Socket, Type};
    use std::{net::SocketAddr, os::windows::io::AsRawSocket};
    use windows_sys::Win32::Networking::WinSock::{
        SO_CONDITIONAL_ACCEPT, SOCKET, SOL_SOCKET, setsockopt,
    };

    pub fn silent_listener() -> (Vec<Socket>, SocketAddr) {
        let silent = Socket::new(Domain::IPV4, Type::STREAM, None).expect("a socket");
        let on: i32 = 1;
        // The option value is a live i32 of the stated size.
        let status = unsafe {
            setsockopt(
                silent.as_raw_socket() as SOCKET,
                SOL_SOCKET,
                SO_CONDITIONAL_ACCEPT,
                (&raw const on).cast(),
                size_of::<i32>() as i32,
            )
        };
        assert_eq!(status, 0, "conditional accept");
        silent
            .bind(&super::loopback().into())
            .expect("loopback binds");
        silent.listen(1).expect("it listens");
        let address = super::address(&silent);
        (vec![silent], address)
    }
}
