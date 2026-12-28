//! The peer seam's contract on every platform (#1645; ADR 0003): a
//! connection this user makes to a socket this user bound is authenticated,
//! from either end. What each platform refuses is its own: Linux and macOS
//! refuse any other user per connection, tested beside that code in
//! `src/peer.unix.rs`; Windows refuses nobody per connection and relies on
//! the private runtime directory, which `private_windows.rs` and
//! `cross_account_windows.rs` test.
use climon2_platform::{
    connection, peer,
    runtime::{self, RuntimeDirectory},
};
use std::{
    fs,
    io::{Read, Write},
    time::Duration,
};

/// Longer than any connection to a bound socket takes: it only ends a hung
/// test.
const GIVE_UP: Duration = Duration::from_secs(300);

/// Runs `body` with the path of a session socket in a runtime directory of
/// its own, which the platform keeps short enough to bind.
fn with_socket_path(body: impl FnOnce(&std::path::Path)) {
    let parent = tempfile::tempdir().unwrap();
    let home = runtime::canonical_home(&parent.path().join("home")).unwrap();
    let directory = RuntimeDirectory::prepare(&home).unwrap();
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    body(&directory.socket_path(&id).unwrap());
    fs::remove_dir_all(directory.path()).unwrap();
}

#[test]
fn accept_returns_this_users_connection_authenticated() {
    with_socket_path(|path| {
        let listener = runtime::bind(path).unwrap();
        let mut client = connection::connect(path, GIVE_UP).unwrap();

        let mut accepted = peer::accept(&listener).unwrap();

        // It is the connection the client made: bytes cross it both ways.
        client.write_all(b"to the daemon").unwrap();
        let mut received = [0; 13];
        accepted.read_exact(&mut received).unwrap();
        assert_eq!(&received, b"to the daemon");
        accepted.write_all(b"to the client").unwrap();
        client.read_exact(&mut received).unwrap();
        assert_eq!(&received, b"to the client");
    });
}

#[test]
fn this_users_connection_is_authenticated_from_either_end() {
    with_socket_path(|path| {
        let listener = runtime::bind(path).unwrap();
        let client = connection::connect(path, GIVE_UP).unwrap();
        let accepted = peer::accept(&listener).unwrap();

        peer::authenticate(&accepted).unwrap();
        peer::authenticate(&client).unwrap();
    });
}
