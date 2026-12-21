//! The `enclosing` seam on Unix (#681): a terminal is its device number,
//! and a process is on it when it is the process's controlling terminal or
//! the one its standard output goes to. Each test stands in for a session's
//! daemon and starts this test binary on a pseudoterminal of its own, in a
//! new system session, where it says whether it is inside that session.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;
#[allow(dead_code, reason = "only `wait_for` is used here")]
#[path = "../../climon2-test-term/src/give_up.rs"]
mod give_up;

use climon2_core::enclosing::{DEPTH_VARIABLE, ID_VARIABLE, SessionTerminal, TERMINAL_VARIABLE};
use climon2_platform::{enclosing, process};
use std::{
    ffi::CStr,
    fs::{File, OpenOptions},
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{fs::OpenOptionsExt, process::CommandExt},
    },
    path::PathBuf,
    process::{Command, Stdio},
    sync::Mutex,
    thread,
};

const ID: &str = "0d5c0000-0000-4000-8000-000000000001";
const ROLE: &str = "enclosing_role";
const INSIDE: &str = "result=inside";
const OUTSIDE: &str = "result=outside";

/// Held while a descriptor that may be inherited exists, and while a child
/// is started: `openpty` gives descriptors without close-on-exec, and a
/// role started meanwhile by another test would keep that test's terminal.
static FORKING: Mutex<()> = Mutex::new(());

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

/// A pseudoterminal. Its main side is kept and read, so the terminal stays
/// open and output on it never waits for a reader: macOS holds a process
/// that exits until the terminal it wrote to is drained.
struct Pty {
    _main: File,
    /// Kept, so reading the main side never finds the terminal closed.
    _terminal: File,
    path: PathBuf,
}

impl Pty {
    fn open() -> Self {
        let (mut main, mut terminal) = (-1, -1);
        let _allocation = climon2_platform::pty::allocation().unwrap();
        let forking = FORKING.lock().unwrap();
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
        for file in [&main, &terminal] {
            // A live descriptor of this test's own.
            let set = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
            assert_eq!(set, 0, "close-on-exec: {}", io::Error::last_os_error());
        }
        drop(forking);
        // The terminal descriptor is live; the name is copied at once.
        let name = unsafe { libc::ttyname(terminal.as_raw_fd()) };
        assert!(!name.is_null(), "ttyname: {}", io::Error::last_os_error());
        let path = PathBuf::from(unsafe { CStr::from_ptr(name) }.to_str().unwrap());
        let mut reader = main.try_clone().unwrap();
        thread::spawn(move || io::copy(&mut reader, &mut io::sink()));
        Self {
            _main: main,
            _terminal: terminal,
            path,
        }
    }

    /// The terminal as a session's own, its daemon this test.
    fn named(&self) -> SessionTerminal {
        let device = process::unix::Terminal::from_path(&self.path)
            .unwrap()
            .device();
        enclosing::terminal(device).unwrap()
    }

    /// The terminal, opened without becoming anyone's controlling terminal.
    fn stdio(&self) -> Stdio {
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY)
            .open(&self.path)
            .unwrap()
            .into()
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
    let mut child = {
        let _forking = FORKING.lock().unwrap();
        process::unix::before_fork();
        command.spawn().unwrap()
    };
    // The role's report is a line, which the pipe holds whole.
    let status = give_up::wait_for("the role to exit", || child.try_wait().unwrap());
    let mut errors = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut errors)
        .unwrap();
    assert!(status.success(), "{status:?}: {errors}");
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
