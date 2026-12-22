//! The tests of `running.rs` that need Windows (#1672).

use super::tests;
use std::fs;

/// A folder at the lock file's name is a lock that can't be tried.
#[test]
fn a_lock_that_cannot_be_tried_is_a_monitor_whose_file_is_not_used() {
    tests::a_lock_that_cannot_be_tried_is_a_monitor_whose_file_is_not_used(|path| {
        fs::create_dir(path).unwrap();
    });
}
