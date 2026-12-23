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

/// A scenario of the end-to-end suite `target`, against the archive.
const fn e2e(target: &'static str, test: &'static str) -> Scenario {
    Scenario {
        package: "climon2-e2e",
        target,
        test,
        systems: UNIX,
        build: Build::Archive,
    }
}

/// A hold of `time` at `mark` in `scenario`, counted from the hold.
const fn hold(said: &'static str, scenario: Scenario, mark: &'static str, time: Duration) -> Hold {
    Hold {
        said,
        scenario,
        mark,
        since: None,
        time,
    }
}

/// What a scenario holds of a quiet window #1835 dropped: nothing happens
/// in the 2 s it waits at `mark` (was `thread::sleep(QUIET)` or
/// `thread::sleep(2 s)`).
const fn quiet(said: &'static str, scenario: Scenario, mark: &'static str) -> Hold {
    hold(said, scenario, mark, Duration::from_secs(2))
}

/// What LOSS-01, LOSS-02 and LOSS-06 hold against a Unix archive: an end
/// shows the loss no sooner than 15 s after it can have heard its last
/// unit, the last chunk the proxy took on `from`'s way, up to `to`. Was
/// `noticed >= 15 s` in loss.rs's `notices_silence_after` (#1835 dropped
/// it).
const fn silence(said: &'static str, scenario: Scenario, from: At, to: At) -> Bound {
    Bound {
        said,
        scenario,
        from,
        to,
        at_least: secs(15),
        under: None,
    }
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

/// LIM-01's restoration deadlines, whose fake daemon paces its records.
const RESTORATION_DEADLINES: Scenario = e2e(
    "limits",
    "installed_library_bounds_a_restoration_by_its_stall_and_total_deadlines",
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

/// LOSS-01 on Unix (`climon2-e2e/tests/loss.rs`).
const SILENCE: Scenario = e2e(
    "loss",
    "loss_01_a_link_silent_one_way_is_lost_within_15_seconds_by_either_end",
);
/// LOSS-02 on Unix.
const SUCCESSION: Scenario = e2e(
    "loss",
    "loss_02_every_ending_leaves_each_session_to_its_succession",
);
/// LOSS-06 on Unix, two gaps.
const TAKEN_BACK: Scenario = e2e(
    "loss",
    "loss_06_only_the_selected_session_is_taken_back_whoever_took_it",
);
/// LOSS-06 on Unix, one gap.
const RECOVERS_PASSIVELY: Scenario = e2e(
    "loss",
    "loss_06_a_session_not_controlled_at_the_drop_recovers_passively",
);
/// The host-stall scenario (`climon2-e2e/tests/monitor.rs`).
const HOST_STALL: Scenario = e2e(
    "monitor",
    "a_host_that_stops_reading_stalls_only_its_own_output",
);
/// LIM-06 (`climon2-e2e/tests/monitor.rs`).
const FRAME_RATE: Scenario = e2e(
    "monitor",
    "rendering_keeps_to_its_frame_rate_while_input_the_large_drawer_and_exit_respond",
);
/// STO-04 (`climon2-e2e/tests/forget.rs`), two quiet windows.
const FORGOTTEN_UNREACHABLE: Scenario = e2e(
    "forget",
    "sto_04_a_relay_forgotten_while_unreachable_keeps_a_stale_entry",
);

/// LIM-11's stream without credit (`climon2-e2e/tests/relay_limits.rs`).
const STARVED: Scenario = e2e(
    "relay_limits",
    "lim_11_a_stream_without_credit_is_left_and_its_session_runs_on",
);

/// LIM-11's stream without credit on Windows
/// (`climon2-cli/tests/limits_windows.rs`).
const STARVED_WINDOWS: Scenario = windows(
    "limits_windows",
    "lim_11_a_stream_without_credit_is_left_and_its_session_runs_on",
);

pub(crate) const BOUNDS: [Bound; 30] = [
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
    silence(
        "LOSS-01: a hub monitor that hears nothing shows the loss no sooner than 15 s after \
         it can have heard its last unit",
        SILENCE,
        At::Last("loss took 0 to hub"),
        At::first("loss-01 hub lost"),
    ),
    silence(
        "LOSS-01: a relay that hears nothing shows the loss no sooner than 15 s after it can \
         have heard its last unit",
        SILENCE,
        At::Last("loss took 1 to relay"),
        At::first("loss-01 relay lost"),
    ),
    // Either end may notice first, so from the earlier of the two ways'
    // last chunks, as on Windows.
    silence(
        "LOSS-02: with the link cut both ways, the relay shows the loss no sooner than 15 s \
         after either end can have heard its last unit",
        SUCCESSION,
        At::Earliest(EITHER_WAY_HEARD),
        At::first("loss-02 relay lost"),
    ),
    silence(
        "LOSS-06: in the first gap the hub monitor shows the loss no sooner than 15 s after \
         it can have heard its last unit",
        TAKEN_BACK,
        At::Last("loss took 0 to hub"),
        At::Nth("loss gap hub lost", 1),
    ),
    silence(
        "LOSS-06: in the second gap the hub monitor shows the loss no sooner than 15 s after \
         it can have heard its last unit",
        TAKEN_BACK,
        At::Last("loss took 1 to hub"),
        At::Nth("loss gap hub lost", 2),
    ),
    silence(
        "LOSS-06: a hub monitor that never had control shows the loss no sooner than 15 s \
         after it can have heard its last unit",
        RECOVERS_PASSIVELY,
        At::Last("loss took 0 to hub"),
        At::first("loss gap hub lost"),
    ),
    // Was `took < 17 s` in monitor.rs, from the exit keys to the exit
    // (#1835 dropped it).
    Bound {
        said: "Exit: a stuck session cannot hold the monitor's exit 17 s",
        scenario: e2e(
            "monitor",
            "a_stuck_session_cannot_hold_exit_beyond_the_operation_deadline",
        ),
        from: At::first("stuck exit asked"),
        to: At::first("stuck exited"),
        at_least: None,
        under: secs(17),
    },
    // Was `took >= 4 s` in monitor.rs, from the exit key to the fail-stop
    // (#1835 dropped it).
    Bound {
        said: "Exit: a stalled Leave fail-stops no sooner than its 4 s deadline",
        scenario: e2e(
            "monitor",
            "a_stalled_leave_fail_stops_at_the_deadline_however_often_exit_is_repeated",
        ),
        from: At::first("stalled leave exit asked"),
        to: At::first("stalled leave exited"),
        at_least: secs(4),
        under: None,
    },
    // Was `after - before <= floor(elapsed * 5) + 1` and `>= 2` over a 2 s
    // sleep in monitor.rs (#1835 dropped it). The scenario counts over a
    // 2 s hold and asserts at most 11 and at least 2: for any count taking
    // 2 s to under 2.2 s, the old limit was 11 too.
    Bound {
        said: "LIM-06: at 5 frames a second, the frames are counted over 2 s to under 2.2 s, \
               so 11 frames at most",
        scenario: FRAME_RATE,
        from: At::first("lim-06 counting"),
        to: At::first("lim-06 counted"),
        at_least: secs(2),
        under: millis(2200),
    },
    // Was `exiting.elapsed() < 10 s` in monitor.rs (#1835 dropped it).
    Bound {
        said: "Host stall: a monitor whose host stopped reading exits in under 10 s",
        scenario: HOST_STALL,
        from: At::first("stall exit asked"),
        to: At::first("stall exited"),
        at_least: None,
        under: secs(10),
    },
    // Was `started.elapsed() >= 5 s` in packaged.rs, from before the
    // client was killed to the clean package (#1835 dropped it).
    Bound {
        said: "Leave policy: a killed installed client's session is cleaned up no sooner than \
               the 5 s hang-up grace",
        scenario: e2e(
            "packaged",
            "killed_installed_client_uses_daemon_leave_policy_and_leaves_nothing",
        ),
        from: At::first("packaged client to be killed"),
        to: At::first("packaged cleaned up"),
        at_least: secs(5),
        under: None,
    },
    // Was `asked.elapsed() >= 1.5 s` in relay_limits.rs, from the
    // stand-in's ask to open the stream to its Stream ended (#1797 moved
    // the test build's to the relay's still clock).
    Bound {
        said: "LIM-11: with a 2 s delivery stall deadline, a stream without credit falls \
               behind no sooner than 1.5 s after it was asked for",
        scenario: STARVED,
        from: At::first("lim-11 asked"),
        to: At::first("lim-11 ended"),
        at_least: millis(1500),
        under: None,
    },
    // Was `heard.after >= 1.5 s` in limits_windows.rs, from the stream's
    // Opened to its Stream ended as the reader timed them (#1797 moved the
    // test build's to the relay's still clock).
    Bound {
        said: "LIM-11 (Windows): with a 2 s delivery stall deadline, a stream without \
               credit falls behind no sooner than 1.5 s after it opened",
        scenario: STARVED_WINDOWS,
        from: At::first("lim-11 opened"),
        to: At::first("lim-11 ended"),
        at_least: millis(1500),
        under: None,
    },
    // Was `taken.elapsed() < 10 s` in streams.rs (#1835 dropped it).
    Bound {
        said: "STR-06: with the link silent, a local client takes a remote session back in \
               under 10 s",
        scenario: e2e(
            "streams",
            "str_06_a_local_client_always_takes_a_remote_session_back",
        ),
        from: At::first("str-06 take sent"),
        to: At::first("str-06 taken"),
        at_least: None,
        under: secs(10),
    },
];

/// Waits in real time a test once slept through, to hold that something
/// did not happen meanwhile.
pub(crate) const HOLDS: [Hold; 17] = [
    // Was `thread::sleep(8 s)` in records_windows.rs, before the relay
    // starts again: three refused dials take that long on Windows (#1826
    // dropped it).
    Hold {
        said: "LOG-06 (Windows): an archive's hub monitor logs only the first of the \
               dials that fail over 8 s",
        scenario: DIALS_LOGGED_WINDOWS,
        mark: "log-06 dials failing",
        since: None,
        time: Duration::from_secs(8),
    },
    // Was `thread::sleep(2 s)` in limits_windows.rs, before the relay's
    // screen is read (#1826 dropped it).
    Hold {
        said: "ADV-06 (Windows): an archive's relay says nothing of sessions not served \
               2 s after the hub monitor lists them all",
        scenario: NOT_SERVED_WINDOWS,
        mark: "adv-06 listed",
        since: None,
        time: Duration::from_secs(2),
    },
    // Was `thread::sleep(2 s)` in relay_limits.rs, before the relay's
    // screen is read (#1797 dropped it).
    hold(
        "ADV-06: an archive's relay says nothing of sessions not served 2 s after the hub \
         monitor lists them all",
        e2e(
            "relay_limits",
            "adv_06_a_relay_with_more_sessions_than_it_may_advertise_says_so",
        ),
        "adv-06 all listed",
        Duration::from_secs(2),
    ),
    // Was `thread::sleep(4 s)` then `accepted == 3` in loss.rs (#1835).
    hold(
        "LOSS-07: a relay that refused as busy is not redialled on the backoff within 4 s",
        e2e(
            "loss",
            "loss_07_a_refusing_relay_is_redialled_every_60_seconds",
        ),
        "loss-07 refused",
        Duration::from_secs(4),
    ),
    // Was `thread::sleep((2 * deadline) - stalled.elapsed())` in
    // monitor.rs: 4 s from the stall to the exit key (#1835).
    Hold {
        said: "Host stall: the host stays stalled 4 s, twice the deadlines, before the exit",
        scenario: HOST_STALL,
        mark: "stall exit",
        since: Some("stall began"),
        time: Duration::from_secs(4),
    },
    // The 2 s LIM-06 counts frames over (#1835; its bound is above).
    hold(
        "LIM-06: frames are counted over 2 s",
        FRAME_RATE,
        "lim-06 counting",
        Duration::from_secs(2),
    ),
    quiet(
        "STO-03: a forgotten hub monitor does not redial within 2 s, before it exits",
        e2e(
            "forget",
            "sto_03_a_forgotten_hub_monitor_stops_redialling_and_pairs_again_with_a_pin",
        ),
        "sto-03 quiet",
    ),
    quiet(
        "STO-03: a hub monitor forgotten offline does not redial within 2 s",
        e2e(
            "forget",
            "sto_03_a_hub_monitor_forgotten_offline_learns_it_on_its_next_dial",
        ),
        "sto-03 offline quiet",
    ),
    quiet(
        "STO-04: a relay forgotten while unreachable is not dialled within 2 s",
        FORGOTTEN_UNREACHABLE,
        "sto-04 unreachable quiet",
    ),
    quiet(
        "STO-04: a monitor started after its relay was forgotten does not dial it within 2 s",
        FORGOTTEN_UNREACHABLE,
        "sto-04 other quiet",
    ),
    quiet(
        "SEC-09: a forgotten thief's monitor links nothing within 2 s",
        e2e(
            "forget",
            "sec_09_a_stolen_invitation_pairs_once_and_a_forgotten_thief_links_nothing",
        ),
        "sec-09 quiet",
    ),
    quiet(
        "AUTH-05: a disconnected relay is not redialled within 2 s of the monitor's start",
        e2e(
            "authority",
            "auth_05_a_disconnected_relay_stays_disconnected_until_reconnected",
        ),
        "auth-05 quiet",
    ),
    // Was `thread::sleep(1.4 s)` and `dials >= 4` in records.rs (#1835).
    hold(
        "LOG-06: with a 200/400 ms backoff, four dials have failed within 1.4 s",
        e2e(
            "records",
            "log_06_the_hub_monitor_records_link_changes_not_every_dial",
        ),
        "log-06 redials failing",
        Duration::from_millis(1400),
    ),
    // Was `thread::sleep(3 s)` then `refused == 1` in revisions.rs (#1835).
    hold(
        "REV-02: an incompatible relay is not redialled within 3 s of its refusal",
        e2e(
            "revisions",
            "rev_02_an_incompatible_relays_rows_say_upgrade_in_the_hub_monitor",
        ),
        "rev-02 refused",
        Duration::from_secs(3),
    ),
    // Was `thread::sleep(6 s)` then the listing in remote.rs (#1835).
    hold(
        "ADV-04: a stopped daemon's session is still listed 6 s on",
        e2e(
            "remote",
            "adv_04_only_proof_withdraws_a_session_and_a_reconnect_takes_a_fresh_snapshot",
        ),
        "adv-04 stopped",
        Duration::from_secs(6),
    ),
    // Was the fake daemon's `pause_ms` of 250 and of 4,000 in limits.rs:
    // a test build's library now stands its clock still and the daemon
    // moves it on (#1798).
    hold(
        "LIM-01: the fake daemon pauses 250 ms after each paced Display of a restoration",
        RESTORATION_DEADLINES,
        "lim-01 paced",
        Duration::from_millis(250),
    ),
    hold(
        "LIM-01: the fake daemon pauses 4 s before each later Title changed",
        RESTORATION_DEADLINES,
        "lim-01 later",
        Duration::from_secs(4),
    ),
];
