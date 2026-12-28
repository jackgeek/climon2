//! A link stream whose peer reads nothing, and what the stream takes
//! before it is full: shared by the socket seam's contract suite and its
//! per-platform suites, which bound what a stream with a limit on unsent
//! bytes takes.

use climon2_platform::link_socket::{self, LinkStream};
use std::{
    net::{Ipv4Addr, SocketAddr},
    time::Duration,
};

/// How long a write may wait for room before the stream counts as full.
const FULL_AFTER: Duration = Duration::from_millis(200);

/// A dialled stream and its peer as a plain socket, whose unread bytes
/// can be counted.
#[allow(
    dead_code,
    reason = "the contract suite fills a stream it pairs itself"
)]
pub fn pair_with_a_plain_peer() -> (LinkStream, socket2::Socket) {
    use socket2::{Domain, Socket, Type};
    let listener = Socket::new(Domain::IPV4, Type::STREAM, None).expect("a socket");
    listener
        .bind(&SocketAddr::from((Ipv4Addr::LOCALHOST, 0)).into())
        .expect("loopback binds");
    listener.listen(1).expect("it listens");
    let address = listener
        .local_addr()
        .expect("a bound socket has an address")
        .as_socket()
        .expect("an internet address");
    let dialled = link_socket::dial(address, Duration::from_secs(300)).expect("the dial connects");
    let (peer, _) = listener.accept().expect("the connection is accepted");
    (dialled, peer)
}

/// What `stream` takes from a peer that reads nothing, offered 16 KiB at
/// a time, until a write finds no room within [`FULL_AFTER`].
pub fn taken_unread(stream: &mut LinkStream) -> usize {
    let chunk = vec![b'x'; 16_384];
    let mut taken = 0;
    loop {
        let took = stream
            .write_some(&chunk, FULL_AFTER)
            .expect("the stream takes bytes or none");
        if took == 0 {
            return taken;
        }
        taken += took;
    }
}
