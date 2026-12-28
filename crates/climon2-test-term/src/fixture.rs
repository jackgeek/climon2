//! The arguments that run one test of a libtest binary as a fixture: a
//! process whose output another test reads, often as a session's command
//! in a terminal (#1592).
//!
//! This file uses nothing outside itself, so a package whose tests cannot
//! depend on this crate (`climon2-platform`, which this crate depends on)
//! includes it by path, and every libtest fixture takes its arguments from
//! here.

/// libtest's arguments to run only the test `test` of a test binary,
/// ignored or not, with its output going straight to the process's own
/// stdout and stderr.
///
/// On one test thread libtest waits for the test with no deadline, so it
/// never prints into the fixture's output that the test "has been running
/// for over 60 seconds", as it does with more threads when a loaded host
/// keeps the fixture alive that long (#1576). Quiet, it names no test
/// either, so the fixture's output is its own but for libtest's
/// `running 1 test` before it and its result after it.
pub fn fixture_args(test: &str) -> [&str; 6] {
    [
        "--exact",
        test,
        "--include-ignored",
        "--nocapture",
        "--test-threads=1",
        "--quiet",
    ]
}
