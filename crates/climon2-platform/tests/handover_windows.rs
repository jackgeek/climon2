//! The hand-over seam on Windows (#551, #1763; ADR 0013, decision 5): a
//! relay restarting for an upgrade names itself, its listeners and its
//! home's lock to the new relay it starts, and waits for it. The new relay
//! takes them from it: the port never closed, the home stayed locked, the
//! old relay holds neither any longer, and it ends with the new one's
//! status, all 32 bits of it. No handle is ever inheritable, so no other
//! program started meanwhile gets one. A value that names anything else is
//! refused and leaves what it named alone. The variable is found by its
//! name in any case.
//!
//! Each test plays both relays as copies of this test binary, told their
//! part by [`PART`].
#![cfg(windows)]

use climon2_platform::{
    handover::{self, Handover, VARIABLE},
    home_lock::{self, Held, Taken},
    link_socket::{self, LinkListener},
};
use climon2_test_net::{OwnPort, listens};
use std::{
    env, fs,
    io::{self, BufRead, Write},
    net::TcpStream,
    os::windows::io::{AsRawHandle, RawHandle},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};

/// Set in a copy of this binary: `old`, `new` or `other`.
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
        .args(climon2_test_term::fixture_args(name))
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
    // Claimed until this process ends, which is after the new relay's checks.
    let ports = [OwnPort::claim(), OwnPort::claim()];
    let listeners: Vec<_> = ports
        .iter()
        .map(|port| link_socket::listen(port.address()).unwrap())
        .collect();
    fs::write(folder.join("address"), addresses(&listeners)).unwrap();
    let error = Handover::new(listeners, lock).restart(copy(name, "new", folder));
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
/// listening, and says so. Then it lets both go and finds the home free and
/// the port closed while the old relay still waits for it, so the old relay
/// holds neither; says so, and ends with [`STATUS`].
fn new(folder: &Path) -> ! {
    let value = env::var_os(VARIABLE).expect("the hand-over is named");
    let handover = Handover::take(&value, &lock_path(folder)).unwrap();
    let (listeners, lock) = handover.into_parts();
    assert_eq!(
        fs::read_to_string(folder.join("address")).unwrap(),
        addresses(&listeners)
    );
    assert!(busy(&lock_path(folder)), "the home is locked");
    let mut bound = Vec::new();
    for listener in &listeners {
        let address = listener.local_address().unwrap();
        let _dial = TcpStream::connect(address).unwrap();
        listener.accept(WAIT).unwrap();
        bound.push(address);
    }
    fs::write(folder.join("taken"), "taken").unwrap();
    drop((listeners, lock));
    assert!(!busy(&lock_path(folder)), "the old relay holds the lock");
    for address in bound {
        assert!(!listens(address).unwrap(), "the old relay holds a listener");
    }
    fs::write(folder.join("let go"), "let go").unwrap();
    std::process::exit(STATUS as i32)
}

/// Another program: runs until it is told a line.
fn other() {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line).unwrap();
}

/// The value `command` names the hand-over as.
fn named(command: &Command) -> std::ffi::OsString {
    let (_, value) = command
        .get_envs()
        .find(|(name, _)| *name == VARIABLE)
        .expect("the hand-over is named");
    value.unwrap().to_owned()
}

/// This process and its start time, as a hand-over value names them, then
/// `handles`.
fn value_of(handles: &str) -> String {
    let own = std::process::id();
    let started = climon2_platform::process::start_time(own).unwrap().unwrap();
    format!("{own}:{started}:{handles}")
}

/// Whether a program this process starts with inheritance on gets `handle`.
fn inherits(handle: usize) -> bool {
    let mut flags = 0u32;
    // The handle is open; the call writes one u32.
    assert_ne!(
        unsafe { GetHandleInformation(handle as RawHandle, &mut flags) },
        0
    );
    flags & HANDLE_FLAG_INHERIT != 0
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
    assert_eq!(
        fs::read_to_string(folder.path().join("let go")).unwrap(),
        "let go"
    );
    assert!(!busy(&lock_path(folder.path())), "the home is free");
}

/// Only the program the command runs gets them (#1763). Another program
/// this process starts while a hand-over is prepared, with inheritance on
/// and no handle list, holds neither: no handle the hand-over names can be
/// inherited, and once this process has let its own go, the lock is free
/// and nothing listens while that program still runs.
#[test]
fn a_program_started_while_a_hand_over_is_prepared_holds_neither() {
    let name = "a_program_started_while_a_hand_over_is_prepared_holds_neither";
    if env::var_os(PART).is_some() {
        return other();
    }
    let folder = tempfile::tempdir().unwrap();
    climon2_platform::private::private_directory(&folder.path().join("links")).unwrap();
    let lock_path = lock_path(folder.path());
    let lock = held(&lock_path);
    let port = OwnPort::claim();
    let listener = link_socket::listen(port.address()).unwrap();
    let mut command = Command::new(env::current_exe().unwrap());
    Handover::new(vec![listener], lock)
        .pass(&mut command)
        .unwrap();
    let value = named(&command);
    let handles = value.to_str().unwrap().rsplit(':').next().unwrap();
    for handle in handles.split(',') {
        assert!(!inherits(handle.parse().unwrap()), "{value:?}");
    }
    let mut other = copy(name, "other", folder.path())
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    // Taking the hand-over back closes the handles it names; dropping it
    // closes the copies, so this process holds neither.
    drop(Handover::take(&value, &lock_path).unwrap());

    assert!(!busy(&lock_path), "the other program holds the lock");
    assert!(
        !listens(port.address()).unwrap(),
        "the other program holds the listener"
    );

    other.stdin.take().unwrap().write_all(b"done\n").unwrap();
    assert!(other.wait().unwrap().success());
}

/// What taking a hand-over named `value` with the lock at `lock` says.
fn refused(value: &str, lock: &Path) -> io::Error {
    Handover::take(value.as_ref(), lock).unwrap_err()
}

#[test]
fn a_value_that_names_no_two_handles_is_refused() {
    let folder = tempfile::tempdir().unwrap();
    let lock = folder.path().join("relay.lock");
    for value in ["", "4", "4,8", "7:9:4", "7:9:0,8", "7:9:a,b"] {
        let error = refused(value, &lock);
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{value:?}");
    }
}

/// A value that names a file in the listener's place, or a listener in the
/// lock's, is refused; so is one that names a handle twice, before either
/// place is checked; and so is one that names a process that did not start
/// when it says. Each handle stays open.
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

    let error = refused(&value_of(&format!("{file_handle},{other_handle}")), &lock);
    assert!(
        error.to_string().contains("not a listening TCP socket"),
        "{error}"
    );
    let error = refused(&value_of(&format!("{socket},{file_handle}")), &lock);
    assert!(
        error.to_string().contains("does not hold the lock"),
        "{error}"
    );
    let error = refused(
        &value_of(&format!("{socket},{socket},{file_handle}")),
        &lock,
    );
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
    assert!(
        error
            .to_string()
            .contains("does not name a listener and a lock"),
        "{error}"
    );
    let earlier = format!("{}:1:{socket},{file_handle}", std::process::id());
    let error = refused(&earlier, &lock);
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
    assert!(
        error.to_string().contains("does not name a running relay"),
        "{error}"
    );

    // All stay open: the files can be read and the listener takes a dial.
    assert!(file.metadata().is_ok());
    assert!(other.metadata().is_ok());
    let address = listener.local_addr().unwrap();
    let _dial = TcpStream::connect(address).unwrap();
    listener.accept().unwrap();
}

/// REV-08-W (#551): a relay started by one restarting for an upgrade finds
/// the hand-over in its environment, whatever the case of its name, the
/// last one set winning; any other relay finds none.
#[test]
fn rev_08_w_the_hand_over_is_found_by_its_name_in_any_case() {
    use std::ffi::OsString;
    let pair = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
    let environment = [
        pair("PATH", r"C:\Windows"),
        pair(VARIABLE, "4,8"),
        pair(&VARIABLE.to_ascii_lowercase(), "12,16"),
    ];
    assert_eq!(
        handover::handed(&environment),
        Some(&OsString::from("12,16"))
    );
    assert_eq!(handover::handed(&environment[..1]), None);
}
