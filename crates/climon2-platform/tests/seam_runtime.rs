//! The runtime seam's contract on every platform (#1625; ADR 0003): the
//! one folder limit `climon2-core` holds fits the system's real socket path
//! limit wherever climon2 runs, and its sockets behave as std's
//! `UnixStream` and `UnixListener` do.

#[path = "../../climon2-test-term/src/give_up.rs"]
mod give_up;

use climon2_core::{
    config::RuntimeSettings,
    layout::{RUNTIME_DIRECTORY_MAX, RuntimeLayout},
};
use climon2_platform::runtime::{self, RuntimeDirectory, SocketListener, SocketStream};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    net::Shutdown,
    path::Path,
};

/// A chosen folder of the longest length the config rule accepts holds a
/// session's socket, which binds. The folder sits in the root climon2's
/// own runtime directories use, which the platform keeps short.
#[test]
fn a_chosen_folder_of_61_bytes_holds_a_session_socket_that_binds() {
    let parent = tempfile::tempdir().unwrap();
    let home = runtime::canonical_home(&parent.path().join("home")).unwrap();
    let own = RuntimeDirectory::prepare(&home).unwrap();
    let root = own.path().parent().unwrap();
    let name = format!("c2-{}-", std::process::id());
    let length = root.as_os_str().as_encoded_bytes().len() + 1 + name.len();
    let folder = root.join(format!(
        "{name}{}",
        "d".repeat(RUNTIME_DIRECTORY_MAX - length)
    ));
    assert_eq!(folder.as_os_str().as_encoded_bytes().len(), 61);

    let settings = RuntimeSettings {
        directory: Some(RuntimeLayout::chosen(&folder).unwrap()),
    };
    let directory = RuntimeDirectory::configured(&home, &settings).unwrap();
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    let socket = directory.socket_path(&id).unwrap();
    let listener = runtime::bind(&socket).unwrap();

    assert!(socket.exists());
    drop(listener);
    fs::remove_dir_all(&folder).unwrap();
    fs::remove_dir_all(own.path()).unwrap();
}

/// A folder of the test's own, short enough for a socket's path.
fn folder() -> tempfile::TempDir {
    tempfile::tempdir_in(runtime::temp_root()).unwrap()
}

/// A socket bound in `folder`, a stream connected to it, and the stream
/// the listener accepted.
fn connected(folder: &Path) -> (SocketListener, SocketStream, SocketStream) {
    let path = folder.join("s");
    let listener = runtime::bind(&path).unwrap();
    let client = SocketStream::connect(&path).unwrap();
    let (server, _) = listener.accept().unwrap();
    (listener, client, server)
}

/// Bytes cross a connection both ways, written and read through the stream
/// itself or a shared reference to it.
#[test]
fn a_connected_stream_carries_bytes_both_ways() {
    let folder = folder();
    let (_listener, mut client, server) = connected(folder.path());
    let mut received = [0; 4];

    client.write_all(b"ping").unwrap();
    client.flush().unwrap();
    (&server).read_exact(&mut received).unwrap();
    assert_eq!(&received, b"ping");

    (&server).write_all(b"pong").unwrap();
    (&server).flush().unwrap();
    client.read_exact(&mut received).unwrap();
    assert_eq!(&received, b"pong");
}

/// `incoming` gives the connections `accept` would.
#[test]
fn incoming_gives_the_next_connection() {
    let folder = folder();
    let path = folder.path().join("s");
    let listener = runtime::bind(&path).unwrap();
    let mut client = SocketStream::connect(&path).unwrap();
    let mut server = listener.incoming().next().unwrap().unwrap();

    server.write_all(b"x").unwrap();
    let mut received = [0];
    client.read_exact(&mut received).unwrap();
    assert_eq!(&received, b"x");
}

/// A stream shut for writing writes no more, and its peer reads the end.
#[test]
fn a_stream_shut_for_writing_writes_no_more() {
    let folder = folder();
    let (_listener, client, mut server) = connected(folder.path());

    client.shutdown(Shutdown::Write).unwrap();

    assert!((&client).write(b"x").is_err());
    assert_eq!(server.read(&mut [0]).unwrap(), 0);
}

/// #2224: a stream closed once it may be loses nothing it wrote, though it
/// never read what its peer sent before that, and its peer writes again
/// after it and before reading.
#[test]
fn a_stream_closed_once_it_may_be_loses_nothing_it_wrote() {
    let folder = folder();
    let (_listener, mut client, mut server) = connected(folder.path());
    server.set_nonblocking(true).unwrap();
    server.write_all(&[7; 100]).unwrap();
    client.write_all(b"unread").unwrap();

    let waiting = (!server.may_close()).then_some(server);
    // Refused where the stream is closed by now.
    let _ = client.write(b"late");

    let mut received = [0; 100];
    client.read_exact(&mut received).unwrap();
    assert_eq!(received, [7; 100]);
    drop(client);
    if let Some(mut server) = waiting {
        give_up::wait_for("the peer's end", || server.may_close().then_some(()));
    }
}

/// Nonblocking, a read with nothing to read and an accept with nothing to
/// accept fail with `WouldBlock` instead of waiting.
#[test]
fn nonblocking_reads_and_accepts_fail_instead_of_waiting() {
    let folder = folder();
    let (listener, client, _server) = connected(folder.path());

    client.set_nonblocking(true).unwrap();
    listener.set_nonblocking(true).unwrap();

    let read = (&client).read(&mut [0]).unwrap_err();
    assert_eq!(read.kind(), ErrorKind::WouldBlock);
    let accepted = listener.accept().unwrap_err();
    assert_eq!(accepted.kind(), ErrorKind::WouldBlock);
}

/// A missing path or a socket may be removed as a stale socket; a file may
/// not.
#[test]
fn only_a_socket_or_nothing_may_be_removed_as_a_stale_socket() {
    let folder = folder();
    let socket = folder.path().join("s");
    drop(runtime::bind(&socket).unwrap());
    let file = folder.path().join("file");
    fs::write(&file, "kept").unwrap();

    runtime::validate_stale_socket(&socket).unwrap();
    runtime::validate_stale_socket(&folder.path().join("missing")).unwrap();
    let error = runtime::validate_stale_socket(&file).unwrap_err();
    assert_eq!(error.to_string(), "stale socket path is not a socket");
}
