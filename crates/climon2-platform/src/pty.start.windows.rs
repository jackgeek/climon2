//! The neutral interface's Windows side (#1659; docs/for-humans/windows/
//! lifecycle.md, "Starting the command"): the bundled ConPTY is loaded from
//! the daemon's own folder, the folder of the helper it is given; the
//! command is found through the session's `PATH` and `PATHEXT` (#322); the
//! session's terminal is set before it starts.
//! `CreateProcessW` reports a command that cannot start, so there is no
//! startup socket to bind and no exec helper; there is no allocation lock
//! either. Ctrl+Break reaches the command's console through the daemon's own
//! executable, started as the Ctrl+Break helper (#326).
use super::{ConPty, Hosted, Opened, break_console, open};
use crate::{
    command::{self, Refusal},
    enclosing,
    pty::{BREAK_HELPER, Clock, Start, StartFailure},
};
use climon2_core::enclosing::TERMINAL_VARIABLE;
use std::{ffi::OsString, io, path::Path, process::Command, time::Instant};

/// Windows has Ctrl+Break (#326).
pub(in crate::pty) const CTRL_BREAK: bool = true;

/// A console has no device number.
const NO_DEVICE: u32 = 0;

/// Windows allocates a pseudoconsole without a lock, so this holds nothing.
pub(in crate::pty) struct Allocation;

pub(in crate::pty) fn allocation() -> io::Result<Allocation> {
    Ok(Allocation)
}

/// `CreateProcessW` reports a command that cannot start, so there is no
/// startup socket.
pub(in crate::pty) struct Startup;

impl Startup {
    pub(in crate::pty) fn bind(
        _socket: &Path,
        _id: &str,
        _deadline: Instant,
    ) -> Result<Self, StartFailure> {
        Ok(Self)
    }
}

impl Hosted {
    /// The pseudoconsole first, then the session's terminal, then the
    /// command, resolved; then the command starts with the session's
    /// terminal set in the daemon's environment, which it inherits.
    pub(in crate::pty) fn start(
        start: Start<'_>,
        _startup: Startup,
        _clock: &impl Clock,
    ) -> Result<Self, StartFailure> {
        let opened = pseudoconsole(&start)?;
        tracing::debug!("pseudoconsole created");
        let terminal = enclosing::terminal(NO_DEVICE)
            .map_err(|_| StartFailure::own("cannot identify the command's pseudoconsole"))?
            .to_string();
        let launch = command::launch(start.command, start.arguments, start.cwd)
            .map_err(|refusal| StartFailure::launch(launch_status(refusal)))?;
        opened
            .start(&launch, start.cwd, &[(TERMINAL_VARIABLE, &terminal)])
            .map_err(|error| {
                tracing::error!(%error, "the command cannot start");
                StartFailure::launch(126)
            })
    }

    /// Hang-up's first step: closing the pseudoconsole.
    pub(in crate::pty) fn hang_up(&mut self) -> io::Result<()> {
        self.close();
        Ok(())
    }

    /// The session job holds every process, so there are no job groups to
    /// record.
    pub(in crate::pty) fn observe_jobs(&mut self) -> io::Result<()> {
        Ok(())
    }

    pub(in crate::pty) fn breaker(&self) -> Option<Breaker<'_>> {
        Some(Breaker(self))
    }
}

/// The command's pseudoconsole, of the bundled ConPTY beside the daemon's
/// own executable, not yet running it.
fn pseudoconsole(start: &Start<'_>) -> Result<Opened, StartFailure> {
    let folder = Path::new(start.helper.get_program())
        .parent()
        .unwrap_or(Path::new(""));
    let conpty = ConPty::load(folder)
        .map_err(|_| StartFailure::own("the bundled ConPTY is missing or cannot be loaded"))?;
    open(conpty, start.rows, start.cols)
        .map_err(|_| StartFailure::own("cannot create the command's pseudoconsole"))
}

/// 127 for a command not found, as on Unix. The CLI refuses a batch argument
/// `cmd.exe` cannot represent before starting the daemon, so here it is only
/// a command that cannot be executed.
fn launch_status(refusal: Refusal) -> u32 {
    match refusal {
        Refusal::NotFound => 127,
        Refusal::Unrepresentable => 126,
    }
}

/// Gives the leader's console Ctrl+Break.
pub(in crate::pty) struct Breaker<'a>(&'a Hosted);

impl Breaker<'_> {
    /// `helper`, as the Ctrl+Break helper, given the leader's PID.
    pub(in crate::pty) fn send(self, mut helper: Command) -> io::Result<()> {
        helper.arg(BREAK_HELPER);
        // Named by pattern, not by number, as the neutral `Breaker` is: a
        // numbered field is a mutation site of its own (#1613 point 10).
        let Self(hosted) = self;
        hosted.send_break(&mut helper)
    }
}

/// Unix's exec helper; nothing starts the daemon this way on Windows.
pub(in crate::pty) fn exec_helper(_arguments: &[OsString]) -> u8 {
    125
}

/// The Ctrl+Break helper: `arguments` is the leader's PID alone. It waits for
/// a leader that has still to join its console (#1788). It exits 0 once the
/// event was generated, and 125, as an invalid invocation does, when it was
/// not.
pub(in crate::pty) fn break_helper(arguments: &[OsString]) -> u8 {
    let [leader] = arguments else {
        return 125;
    };
    let generated = leader
        .to_str()
        .and_then(|leader| leader.parse().ok())
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))
        .and_then(break_console);
    generated.map_or(125, |()| 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::exit::ExitStatus;
    use climon2_test_term::give_up;
    use std::{ffi::OsStr, path::PathBuf, time::Duration};

    /// The start waits on no clock on Windows.
    struct Unused;

    impl Clock for Unused {
        fn now(&self) -> Instant {
            unreachable!("Windows confirms no start")
        }

        fn look_again(&self, _period: Duration) {
            unreachable!("Windows confirms no start")
        }
    }

    /// A daemon executable beside the pinned ConPTY.
    fn daemon_in(folder: &Path) -> Command {
        Command::new(folder.join("climon2-daemon.exe"))
    }

    fn pinned() -> PathBuf {
        climon2_test_term::ConPty::pinned()
            .unwrap()
            .folder()
            .to_path_buf()
    }

    /// `argv` started in `cwd` as the daemon starts its command.
    fn started(argv: &[&str], cwd: &Path, helper: Command) -> Result<Hosted, StartFailure> {
        let arguments: Vec<OsString> = argv[1..].iter().map(OsString::from).collect();
        let start = Start {
            command: OsStr::new(argv[0]),
            arguments: &arguments,
            cwd,
            rows: 24,
            cols: 80,
            helper,
        };
        let startup = Startup::bind(Path::new("unused"), "id", crate::clock::epoch()).unwrap();
        Hosted::start(start, startup, &Unused)
    }

    /// Everything the command wrote until its output ended.
    fn output(hosted: &Hosted) -> String {
        let mut shown = Vec::new();
        give_up::wait_for("the end of the command's output", || {
            let mut bytes = [0u8; 512];
            match hosted.read(&mut bytes) {
                Ok(count) => {
                    shown.extend_from_slice(&bytes[..count]);
                    None
                }
                Err(error) if crate::pty::output_ended(&error) => Some(()),
                Err(_) => None,
            }
        });
        String::from_utf8_lossy(&shown).into_owned()
    }

    #[test]
    fn a_refusal_is_not_found_or_cannot_be_executed() {
        assert_eq!(launch_status(Refusal::NotFound), 127);
        assert_eq!(launch_status(Refusal::Unrepresentable), 126);
    }

    /// 125: without `conpty.dll` and `OpenConsole.exe` beside the daemon
    /// nothing starts.
    #[test]
    fn missing_conpty_files_are_the_daemons_own_failure() {
        let folder = tempfile::tempdir().unwrap();
        let failure = started(
            &["cmd", "/d", "/c", "exit"],
            &std::env::temp_dir(),
            daemon_in(folder.path()),
        )
        .err();
        assert_eq!(
            failure,
            Some(StartFailure::own(
                "the bundled ConPTY is missing or cannot be loaded"
            ))
        );
    }

    /// 127: no `PATH` folder holds the command.
    #[test]
    fn a_command_not_found_is_127() {
        let failure = started(
            &["climon2-no-such-command"],
            &std::env::temp_dir(),
            daemon_in(&pinned()),
        )
        .err();
        assert_eq!(failure, Some(StartFailure::launch(127)));
    }

    /// 126: `CreateProcessW` refuses a working directory that is not there.
    #[test]
    fn a_command_that_fails_to_start_is_126() {
        let folder = tempfile::tempdir().unwrap();
        let failure = started(
            &["cmd", "/d", "/c", "exit"],
            &folder.path().join("missing"),
            daemon_in(&pinned()),
        )
        .err();
        assert_eq!(failure, Some(StartFailure::launch(126)));
    }

    /// The command inherits this process's environment, the session's, and
    /// gets the session's terminal.
    #[test]
    fn the_command_sees_the_sessions_environment_and_terminal() {
        let mut hosted = started(
            &[
                "cmd",
                "/d",
                "/c",
                "echo [%PATHEXT%][%CLIMON2_SESSION_TERMINAL%]",
            ],
            &std::env::temp_dir(),
            daemon_in(&pinned()),
        )
        .unwrap();
        let shown = output(&hosted);
        let pathext = std::env::var("PATHEXT").unwrap();
        let terminal = enclosing::terminal(NO_DEVICE).unwrap().to_string();
        assert!(
            shown.contains(&format!("[{pathext}][{terminal}]")),
            "{shown:?}"
        );
        hosted.finish().unwrap();
    }

    /// A leader's status is reported in all 32 bits, here
    /// `STATUS_CONTROL_C_EXIT`.
    #[test]
    fn the_leaders_status_is_reported_in_full() {
        let mut hosted = started(
            &["cmd", "/d", "/c", "exit -1073741510"],
            &std::env::temp_dir(),
            daemon_in(&pinned()),
        )
        .unwrap();
        let status = give_up::wait_for("the leader's end", || hosted.try_wait().unwrap());
        assert_eq!(status, ExitStatus::Command(0xC000_013A));
        assert!(hosted.breaker().is_some());
        hosted.observe_jobs().unwrap();
        hosted.hang_up().unwrap();
    }

    #[test]
    fn the_bundled_conpty_loads_only_beside_open_console() {
        let pinned = pinned();
        let folder = tempfile::tempdir().unwrap();
        copy(&pinned, folder.path(), "conpty.dll");
        let missing = ConPty::load(folder.path()).err().unwrap();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
        assert!(missing.to_string().contains("OpenConsole.exe"), "{missing}");
        let console_only = tempfile::tempdir().unwrap();
        copy(&pinned, console_only.path(), "OpenConsole.exe");
        assert!(ConPty::load(console_only.path()).is_err());
    }

    fn copy(from: &Path, to: &Path, name: &str) {
        std::fs::copy(from.join(name), to.join(name)).unwrap();
    }

    /// `CreateProcessW` names why a command cannot start: here
    /// `ERROR_DIRECTORY`, for a working directory that is not there.
    #[test]
    fn a_command_that_cannot_start_fails_to_start() {
        let missing = std::env::temp_dir().join("climon2-no-such-directory");
        let launch = command::launch(OsStr::new("cmd"), &["/d".into()], &missing).unwrap();
        let error = open(ConPty::load(&pinned()).unwrap(), 24, 80)
            .unwrap()
            .start(&launch, &missing, &[])
            .err()
            .unwrap();
        assert_eq!(error.raw_os_error(), Some(267));
    }

    #[test]
    fn only_a_leaders_pid_makes_a_break_helper() {
        assert_eq!(break_helper(&[]), 125);
        assert_eq!(break_helper(&["1".into(), "2".into()]), 125);
        assert_eq!(break_helper(&["not a pid".into()]), 125);
        assert_eq!(exec_helper(&["a".into()]), 125);
        assert!(allocation().is_ok());
    }
}
