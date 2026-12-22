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
    time::Duration,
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
    // Nothing to read: the wait ends at its deadline. That it lasts the
    // whole deadline is the waiting seam's to show (`seam_waiting.rs`).
    let error = connection::wait(&stream, Interest::Read, Duration::ZERO).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::TimedOut);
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
    let bound = bound_without_listening(&path);
    let refused = connection::connect(&path, Duration::from_millis(100)).unwrap_err();
    assert!(connection::nobody_listening(&refused));
    drop(bound);
    let timed_out = std::io::Error::from(ErrorKind::TimedOut);
    assert!(!connection::nobody_listening(&timed_out));
    let denied = std::io::Error::from_raw_os_error(libc::EACCES);
    assert!(!connection::nobody_listening(&denied));
}

/// A socket bound at `path` that never listens, so every connection to it is
/// refused. A listener dropped after binding would not do: on macOS a socket
/// is not created close-on-exec, so a child that another test of this binary
/// starts at that moment keeps the listener open and the connection succeeds.
fn bound_without_listening(path: &std::path::Path) -> std::os::fd::OwnedFd {
    use std::os::{fd::FromRawFd, unix::ffi::OsStrExt};
    // SAFETY: socket(2) takes no pointers; a negative result is checked below.
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
    assert!(fd >= 0, "socket: {}", std::io::Error::last_os_error());
    // SAFETY: `fd` is a new descriptor that nothing else owns.
    let socket = unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) };
    // SAFETY: `sockaddr_un` is plain data for which all zeroes is valid.
    let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let bytes = path.as_os_str().as_bytes();
    assert!(bytes.len() < address.sun_path.len(), "socket path too long");
    for (slot, byte) in address.sun_path.iter_mut().zip(bytes) {
        *slot = *byte as libc::c_char;
    }
    let length = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
    // SAFETY: `address` is a valid `sockaddr_un` of `length` bytes.
    let bound = unsafe {
        libc::bind(
            fd,
            std::ptr::addr_of!(address).cast::<libc::sockaddr>(),
            length,
        )
    };
    assert_eq!(bound, 0, "bind: {}", std::io::Error::last_os_error());
    socket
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
