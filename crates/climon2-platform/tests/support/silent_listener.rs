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
/// `somaxconn` (128) (#1091), so eight dials never filled it. The fillers
/// dial without waiting, so the listener is handed out only once the
/// system says its queue is full (#1800).
#[cfg(unix)]
mod native {
    use socket2::{Domain, Socket, Type};
    use std::net::SocketAddr;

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
        crate::give_up::wait_for("the silent listener's queue to fill", || {
            queue::full(&silent).then_some(())
        });
        held.push(silent);
        (held, address)
    }

    /// Linux reports a listener's queue in its `TCP_INFO`: how many
    /// connections wait in `tcpi_unacked`, and the backlog in
    /// `tcpi_sacked`. It drops a dial while the first is above the second.
    #[cfg(target_os = "linux")]
    mod queue {
        use socket2::Socket;
        use std::os::fd::AsRawFd;

        pub fn full(listener: &Socket) -> bool {
            // An all-zero `tcp_info` is a valid value of it.
            let mut info: libc::tcp_info = unsafe { std::mem::zeroed() };
            let mut length = size_of::<libc::tcp_info>() as libc::socklen_t;
            // `info` is a live `tcp_info` of the stated length.
            let status = unsafe {
                libc::getsockopt(
                    listener.as_raw_fd(),
                    libc::IPPROTO_TCP,
                    libc::TCP_INFO,
                    (&raw mut info).cast(),
                    &raw mut length,
                )
            };
            assert_eq!(status, 0, "{}", std::io::Error::last_os_error());
            info.tcpi_unacked > info.tcpi_sacked
        }
    }

    /// macOS reports a listener's queue in its socket information
    /// (`proc_pidfdinfo`): how many connections it holds, how many of
    /// those are still shaking hands, and its limit. It refuses a dial
    /// while it holds its limit, unless one still shaking hands can make
    /// room, so it is full once it holds its limit and all have connected.
    #[cfg(target_os = "macos")]
    mod queue {
        use socket2::Socket;
        use std::os::fd::AsRawFd;

        /// `PROC_PIDFDSOCKETINFO` of `<sys/proc_info.h>`.
        const SOCKET_INFO: libc::c_int = 3;

        /// The head of `struct socket_fdinfo`, up to the queue's fields,
        /// then room for the rest of it.
        #[repr(C)]
        #[allow(
            dead_code,
            reason = "the system writes every field; the queue's are read"
        )]
        struct SocketFdInfo {
            /// `struct proc_fileinfo`.
            file: [u64; 3],
            /// `struct vinfo_stat`.
            stat: [u64; 17],
            so: u64,
            pcb: u64,
            kind: libc::c_int,
            protocol: libc::c_int,
            family: libc::c_int,
            options: libc::c_short,
            linger: libc::c_short,
            state: libc::c_short,
            qlen: libc::c_short,
            incqlen: libc::c_short,
            qlimit: libc::c_short,
            rest: [u64; 128],
        }

        pub fn full(listener: &Socket) -> bool {
            // An all-zero `SocketFdInfo` is a valid value of it.
            let mut info: SocketFdInfo = unsafe { std::mem::zeroed() };
            // `info` is live and as long as the size passed.
            let written = unsafe {
                libc::proc_pidfdinfo(
                    std::process::id() as libc::c_int,
                    listener.as_raw_fd(),
                    SOCKET_INFO,
                    (&raw mut info).cast(),
                    size_of::<SocketFdInfo>() as libc::c_int,
                )
            };
            assert!(written > 0, "{}", std::io::Error::last_os_error());
            assert_eq!(
                (info.family, info.protocol),
                (libc::AF_INET, libc::IPPROTO_TCP),
                "the socket information is read as laid out"
            );
            info.incqlen == 0 && info.qlen >= info.qlimit
        }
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
