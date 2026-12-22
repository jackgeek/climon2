//! The hand-off's contract on every platform (ADR 0003): the process the
//! caller was ends with the program's status and the caller never runs
//! again, and a hand-off that cannot be made returns why to a caller that
//! runs on. A process that waits through console events, as `c2 kill` does
//! for its client, runs on and gets its program's status. The process that
//! hands off is a child of the test: its own test binary, playing a role.

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_platform::handoff;
use std::{
    env,
    path::Path,
    process::{Command, Output},
};

const ROLE: &str = "CLIMON2_HANDOFF_ROLE";
const FOLDER: &str = "CLIMON2_HANDOFF_FOLDER";

/// This test binary, playing `role`.
fn role(role: &str, folder: &Path) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(fixture::fixture_args("handing_fixture"))
        .env(ROLE, role)
        .env(FOLDER, folder);
    command
}

/// What the hand-off returned to a caller that runs on.
const RETURNED: &str = "the hand-off returned";

/// Plays the role a test gave this process.
#[test]
#[ignore = "owned subprocess fixture"]
fn handing_fixture() {
    let folder = env::var_os(FOLDER).expect("a folder");
    let folder = Path::new(&folder);
    let error = match env::var(ROLE).expect("a role").as_str() {
        "ended" => std::process::exit(7),
        "hands off" => handoff::replace(role("ended", folder)),
        "hands off to no program" => handoff::replace(Command::new(folder.join("no-such-program"))),
        "waits through console events" => waits_through_console_events(folder),
        other => panic!("unknown role {other:?}"),
    };
    println!("\n{RETURNED} {:?}", error.kind());
}

/// Waits through console events, then runs a program and waits for it, as
/// `c2 kill` waits for its client; exits with the program's status.
fn waits_through_console_events(folder: &Path) -> ! {
    handoff::wait_through_console_events().unwrap();
    let status = role("ended", folder).status().unwrap();
    std::process::exit(status.code().unwrap() + 1)
}

/// How a child playing `played` ended, and what it printed.
fn played(played: &str) -> (Output, String) {
    let folder = tempfile::tempdir().unwrap();
    let output = role(played, folder.path()).output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    (output, text)
}

#[test]
fn the_process_ends_with_the_programs_status_and_the_caller_never_runs_again() {
    let (output, text) = played("hands off");
    assert_eq!(output.status.code(), Some(7), "{output:?}");
    assert!(!text.contains(RETURNED), "{text}");
}

#[test]
fn a_program_that_cannot_start_is_the_reason_returned_to_a_caller_that_runs_on() {
    let (output, text) = played("hands off to no program");
    assert!(output.status.success(), "{output:?}");
    assert!(text.contains(&format!("{RETURNED} NotFound")), "{text}");
}

#[test]
fn a_process_that_waits_through_console_events_runs_on_with_its_programs_status() {
    let (output, text) = played("waits through console events");
    assert_eq!(output.status.code(), Some(8), "{output:?}");
    assert!(!text.contains(RETURNED), "{text}");
}
