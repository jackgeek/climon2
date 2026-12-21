//! The `connection` seam on Unix: connecting to a session socket, waiting
//! for it, and sends that never raise `SIGPIPE`.
#![cfg(unix)]

use climon2_platform::{
    connection::{self, Interest},
    runtime::SocketStream,
};
use std::{
    io::{ErrorKind, Write},
    os::unix::{
        net::{UnixListener, UnixStream},
        process::ExitStatusExt,
    },
    process::Command,
    time::{Duration, Instant},
};

/// Set in a child of this test binary that sends with `SIGPIPE`'s default
/// action restored.
const CHILD: &str = "CLIMON2_CONNECTION_TEST_CHILD";

/// #19: probes reach a daemon socket and wait for readiness only until their deadline.
#[test]
fn issue19_socket_connection_waits_for_real_readiness_until_the_deadline() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("daemon.sock");
    assert!(connection::connect(&path, Duration::from_millis(100)).is_err());
    let listener = UnixListener::bind(&path).unwrap();
    let stream = connection::connect(&path, Duration::from_secs(1)).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    connection::wait(&stream, Interest::Write, Duration::from_secs(1)).unwrap();
    let started = Instant::now();
    let error = connection::wait(&stream, Interest::Read, Duration::from_millis(50)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert!(started.elapsed() >= Duration::from_millis(50));
    peer.write_all(b"x").unwrap();
    connection::wait(&stream, Interest::Read, Duration::from_secs(1)).unwrap();
}

/// #311: a missing or refusing socket says nobody listens; nothing else does.
#[test]
fn issue311_only_a_missing_or_refusing_socket_says_nobody_listens() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("daemon.sock");
    let missing = connection::connect(&path, Duration::from_millis(100)).unwrap_err();
    assert!(connection::nobody_listening(&missing));
    drop(UnixListener::bind(&path).unwrap());
    let refused = connection::connect(&path, Duration::from_millis(100)).unwrap_err();
    assert!(connection::nobody_listening(&refused));
    let timed_out = std::io::Error::from(ErrorKind::TimedOut);
    assert!(!connection::nobody_listening(&timed_out));
    let denied = std::io::Error::from_raw_os_error(libc::EACCES);
    assert!(!connection::nobody_listening(&denied));
}

/// #312: a send to a closed peer fails with `EPIPE` and raises no `SIGPIPE`.
/// Rust test binaries ignore `SIGPIPE`, so a child of this binary restores
/// its default action, which would end the child, and sends there.
#[test]
fn issue312_a_send_to_a_closed_peer_fails_and_raises_no_sigpipe() {
    const TEST: &str = "issue312_a_send_to_a_closed_peer_fails_and_raises_no_sigpipe";
    if std::env::var_os(CHILD).is_some() {
        // SAFETY: setting a signal's action to its default touches no memory.
        unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
        let (ours, peer) = UnixStream::pair().unwrap();
        let ours = SocketStream::from(ours);
        connection::quiet(&ours).unwrap();
        assert_eq!(connection::send(&ours, b"ab").unwrap(), 2);
        drop(peer);
        let error = connection::send(&ours, b"c").unwrap_err();
        assert_eq!(error.kind(), ErrorKind::BrokenPipe);
        return;
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", TEST, "--test-threads", "1"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert_eq!(output.status.signal(), None, "the child died of a signal");
    assert!(output.status.success(), "{output:?}");
}
