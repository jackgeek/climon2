//! The peer check's test hook on Linux and macOS (`src/peer.hook.rs`): a
//! program whose environment has `CLIMON2_PEER_FOREIGN` refuses every
//! connection as another user's, from either end, and one without it
//! admits this user's own.
#![cfg(unix)]

use climon2_platform::{
    peer::{self, hook::FOREIGN},
    runtime::{self, SocketStream},
};
use std::{
    io::{BufRead, BufReader, ErrorKind, Read},
    process::{Command, Stdio},
};

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

/// Where [`listening_role`] is told to listen.
const SOCKET: &str = "CLIMON2_PLATFORM_PEER_SOCKET";

/// The role this binary plays when a test starts it: it listens at the
/// path its environment names, says so, and accepts nothing until its
/// standard input ends.
#[test]
#[ignore = "started by the tests of this file"]
fn listening_role() {
    let _listener = runtime::bind(std::env::var_os(SOCKET).unwrap().as_ref()).unwrap();
    println!("listening");
    let mut rest = Vec::new();
    std::io::stdin().read_to_end(&mut rest).unwrap();
}

/// #1357: the process at the other end of a connection to a listening
/// socket is the process that listens there, as the kernel says, whether
/// or not it has accepted the connection.
#[test]
fn the_process_at_the_other_end_is_the_one_that_listens() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("socket");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args("listening_role"))
        .env(SOCKET, &path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut said = BufReader::new(child.stdout.take().unwrap()).lines();
    let listening = said.find(|line| line.as_deref().is_ok_and(|line| line == "listening"));
    assert!(listening.is_some(), "the child never listened");

    let client = SocketStream::connect(&path).unwrap();

    peer::authenticate(&client).unwrap();
    assert_eq!(peer::process(&client).unwrap(), Some(child.id()));
    assert_ne!(child.id(), std::process::id());
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
}

/// This test binary itself runs the check both ways: as it was started,
/// with no variable, and as a child of this test with the variable set.
#[test]
fn a_program_told_that_its_peers_are_foreign_refuses_each() {
    const TEST: &str = "a_program_told_that_its_peers_are_foreign_refuses_each";
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("socket");
    let listener = runtime::bind(&path).unwrap();
    let client = SocketStream::connect(&path).unwrap();
    let accepted = peer::accept(&listener);
    let connected = peer::authenticate(&client);
    if std::env::var_os(FOREIGN).is_some() {
        for refused in [accepted.map(drop), connected] {
            let error = refused.unwrap_err();
            assert_eq!(error.kind(), ErrorKind::PermissionDenied);
            assert_eq!(error.to_string(), "peer UID mismatch");
        }
        return;
    }
    accepted.unwrap();
    connected.unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", TEST, "--test-threads", "1"])
        .env(FOREIGN, "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let ran = String::from_utf8_lossy(&output.stdout);
    assert!(ran.contains("1 passed"), "the child ran no test: {ran}");
}
