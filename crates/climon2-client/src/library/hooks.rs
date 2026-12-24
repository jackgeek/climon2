//! Test-only faults, compiled only with `test-hooks` and selected by
//! `CLIMON2_LIBRARY_FAULT`:
//!
//! - `panic:<call>[,<call>...]` panics once in the process at the boundary of
//!   each named exported call, the first time it is made (`bootstrap` is
//!   `climon2_client_get_interface`), or at `receive`, as a running
//!   connection handles a frame from its daemon;
//! - `abort:<call>[,<call>...]` aborts the whole process at the same points,
//!   a native crash no instance can contain (#118);
//! - `worker` makes `run` start one worker that ends with its stream;
//! - `stall-cleanup` makes `run` start one worker whose cleanup never ends;
//! - `joined-worker` makes `run` start one worker that briefly holds a block
//!   of `chunk_bytes` and ends, and join it before going on, so it never runs
//!   beside its instance's other work. With any of these three, the
//!   description states one worker (#1222);
//! - `counters:<input>,<display>,<drained>,<released>` starts each new
//!   instance's monotonic snapshot counters at those values, near exhaustion
//!   (#99);
//! - `wire-ids:<last>` makes each new connection's first wire request ID
//!   `last` plus one, near exhaustion (#99);
//! - `hold-open:<path>` holds each Open, before it reads the session's
//!   metadata, until a file is at `path`, so that a session can end while
//!   its client is still connecting (#1095);
//! - `hold-receive:<path>` holds each connection as it handles a frame from
//!   its daemon, and logs that it does, while a file is at `path`, so that
//!   what the daemon does next is still unread when the caller acts (#2143).

use std::{path::Path, sync::Mutex, time::Duration};

/// The calls whose injected panic has happened.
static PANICKED: Mutex<Vec<&str>> = Mutex::new(Vec::new());

fn fault() -> String {
    std::env::var("CLIMON2_LIBRARY_FAULT").unwrap_or_default()
}

pub(super) fn panic_at(call: &'static str) {
    let fault = fault();
    let named = |kind: &str| {
        fault
            .strip_prefix(kind)
            .is_some_and(|calls| calls.split(',').any(|name| name == call))
    };
    if named("abort:") {
        std::process::abort();
    }
    if named("panic:") && first(call) {
        panic!("CLIMON2_LIBRARY_FAULT panic at {call}");
    }
}

/// Every exported call a panic can be injected at.
const CALLS: usize = 12;

/// Reserves the list of injected panics at bootstrap, so recording one
/// allocates nothing an instance is charged for.
pub(super) fn prepare() {
    PANICKED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .reserve(CALLS);
}

/// Whether this is the first injected panic at `call`.
fn first(call: &'static str) -> bool {
    let mut panicked = PANICKED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let first = !panicked.contains(&call);
    panicked.push(call);
    first
}

/// The worker a fault makes `run` start.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Worker {
    /// Ends with its instance's stream.
    Ends,
    /// Never ends, so its cleanup stalls.
    Stalls,
    /// Holds one block of `chunk_bytes` and ends, and `run` joins it before
    /// it goes on.
    Joined,
}

/// The values after `prefix` in the selected fault, comma-separated, if the
/// fault has it.
fn values(prefix: &str) -> Option<Vec<u64>> {
    let fault = fault();
    let values = fault.strip_prefix(prefix)?.split(',');
    Some(values.map(|value| value.parse().expect("a u64")).collect())
}

/// Where a new instance's snapshot counters start: zero, or the four values
/// `counters:` names.
pub(super) fn counters() -> [u64; 4] {
    values("counters:").map_or([0; 4], |values| values.try_into().expect("four counters"))
}

/// The wire request ID a new connection counts as already used: zero, or
/// the one `wire-ids:` names.
pub(super) fn last_wire_id() -> u64 {
    values("wire-ids:").map_or(0, |values| values[0])
}

/// The worker `run` starts, if any.
pub(super) fn worker() -> Option<Worker> {
    let fault = fault();
    [
        ("worker", Worker::Ends),
        ("stall-cleanup", Worker::Stalls),
        ("joined-worker", Worker::Joined),
    ]
    .into_iter()
    .find(|(name, _)| fault == *name)
    .map(|(_, worker)| worker)
}

/// Holds an Open until the file `hold-open:` names exists, if it names one.
pub(super) fn hold_open() {
    hold_until(fault().strip_prefix("hold-open:").map(Path::new));
}

/// Holds a connection handling a frame while the file `hold-receive:` names
/// exists, if it names one.
pub(super) fn hold_receive() {
    hold_while(fault().strip_prefix("hold-receive:").map(Path::new));
}

/// Returns once there is no file at `path`, or at once without one; says
/// in the log that it waits.
fn hold_while(path: Option<&Path>) {
    let held = || path.is_some_and(Path::exists);
    if held() {
        tracing::info!("test hook: receive held");
    }
    while held() {
        // The pace of the look, never a deadline: the clock seam's rest.
        climon2_platform::clock::rest(Duration::from_millis(10));
    }
}

/// Returns once there is a file at `path`, or at once without one.
fn hold_until(path: Option<&Path>) {
    while path.is_some_and(|path| !path.exists()) {
        // The pace of the look, never a deadline: the clock seam's rest.
        climon2_platform::clock::rest(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An Open is held only while the file the fault names is missing:
    /// with no file named, or once it exists, it goes on (#1095).
    #[test]
    fn an_open_is_held_only_until_the_named_file_exists() {
        hold_until(None);
        let directory = tempfile::tempdir().unwrap();
        let release = directory.path().join("release");
        let held = {
            let release = release.clone();
            std::thread::spawn(move || hold_until(Some(&release)))
        };
        std::fs::write(&release, b"").unwrap();
        held.join().unwrap();
        hold_until(Some(&release));
    }

    /// A connection handling a frame is held only while the file the fault
    /// names exists: with no file named, or none there, it goes on (#2143).
    #[test]
    fn a_receive_is_held_only_while_the_named_file_exists() {
        hold_while(None);
        let directory = tempfile::tempdir().unwrap();
        let hold = directory.path().join("hold");
        hold_while(Some(&hold));
        std::fs::write(&hold, b"").unwrap();
        let held = {
            let hold = hold.clone();
            std::thread::spawn(move || hold_while(Some(&hold)))
        };
        std::fs::remove_file(&hold).unwrap();
        held.join().unwrap();
    }
}
