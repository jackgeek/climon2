//! What the socket seam does on Unix alone: `TCP_NOTSENT_LOWAT` keeps the
//! bytes a stream has taken but not sent short.
#![cfg(unix)]

#[path = "support/unread_peer.rs"]
mod unread_peer;

use std::{io, os::fd::AsRawFd};
use unread_peer::{pair_with_a_plain_peer, taken_unread};

/// How many bytes have arrived at `peer` that it has not read (`FIONREAD`).
fn unread(peer: &socket2::Socket) -> usize {
    let mut count: libc::c_int = 0;
    // SAFETY: FIONREAD writes one int, into `count`.
    let result = unsafe { libc::ioctl(peer.as_raw_fd(), libc::FIONREAD, &raw mut count) };
    assert_eq!(result, 0, "{}", io::Error::last_os_error());
    usize::try_from(count).expect("a count of bytes")
}

/// A stream whose unsent bytes are limited takes no more than its peer
/// has received, what is in flight and the limit, though the system would
/// buffer megabytes for it: what it cannot send waits with its caller.
///
/// What the peer has received is counted and taken off, since the limit
/// governs only the stream's own side: macOS grows a receive buffer as
/// bytes arrive, whether its program reads or not, by sixteen segments
/// (256 KiB on loopback) at a time even past a size `SO_RCVBUF` set
/// (`tcp_sbrcv_grow_rwin`). A stream took 1.1 MB there, and 336 KiB with
/// its peer's `SO_RCVBUF` at 16 KiB (#1091). What is left, unsent or in
/// flight, is at most the 16 KiB limit and one 16 KiB write; an unlimited
/// stream fills its own send buffer, 128 KiB at least on macOS and megabytes
/// on Linux.
#[test]
fn a_stream_with_a_limit_on_unsent_bytes_takes_little_more_than_its_peer_reads() {
    let (mut limited, peer) = pair_with_a_plain_peer();
    limited
        .limit_unsent(16_384)
        .expect("the system limits unsent bytes");
    let taken = taken_unread(&mut limited);
    assert!(taken > 0);
    let received = unread(&peer);
    let unsent = taken - received;
    assert!(
        unsent < 64 << 10,
        "took {taken} bytes, of which the peer received {received}"
    );
}
