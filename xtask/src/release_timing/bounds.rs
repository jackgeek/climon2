//! Every real-time bound checked against a release archive, in one place
//! (#1820). Each was once a real-clock check in a test, taken out because
//! tests read no real clock; none here is looser than the check it
//! replaces. The test-build check of each stays in its suite, exact on a
//! hook clock.
//!
//! To add one: in the scenario, call
//! `climon2_test_term::release_timing::mark("<name>")` where the test read
//! the clock, at the start and at the end of what it timed, and add an
//! entry below naming the scenario, the two marks and the limits the test
//! held. A mark marked more than once is counted by number ([`At`]'s
//! `nth`), as for gaps between successive dials.

use super::{At, Bound, Scenario, UNIX, WINDOWS};
use std::time::Duration;

const fn secs(seconds: u64) -> Option<Duration> {
    Some(Duration::from_secs(seconds))
}

/// HOS-04's exit against a relay that never ends a stream
/// (`climon2-e2e/tests/hostile.rs`).
const HOSTILE_EXIT: Scenario = Scenario {
    package: "climon2-e2e",
    target: "hostile",
    test: "a_relay_that_never_ends_a_stream_fails_the_exit_naming_only_its_leave",
    systems: UNIX,
};

/// STR-06 on Windows (`climon2-cli/tests/streams_windows.rs`).
const TAKE_BACK_WINDOWS: Scenario = Scenario {
    package: "climon2-cli",
    target: "streams_windows",
    test: "str_06_a_local_client_always_takes_a_remote_session_back",
    systems: WINDOWS,
};

pub(crate) const BOUNDS: [Bound; 2] = [
    // Was `took >= 2 s` and `took < 5 s` in hostile.rs, from the exit key
    // to the monitor's exit (#1815 moved the test build's to the shutdown
    // hook clock).
    Bound {
        said: "HOS-04: with a 2 s shutdown deadline, a hub monitor whose relay never ends a \
               stream exits 2 s to 5 s after its exit is asked",
        scenario: HOSTILE_EXIT,
        from: At::first("hos-04 exit asked"),
        to: At::first("hos-04 exited"),
        at_least: secs(2),
        under: secs(5),
    },
    // Was `taken.elapsed() < 10 s` in streams_windows.rs, from the take
    // key to the attachment's own size on screen (#1796 left the test a
    // check that the link was not yet lost).
    Bound {
        said: "STR-06 (Windows): with the link silent, a local client takes a remote \
               session back in under 10 s",
        scenario: TAKE_BACK_WINDOWS,
        from: At::first("str-06 take sent"),
        to: At::first("str-06 taken"),
        at_least: None,
        under: secs(10),
    },
];
