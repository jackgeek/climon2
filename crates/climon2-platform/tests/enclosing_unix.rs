//! The `enclosing` seam on Unix (#681): a terminal is its device number,
//! and a process is on it when it is the process's controlling terminal or
//! the one its standard output goes to. Each test stands in for a session's
//! daemon and starts this test binary on a pseudoterminal of its own, in a
//! new system session, where it says whether it is inside that session.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_core::enclosing::{DEPTH_VARIABLE, ID_VARIABLE, SessionTerminal, TERMINAL_VARIABLE};
use climon2_platform::{enclosing, process};
use std::{
    fs::File,
    io,
    os::{fd::FromRawFd, unix::process::CommandExt},
    process::{Command, Stdio},
};

const ID: &str = "0d5c0000-0000-4000-8000-000000000001";
const ROLE: &str = "enclosing_role";
const INSIDE: &str = "result=inside";
const OUTSIDE: &str = "result=outside";

/// The role this binary plays when a test starts it: it reports whether it
/// runs inside the session its environment names.
#[test]
#[ignore = "started by the tests of this file"]
fn enclosing_role() {
    let verdict = match enclosing::current() {
        Some(_) => INSIDE,
        None => OUTSIDE,
    };
    eprintln!("{verdict}");
}

/// A pseudoterminal, its main side kept so the terminal stays open.
struct Pty {
    _main: File,
    terminal: File,
}

impl Pty {
    fn open() -> Self {
        let (mut main, mut terminal) = (-1, -1);
        let _allocation = climon2_platform::pty::allocation().unwrap();
        // Both pointers are to live descriptors; the rest may be null.
        let opened = unsafe {
            libc::openpty(
                &mut main,
                &mut terminal,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(opened, 0, "openpty: {}", io::Error::last_os_error());
        // openpty returned both descriptors, which nothing else owns.
        let (main, terminal) = unsafe { (File::from_raw_fd(main), File::from_raw_fd(terminal)) };
        Self {
            _main: main,
            terminal,
        }
    }

    /// The terminal as a session's own, its daemon this test.
    fn named(&self) -> SessionTerminal {
        let device = process::Terminal::from_file(&self.terminal)
            .unwrap()
            .device();
        enclosing::terminal(device).unwrap()
    }

    fn stdio(&self) -> Stdio {
        self.terminal.try_clone().unwrap().into()
    }
}

fn null() -> Stdio {
    File::options()
        .read(true)
        .write(true)
        .open("/dev/null")
        .unwrap()
        .into()
}

/// Whether this binary counts itself inside the session with `terminal`.
/// It leads a new system session, whose controlling terminal is `input` if
/// that is a terminal, and otherwise has none.
fn is_inside(terminal: SessionTerminal, input: Stdio, output: Stdio) -> bool {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(fixture::fixture_args(ROLE))
        .env(ID_VARIABLE, ID)
        .env(DEPTH_VARIABLE, "2")
        .env(TERMINAL_VARIABLE, terminal.to_string())
        .stdin(input)
        .stdout(output)
        .stderr(Stdio::piped());
    // setsid, isatty and ioctl are safe between fork and exec.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            if libc::isatty(0) == 1 && libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let output = command.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let errors = String::from_utf8(output.stderr).unwrap();
    match (errors.contains(INSIDE), errors.contains(OUTSIDE)) {
        (true, false) => true,
        (false, true) => false,
        _ => panic!("the role reported no verdict: {errors}"),
    }
}

/// The session's terminal is the process's own when it controls the
/// process, and when it is where the process's standard output goes: a
/// program started with no controlling terminal (`setsid`) still draws
/// there.
#[test]
fn a_terminal_is_a_processs_own_by_controlling_it_or_showing_its_output() {
    let session = Pty::open();
    let named = session.named();
    assert!(is_inside(named, session.stdio(), null()));
    assert!(is_inside(named, null(), session.stdio()));
}

/// A process with neither on the session's terminal is outside, whatever
/// device the session names.
#[test]
fn a_process_on_no_terminal_is_outside_every_session() {
    let session = Pty::open();
    let named = session.named();
    for device in [named.device, 0, 1] {
        let terminal = SessionTerminal { device, ..named };
        assert!(!is_inside(terminal, null(), null()), "device {device}");
    }
}

/// A process on another terminal is outside the session it names: a
/// terminal opened by a program the session started.
#[test]
fn a_process_on_another_terminal_is_outside_the_session_it_names() {
    let (session, other) = (Pty::open(), Pty::open());
    assert!(!is_inside(session.named(), other.stdio(), other.stdio()));
}
