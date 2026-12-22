//! The peer check's test hook on Linux and macOS (`src/peer.hook.rs`): a
//! program whose environment has `CLIMON2_PEER_FOREIGN` refuses every
//! connection as another user's, from either end, and one without it
//! admits this user's own.
#![cfg(unix)]

use climon2_platform::{
    peer::{self, hook::FOREIGN},
    runtime::{self, SocketStream},
};
use std::{io::ErrorKind, process::Command};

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
