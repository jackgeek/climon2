//! Give-up code (`xtask/tests/test_timing.rs`): the one place the embed
//! crate's tests touch real time, only to fail a hung test.

use std::{sync::mpsc::Receiver, time::Duration};

/// How long a wait lasts before its test is given up as hung.
const LIMIT: Duration = Duration::from_secs(300);

/// The next message from `from`; the test fails, naming `what`, when none
/// comes in five minutes or its senders are gone.
pub fn received<T>(what: &str, from: &Receiver<T>) -> T {
    from.recv_timeout(LIMIT)
        .unwrap_or_else(|error| panic!("gave up waiting for {what}: {error}"))
}
