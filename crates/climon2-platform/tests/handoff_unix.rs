//! The hand-off on Unix: the program runs in the very process that handed
//! off, with the descriptor limit that process had before it raised it
//! (#1256), and a limit that cannot be put back stops the hand-off. The
//! process that hands off is a child of the test: its own test binary,
//! started by a shell that sets its limits. The program handed to is a
//! shell that prints its process ID and its limits, as its `ulimit` says.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_platform::{descriptor_limit, handoff};
use std::process::{Command, Output, Stdio};

/// What the fixture raises its limit to before it hands off, if set.
const NEEDED: &str = "CLIMON2_HANDOFF_NEEDED";
/// The soft and hard limit the fixture then lowers itself to, if set.
const LOWERED: &str = "CLIMON2_HANDOFF_LOWERED";

/// A shell that prints `words`, where `$$` is its process ID, and its soft
/// and hard limit.
fn shell(words: &str) -> Command {
    let mut command = Command::new("/bin/sh");
    command.args(["-c", &format!("echo {words} $(ulimit -Sn) $(ulimit -Hn)")]);
    command
}

/// Sets this process's soft and hard limit to `limit`.
fn lower(limit: u64) {
    let limit = libc::rlimit {
        rlim_cur: limit,
        rlim_max: limit,
    };
    // SAFETY: setrlimit only reads `limit`.
    assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) }, 0);
}

/// Says its process ID, raises and lowers its limit as its variables say,
/// showing what a program it starts inherits after each, and hands off to
/// a shell. Runs on only when the hand-off returns, and says why it did.
#[test]
#[ignore = "owned subprocess fixture"]
fn handing_fixture() {
    println!("\nfixture {}", std::process::id());
    if let Ok(needed) = std::env::var(NEEDED) {
        descriptor_limit::raise(needed.parse().unwrap());
        assert!(shell("raised").status().unwrap().success());
    }
    if let Ok(lowered) = std::env::var(LOWERED) {
        lower(lowered.parse().unwrap());
        assert!(shell("lowered").status().unwrap().success());
    }
    let error = handoff::replace(shell("program $$"));
    println!("returned {:?}", error.kind());
}

/// The fixture, started with the limits `soft` and `hard` and with
/// `variables`: its process ID as the test started it, how it ended, and
/// each line it and its programs said.
fn handed(soft: u64, hard: u64, variables: &[(&str, &str)]) -> (u32, Output, Vec<String>) {
    let child = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!(
            r#"ulimit -Sn {soft} && ulimit -Hn {hard} && exec "$0" "$@""#
        ))
        .arg(std::env::current_exe().unwrap())
        .args(fixture::fixture_args("handing_fixture"))
        .envs(variables.iter().copied())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let id = child.id();
    let output = child.wait_with_output().unwrap();
    let text = String::from_utf8(output.stdout.clone()).unwrap();
    let said = ["fixture ", "raised ", "lowered ", "program ", "returned "];
    let lines = text
        .lines()
        .filter(|line| said.iter().any(|word| line.starts_with(word)))
        .map(str::to_owned)
        .collect();
    (id, output, lines)
}

/// The program is the process the test started and the fixture ran in: it
/// was replaced, not joined by a child, and nothing of the fixture runs
/// after it.
#[test]
fn the_program_runs_in_the_process_that_handed_off() {
    let (id, output, lines) = handed(100, 600, &[]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        lines,
        [format!("fixture {id}"), format!("program {id} 100 600")]
    );
}

/// #1256: the program has the limit the process had before it raised it,
/// not the raised one a program started before the hand-off inherited.
#[test]
fn issue1256_a_raised_limit_is_put_back_for_the_program() {
    let (id, output, lines) = handed(100, 600, &[(NEEDED, "300")]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        lines,
        [
            format!("fixture {id}"),
            "raised 300 600".to_owned(),
            format!("program {id} 100 600")
        ]
    );
}

/// A process whose hard limit fell below the limit it first had cannot put
/// that limit back. The hand-off returns why, and the program never runs
/// with a limit that is not the user's own.
#[test]
fn a_limit_that_cannot_be_put_back_stops_the_hand_off() {
    let (id, output, lines) = handed(100, 600, &[(NEEDED, "300"), (LOWERED, "50")]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        lines,
        [
            format!("fixture {id}"),
            "raised 300 600".to_owned(),
            "lowered 50 50".to_owned(),
            "returned InvalidInput".to_owned()
        ]
    );
}
