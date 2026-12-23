//! The `process` seam's contract, on every platform: a process is its PID
//! plus when it started, a daemon is the same one only while the identity
//! its record holds is that of the running process, and a process that
//! ended is nobody. Each platform's own facts are in `process_unix.rs`,
//! `process_linux.rs` and `process_windows.rs`.

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_core::metadata::SessionMetadata;
use climon2_platform::process;
use std::{
    io::Read,
    process::{Child, Command, Stdio},
};

/// The role this binary plays when a test starts it: it runs until its
/// standard input ends, then leaves through the seam with a status.
#[test]
#[ignore = "started by the tests of this file"]
fn waiting_role() {
    let mut rest = Vec::new();
    std::io::stdin().read_to_end(&mut rest).unwrap();
    process::exit(7);
}

/// This binary as [`waiting_role`], running until its standard input closes.
fn role() -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args("waiting_role"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// The record a daemon with this PID writes, read from the running
/// process: its start time, and its Linux identity where the platform has
/// one.
fn recorded(pid: u32) -> SessionMetadata {
    let bytes = include_bytes!("../../climon2-core/tests/goldens/metadata-v1.json");
    let mut metadata = SessionMetadata::from_json(
        std::path::Path::new("550e8400-e29b-41d4-a716-446655440000.pty"),
        bytes,
    )
    .unwrap();
    metadata.daemon_pid = pid;
    metadata.daemon_start_time = process::start_time(pid).unwrap().unwrap();
    metadata.daemon_linux_identity = process::linux_identity(pid).unwrap();
    metadata
}

/// `metadata` as a process started at another moment would have written
/// it, whichever identity the platform compares.
fn started_later(metadata: &SessionMetadata) -> SessionMetadata {
    let mut later = metadata.clone();
    later.daemon_start_time += 1;
    if let Some(identity) = later.daemon_linux_identity.as_mut() {
        identity.start_ticks += 1;
    }
    later
}

/// #26: a PID alone is not a process. Only the start time the process has
/// makes it the same one.
#[test]
fn issue26_a_running_process_is_the_same_only_at_its_own_start_time() {
    let pid = std::process::id();
    let started = process::start_time(pid).unwrap().unwrap();
    assert!(started > 1_000_000_000_000_000, "{started}");
    assert_eq!(process::start_time(pid).unwrap(), Some(started));
    assert!(process::is_same_process(pid, started).unwrap());
    assert!(!process::is_same_process(pid, started + 1).unwrap());
    assert!(!process::is_same_process(pid, started - 1).unwrap());
}

/// #26: a daemon is the same one while the running process has the
/// identity its record holds, and not when the record is of a process that
/// started at another moment with that PID.
#[test]
fn issue26_a_daemon_is_the_same_only_with_the_identity_its_record_holds() {
    let metadata = recorded(std::process::id());
    assert!(process::is_same_daemon(&metadata).unwrap());
    assert!(!process::is_same_daemon(&started_later(&metadata)).unwrap());
}

/// #26: a process that ended is nobody: it has no start time and no Linux
/// identity, and neither it nor a daemon recorded with its PID is the same
/// any more. It also left with the status it gave the seam.
#[test]
fn issue26_a_process_that_ended_is_no_longer_the_same() {
    let mut child = role();
    let pid = child.id();
    let metadata = recorded(pid);
    let running = process::is_same_daemon(&metadata).unwrap();
    drop(child.stdin.take());
    let status = child.wait().unwrap();
    assert!(running);
    assert_eq!(status.code(), Some(7));
    assert_eq!(process::start_time(pid).unwrap(), None);
    assert_eq!(process::linux_identity(pid).unwrap(), None);
    assert!(!process::is_same_process(pid, metadata.daemon_start_time).unwrap());
    assert!(!process::is_same_daemon(&metadata).unwrap());
}

/// #1357: a process is stopped only as the one it is, by its PID and its
/// start time together. Asked with another start time nothing is stopped:
/// the process runs on and leaves with its own status.
#[test]
fn issue1357_a_process_named_with_another_start_time_is_not_stopped() {
    let mut child = role();
    let pid = child.id();
    let started = process::start_time(pid).unwrap().unwrap();
    assert!(!process::stop(pid, started + 1).unwrap());
    assert!(!process::stop(pid, started - 1).unwrap());
    drop(child.stdin.take());
    assert_eq!(child.wait().unwrap().code(), Some(7), "it ran on");
}

/// #1357: named by its PID and its own start time, a process is stopped at
/// once and without its leave: it never gives the status it would have
/// left with. Stopping it again, when it is gone, stops nothing.
#[test]
fn issue1357_a_process_named_by_its_own_start_time_is_stopped_at_once() {
    let mut child = role();
    let pid = child.id();
    let started = process::start_time(pid).unwrap().unwrap();
    let stopped = process::stop(pid, started);
    // Its standard input closes only now: a process that was not stopped
    // leaves by itself with its own status, and nothing waits on it.
    drop(child.stdin.take());
    let status = child.wait().unwrap();
    assert!(stopped.unwrap());
    assert!(!status.success(), "{status:?}");
    assert_ne!(status.code(), Some(7), "it did not leave by itself");
    assert!(!process::stop(pid, started).unwrap(), "it is gone");
}

/// #312: admission has a limit to count against, and only running out of
/// descriptors reads as that.
#[test]
fn issue312_there_is_a_descriptor_limit_and_another_error_is_not_running_out() {
    assert!(process::descriptor_limit() > 1);
    assert!(!process::out_of_descriptors(&std::io::Error::other("full")));
}
