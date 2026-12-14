//! The socket seam's contract suite (ONE-03): every platform's sockets pass
//! these by themselves, over loopback, with no link code and no second
//! machine. A listener honours its deadlines: for a connection to arrive,
//! for a dial to connect and for bytes to be read. Only the silent listener
//! a connect deadline needs is made each platform's way
//! (`support/silent_listener.rs`).

#[path = "support/silent_listener.rs"]
mod silent_listener;

use climon2_platform::link_socket::{self, LinkListener, LinkStream};
use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

/// Long enough that only a hang reaches it.
const GENEROUS: Duration = Duration::from_secs(10);
/// The deadline every expiry test sets.
const SHORT: Duration = Duration::from_millis(200);

fn loopback() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
}

fn listener() -> (LinkListener, SocketAddr) {
    let listener = link_socket::listen(loopback()).expect("loopback listens");
    let address = listener
        .local_address()
        .expect("a bound listener has an address");
    (listener, address)
}

/// A dialled stream and the listener's end of it.
fn pair() -> (LinkStream, LinkStream) {
    let (listener, address) = listener();
    let dialled = link_socket::dial(address, GENEROUS).expect("the dial connects");
    let accepted = listener
        .accept(GENEROUS)
        .expect("the connection is accepted");
    (dialled, accepted)
}

/// Runs `wait`, which must give up on `SHORT`: with a timed-out error, no
/// sooner than the deadline. A wait that ignores its deadline never returns.
fn expires<T: std::fmt::Debug>(wait: impl FnOnce() -> io::Result<T>) {
    let started = Instant::now();
    let error = wait().expect_err("nothing arrived, so the wait expires");
    let waited = started.elapsed();

    assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error}");
    assert!(waited >= SHORT, "gave up after only {waited:?}");
}

fn read_exactly(stream: &mut LinkStream, length: usize) -> Vec<u8> {
    let mut bytes = vec![0; length];
    let mut filled = 0;
    while filled < length {
        let read = stream
            .read(&mut bytes[filled..], GENEROUS)
            .expect("bytes arrive");
        assert_ne!(read, 0, "the stream ended after {filled} bytes");
        filled += read;
    }
    bytes
}

#[test]
fn a_listener_on_port_zero_reports_the_port_it_was_given() {
    let (_listener, address) = listener();

    assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
    assert_ne!(address.port(), 0);
}

#[test]
fn bytes_cross_in_both_directions() {
    let (mut dialled, mut accepted) = pair();

    dialled
        .write_all(b"opening request")
        .expect("the dialler sends");
    assert_eq!(read_exactly(&mut accepted, 15), b"opening request");
    accepted
        .write_all(b"opening reply")
        .expect("the listener sends");
    assert_eq!(read_exactly(&mut dialled, 13), b"opening reply");
}

#[test]
fn a_megabyte_crosses_whole_and_in_order() {
    let (mut dialled, mut accepted) = pair();
    let sent: Vec<u8> = (0..1_048_576u32).map(|place| (place % 251) as u8).collect();

    let received = thread::scope(|scope| {
        let reader = scope.spawn(|| read_exactly(&mut accepted, 1_048_576));
        dialled.write_all(&sent).expect("the megabyte is sent");
        reader.join().expect("the megabyte is read")
    });

    assert!(received == sent);
}

#[test]
fn a_read_takes_what_has_arrived_without_waiting_for_a_full_buffer() {
    let (mut dialled, mut accepted) = pair();
    dialled.write_all(b"abc").expect("three bytes are sent");

    let mut buffer = [0; 64];
    let read = accepted.read(&mut buffer, GENEROUS).expect("bytes arrive");

    assert!((1..=3).contains(&read));
    assert_eq!(&buffer[..read], &b"abc"[..read]);
}

#[test]
fn each_end_knows_the_others_address() {
    let (listener, address) = listener();
    let dialled = link_socket::dial(address, GENEROUS).expect("the dial connects");
    let accepted = listener
        .accept(GENEROUS)
        .expect("the connection is accepted");

    let dialler = accepted
        .peer_address()
        .expect("the listener sees the dialler");

    assert_eq!(
        dialled
            .peer_address()
            .expect("the dialler sees the listener"),
        address
    );
    assert_eq!(dialler.ip(), Ipv4Addr::LOCALHOST);
    assert_ne!(dialler.port(), address.port());
}

#[test]
fn a_listener_accepts_connections_in_the_order_they_were_made() {
    let (listener, address) = listener();
    let mut first = link_socket::dial(address, GENEROUS).expect("the first dial connects");
    first.write_all(b"1").expect("the first sends");
    let mut first_accepted = listener.accept(GENEROUS).expect("the first is accepted");
    let mut second = link_socket::dial(address, GENEROUS).expect("the second dial connects");
    second.write_all(b"2").expect("the second sends");
    let mut second_accepted = listener.accept(GENEROUS).expect("the second is accepted");

    assert_eq!(read_exactly(&mut first_accepted, 1), b"1");
    assert_eq!(read_exactly(&mut second_accepted, 1), b"2");
}

#[test]
fn a_closed_peer_reads_as_the_end_of_the_stream() {
    let (dialled, mut accepted) = pair();
    drop(dialled);

    let mut buffer = [0; 8];
    assert_eq!(
        accepted
            .read(&mut buffer, GENEROUS)
            .expect("the end is not an error"),
        0
    );
}

#[test]
fn the_listeners_end_honours_a_read_deadline() {
    let (_dialled, mut accepted) = pair();

    expires(|| accepted.read(&mut [0; 8], SHORT));
}

#[test]
fn the_diallers_end_honours_a_read_deadline() {
    let (mut dialled, _accepted) = pair();

    expires(|| dialled.read(&mut [0; 8], SHORT));
}

#[test]
fn a_stream_still_reads_after_a_deadline_expired() {
    let (mut dialled, mut accepted) = pair();
    expires(|| accepted.read(&mut [0; 8], SHORT));

    dialled.write_all(b"late").expect("the dialler sends");

    assert_eq!(read_exactly(&mut accepted, 4), b"late");
}

#[test]
fn a_read_deadline_is_measured_from_each_read() {
    let (mut dialled, mut accepted) = pair();
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(SHORT * 2);
            dialled.write_all(b"x").expect("the dialler sends");
        });
        // Bytes that arrive after one short deadline are inside a long one.
        expires(|| accepted.read(&mut [0; 8], SHORT));
        assert_eq!(read_exactly(&mut accepted, 1), b"x");
    });
}

#[test]
fn a_listener_honours_an_accept_deadline_and_still_accepts_afterwards() {
    let (listener, address) = listener();

    expires(|| listener.accept(SHORT));

    let _dialled = link_socket::dial(address, GENEROUS).expect("the dial connects");
    listener
        .accept(GENEROUS)
        .expect("the connection is accepted");
}

#[test]
fn an_accept_returns_as_soon_as_a_connection_arrives() {
    let (listener, address) = listener();
    thread::scope(|scope| {
        scope.spawn(|| {
            thread::sleep(SHORT);
            TcpStream::connect(address).expect("a late dial connects")
        });
        // At its deadline the accept fails instead.
        listener
            .accept(GENEROUS)
            .expect("the late connection is accepted");
    });
}

/// One connection to a listener several callers wait on wakes them all, but
/// only one can take it. Every other caller then finds nothing to accept,
/// as a caller does whose connection was reset between becoming ready and
/// being accepted. It must give up by its deadline, not wait for a later
/// connection. Whether a woken caller loses that race is up to the
/// scheduler, so the test runs several rounds.
#[test]
fn an_accept_that_finds_its_connection_gone_still_gives_up_by_its_deadline() {
    const CALLERS: usize = 4;
    let (listener, address) = listener();
    let listener = Arc::new(listener);
    for round in 0..4 {
        let (report, reports) = mpsc::channel();
        for _ in 0..CALLERS {
            let (listener, report) = (Arc::clone(&listener), report.clone());
            thread::spawn(move || {
                let accepted = listener.accept(SHORT * 5).map(drop);
                let _ = report.send(accepted.map_err(|error| error.kind()));
            });
        }
        // Every caller is waiting before the connection arrives.
        thread::sleep(SHORT / 2);
        let _dialled = TcpStream::connect(address).expect("the dial connects");

        let outcomes: Vec<_> = (0..CALLERS)
            .map(|_| {
                reports.recv_timeout(GENEROUS).unwrap_or_else(|_| {
                    panic!("round {round}: a caller waited long past its deadline")
                })
            })
            .collect();
        let accepted = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
        let expired = outcomes
            .iter()
            .filter(|outcome| **outcome == Err(io::ErrorKind::TimedOut));
        assert_eq!(
            (accepted, expired.count()),
            (1, CALLERS - 1),
            "round {round}: {outcomes:?}"
        );
    }
}

#[test]
fn a_dial_to_a_port_nobody_listens_on_is_refused() {
    let (listener, address) = listener();
    drop(listener);

    let error = link_socket::dial(address, GENEROUS).expect_err("nobody listens");

    assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused);
}

/// A listener that answers no dial, so a dial to it can only expire.
#[test]
fn a_dial_honours_a_connect_deadline() {
    let (silent, address) = silent_listener::silent_listener();

    expires(|| link_socket::dial(address, SHORT));
    drop(silent);
}

#[test]
fn the_seam_carries_ipv6_when_the_host_has_it() {
    let Ok(listener) = link_socket::listen(SocketAddr::from((Ipv6Addr::LOCALHOST, 0))) else {
        // No IPv6 loopback on this host: nothing to carry.
        return;
    };
    let address = listener
        .local_address()
        .expect("a bound listener has an address");
    let mut dialled = link_socket::dial(address, GENEROUS).expect("the dial connects");
    let mut accepted = listener
        .accept(GENEROUS)
        .expect("the connection is accepted");

    dialled.write_all(b"six").expect("the dialler sends");

    assert_eq!(read_exactly(&mut accepted, 3), b"six");
}

#[test]
fn two_listeners_cannot_share_an_address() {
    let (_listener, address) = listener();

    let error = link_socket::listen(address).expect_err("the address is taken");

    assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
}

/// CM9: a hub monitor dials the address its user typed, a host name or an
/// IP literal with a port, resolved at each dial.
#[test]
fn a_dial_by_name_resolves_the_host_and_reaches_the_listener() {
    let (listener, address) = listener();
    for typed in [
        format!("localhost:{}", address.port()),
        format!("127.0.0.1:{}", address.port()),
    ] {
        let mut dialled = link_socket::dial_named(&typed, GENEROUS).expect(&typed);
        let mut accepted = listener.accept(GENEROUS).expect("the dial arrives");
        dialled.write_all(b"hi").unwrap();
        assert_eq!(read_exactly(&mut accepted, 2), b"hi", "{typed}");
    }
}

#[test]
fn a_dial_by_name_to_a_port_nobody_listens_on_is_refused() {
    let (listener, address) = listener();
    drop(listener);
    let error = link_socket::dial_named(&format!("127.0.0.1:{}", address.port()), GENEROUS)
        .expect_err("nobody listens");
    assert_eq!(error.kind(), io::ErrorKind::ConnectionRefused, "{error}");
}

#[test]
fn a_dial_by_name_without_a_port_or_with_an_unknown_host_fails() {
    for typed in [
        "localhost",
        "localhost:",
        "localhost:70000",
        ":7222",
        "[]:7222",
        "",
    ] {
        let error = link_socket::dial_named(typed, GENEROUS).expect_err(typed);
        assert_eq!(
            error.kind(),
            io::ErrorKind::InvalidInput,
            "{typed}: {error}"
        );
    }
    let error = link_socket::dial_named("no-such-host.invalid:7222", GENEROUS)
        .expect_err("the name resolves to nothing");
    assert_ne!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
}

#[test]
fn a_dial_by_name_takes_a_bracketed_ipv6_literal_when_the_host_has_it() {
    let Ok(listener) = link_socket::listen(SocketAddr::from((Ipv6Addr::LOCALHOST, 0))) else {
        return;
    };
    let port = listener.local_address().unwrap().port();
    link_socket::dial_named(&format!("[::1]:{port}"), GENEROUS).expect("the dial connects");
    listener
        .accept(GENEROUS)
        .expect("the connection is accepted");
}

/// A write that may wait sends what the connection takes, and gives how
/// much: all of a short message at once, which arrives whole.
#[test]
fn a_bounded_write_sends_what_the_connection_takes() {
    let (mut dialled, mut accepted) = pair();
    assert_eq!(dialled.write_some(b"hello", GENEROUS).unwrap(), 5);
    assert_eq!(read_exactly(&mut accepted, 5), b"hello");
}

/// A peer that reads nothing never holds a bounded write past its deadline:
/// once the connection holds all it can, each write takes nothing, within
/// its deadline, and the stream still works.
#[test]
fn a_bounded_write_to_a_peer_that_reads_nothing_takes_nothing_by_its_deadline() {
    let (mut dialled, mut accepted) = pair();
    let chunk = vec![7; 65_536];
    let mut sent = 0;
    let deadline = Instant::now() + GENEROUS;
    loop {
        let taken = dialled.write_some(&chunk, SHORT).unwrap();
        if taken == 0 {
            break;
        }
        sent += taken;
        assert!(Instant::now() < deadline, "the connection never filled");
    }
    assert!(sent > 0);
    let mut buffer = vec![0; 65_536];
    let read = accepted.read(&mut buffer, GENEROUS).unwrap();
    assert!(read > 0 && buffer[..read].iter().all(|byte| *byte == 7));
}

/// A bounded write never waits for its peer to read: one far longer than
/// the connection holds, to a peer that reads nothing, gives back what it
/// took long before a hang, and never more than it was given.
#[test]
fn a_bounded_write_longer_than_the_connection_holds_never_waits_for_its_peer() {
    let (mut dialled, _peer) = pair();
    let (took, taken) = mpsc::channel();
    thread::spawn(move || {
        let long = vec![b'x'; 64 << 20];
        let _ = took.send(
            dialled
                .write_some(&long, SHORT)
                .map(|took| (took, long.len())),
        );
    });
    let (took, given) = taken
        .recv_timeout(GENEROUS)
        .expect("the write waited for its peer to read")
        .expect("the stream takes bytes or none");
    assert!(took > 0 && took <= given, "took {took} of {given} bytes");
}

/// After a bounded write the stream waits for its peer again: a whole
/// write longer than the connection holds waits until a peer that reads
/// late has taken it all, rather than failing for want of room.
#[test]
fn a_stream_waits_for_whole_writes_again_after_a_bounded_write() {
    let (mut dialled, mut accepted) = pair();
    let long = vec![b'y'; 32 << 20];
    let expected = long.len() + 5;
    let received = thread::spawn(move || {
        thread::sleep(SHORT);
        let mut buffer = vec![0; 1 << 20];
        let mut received = 0;
        while received < expected {
            match accepted.read(&mut buffer, GENEROUS) {
                Ok(0) | Err(_) => break,
                Ok(read) => received += read,
            }
        }
        received
    });
    assert_eq!(dialled.write_some(b"hello", GENEROUS).unwrap(), 5);
    dialled
        .write_all(&long)
        .expect("a whole write waits for its peer");
    assert_eq!(received.join().unwrap(), expected);
}

/// An accepted stream waits for its whole writes too: a write longer than
/// the connection holds waits until a peer that reads late has taken it
/// all, though the listener does not wait for its connections.
#[test]
fn an_accepted_stream_waits_for_whole_writes() {
    let (mut dialled, mut accepted) = pair();
    let long = vec![b'z'; 32 << 20];
    let expected = long.len();
    let received = thread::spawn(move || {
        thread::sleep(SHORT);
        let mut buffer = vec![0; 1 << 20];
        let mut received = 0;
        while received < expected {
            match dialled.read(&mut buffer, GENEROUS) {
                Ok(0) | Err(_) => break,
                Ok(read) => received += read,
            }
        }
        received
    });
    accepted
        .write_all(&long)
        .expect("a whole write waits for its peer");
    assert_eq!(received.join().unwrap(), expected);
}

/// What `stream` takes in a second from a peer that reads nothing,
/// offered 16 KiB at a time.
fn taken_unread(stream: &mut LinkStream) -> usize {
    let chunk = vec![b'x'; 16_384];
    let mut taken = 0;
    let until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < until {
        let took = stream
            .write_some(&chunk, Duration::from_millis(1))
            .expect("the stream takes bytes or none");
        if took == 0 {
            thread::sleep(Duration::from_millis(10));
        }
        taken += took;
    }
    taken
}

/// A dialled stream and its peer as a plain socket, whose unread bytes
/// can be counted.
fn pair_with_a_plain_peer() -> (LinkStream, socket2::Socket) {
    use socket2::{Domain, Socket, Type};
    let listener = Socket::new(Domain::IPV4, Type::STREAM, None).expect("a socket");
    listener.bind(&loopback().into()).expect("loopback binds");
    listener.listen(1).expect("it listens");
    let address = listener
        .local_addr()
        .expect("a bound socket has an address")
        .as_socket()
        .expect("an internet address");
    let dialled = link_socket::dial(address, GENEROUS).expect("the dial connects");
    let (peer, _) = listener.accept().expect("the connection is accepted");
    (dialled, peer)
}

/// How many bytes have arrived at `peer` that it has not read (`FIONREAD`).
#[cfg(unix)]
fn unread(peer: &socket2::Socket) -> usize {
    use std::os::fd::AsRawFd;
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
/// On Unix what the peer has received is counted and taken off, since the
/// limit governs only the stream's own side: macOS grows a receive buffer
/// as bytes arrive, whether its program reads or not, by sixteen segments
/// (256 KiB on loopback) at a time even past a size `SO_RCVBUF` set
/// (`tcp_sbrcv_grow_rwin`). A stream took 1.1 MB there, and 336 KiB with
/// its peer's `SO_RCVBUF` at 16 KiB (#1091). What is left, unsent or in
/// flight, is at most the 16 KiB limit and one 16 KiB write; an unlimited
/// stream fills its own send buffer, 128 KiB at least on macOS and megabytes
/// on Linux. Windows has no such limit (#548): its short writes alone keep
/// what it takes short, so there it is the whole that is bounded.
#[test]
fn a_stream_with_a_limit_on_unsent_bytes_takes_little_more_than_its_peer_reads() {
    let (mut limited, peer) = pair_with_a_plain_peer();
    limited
        .limit_unsent(16_384)
        .expect("the system limits unsent bytes");
    let taken = taken_unread(&mut limited);
    assert!(taken > 0);
    #[cfg(unix)]
    {
        let received = unread(&peer);
        let unsent = taken - received;
        assert!(
            unsent < 64 << 10,
            "took {taken} bytes, of which the peer received {received}"
        );
    }
    #[cfg(windows)]
    {
        drop(peer);
        assert!(taken < 1 << 20, "took {taken} bytes");
    }
}

/// A stream dropped while bytes it never read wait for it still delivers
/// what it sent, then ends the stream: its last words, such as a link's
/// Close, are never lost to a reset. Windows resets a connection closed
/// with unread bytes, and its peer then loses what it had not read (#549).
#[test]
fn a_stream_dropped_with_unread_bytes_still_delivers_what_it_sent() {
    let (mut closing, mut peer) = pair();
    peer.write_all(b"never read").expect("the peer sends");
    std::thread::sleep(Duration::from_millis(100));
    closing.write_all(b"goodbye").expect("the last words go");
    drop(closing);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(read_exactly(&mut peer, 7), b"goodbye");
    let mut rest = [0; 16];
    assert_eq!(peer.read(&mut rest, GENEROUS).expect("an orderly end"), 0);
}

/// A peer that is still sending when the stream drops still gets the
/// stream's last words: the stream waits a moment for the peer to end too,
/// so nothing it sends meanwhile resets the connection (#549).
#[test]
fn a_stream_dropped_while_its_peer_sends_still_delivers_what_it_sent() {
    let (mut closing, mut peer) = pair();
    closing.write_all(b"goodbye").expect("the last words go");
    // The peer talks until a little after the drop, however slowly a loaded
    // machine runs the test, and then stops well inside the stream's
    // linger: a peer that outtalks the linger is reset, as it would be in
    // use.
    let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let told = std::sync::Arc::clone(&dropped);
    let sender = std::thread::spawn(move || {
        let mut seen: Option<Instant> = None;
        while seen.is_none_or(|seen| seen.elapsed() < Duration::from_millis(30)) {
            if peer.write_all(b"still talking").is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
            if seen.is_none() && told.load(std::sync::atomic::Ordering::SeqCst) {
                seen = Some(Instant::now());
            }
        }
        let words = read_exactly(&mut peer, 7);
        drop(peer);
        words
    });
    std::thread::sleep(Duration::from_millis(20));
    // Told first, as the drop waits out the linger before it returns.
    dropped.store(true, std::sync::atomic::Ordering::SeqCst);
    drop(closing);
    assert_eq!(sender.join().unwrap(), b"goodbye");
}

/// A stream that never wrote has nothing to deliver, and closes at once
/// however its peer behaves: a relay turning a connection away waits for
/// nothing (SEC-05).
#[test]
fn a_stream_that_never_wrote_closes_at_once() {
    let (closing, _peer) = pair();
    let started = std::time::Instant::now();
    drop(closing);
    assert!(
        started.elapsed() < Duration::from_millis(50),
        "{:?}",
        started.elapsed()
    );
}

/// Writes that give up at their deadline lose and repeat nothing: every
/// byte a write said it took arrives once, in order, and no byte it said it
/// did not take arrives at all. Windows leaves a blocking socket whose send
/// timed out in no known state (#548).
///
/// The reader makes writes give up by reading nothing, sixteen times over,
/// until the writer says one has. It paces itself by that word alone and
/// never sleeps: 2,048 sleeps of 200 microseconds took a second, or half a
/// minute whenever Windows gave each of them a whole 15.6 ms timer tick.
#[test]
fn writes_that_give_up_lose_and_repeat_nothing() {
    const PAUSES: usize = 16;
    let (mut writer, mut reader) = pair();
    writer.limit_unsent(16_384).expect("limited");
    let pattern: Vec<u8> = (0..8u32 << 20).map(|at| (at % 251) as u8).collect();
    let length = pattern.len();
    let (gave_up, given_up) = mpsc::channel();
    let received = thread::spawn(move || {
        let mut received = Vec::with_capacity(length);
        let mut buffer = vec![0; 4096];
        let mut pause_at = 0;
        loop {
            if received.len() >= pause_at {
                // Give-ups from before this pause do not end it. Nor is it
                // endless: the writer's word ends when the writer is done.
                while given_up.try_recv().is_ok() {}
                let _ = given_up.recv();
                pause_at += length / PAUSES;
            }
            match reader.read(&mut buffer, GENEROUS).expect("bytes arrive") {
                0 => return received,
                read => received.extend_from_slice(&buffer[..read]),
            }
        }
    });
    let mut taken = 0;
    let mut given_up = 0;
    while taken < length {
        let took = writer
            .write_some(&pattern[taken..], Duration::from_millis(1))
            .expect("a write takes bytes or none");
        if took == 0 {
            given_up += 1;
            let _ = gave_up.send(());
        }
        taken += took;
    }
    drop(gave_up);
    drop(writer);
    let received = received.join().unwrap();
    assert!(given_up > 0, "no write gave up");
    assert_eq!(received.len(), taken, "bytes repeated or lost");
    assert!(received == pattern[..taken], "bytes out of order");
}

/// One write to a limited stream takes no more than the limit, however
/// much it is given: Windows otherwise takes a whole write at once while
/// its buffer has any room (#548).
#[test]
fn one_write_to_a_limited_stream_takes_no_more_than_the_limit() {
    let (mut limited, _peer) = pair();
    limited.limit_unsent(16_384).expect("limited");
    let took = limited
        .write_some(&vec![b'x'; 4 << 20], Duration::from_millis(50))
        .expect("an idle stream takes bytes");
    assert!(took > 0 && took <= 16_384, "took {took} bytes");
}

/// Fills `stream`, whose peer reads nothing, until it takes nothing for a
/// second, then waits to send or read, which must expire as [`expires`]
/// says. Windows may find room again after such a second, as it tunes its
/// send backlog and the peer's window, and then the wait rightly says the
/// stream can send: so it is filled again, five times at most, until a
/// wait expires.
fn full_then_expires(stream: &mut LinkStream) {
    for _ in 0..5 {
        while taken_unread(stream) > 0 {}
        let started = Instant::now();
        match stream.wait_to_send_or_read(SHORT) {
            Ok(readable) => assert!(!readable, "nothing was sent to it"),
            Err(error) => {
                let waited = started.elapsed();
                assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error}");
                assert!(waited >= SHORT, "gave up after only {waited:?}");
                return;
            }
        }
    }
    panic!("the stream found room again after each of five fills");
}

/// Waiting to send or read wakes when bytes arrive, saying the stream is
/// readable, and when there is room to send, saying it is not; with
/// neither, it gives up at its deadline.
#[test]
fn a_stream_waits_until_it_can_send_or_read() {
    let (mut dialled, mut accepted) = pair();
    dialled.limit_unsent(16_384).expect("limited");
    let readable = dialled
        .wait_to_send_or_read(SHORT)
        .expect("an idle stream can send");
    assert!(!readable);
    full_then_expires(&mut dialled);
    accepted.write_all(b"hello").expect("the peer sends");
    let readable = dialled
        .wait_to_send_or_read(GENEROUS)
        .expect("bytes arrived");
    assert!(readable);
    let mut drained = vec![0; 1 << 20];
    let mut emptied = 0;
    while emptied < 4 << 20 {
        match accepted.read(&mut drained, Duration::from_millis(50)) {
            Ok(read) => emptied += read,
            Err(_) => break,
        }
    }
    assert_eq!(read_exactly(&mut dialled, 5), b"hello");
    let readable = dialled
        .wait_to_send_or_read(GENEROUS)
        .expect("room to send again");
    assert!(!readable);
}

/// #718: a reader looping short reads at bytes that trickle in gets bytes
/// or an expired wait each time, never another error, and every byte once
/// and in order.
#[test]
fn short_reads_of_trickling_bytes_expire_or_give_bytes_and_lose_nothing() {
    let (mut writer, mut reader) = pair();
    let pattern: Vec<u8> = (0..4096u32).map(|at| (at % 251) as u8).collect();
    let trickled = pattern.clone();
    let writing = thread::spawn(move || {
        for byte in trickled.chunks(1) {
            writer.write_all(byte).expect("a byte is written");
            thread::yield_now();
        }
        writer
    });
    let mut received = Vec::with_capacity(pattern.len());
    let mut buffer = [0; 64];
    let deadline = Instant::now() + Duration::from_secs(300);
    while received.len() < pattern.len() {
        assert!(Instant::now() < deadline, "{} bytes", received.len());
        match reader.read(&mut buffer, Duration::from_millis(1)) {
            Ok(0) => panic!("the stream ended after {} bytes", received.len()),
            Ok(read) => received.extend_from_slice(&buffer[..read]),
            Err(error) => assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error}"),
        }
    }
    drop(writing.join().unwrap());
    assert!(received == pattern, "bytes out of order");
}

/// A relay listens on several addresses at once (an IPv4 and an IPv6
/// loopback, say): a connection to any of its listeners is accepted, from
/// the listener it was made to, and with none made the wait expires.
#[test]
fn a_connection_to_any_of_several_listeners_is_accepted() {
    let (first, first_address) = listener();
    let (second, second_address) = listener();
    let listeners = [first, second];
    expires(|| LinkListener::accept_any(&listeners, SHORT));
    for (address, said) in [(second_address, b"second"), (first_address, b"first!")] {
        let mut dialled = link_socket::dial(address, GENEROUS).expect("the dial connects");
        dialled.write_all(said).expect("the dialler sends");
        let mut accepted =
            LinkListener::accept_any(&listeners, GENEROUS).expect("the connection is accepted");
        assert_eq!(read_exactly(&mut accepted, said.len()), said);
    }
}
