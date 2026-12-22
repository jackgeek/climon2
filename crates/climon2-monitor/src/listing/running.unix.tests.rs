//! The tests of `running.rs` that need Unix (#1672).

use super::tests;

/// A link at the lock file's name, which is never followed, is a lock that
/// can't be tried.
#[test]
fn a_lock_that_cannot_be_tried_is_a_monitor_whose_file_is_not_used() {
    tests::a_lock_that_cannot_be_tried_is_a_monitor_whose_file_is_not_used(|path| {
        std::os::unix::fs::symlink("elsewhere", path).unwrap();
    });
}
