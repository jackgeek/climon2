//! The `enclosing` seam (#681): whether a process runs inside the session
//! its environment names. What every platform does alike; how each asks
//! whether a terminal is its own is in `enclosing_unix.rs` and
//! `enclosing_windows.rs`.

use climon2_core::enclosing::{DEPTH_VARIABLE, ID_VARIABLE, SessionTerminal, TERMINAL_VARIABLE};
use climon2_platform::enclosing;
use std::ffi::OsString;

const ID: &str = "0d5c0000-0000-4000-8000-000000000001";

/// An environment naming session [`ID`] at depth 2, with `terminal`.
fn naming(terminal: SessionTerminal) -> Vec<(OsString, OsString)> {
    [
        (ID_VARIABLE, ID.to_owned()),
        (DEPTH_VARIABLE, "2".to_owned()),
        (TERMINAL_VARIABLE, terminal.to_string()),
    ]
    .map(|(name, value)| (name.into(), value.into()))
    .to_vec()
}

/// A daemon names its session's terminal by itself and the device it gives.
#[test]
fn a_daemon_names_itself_and_the_device_it_gives() {
    for device in [0, 7] {
        let named = enclosing::terminal(device).unwrap();
        assert_eq!(named.daemon_pid, std::process::id());
        assert_eq!(named.device, device);
    }
}

/// An environment that names no session is inside none.
#[test]
fn an_environment_naming_no_session_is_inside_none() {
    assert_eq!(enclosing::within(&[]), None);
}

/// Once its daemon has ended, the system gives the daemon's PID to a later
/// process: that one, though it runs, did not make the terminal.
#[test]
fn a_terminal_whose_daemon_has_ended_is_no_ones() {
    let this = enclosing::terminal(0).unwrap();
    for daemon_started in [this.daemon_started - 1, this.daemon_started + 1] {
        let ended = SessionTerminal {
            daemon_started,
            ..this
        };
        assert_eq!(enclosing::within(&naming(ended)), None);
    }
}
