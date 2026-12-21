//! Give-up code (`xtask/tests/test_timing.rs`): the one place the core
//! crate's tests touch real time, only to fail a hung test.

use std::{
    process::{Child, ExitStatus},
    thread,
    time::{Duration, Instant},
};

/// How long a wait lasts before its test is given up as hung.
const LIMIT: Duration = Duration::from_secs(300);

/// The pause between two polls.
const PAUSE: Duration = Duration::from_millis(10);

/// How `child` exits. A child still running after five minutes is killed
/// and reaped, and the test fails naming it as `what`.
pub fn exited(what: &str, child: &mut Child) -> ExitStatus {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("poll the child") {
            return status;
        }
        if started.elapsed() >= LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            panic!("gave up waiting for {what} to finish");
        }
        thread::sleep(PAUSE);
    }
}
