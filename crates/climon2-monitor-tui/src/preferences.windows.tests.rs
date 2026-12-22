//! The tests of `preferences.rs` that need Windows: a process that always
//! runs (#1672).

use super::tests;

/// SET-07 on Windows, which gives a file no mode to check.
#[test]
fn set07_files_are_private_and_a_failed_write_keeps_the_choice() {
    tests::set07_files_are_private_and_a_failed_write_keeps_the_choice(|_| {});
}

/// The running process is the System process, which always runs.
#[test]
fn interrupted_saves_are_cleaned_up() {
    tests::interrupted_saves_are_cleaned_up(4);
}
