//! The waiting seam's contract (#310, #316), the same on every platform:
//! one wait over a set of slots reports which are ready and never an idle
//! one, and with nothing ready it ends once its timeout has passed.

use climon2_platform::{
    runtime::{self, SocketListener, SocketStream},
    waiting::{self, Interest, Watch},
};
use std::{
    io::Write,
    net::{TcpListener, TcpStream},
    path::Path,
    time::Duration,
};

/// A wait that ends only because something is ready: no test waits it out.
const READY: Duration = Duration::from_secs(300);

/// A socket bound at `path`, a stream connected to it, and the stream
/// accepted at the other end.
fn connected(path: &Path) -> (SocketListener, SocketStream, SocketStream) {
    let listener = runtime::bind(path).unwrap();
    let client = SocketStream::connect(path).unwrap();
    let (peer, _) = listener.accept().unwrap();
    (listener, client, peer)
}

fn folder() -> tempfile::TempDir {
    tempfile::tempdir_in(runtime::temp_root()).unwrap()
}

/// One wait covers a set of handles: it reports which are ready, never an
/// idle slot, and with nothing ready it returns once its timeout passes.
#[test]
fn issue310_one_wait_reports_each_ready_handle_until_the_timeout() {
    let folder = folder();
    let (_quiet_listener, quiet, mut quiet_peer) = connected(&folder.path().join("q.sock"));
    let (_loud_listener, loud, mut loud_peer) = connected(&folder.path().join("l.sock"));
    let mut watches = [Watch::new(&quiet, Interest::Read), Watch::idle()];
    let count = waiting::wait(&mut watches, Duration::ZERO).unwrap();
    assert_eq!(count, 0);
    assert!(!watches[0].ready() && !watches[1].ready());

    loud_peer.write_all(b"x").unwrap();
    let mut watches = [
        Watch::new(&quiet, Interest::Read),
        Watch::idle(),
        Watch::new(&loud, Interest::Read),
        Watch::new(&quiet, Interest::Write),
    ];
    // A wait that ran to its timeout would report none ready.
    let count = waiting::wait(&mut watches, READY).unwrap();
    assert_eq!(count, 2);
    let ready: Vec<_> = watches.iter().map(Watch::ready).collect();
    assert_eq!(ready, [false, false, true, true]);
    assert!(watches[2].readable());
    assert!(!watches[3].readable());

    quiet_peer.write_all(b"y").unwrap();
    let mut watches = [Watch::new(&quiet, Interest::ReadWrite)];
    // No deadline to keep: the wait ends only when something is ready.
    waiting::wait(&mut watches, Duration::MAX).unwrap();
    assert!(watches[0].readable());
}

/// A listener is ready to read once a client waits to be accepted, and stays
/// ready until it is (#1461).
#[test]
fn a_listener_is_ready_while_a_client_waits_to_be_accepted() {
    let folder = folder();
    let path = folder.path().join("s.sock");
    let listener = runtime::bind(&path).unwrap();
    let ready = |timeout| {
        let mut watches = [Watch::new(&listener, Interest::Read)];
        waiting::wait(&mut watches, timeout).unwrap();
        watches[0].readable()
    };
    assert!(!ready(Duration::ZERO));
    let _client = SocketStream::connect(&path).unwrap();
    assert!(ready(READY));
    assert!(ready(READY), "still waiting to be accepted");
    let _accepted = listener.accept().unwrap();
    assert!(!ready(Duration::ZERO));
}

/// A peer that hangs up makes the handle ready without data to read.
#[test]
fn issue310_a_hung_up_peer_is_ready() {
    let folder = folder();
    let (_listener, stream, peer) = connected(&folder.path().join("h.sock"));
    drop(peer);
    let mut watches = [Watch::new(&stream, Interest::Read)];
    assert_eq!(waiting::wait(&mut watches, READY).unwrap(), 1);
    assert!(watches[0].ready());
}

/// Idle slots are never waited on, so a set of them is never ready.
#[test]
fn issue310_idle_slots_wait_out_the_timeout() {
    let mut watches = [Watch::idle(), Watch::idle()];
    assert_eq!(waiting::wait(&mut watches, Duration::ZERO).unwrap(), 0);
    assert!(!watches[0].ready() && !watches[1].ready());
    assert!(!watches[1].readable());
}

/// A TCP listener is ready once a connection waits on it, and a TCP stream
/// once its peer has sent bytes (#1325).
#[test]
fn a_tcp_listener_and_a_tcp_stream_are_watched() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut idle = [Watch::new(&listener, Interest::Read)];
    assert_eq!(waiting::wait(&mut idle, Duration::ZERO).unwrap(), 0);
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let mut waiting_one = [Watch::new(&listener, Interest::Read)];
    waiting::wait(&mut waiting_one, READY).unwrap();
    assert!(waiting_one[0].readable());

    let (accepted, _) = listener.accept().unwrap();
    let mut quiet = [Watch::new(&accepted, Interest::Read)];
    assert_eq!(waiting::wait(&mut quiet, Duration::ZERO).unwrap(), 0);
    client.write_all(b"x").unwrap();
    let mut sent = [Watch::new(&accepted, Interest::Read)];
    waiting::wait(&mut sent, READY).unwrap();
    assert!(sent[0].readable());
}
