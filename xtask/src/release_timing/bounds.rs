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
//! held. A mark marked more than once is counted by number
//! ([`At::Nth`]), as for gaps between successive dials, as the last before
//! the bound's end ([`At::Last`]), or pairwise with the end's
//! ([`At::Each`]), as for each call of a kind.
//!
//! A test that waited a while in real time, to hold that something did not
//! happen meanwhile, holds a mark with `release_timing::hold` instead, and
//! [`HOLDS`] says how long the suite holds it.

use super::{At, Bound, Build, Hold, Scenario, UNIX, WINDOWS};
use std::time::Duration;

const fn secs(seconds: u64) -> Option<Duration> {
    Some(Duration::from_secs(seconds))
}

const fn millis(millis: u64) -> Option<Duration> {
    Some(Duration::from_millis(millis))
}

/// A scenario of the CLI's Windows suite `target`, against the archive.
const fn windows(target: &'static str, test: &'static str) -> Scenario {
    Scenario {
        package: "climon2-cli",
        target,
        test,
        systems: WINDOWS,
        build: Build::Archive,
    }
}

/// HOS-04's exit against a relay that never ends a stream
/// (`climon2-e2e/tests/hostile.rs`).
const HOSTILE_EXIT: Scenario = Scenario {
    package: "climon2-e2e",
    target: "hostile",
    test: "a_relay_that_never_ends_a_stream_fails_the_exit_naming_only_its_leave",
    systems: UNIX,
    build: Build::Archive,
};

/// STR-06 on Windows (`climon2-cli/tests/streams_windows.rs`).
const TAKE_BACK_WINDOWS: Scenario = windows(
    "streams_windows",
    "str_06_a_local_client_always_takes_a_remote_session_back",
);

/// LOSS-01 on Windows (`climon2-cli/tests/loss_windows.rs`).
const SILENCE_WINDOWS: Scenario = windows(
    "loss_windows",
    "loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end",
);

/// LOSS-02 on Windows (`climon2-cli/tests/loss_windows.rs`).
const SUCCESSION_WINDOWS: Scenario = windows(
    "loss_windows",
    "loss_02_every_ending_leaves_each_session_to_its_succession",
);

/// LOSS-07's backoff on Windows (`climon2-cli/tests/loss_windows.rs`).
const BACKOFF_WINDOWS: Scenario = windows(
    "loss_windows",
    "loss_07_a_lost_relay_is_redialled_by_the_backoff_until_it_returns",
);

/// LOSS-07's minute on Windows (`climon2-cli/tests/loss_windows.rs`).
const REFUSING_WINDOWS: Scenario = windows(
    "loss_windows",
    "loss_07_a_refusing_relay_is_redialled_every_60_seconds",
);

/// LOG-06 on Windows (`climon2-cli/tests/records_windows.rs`).
const DIALS_LOGGED_WINDOWS: Scenario = windows(
    "records_windows",
    "log_06_the_hub_monitor_records_link_changes_not_every_dial",
);

/// ADV-06 on Windows (`climon2-cli/tests/limits_windows.rs`).
const NOT_SERVED_WINDOWS: Scenario = windows(
    "limits_windows",
    "adv_06_a_relay_with_more_sessions_than_it_may_advertise_says_so",
);

/// The leave policy's grace on Windows
/// (`climon2-cli/tests/sessions_windows.rs`).
const GRACE_WINDOWS: Scenario = windows(
    "sessions_windows",
    "a_client_ended_by_terminate_process_leaves_the_session_to_the_leave_policy",
);

/// LIB-05 (`climon2-e2e/tests/passive.rs`): the library host marks each
/// call (`climon2-fixtures/src/bin/library/script.rs`).
const STALLED_INSTANCE: Scenario = Scenario {
    package: "climon2-e2e",
    target: "passive",
    test: "installed_library_instance_stalled_by_its_daemon_never_stops_another",
    systems: UNIX,
    build: Build::Archive,
};

/// LIB-06 (`climon2-e2e/tests/instance.rs`): its stalled worker needs the
/// library's `stall-cleanup` hook, so it runs on the test build; the
/// library waits for its workers on the system's clock there too. The
/// library host marks the calls (`climon2-fixtures/src/bin/library/faults.rs`).
const STALLED_CLEANUP: Scenario = Scenario {
    package: "climon2-e2e",
    target: "instance",
    test: "installed_library_reports_stalled_worker_cleanup_as_incomplete_and_never_destroys",
    systems: UNIX,
    build: Build::Hooked,
};

/// What LOSS-07's backoff, with a 1 s start, a 4 s cap and no jitter,
/// holds of the gap between the proxy's `from`th and next accept, `wait`
/// seconds apart: no more than 50 ms sooner, and less than 3 s, a
/// Windows refusal's give-up, later. Was `gap + 50 ms >= wait` and `gap <
/// wait + 3 s` in loss_windows.rs (#1826 dropped them).
const fn backoff(said: &'static str, from: usize, wait: u64) -> Bound {
    Bound {
        said,
        scenario: BACKOFF_WINDOWS,
        from: At::Nth("proxy accepted", from),
        to: At::Nth("proxy accepted", from + 1),
        at_least: millis(wait * 1000 - 50),
        under: secs(wait + 3),
    }
}

/// What LIB-05 holds of each `call` of the library host: it returns in
/// under 1 s. Was `elapsed_us < PROMPT_US` in passive.rs (#1829 dropped
/// it), timed in the host around the call.
const fn prompt(said: &'static str, called: &'static str, returned: &'static str) -> Bound {
    Bound {
        said,
        scenario: STALLED_INSTANCE,
        from: At::Each(called),
        to: At::Each(returned),
        at_least: None,
        under: secs(1),
    }
}

/// The last moment each end of the Windows LOSS-02 link can have heard a
/// unit.
const EITHER_WAY_HEARD: &[At] = &[
    At::Last("loss took 0 to relay"),
    At::Last("loss took 0 to hub"),
];

pub(crate) const BOUNDS: [Bound; 16] = [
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
    // Was `noticed >= 15 s` in loss_windows.rs's `notices_silence`, from
    // when the proxy last took a chunk the end hears to the loss on its
    // screen (#1826 dropped it).
    Bound {
        said: "LOSS-01 (Windows): a hub monitor that hears nothing shows the loss no sooner \
               than 15 s after it can have heard its last unit",
        scenario: SILENCE_WINDOWS,
        from: At::Last("loss took 0 to hub"),
        to: At::first("loss-01 hub lost"),
        at_least: secs(15),
        under: None,
    },
    Bound {
        said: "LOSS-01 (Windows): a relay that hears nothing shows the loss no sooner than \
               15 s after it can have heard its last unit",
        scenario: SILENCE_WINDOWS,
        from: At::Last("loss took 1 to relay"),
        to: At::first("loss-01 relay lost"),
        at_least: secs(15),
        under: None,
    },
    // Either end may notice first: once the hub monitor has, it closes the
    // connection and the relay shows the loss. So from the earlier of the
    // two ways' last chunks.
    Bound {
        said: "LOSS-02 (Windows): with the link cut both ways, the relay shows the loss no \
               sooner than 15 s after either end can have heard its last unit",
        scenario: SUCCESSION_WINDOWS,
        from: At::Earliest(EITHER_WAY_HEARD),
        to: At::first("loss-02 relay lost"),
        at_least: secs(15),
        under: None,
    },
    backoff(
        "LOSS-07 (Windows): the second redial comes 2 s after the first",
        2,
        2,
    ),
    backoff(
        "LOSS-07 (Windows): the third redial comes 4 s after the second",
        3,
        4,
    ),
    backoff(
        "LOSS-07 (Windows): the fourth redial comes 4 s after the third",
        4,
        4,
    ),
    backoff(
        "LOSS-07 (Windows): the fifth redial comes 4 s after the fourth",
        5,
        4,
    ),
    // Was `waited >= 60 s` in loss_windows.rs, from the stand-in's busy
    // close to the proxy's fourth accept (#1826 dropped it).
    Bound {
        said: "LOSS-07 (Windows): a relay that refused as busy is dialled again no sooner \
               than 60 s later",
        scenario: REFUSING_WINDOWS,
        from: At::first("loss-07 refused as busy"),
        to: At::Nth("proxy accepted", 4),
        at_least: secs(60),
        under: None,
    },
    // Was `killed.elapsed() >= GRACE` in sessions_windows.rs, from just
    // before the client was ended to the job's end (#1826 dropped it).
    Bound {
        said: "Leave policy (Windows): a session whose client was ended ends its job no \
               sooner than the 5 s hang-up grace",
        scenario: GRACE_WINDOWS,
        from: At::first("sessions client ended"),
        to: At::first("sessions job ended"),
        at_least: secs(5),
        under: None,
    },
    prompt(
        "LIB-05: a stalled instance's or a live one's submit returns in under 1 s",
        "library submit called",
        "library submit returned",
    ),
    prompt(
        "LIB-05: each drain returns in under 1 s",
        "library drain called",
        "library drain returned",
    ),
    prompt(
        "LIB-05: each delivery's release returns in under 1 s",
        "library release called",
        "library release returned",
    ),
    prompt(
        "LIB-05: a stalled instance's snapshot returns in under 1 s",
        "library snapshot called",
        "library snapshot returned",
    ),
    // Was `elapsed_ms >= 200` in instance.rs, the host timing `run` and
    // `destroy` together (#1829 dropped it).
    Bound {
        said: "LIB-06: with a 200 ms cleanup limit, run waits for a stalled worker's \
               cleanup at least that long",
        scenario: STALLED_CLEANUP,
        from: At::first("library workers run called"),
        to: At::first("library workers destroyed"),
        at_least: millis(200),
        under: None,
    },
];

/// Waits in real time a test once slept through, to hold that something
/// did not happen meanwhile.
pub(crate) const HOLDS: [Hold; 2] = [
    // Was `thread::sleep(8 s)` in records_windows.rs, before the relay
    // starts again: three refused dials take that long on Windows (#1826
    // dropped it).
    Hold {
        said: "LOG-06 (Windows): an archive's hub monitor logs only the first of the \
               dials that fail over 8 s",
        scenario: DIALS_LOGGED_WINDOWS,
        mark: "log-06 dials failing",
        time: Duration::from_secs(8),
    },
    // Was `thread::sleep(2 s)` in limits_windows.rs, before the relay's
    // screen is read (#1826 dropped it).
    Hold {
        said: "ADV-06 (Windows): an archive's relay says nothing of sessions not served \
               2 s after the hub monitor lists them all",
        scenario: NOT_SERVED_WINDOWS,
        mark: "adv-06 listed",
        time: Duration::from_secs(2),
    },
];
