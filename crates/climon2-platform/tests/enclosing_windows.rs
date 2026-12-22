//! The `enclosing` seam on Windows (#681), on real consoles. A console has
//! no name to compare, but it lists the processes attached to it: a process
//! is on its session's console when a child of the session's daemon is
//! attached to its own. Each test stands in for a session's daemon, or names
//! another process as one, and hosts this test binary on a pseudoconsole of
//! the pinned ConPTY, or on no console, where it reports whether it is
//! inside that session.
#![cfg(windows)]
use climon2_core::enclosing::{DEPTH_VARIABLE, ID_VARIABLE, SessionTerminal, TERMINAL_VARIABLE};
use climon2_platform::{enclosing, process};
use climon2_test_term::{Terminal, give_up::wait_for, inside_session};
use portable_pty::CommandBuilder;
use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use windows_sys::Win32::System::Threading::DETACHED_PROCESS;

const ID: &str = "0d5c0000-0000-4000-8000-000000000001";
const ROLE: &str = "enclosing_role";
const REPORT: &str = "CLIMON2_ENCLOSING_REPORT";
const INSIDE: &str = "inside";
const OUTSIDE: &str = "outside";

/// The role this binary plays when a test hosts it: it reports to a file
/// whether it runs inside the session its environment names.
#[test]
#[ignore = "hosted by the tests of this file"]
fn enclosing_role() {
    let report = PathBuf::from(env::var_os(REPORT).expect("a report path"));
    let verdict = match enclosing::current() {
        Some(_) => INSIDE,
        None => OUTSIDE,
    };
    // Written whole, then named, so the test never reads half of it.
    let part = report.with_extension("part");
    fs::write(&part, verdict).unwrap();
    fs::rename(part, report).unwrap();
}

/// Where the role reports, and what it reported.
struct Report(tempfile::TempDir);

impl Report {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> PathBuf {
        self.0.path().join("report")
    }

    /// Whether the role found itself inside, once it has said.
    fn inside(&self) -> bool {
        let verdict = wait_for("the role's verdict", || read(&self.path()));
        match verdict.as_str() {
            INSIDE => true,
            OUTSIDE => false,
            other => panic!("unknown verdict {other}"),
        }
    }
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// This binary playing the role on a pseudoconsole of its own, as a child
/// of this test, with `configure` naming its session.
fn hosted(configure: impl FnOnce(&mut CommandBuilder)) -> bool {
    let report = Report::new();
    let mut command = CommandBuilder::new(env::current_exe().unwrap());
    command.args(climon2_test_term::fixture_args(ROLE));
    command.env(REPORT, report.path());
    configure(&mut command);
    let _terminal = Terminal::spawn(command, 24, 80).unwrap();
    report.inside()
}

/// The program on a session's console is that session's command, a child of
/// its daemon, so a process sharing the console with it is inside.
#[test]
fn a_process_on_the_sessions_console_is_inside_it() {
    assert!(hosted(|command| inside_session(command, ID, "2")));
}

/// A console that holds no child of the named daemon is another session's,
/// or none's: here the daemon is a program on a console of its own.
#[test]
fn a_process_on_another_console_is_outside_the_session_it_names() {
    let mut shell = CommandBuilder::new("cmd.exe");
    shell.arg("/d");
    let other = Terminal::spawn(shell, 24, 80).unwrap();
    let daemon_pid = other.pid();
    let named = SessionTerminal {
        daemon_pid,
        daemon_started: process::start_time(daemon_pid).unwrap().unwrap(),
        device: 0,
    };
    assert!(!hosted(|command| {
        command.env(ID_VARIABLE, ID);
        command.env(DEPTH_VARIABLE, "2");
        command.env(TERMINAL_VARIABLE, named.to_string());
    }));
}

/// A process with no console shares one with nobody, so it is outside even
/// the session whose daemon started it.
#[test]
fn a_process_on_no_console_is_outside_every_session() {
    let report = Report::new();
    let status = Command::new(env::current_exe().unwrap())
        .args(climon2_test_term::fixture_args(ROLE))
        .env(REPORT, report.path())
        .env(ID_VARIABLE, ID)
        .env(DEPTH_VARIABLE, "2")
        .env(
            TERMINAL_VARIABLE,
            enclosing::terminal(0).unwrap().to_string(),
        )
        .creation_flags(DETACHED_PROCESS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "{status:?}");
    assert!(!report.inside());
}

/// A Windows daemon is told apart from a later process with its PID by its
/// start time, as `process::start_time` gives it.
#[test]
fn a_daemon_names_its_start_time() {
    let pid = std::process::id();
    assert_eq!(
        enclosing::terminal(0).unwrap().daemon_started,
        process::start_time(pid).unwrap().unwrap()
    );
}
