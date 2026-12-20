//! Give-up code (`xtask/tests/test_timing.rs`): the one place these tests
//! touch real time. It is not `climon2-test-term`'s, whose crate depends on
//! this package.

use std::{
    sync::mpsc::Receiver,
    thread,
    time::{Duration, Instant},
};

/// How long a wait lasts before its test is given up as hung.
const LIMIT: Duration = Duration::from_secs(300);

/// The pause between two polls.
const PAUSE: Duration = Duration::from_millis(10);

/// What `poll` finds, polled until it finds something; `what` names it
/// when nothing is found in five minutes.
pub fn wait_for<T>(what: &str, poll: impl FnMut() -> Option<T>) -> T {
    poll_for(poll).unwrap_or_else(|| panic!("gave up waiting for {what}"))
}

/// What `poll` finds, polled until it finds something, or `None` once
/// five minutes passed: for a wait that shows, as it fails, what it
/// waited on.
pub fn poll_for<T>(mut poll: impl FnMut() -> Option<T>) -> Option<T> {
    let started = Instant::now();
    loop {
        if let Some(found) = poll() {
            return Some(found);
        }
        if started.elapsed() >= LIMIT {
            return None;
        }
        thread::sleep(PAUSE);
    }
}

/// The next message `from` gets, waited for; `what` names it when none
/// comes in five minutes, or when every sender is gone first.
pub fn received<T>(what: &str, from: &Receiver<T>) -> T {
    from.recv_timeout(LIMIT)
        .unwrap_or_else(|error| panic!("gave up waiting for {what}: {error}"))
}
