//! The `presentation` seam on Unix (#37, #515): the local time follows `TZ`,
//! and the width is the standard output terminal's, read by a child of this
//! test binary on a pseudoterminal of the width under test.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_platform::presentation;
use std::{
    fs::File,
    os::fd::{AsRawFd, FromRawFd},
    process::{Command, Stdio},
};

const FIXTURE: &str = "CLIMON2_PRESENTATION_FIXTURE";

#[test]
#[ignore = "owned subprocess fixture"]
fn owned_presentation_fixture() {
    match std::env::var(FIXTURE).unwrap().as_str() {
        "datetime" => {
            let created = "2026-01-02T20:30:00.000Z".parse().unwrap();
            eprintln!("result={}", presentation::local_datetime(&created).unwrap());
        }
        "columns" => eprintln!("result={}", presentation::columns()),
        "offset" => {
            // 2026-07-01T12:00:00Z and 2026-01-01T12:00:00Z.
            let (summer, winter) = (1_782_907_200, 1_767_268_800);
            let summer = presentation::utc_offset(summer);
            // Past what time_t holds, and past what a calendar can say.
            let beyond = [u64::MAX, i64::MAX as u64].map(presentation::utc_offset);
            eprintln!(
                "result={summer} {} {} {}",
                presentation::utc_offset(winter),
                beyond[0],
                beyond[1]
            );
        }
        mode => panic!("unknown presentation fixture {mode}"),
    }
}

fn fixture(mode: &str, configure: impl FnOnce(&mut Command)) -> String {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(fixture::fixture_args("owned_presentation_fixture"))
        .env(FIXTURE, mode)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    configure(&mut command);
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    stderr
        .lines()
        .find_map(|line| line.strip_prefix("result="))
        .unwrap_or_else(|| panic!("fixture reported no result: {stderr}"))
        .to_owned()
}

fn pty_with_columns(columns: u16) -> (File, File) {
    let (mut master, mut slave) = (-1, -1);
    let _allocation = climon2_platform::pty::allocation().unwrap();
    assert_eq!(
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        },
        0
    );
    let (master, slave) = unsafe { (File::from_raw_fd(master), File::from_raw_fd(slave)) };
    let size = libc::winsize {
        ws_row: 24,
        ws_col: columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    assert_eq!(
        unsafe { libc::ioctl(slave.as_raw_fd(), libc::TIOCSWINSZ, &size) },
        0
    );
    (master, slave)
}

fn columns_on_terminal(columns: u16) -> String {
    let (_master, slave) = pty_with_columns(columns);
    fixture("columns", |command| {
        command.stdout(slave);
    })
}

/// #37: CREATED renders in the process's local timezone, not UTC.
#[test]
fn issue37_created_time_uses_the_subprocess_local_timezone() {
    let local = |zone: &str| {
        fixture("datetime", |command| {
            command.env("TZ", zone);
        })
    };
    assert_eq!(local("UTC"), "2026-01-02 20:30:00");
    assert_eq!(local("Asia/Tokyo"), "2026-01-03 05:30:00");
}

/// #515 (LOG-02): the relay's events pane shows local time, so the offset
/// from UTC is the system's at each instant, summer time included.
#[test]
fn the_offset_from_utc_is_the_subprocess_local_timezones_at_each_instant() {
    let offsets = |zone: &str| {
        fixture("offset", |command| {
            command.env("TZ", zone);
        })
    };
    assert_eq!(offsets("UTC"), "0 0 0 0");
    assert_eq!(
        offsets("Asia/Tokyo"),
        "32400 32400 0 0",
        "UTC beyond its range"
    );
    assert_eq!(offsets("Europe/London"), "3600 0 0 0");
    assert_eq!(offsets("America/New_York"), "-14400 -18000 0 0");
}

/// #37: table width follows the real stdout terminal; zero-width or redirected stdout is 80.
#[test]
fn issue37_table_width_follows_real_stdout_terminal_with_80_fallback() {
    assert_eq!(columns_on_terminal(132), "132");
    assert_eq!(columns_on_terminal(0), "80");
    assert_eq!(fixture("columns", |_| ()), "80");
}
