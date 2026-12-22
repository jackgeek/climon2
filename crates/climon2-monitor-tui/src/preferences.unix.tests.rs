//! The tests of `preferences.rs` that need Unix: its file's mode, and a
//! process that runs as long as the test does (#1672).

use super::tests;
use std::{fs, os::unix::fs::PermissionsExt};

/// SET-07 on Unix: the file's mode lets only its user read and write it.
#[test]
fn set07_files_are_private_and_a_failed_write_keeps_the_choice() {
    tests::set07_files_are_private_and_a_failed_write_keeps_the_choice(|file| {
        let mode = fs::metadata(file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    });
}

/// The running process is the test runner's parent, which runs as long as
/// this test does.
#[test]
fn interrupted_saves_are_cleaned_up() {
    tests::interrupted_saves_are_cleaned_up(std::os::unix::process::parent_id());
}
