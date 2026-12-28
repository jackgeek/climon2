//! #316: how `list` shows a creation time and how wide its table may be, on
//! Windows.
#![cfg(windows)]
use climon2_platform::presentation;
use climon2_test_term::{Terminal, give_up::wait_for};
use portable_pty::CommandBuilder;
use std::{env, fs, path::PathBuf, process::Command};

const ROLE: &str = "presentation_console_role";
const REPORT: &str = "CLIMON2_PRESENTATION_REPORT";

/// A winter and a summer instant, so a daylight-saving zone shows both
/// offsets.
const INSTANTS: [&str; 2] = ["2026-01-02T20:30:00.000Z", "2026-07-02T05:04:03.000Z"];

/// The local times Windows itself gives for the instants, as .NET reads them.
fn local_by_dotnet() -> Vec<String> {
    let output = Command::new("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!(
            "'{}', '{}' | ForEach-Object {{ [DateTimeOffset]::Parse($_).ToLocalTime().ToString('yyyy-MM-dd HH:mm:ss') }}",
            INSTANTS[0], INSTANTS[1]
        ))
        .env_remove("PSModulePath")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_creation_time_is_shown_in_the_systems_local_time() {
    let shown: Vec<_> = INSTANTS
        .iter()
        .map(|instant| presentation::local_datetime(&instant.parse().unwrap()).unwrap())
        .collect();
    assert_eq!(shown, local_by_dotnet());
}

/// Under `cargo test` stdout is a pipe, not a console.
#[test]
fn redirected_output_is_80_columns_wide() {
    assert_eq!(presentation::columns(), 80);
}

/// The role a test hosts this binary in on a console: it writes to a file
/// how many columns `list`'s table may use there.
#[test]
#[ignore = "hosted by the tests of this file"]
fn presentation_console_role() {
    let report = PathBuf::from(env::var_os(REPORT).expect("a report path"));
    // Written whole, then named, so the test never reads half of it.
    let part = report.with_extension("part");
    fs::write(&part, presentation::columns().to_string()).unwrap();
    fs::rename(part, report).unwrap();
}

/// #1583: on a real console, of the pinned ConPTY, the table is as wide as
/// the console's window.
#[test]
fn a_table_on_a_console_is_as_wide_as_its_window() {
    for width in [132, 57] {
        let folder = tempfile::tempdir().unwrap();
        let report = folder.path().join("report");
        let mut command = CommandBuilder::new(env::current_exe().unwrap());
        command.args(climon2_test_term::fixture_args(ROLE));
        command.env(REPORT, &report);
        let _console = Terminal::spawn(command, 24, width).unwrap();
        let columns = wait_for("the role's report", || fs::read_to_string(&report).ok());
        assert_eq!(columns, width.to_string());
    }
}
