//! The `presentation` seam (#37, #316, #515): what every platform does
//! alike. How each finds the local time and the terminal's width is in
//! `presentation_unix.rs` and `presentation_windows.rs`.

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_platform::presentation;
use std::process::{Command, Stdio};
use time::{OffsetDateTime, format_description::well_known::Rfc3339, macros};

const ROLE: &str = "presentation_columns_role";

/// The role a test starts this binary in: it says on stderr how many
/// columns `list`'s table may use.
#[test]
#[ignore = "started by the tests of this file"]
fn presentation_columns_role() {
    eprintln!("columns={}", presentation::columns());
}

/// Output that goes to no terminal gets a table 80 columns wide.
#[test]
fn output_to_no_terminal_is_80_columns_wide() {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args(ROLE))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let stderr = String::from_utf8(output.stderr).unwrap();
    let columns = stderr
        .lines()
        .find_map(|line| line.strip_prefix("columns="));
    assert_eq!(columns, Some("80"), "{stderr}");
}

/// A shown time is the instant moved by the offset from UTC the system
/// gives for it, written `YYYY-MM-DD HH:MM:SS`, in winter and in summer.
#[test]
fn a_shown_time_is_the_instant_moved_by_its_offset_from_utc() {
    for instant in ["2026-01-02T20:30:00.000Z", "2026-07-02T05:04:03.000Z"] {
        let at = OffsetDateTime::parse(instant, &Rfc3339).unwrap();
        let offset = presentation::utc_offset(u64::try_from(at.unix_timestamp()).unwrap());
        let expected = (at + time::Duration::seconds(offset))
            .format(macros::format_description!(
                "[year]-[month]-[day] [hour]:[minute]:[second]"
            ))
            .unwrap();
        let shown = presentation::local_datetime(&instant.parse().unwrap()).unwrap();
        assert_eq!(shown, expected, "{instant}");
    }
}

/// An instant past what the system or a calendar can say is shown in UTC.
#[test]
fn an_instant_beyond_the_calendar_has_no_offset_from_utc() {
    assert_eq!(presentation::utc_offset(u64::MAX), 0);
    assert_eq!(presentation::utc_offset(i64::MAX as u64), 0);
}
