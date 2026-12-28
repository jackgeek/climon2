//! The hand-over seam on macOS and Linux (#509): a relay's listener and
//! its home's lock, passed to the program a command runs, stay open across
//! exec, so the port never closes and the home stays locked; no other
//! program started meanwhile gets either (#1742); a hand-over taken in the
//! next program is the same listener and the same lock, and closes on a
//! later exec; a value that names anything else is refused and leaves what
//! it named alone; and the variable is found by its exact name only.
#![cfg(unix)]

use climon2_platform::{
    handover::{self, Handover, VARIABLE},
    home_lock::{self, Held, Taken},
    link_socket::{self, LinkListener},
};
use climon2_test_net::{OwnPort, listens};
use std::{
    ffi::OsString,
    fs::File,
    io::{self, Write},
    net::TcpStream,
    os::fd::{AsRawFd, RawFd},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::Duration,
};

/// One test at a time starts a program or lets a lock go: a process forked
/// to start a program shares every lock held then until it execs (#1727).
static INHERITING: Mutex<()> = Mutex::new(());

const WAIT: Duration = Duration::from_secs(10);

struct Relay {
    _folder: tempfile::TempDir,
    lock_path: PathBuf,
    port: OwnPort,
    handover: Handover,
}

/// A relay's listener on a port of the test's own and its lock in a fresh
/// folder.
fn relay() -> Relay {
    let folder = tempfile::tempdir().unwrap();
    let lock_path = folder.path().join("relay.lock");
    let lock = held(&lock_path);
    let port = OwnPort::claim();
    let listener = link_socket::listen(port.address()).unwrap();
    Relay {
        _folder: folder,
        lock_path,
        port,
        handover: Handover::new(vec![listener], lock),
    }
}

fn held(path: &Path) -> Held {
    match home_lock::take(path).unwrap() {
        Taken::Held(held) => held,
        Taken::Busy(note) => panic!("the lock is busy: {note:?}"),
    }
}

fn busy(path: &Path) -> bool {
    matches!(home_lock::take(path).unwrap(), Taken::Busy(_))
}

/// What `command`'s environment names the hand-over as.
fn named(command: &Command) -> OsString {
    let (_, value) = command
        .get_envs()
        .find(|(name, _)| *name == VARIABLE)
        .expect("the hand-over is named");
    value.unwrap().to_owned()
}

/// Every listener's descriptor `value` names, then the lock's.
fn all_numbers(value: &OsString) -> (Vec<RawFd>, RawFd) {
    let mut numbers: Vec<RawFd> = value
        .to_str()
        .unwrap()
        .split(',')
        .map(|number| number.parse().unwrap())
        .collect();
    let lock = numbers.pop().unwrap();
    (numbers, lock)
}

/// The one listener's descriptor `value` names, then the lock's.
fn numbers(value: &OsString) -> (RawFd, RawFd) {
    let (listeners, lock) = all_numbers(value);
    let [listener] = listeners[..] else {
        panic!("one listener: {value:?}");
    };
    (listener, lock)
}

fn closes_on_exec(descriptor: RawFd) -> bool {
    // SAFETY: F_GETFD only reads the descriptor's flags.
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
    assert_ne!(flags, -1, "descriptor {descriptor} is open");
    flags & libc::FD_CLOEXEC != 0
}

/// Leaves `descriptors` as the program they were handed to finds them:
/// open across exec.
fn as_the_next_program_finds(descriptors: &[RawFd]) {
    for descriptor in descriptors {
        // SAFETY: F_SETFD only sets the descriptor's flags.
        assert_eq!(unsafe { libc::fcntl(*descriptor, libc::F_SETFD, 0) }, 0);
        assert!(!closes_on_exec(*descriptor));
    }
}

fn accepts(listener: &LinkListener) {
    listener.accept(WAIT).expect("a queued dial is accepted");
}

/// The program a command runs inherits both: while it lives, and this
/// process has closed its own descriptors, the home stays locked and a dial
/// is queued; once it ends, the lock is free and nothing listens.
#[test]
fn the_program_a_command_runs_holds_the_listener_and_the_lock() {
    let _inheriting = INHERITING.lock().unwrap();
    let relay = relay();
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "read line"]).stdin(Stdio::piped());
    relay.handover.pass(&mut command).unwrap();
    let mut child = command.spawn().unwrap();
    let (listener, lock) = numbers(&named(&command));
    for descriptor in [listener, lock] {
        // SAFETY: `pass` gave both up; nothing in this process owns them.
        assert_eq!(unsafe { libc::close(descriptor) }, 0);
    }

    assert!(busy(&relay.lock_path), "the program holds the lock");
    TcpStream::connect(relay.port.address()).expect("the port is still open");

    child.stdin.take().unwrap().write_all(b"done\n").unwrap();
    assert!(child.wait().unwrap().success());
    drop(held(&relay.lock_path));
    assert!(!listens(relay.port.address()).unwrap());
}

/// Only the program the command runs gets them. Another program this
/// process starts while a hand-over is prepared holds neither: with this
/// process's own descriptors closed, the lock is free and nothing listens
/// while that program still runs.
#[test]
fn a_program_started_while_a_hand_over_is_prepared_holds_neither() {
    let _inheriting = INHERITING.lock().unwrap();
    let relay = relay();
    let mut command = Command::new("/bin/true");
    relay.handover.pass(&mut command).unwrap();
    let (listener, lock) = numbers(&named(&command));
    assert!(closes_on_exec(listener));
    assert!(closes_on_exec(lock));
    let mut other = Command::new("/bin/sh");
    other.args(["-c", "read line"]).stdin(Stdio::piped());
    let mut other = other.spawn().unwrap();
    for descriptor in [listener, lock] {
        // SAFETY: `pass` gave both up; nothing in this process owns them.
        assert_eq!(unsafe { libc::close(descriptor) }, 0);
    }

    assert!(!busy(&relay.lock_path), "the other program holds the lock");
    assert!(
        !listens(relay.port.address()).unwrap(),
        "the other program holds the listener"
    );

    other.stdin.take().unwrap().write_all(b"done\n").unwrap();
    assert!(other.wait().unwrap().success());
}

/// What is passed is taken back whole in the next program, as this process
/// stands for it: the listener accepts a dial made before the hand-over,
/// the lock is still held, and neither stays open across a later exec.
#[test]
fn a_hand_over_taken_is_the_listener_and_the_lock_that_were_passed() {
    let _inheriting = INHERITING.lock().unwrap();
    let relay = relay();
    let early = TcpStream::connect(relay.port.address()).unwrap();
    let mut command = Command::new("/bin/true");
    relay.handover.pass(&mut command).unwrap();
    let value = named(&command);
    let (listener, lock) = numbers(&value);
    assert!(closes_on_exec(listener));
    assert!(closes_on_exec(lock));
    as_the_next_program_finds(&[listener, lock]);

    let taken = Handover::take(&value, &relay.lock_path).unwrap();
    assert!(closes_on_exec(listener));
    assert!(closes_on_exec(lock));
    let (listeners, lock) = taken.into_parts();
    let [listener] = &listeners[..] else {
        panic!("one listener");
    };
    assert_eq!(listener.local_address().unwrap(), relay.port.address());
    accepts(listener);
    drop(early);
    assert!(busy(&relay.lock_path));
    drop(lock);
    drop(held(&relay.lock_path));
}

fn refused(value: &str, lock: &Path) -> io::Error {
    Handover::take(OsString::from(value).as_os_str(), lock).unwrap_err()
}

/// A value that is not at least one listener's descriptor and the lock's
/// is refused as invalid input.
#[test]
fn a_value_that_names_no_listener_and_lock_is_refused() {
    let error = refused("3", Path::new("/nowhere"));
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        error.to_string(),
        "CLIMON2_RELAY_HANDOVER does not name a listener and a lock: \"3\""
    );
}

/// A relay that listens on several addresses hands every listener over,
/// in order, with the lock: each is taken back whole and accepts a dial
/// made before the hand-over.
#[test]
fn every_listener_is_handed_over_with_the_lock() {
    let _inheriting = INHERITING.lock().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let lock_path = folder.path().join("relay.lock");
    let lock = held(&lock_path);
    let listeners: Vec<_> = (0..2)
        .map(|_| link_socket::listen("127.0.0.1:0".parse().unwrap()).unwrap())
        .collect();
    let addresses: Vec<_> = listeners
        .iter()
        .map(|listener| listener.local_address().unwrap())
        .collect();
    let early: Vec<_> = addresses
        .iter()
        .map(|address| TcpStream::connect(address).unwrap())
        .collect();
    let mut command = Command::new("/bin/true");
    Handover::new(listeners, lock).pass(&mut command).unwrap();
    let value = named(&command);
    let (numbers, lock) = all_numbers(&value);
    assert_eq!(numbers.len(), 2, "{value:?}");
    as_the_next_program_finds(&numbers);
    as_the_next_program_finds(&[lock]);

    let (taken, _lock) = Handover::take(&value, &lock_path).unwrap().into_parts();
    for descriptor in numbers.iter().chain([&lock]) {
        assert!(closes_on_exec(*descriptor));
    }
    let taken_addresses: Vec<_> = taken
        .iter()
        .map(|listener| listener.local_address().unwrap())
        .collect();
    assert_eq!(taken_addresses, addresses);
    taken.iter().for_each(accepts);
    drop(early);
    assert!(busy(&lock_path));
}

/// Descriptors that are not a listener, or not the lock, are refused, and
/// each stays open as it was: the hand-over they were named with is still
/// whole afterwards.
#[test]
fn a_value_that_names_something_else_is_refused_and_leaves_it_open() {
    let _inheriting = INHERITING.lock().unwrap();
    let relay = relay();
    let path = &relay.lock_path;
    let mut command = Command::new("/bin/true");
    relay.handover.pass(&mut command).unwrap();
    let value = named(&command);
    let (listener, lock) = numbers(&value);
    let folder = tempfile::tempdir().unwrap();
    let plain = File::create(folder.path().join("plain")).unwrap();
    let connected = TcpStream::connect(relay.port.address()).unwrap();
    let another_open = File::open(path).unwrap();
    let not_listening = [plain.as_raw_fd(), connected.as_raw_fd()];
    for descriptor in not_listening {
        let error = refused(&format!("{descriptor},{lock}"), path);
        assert_eq!(
            error.to_string(),
            format!("descriptor {descriptor} is not a listening TCP socket")
        );
    }
    // The listener named as the lock too is named twice: no value at all.
    let error = refused(&format!("{listener},{listener}"), path);
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    for descriptor in [plain.as_raw_fd(), another_open.as_raw_fd()] {
        let error = refused(&format!("{listener},{descriptor}"), path);
        assert_eq!(
            error.to_string(),
            format!(
                "descriptor {descriptor} does not hold the lock on {}",
                path.display()
            )
        );
    }

    plain.metadata().unwrap();
    another_open.metadata().unwrap();
    connected.peer_addr().unwrap();
    let (listeners, _lock) = Handover::take(&value, path).unwrap().into_parts();
    listeners.iter().for_each(accepts);
    assert!(busy(path));
}

/// A listener taken over never blocks an accept past its deadline, even
/// one that was handed over blocking: it is made non-blocking, as
/// `link_socket::listen` makes its own.
#[test]
fn a_listener_taken_over_is_non_blocking() {
    let _inheriting = INHERITING.lock().unwrap();
    let relay = relay();
    let mut command = Command::new("/bin/true");
    relay.handover.pass(&mut command).unwrap();
    let (listener, lock) = numbers(&named(&command));
    let blocking = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let blocking = std::os::fd::IntoRawFd::into_raw_fd(blocking);
    assert!(!non_blocking(blocking));
    let value = OsString::from(format!("{blocking},{lock}"));
    let (taken, _lock) = Handover::take(&value, &relay.lock_path)
        .unwrap()
        .into_parts();
    assert!(non_blocking(blocking));
    drop(taken);
    // SAFETY: nothing in this process owns the listener `pass` gave up.
    assert_eq!(unsafe { libc::close(listener) }, 0);
}

fn non_blocking(descriptor: RawFd) -> bool {
    // SAFETY: F_GETFL only reads the descriptor's status flags.
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
    assert_ne!(flags, -1, "descriptor {descriptor} is open");
    flags & libc::O_NONBLOCK != 0
}

/// Unix names variables by their exact bytes, so a name in another case is
/// another variable, not the hand-over.
#[test]
fn the_hand_over_is_found_by_its_exact_name_only() {
    let pair = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
    let environment = [
        pair("PATH", "/usr/bin"),
        pair(VARIABLE, "3,4"),
        pair(&VARIABLE.to_ascii_lowercase(), "5,6"),
    ];
    assert_eq!(handover::handed(&environment), Some(&environment[1].1));
    assert_eq!(handover::handed(&environment[2..]), None);
}
