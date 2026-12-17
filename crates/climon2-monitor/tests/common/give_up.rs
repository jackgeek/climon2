//! Give-up code (`xtask/tests/test_timing.rs`): the one place these tests
//! touch real time. It is not `climon2-test-term`'s, whose crate depends on
//! this package.

use std::{
    thread,
    time::{Duration, Instant},
};

/// How long a wait lasts before its test is given up as hung.
const LIMIT: Duration = Duration::from_secs(300);

/// The pause between two polls.
const PAUSE: Duration = Duration::from_millis(10);

/// What `poll` finds, polled until it finds something; `what` names it
/// when nothing is found in five minutes.
pub fn wait_for<T>(what: &str, mut poll: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(found) = poll() {
            return found;
        }
        assert!(started.elapsed() < LIMIT, "gave up waiting for {what}");
        thread::sleep(PAUSE);
    }
}
