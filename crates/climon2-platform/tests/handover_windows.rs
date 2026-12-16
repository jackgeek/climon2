//! The hand-over seam on Windows (#551; ADR 0013, decision 5): a relay
//! restarting for an upgrade starts the new relay through a handle list that
//! names only its listener, its home's lock and the console's standard
//! handles, closes its copies and waits for it. The new relay takes both:
//! the port never closed, the home stayed locked, and the old relay ends
//! with the new one's status, all 32 bits of it. A value that names anything
//! else is refused and leaves what it named alone.
//!
//! Each test plays both relays as copies of this test binary, told their
//! part by [`PART`].
#![cfg(windows)]

use climon2_platform::{
    handover::{Handover, VARIABLE},
    home_lock::{self, Held, Taken},
    link_socket::{self, LinkListener},
};
use std::{
    env, fs, io,
    net::TcpStream,
    os::windows::io::AsRawHandle,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// Set in a copy of this binary: `old` or `new`.
const PART: &str = "CLIMON2_TEST_HANDOVER_PART";
/// The folder a test's relays share.
const FOLDER: &str = "CLIMON2_TEST_HANDOVER_FOLDER";
const WAIT: Duration = Duration::from_secs(300);
/// What the new relay ends with: a full-width status.
const STATUS: u32 = 0xC000_013A;

fn held(path: &Path) -> Held {
    match home_lock::take(path).unwrap() {
        Taken::Held(held) => held,
        Taken::Busy(note) => panic!("the lock is busy: {note:?}"),
    }
}

fn busy(path: &Path) -> bool {
    matches!(home_lock::take(path).unwrap(), Taken::Busy(_))
}

/// This binary running only the test `name`, as `part`, in `folder`.
fn copy(name: &str, part: &str, folder: &Path) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env(PART, part)
        .env(FOLDER, folder);
    command
}

/// The lock file in `folder`'s private `links`.
fn lock_path(folder: &Path) -> PathBuf {
    folder.join("links").join("relay.lock")
}

/// The old relay: listens on two loopback addresses, takes the lock,
/// writes the addresses, and hands all three to the new relay, a copy of
/// this binary. Returns only if the hand-over failed.
fn old(name: &str, folder: &Path) {
    climon2_platform::private::private_directory(&folder.join("links")).unwrap();
    let lock = held(&lock_path(folder));
    let listeners: Vec<_> = (0..2)
        .map(|_| link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap())
        .collect();
    fs::write(folder.join("address"), addresses(&listeners)).unwrap();
    let error = Handover::new(listeners, lock).replace(copy(name, "new", folder));
    panic!("the hand-over failed: {error}");
}

/// Each of `listeners`' addresses, a line each.
fn addresses(listeners: &[LinkListener]) -> String {
    listeners
        .iter()
        .map(|listener| format!("{}\n", listener.local_address().unwrap()))
        .collect()
}

/// The new relay: takes the hand-over, finds the home locked and the port
/// listening, says so, and ends with [`STATUS`].
fn new(folder: &Path) -> ! {
    let value = env::var_os(VARIABLE).expect("the hand-over is named");
    let handover = Handover::take(&value, &lock_path(folder)).unwrap();
    let (listeners, _lock) = handover.into_parts();
    assert_eq!(
        fs::read_to_string(folder.join("address")).unwrap(),
        addresses(&listeners)
    );
    assert!(busy(&lock_path(folder)), "the home is locked");
    for listener in &listeners {
        let _dial = TcpStream::connect(listener.local_address().unwrap()).unwrap();
        listener.accept(WAIT).unwrap();
    }
    fs::write(folder.join("taken"), "taken").unwrap();
    std::process::exit(STATUS as i32)
}

/// REV-08-W (#551): the relay the old one starts takes its listener and its
/// lock, accepts a dial on the port the old one bound, and ends with a
/// full-width status the old one passes through. Once both have ended the
/// home is free again.
#[test]
fn the_new_relay_takes_the_listener_and_the_lock_and_its_status_passes_through() {
    let name = "the_new_relay_takes_the_listener_and_the_lock_and_its_status_passes_through";
    if let (Ok(part), Some(folder)) = (env::var(PART), env::var_os(FOLDER)) {
        let folder = PathBuf::from(folder);
        return match part.as_str() {
            "old" => old(name, &folder),
            _ => new(&folder),
        };
    }
    let folder = tempfile::tempdir().unwrap();
    let status = copy(name, "old", folder.path()).status().unwrap();
    assert_eq!(status.code().map(|code| code as u32), Some(STATUS));
    assert_eq!(
        fs::read_to_string(folder.path().join("taken")).unwrap(),
        "taken"
    );
    assert!(!busy(&lock_path(folder.path())), "the home is free");
}

/// What taking a hand-over named `value` with the lock at `lock` says.
fn refused(value: &str, lock: &Path) -> io::Error {
    Handover::take(value.as_ref(), lock).unwrap_err()
}

#[test]
fn a_value_that_names_no_two_handles_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let lock = folder.path().join("relay.lock");
    for value in ["", "4", "0,8", "a,b"] {
        let error = refused(value, &lock);
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{value:?}");
    }
}

/// A value that names a file in the listener's place, or a listener in the
/// lock's, is refused, and so is one that names a handle twice, before
/// either place is checked; each handle stays open.
#[test]
fn a_value_that_names_something_else_is_refused_and_leaves_it_open() {
    use std::os::windows::io::AsRawSocket;
    let folder = tempfile::tempdir().unwrap();
    climon2_platform::private::private_directory(&folder.path().join("links")).unwrap();
    let lock = lock_path(folder.path());
    let _held = held(&lock);
    let file = fs::File::open(env::current_exe().unwrap()).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let other = fs::File::open(env::current_exe().unwrap()).unwrap();
    let (file_handle, other_handle, socket) = (
        file.as_raw_handle() as usize,
        other.as_raw_handle() as usize,
        listener.as_raw_socket() as usize,
    );

    let error = refused(&format!("{file_handle},{other_handle}"), &lock);
    assert!(
        error.to_string().contains("not a listening TCP socket"),
        "{error}"
    );
    let error = refused(&format!("{socket},{file_handle}"), &lock);
    assert!(
        error.to_string().contains("does not hold the lock"),
        "{error}"
    );
    let error = refused(&format!("{socket},{socket},{file_handle}"), &lock);
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
    assert!(
        error
            .to_string()
            .contains("does not name a listener and a lock"),
        "{error}"
    );

    // All stay open: the files can be read and the listener takes a dial.
    assert!(file.metadata().is_ok());
    assert!(other.metadata().is_ok());
    let address = listener.local_addr().unwrap();
    let _dial = TcpStream::connect(address).unwrap();
    listener.accept().unwrap();
}
