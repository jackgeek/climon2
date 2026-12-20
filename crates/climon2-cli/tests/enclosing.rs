//! Whether a process is inside the session its environment names (#681), as
//! bare `c2` tells: it names the session it's within above its usage error.
//! The tests stand in for that session's daemon.

use climon2_core::enclosing::{SessionTerminal, TERMINAL_VARIABLE};
use climon2_platform::enclosing;
use climon2_test_term::{Terminal, inside_session};
use portable_pty::CommandBuilder;
use std::time::Duration;

const CLI: &str = env!("CARGO_BIN_EXE_climon2-cli");
const ID: &str = "0d5c0000-0000-4000-8000-000000000001";
const WITHIN: &str = "Within 2nd climon2 session";
const USAGE: &str = "climon2: error: no command given";
/// Only ends a hung test.
const TIMEOUT: Duration = Duration::from_secs(300);

/// `program` inside session [`ID`] at depth 2.
fn inside(program: &str) -> CommandBuilder {
    let mut command = CommandBuilder::new(program);
    inside_session(&mut command, ID, "2");
    command
}

/// What bare `c2`, run by `command`, shows.
fn shown(command: CommandBuilder) -> String {
    let mut terminal = Terminal::spawn(command, 24, 120).unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 2);
    let screen = terminal.screen();
    assert!(screen.contains(USAGE), "{screen}");
    screen
}

#[test]
fn a_process_on_the_sessions_terminal_is_inside_it() {
    let screen = shown(inside(CLI));
    assert!(screen.contains(WITHIN), "{screen}");
}

/// The issue's case: a program started from the session opened this terminal.
#[test]
fn a_process_on_another_terminal_is_outside_the_session_it_names() {
    let other = native::Other::open();
    let mut command = inside(CLI);
    command.env(TERMINAL_VARIABLE, other.named().to_string());
    let screen = shown(command);
    assert!(!screen.contains("Within"), "{screen}");
}

#[cfg(unix)]
mod native {
    use super::*;
    use climon2_core::enclosing::{DEPTH_VARIABLE, ID_VARIABLE};
    use climon2_platform::process;
    use portable_pty::{PtyPair, PtySize};
    use std::{
        fs::{File, OpenOptions},
        io,
        os::unix::{fs::OpenOptionsExt, process::CommandExt},
        path::PathBuf,
        process::Stdio,
    };

    /// A terminal no process of this test is on.
    pub struct Other {
        /// Keeps the terminal, and so its number.
        _pair: PtyPair,
        path: PathBuf,
    }

    impl Other {
        pub fn open() -> Self {
            let _allocation = climon2_platform::pty::allocation().unwrap();
            let pair = portable_pty::native_pty_system()
                .openpty(PtySize::default())
                .unwrap();
            let path = pair.master.tty_name().unwrap();
            Self { _pair: pair, path }
        }

        /// The terminal as a session's own, its daemon this test.
        pub fn named(&self) -> SessionTerminal {
            let terminal = process::unix::Terminal::from_path(&self.path).unwrap();
            enclosing::terminal(terminal.device()).unwrap()
        }

        fn file(&self) -> Stdio {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_NOCTTY)
                .open(&self.path)
                .unwrap();
            file.into()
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

    /// Whether bare `c2` counts itself inside the session with `terminal`.
    /// It leads a new system session, whose controlling terminal is `input`
    /// if that is a terminal, and otherwise has none.
    fn is_inside(terminal: SessionTerminal, input: Stdio, output: Stdio) -> bool {
        let mut command = climon2_test_term::process_command(CLI);
        command
            .env(ID_VARIABLE, ID)
            .env(DEPTH_VARIABLE, "2")
            .env(TERMINAL_VARIABLE, terminal.to_string())
            .stdin(input)
            .stdout(output)
            .stderr(Stdio::piped());
        // Both calls are safe between fork and exec.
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
        let output = command.spawn().unwrap().wait_with_output().unwrap();
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(errors.contains(USAGE), "{errors}");
        errors.contains(WITHIN)
    }

    /// Either the controlling terminal or where standard output goes is the
    /// process's own terminal, and a process with neither has none.
    #[test]
    fn a_terminal_is_a_processs_own_by_controlling_it_or_showing_its_output() {
        let session = Other::open();
        let named = session.named();
        assert!(is_inside(named, session.file(), null()));
        assert!(is_inside(named, null(), session.file()));
        assert!(!is_inside(named, null(), null()));
        let none = SessionTerminal { device: 0, ..named };
        assert!(!is_inside(none, null(), null()));
    }

    /// Once the session has ended, the system gives its terminal's number to
    /// the next terminal opened, often one of the program the session left
    /// running.
    #[test]
    fn a_terminal_with_the_number_of_an_ended_sessions_is_not_that_sessions() {
        let reused = Other::open();
        let named = reused.named();
        assert!(is_inside(named, reused.file(), reused.file()));
        let ended = SessionTerminal {
            daemon_started: named.daemon_started - 1,
            ..named
        };
        assert!(!is_inside(ended, reused.file(), reused.file()));
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use climon2_platform::process;

    /// Another session's console. The program hosted there stands in for
    /// that session's daemon, with no child on this test's consoles.
    pub struct Other(Terminal);

    impl Other {
        pub fn open() -> Self {
            let mut command = CommandBuilder::new("cmd.exe");
            command.arg("/d");
            Self(Terminal::spawn(command, 24, 80).unwrap())
        }

        pub fn named(&self) -> SessionTerminal {
            let daemon_pid = self.0.pid();
            SessionTerminal {
                daemon_pid,
                daemon_started: process::start_time(daemon_pid).unwrap().unwrap(),
                device: 0,
            }
        }
    }

    /// Windows gives an ended daemon's PID to a later process.
    #[test]
    fn a_process_with_the_pid_of_an_ended_daemon_is_not_that_daemon() {
        let this = enclosing::terminal(0).unwrap();
        let ended = SessionTerminal {
            daemon_started: this.daemon_started - 1,
            ..this
        };
        for (named, within) in [(this, true), (ended, false)] {
            let mut command = inside(CLI);
            command.env(TERMINAL_VARIABLE, named.to_string());
            let screen = shown(command);
            assert_eq!(screen.contains(WITHIN), within, "{screen}");
        }
    }
}
