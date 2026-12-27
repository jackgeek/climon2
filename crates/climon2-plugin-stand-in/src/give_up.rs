//! Give-up code: the one place this crate touches real time. A test waits
//! for its stand-ins with [`notified`], and for an effect it must look for
//! with [`wait_for`]; the limit is minutes long and only ends a hung test.
//! `cargo test -p xtask --test test_timing` holds this file to that. It is
//! not `climon2-test-term`'s, which would bring every product crate into a
//! plugin's tests.

use std::{
    sync::{Condvar, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

/// How long a wait lasts before its test is given up as hung.
const LIMIT: Duration = Duration::from_secs(300);

/// The pause between two polls.
const PAUSE: Duration = Duration::from_millis(5);

/// What `poll` finds in the state `lock` guards, asked at once and again
/// each time `changed` is notified.
///
/// # Panics
///
/// When it finds nothing in five minutes, naming `what`.
pub fn notified<S, T>(
    what: &str,
    lock: &Mutex<S>,
    changed: &Condvar,
    mut poll: impl FnMut(&S) -> Option<T>,
) -> T {
    let started = Instant::now();
    let mut state = lock.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if let Some(found) = poll(&state) {
            return found;
        }
        let Some(left) = LIMIT.checked_sub(started.elapsed()) else {
            panic!("gave up waiting for {what} after {} s", LIMIT.as_secs());
        };
        state = changed
            .wait_timeout(state, left)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

/// What `poll` finds, asked again and again until it finds something: how
/// a test that plays the host takes turns until a plugin's doing shows.
///
/// # Panics
///
/// When it finds nothing in five minutes, naming `what`.
pub fn wait_for<T>(what: &str, mut poll: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(found) = poll() {
            return found;
        }
        assert!(
            started.elapsed() < LIMIT,
            "gave up waiting for {what} after {} s",
            LIMIT.as_secs()
        );
        thread::sleep(PAUSE);
    }
}

/// Ends a hung test that waits inside the code it tests: that code calls
/// back, such as for the time, and the callback calls [`GiveUp::unless_hung`].
pub struct GiveUp {
    started: Instant,
}

impl Default for GiveUp {
    fn default() -> Self {
        Self::new()
    }
}

impl GiveUp {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
        }
    }

    /// Does nothing until the test has run for five minutes.
    ///
    /// # Panics
    ///
    /// From then on, naming `what` was waited for.
    pub fn unless_hung(&self, what: &str) {
        assert!(
            self.started.elapsed() < LIMIT,
            "gave up waiting for {what} after {} s",
            LIMIT.as_secs()
        );
    }
}
