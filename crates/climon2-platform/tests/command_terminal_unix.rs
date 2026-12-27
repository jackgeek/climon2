//! The terminal of a command that runs a plugin (#2402, #2436), on a real
//! pseudoterminal and without one. Each test starts this test binary as the
//! command, types at it or signals it, and reads what it says it found.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;
#[allow(dead_code, reason = "only `poll_for` is used here")]
#[path = "../../climon2-test-term/src/give_up.rs"]
mod give_up;

use climon2_platform::command_terminal::{CommandTerminal, Look};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsRawFd, FromRawFd},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const ROLE: &str = "the_command";
/// One look of the many a command takes. Nothing here depends on how long it
/// is: a signal is told by the look after it.
const TURN: Duration = Duration::from_millis(10);

/// The command this binary is when a test starts it. It says on stderr what
/// each look finds until one stops it, and exits with that status.
#[test]
#[ignore = "started by the tests of this file"]
fn the_command() {
    let mut terminal = CommandTerminal::open().unwrap();
    terminal.draw("drawn\r\n");
    eprintln!("held={}", terminal.held());
    let status = loop {
        match terminal.look(TURN) {
            Look::Typed(bytes) if bytes.is_empty() => {}
            Look::Typed(bytes) => eprintln!("typed={}", bytes.escape_ascii()),
            Look::Stop(status) => break status,
        }
    };
    eprintln!("again={:?}", terminal.look(Duration::ZERO));
    terminal.give_back();
    terminal.draw("late\r\n");
    eprintln!("held={}", terminal.held());
    std::process::exit(i32::try_from(status).unwrap());
}

fn command() -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(fixture::fixture_args(ROLE));
    command
}

/// What is read from a stream until it ends, as it comes.
#[derive(Clone, Default)]
struct Shown(Arc<Mutex<Vec<u8>>>);

impl Shown {
    fn of(mut stream: impl Read + Send + 'static) -> Self {
        let shown = Self::default();
        let kept = shown.clone();
        thread::spawn(move || {
            let mut bytes = [0; 1024];
            while let Ok(count @ 1..) = stream.read(&mut bytes) {
                kept.0.lock().unwrap().extend_from_slice(&bytes[..count]);
            }
        });
        shown
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }

    fn wait_for(&self, text: &str) {
        let found = give_up::poll_for(|| self.text().contains(text).then_some(()));
        assert!(found.is_some(), "no {text:?} in {:?}", self.text());
    }
}

/// A pseudoterminal: the side the test types at, and the command's.
fn terminal() -> (File, File) {
    let (mut main, mut end) = (-1, -1);
    let _allocation = climon2_platform::pty::allocation().unwrap();
    let null = std::ptr::null_mut();
    // SAFETY: openpty writes both descriptors, which the files alone then
    // own; it accepts null for the rest.
    unsafe {
        let opened = libc::openpty(&mut main, &mut end, null, null.cast(), null.cast());
        assert_eq!(opened, 0, "{}", io::Error::last_os_error());
        (File::from_raw_fd(main), File::from_raw_fd(end))
    }
}

/// Whether the terminal echoes and edits lines by itself, as a shell leaves
/// it.
fn cooked(terminal: &File) -> bool {
    // SAFETY: a termios is plain numbers, which tcgetattr fills in.
    let modes = unsafe {
        let mut modes: libc::termios = std::mem::zeroed();
        assert_eq!(libc::tcgetattr(terminal.as_raw_fd(), &mut modes), 0);
        modes
    };
    let both = libc::ECHO | libc::ICANON;
    modes.c_lflag & both == both
}

fn status(mut child: Child) -> Option<i32> {
    child.wait().unwrap().code()
}

/// PRM-04: the terminal is raw while it is held, so nothing echoes but what
/// is drawn; keys come as typed, Ctrl+C is told as 130 and not as a key, and
/// the terminal is a shell's again afterwards.
#[test]
fn prm_04_a_held_terminal_gives_keys_and_goes_back() {
    let (mut main, end) = terminal();
    let shown = Shown::of(main.try_clone().unwrap());
    let stdio = || Stdio::from(end.try_clone().unwrap());
    let mut child = command()
        .stdin(stdio())
        .stdout(stdio())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let said = Shown::of(child.stderr.take().unwrap());
    shown.wait_for("drawn\r\n");
    said.wait_for("held=true");
    assert!(!cooked(&end));
    main.write_all(b"secret\r").unwrap();
    said.wait_for("typed=secret\\r");
    main.write_all(b"\x03").unwrap();
    said.wait_for("held=false");
    assert_eq!(status(child), Some(130));
    assert!(cooked(&end));
    assert!(!shown.text().contains("secret"), "{}", shown.text());
    assert!(!shown.text().contains("late"), "{}", shown.text());
}

/// With no terminal there is nothing to hold or draw on, and a signal still
/// stops the command: once, so that it can stop tidily.
#[test]
fn a_signal_stops_a_command_without_a_terminal_and_is_told_once() {
    for (signal, stopped) in [(libc::SIGINT, 130), (libc::SIGTERM, 143)] {
        let mut child = command()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let shown = Shown::of(child.stdout.take().unwrap());
        let said = Shown::of(child.stderr.take().unwrap());
        said.wait_for("held=false");
        // SAFETY: the child is this test's own and has not been waited for.
        let sent = unsafe { libc::kill(child.id().cast_signed(), signal) };
        assert_eq!(sent, 0);
        assert_eq!(status(child), Some(stopped));
        said.wait_for("again=Typed([])");
        assert!(!shown.text().contains("drawn"), "{}", shown.text());
    }
}
