//! The hand-over seam's contract suite (#509, #551), the same on every
//! platform: a new relay finds the hand-over by [`VARIABLE`], the last one
//! set winning; a hand-over passed is taken back as the same listeners, in
//! order, and the lock, held; a value that names no listener and lock is
//! refused as invalid input; and a restart whose program cannot be started
//! returns why. The ways each platform names and passes what it hands over
//! are in `handover_unix.rs` and `handover_windows.rs`.

use climon2_platform::{
    handover::{self, Handover, VARIABLE},
    home_lock::{self, Held, Taken},
    link_socket::{self, LinkListener},
    private,
};
use std::{
    ffi::OsString,
    io,
    net::TcpStream,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// How long an accept of a dial already queued may take: it only ends a
/// hung test.
const WAIT: Duration = Duration::from_secs(300);

fn pair(name: &str, value: &str) -> (OsString, OsString) {
    (OsString::from(name), OsString::from(value))
}

/// A home's lock in `folder`'s private `links`, held.
fn held(folder: &Path) -> (PathBuf, Held) {
    let links = folder.join("links");
    private::private_directory(&links).unwrap();
    let path = links.join("relay.lock");
    match home_lock::take(&path).unwrap() {
        Taken::Held(held) => (path, held),
        Taken::Busy(note) => panic!("the lock is busy: {note:?}"),
    }
}

fn busy(path: &Path) -> bool {
    matches!(home_lock::take(path).unwrap(), Taken::Busy(_))
}

fn listening() -> LinkListener {
    link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap()
}

/// What `command`'s environment names the hand-over as.
fn named(command: &Command) -> OsString {
    let (_, value) = command
        .get_envs()
        .find(|(name, _)| *name == VARIABLE)
        .expect("the hand-over is named");
    value.unwrap().to_owned()
}

/// REV-08 (#509, #551): a relay started by one restarting for an upgrade
/// finds the hand-over in its environment, the last one set winning; any
/// other relay finds none.
#[test]
fn the_hand_over_is_the_last_value_of_its_variable() {
    let environment = [
        pair(VARIABLE, "first"),
        pair("PATH", "bin"),
        pair(VARIABLE, "second"),
    ];
    assert_eq!(
        handover::handed(&environment),
        Some(&OsString::from("second"))
    );
    assert_eq!(handover::handed(&environment[..1]), Some(&environment[0].1));
    assert_eq!(handover::handed(&environment[1..2]), None);
    assert_eq!(handover::handed(&[]), None);
}

/// A hand-over passed is taken back whole, as the next relay takes it: the
/// listeners in order, each accepting a dial made before the hand-over, and
/// the lock, still held until the hand-over taken lets it go.
#[test]
fn a_hand_over_passed_is_taken_back_as_the_same_listeners_and_lock() {
    let folder = tempfile::tempdir().unwrap();
    let (lock_path, lock) = held(folder.path());
    let listeners = vec![listening(), listening()];
    let addresses: Vec<_> = listeners
        .iter()
        .map(|listener| listener.local_address().unwrap())
        .collect();
    let early: Vec<_> = addresses
        .iter()
        .map(|address| TcpStream::connect(address).unwrap())
        .collect();
    let mut command = Command::new("climon2-no-such-program");
    Handover::new(listeners, lock).pass(&mut command).unwrap();

    let (taken, lock) = Handover::take(&named(&command), &lock_path)
        .unwrap()
        .into_parts();
    let taken_addresses: Vec<_> = taken
        .iter()
        .map(|listener| listener.local_address().unwrap())
        .collect();
    assert_eq!(taken_addresses, addresses);
    for listener in &taken {
        listener.accept(WAIT).expect("a queued dial is accepted");
    }
    drop(early);
    assert!(busy(&lock_path), "the home is still locked");
    drop((taken, lock));
    assert!(!busy(&lock_path), "the hand-over taken let the lock go");
}

/// A program whose listeners are plain sockets, as the web monitor's two on
/// loopback are, hands them over the same way: they are taken back in
/// order, each still bound where it was, with an accept that never waits,
/// and the lock is held throughout.
#[test]
fn plain_sockets_are_handed_over_as_listeners_are() {
    let folder = tempfile::tempdir().unwrap();
    let (lock_path, lock) = held(folder.path());
    let sockets: Vec<_> = ["127.0.0.1:0", "127.0.0.1:0"]
        .iter()
        .map(|address| std::net::TcpListener::bind(address).unwrap())
        .collect();
    let addresses: Vec<_> = sockets
        .iter()
        .map(|socket| socket.local_addr().unwrap())
        .collect();
    let mut command = Command::new("climon2-no-such-program");
    Handover::of_sockets(sockets, lock)
        .pass(&mut command)
        .unwrap();

    let taken = Handover::take(&named(&command), &lock_path).unwrap();
    let (sockets, lock) = taken.into_sockets();
    let taken_addresses: Vec<_> = sockets
        .iter()
        .map(|socket| socket.local_addr().unwrap())
        .collect();
    assert_eq!(taken_addresses, addresses);
    for socket in &sockets {
        let nobody = socket.accept().unwrap_err();
        assert_eq!(nobody.kind(), io::ErrorKind::WouldBlock, "it never waits");
    }
    assert!(busy(&lock_path), "the home is still locked");
    drop((sockets, lock));
    assert!(!busy(&lock_path));
}

/// A value that names no listener and lock, on any platform, is refused as
/// invalid input, and the error names the variable.
#[test]
fn a_value_that_names_no_listener_and_lock_is_refused() {
    for value in ["", "3", "x,y"] {
        let error =
            Handover::take(OsString::from(value).as_os_str(), Path::new("relay.lock")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{value:?}");
        assert_eq!(
            error.to_string(),
            format!("{VARIABLE} does not name a listener and a lock: {value:?}")
        );
    }
}

/// A restart into a program that cannot be started returns the reason, and
/// this process goes on running.
#[test]
fn a_restart_into_no_program_returns_why() {
    let folder = tempfile::tempdir().unwrap();
    let (_lock_path, lock) = held(folder.path());
    let missing = folder.path().join("no-such-program");
    let error = Handover::new(vec![listening()], lock).restart(Command::new(missing));
    assert_eq!(error.kind(), io::ErrorKind::NotFound, "{error}");
}
