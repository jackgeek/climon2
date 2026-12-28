//! How the command starts on Unix: the daemon runs its own executable on the
//! terminal as the exec helper, which connects to the startup socket, says it
//! is there, and execs the command. A successful exec closes its
//! close-on-exec connection, which the daemon reads as the command's start;
//! a failed one writes 126 or 127 first. So the daemon learns a command that
//! cannot start before it announces the session.
use crate::{
    peer,
    pty::{Clock, StartFailure},
    runtime,
};
use std::{
    ffi::OsString,
    io::{self, Read, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

/// How long the daemon looks away between looks at the startup socket.
const LOOK: Duration = Duration::from_millis(2);

/// The startup socket, bound until the command started or failed to.
pub(in crate::pty) struct Startup {
    listener: runtime::SocketListener,
    path: PathBuf,
    deadline: Instant,
}

impl Startup {
    /// Beside the session's `socket`, in the directory the daemon found
    /// private.
    pub(in crate::pty) fn bind(
        socket: &Path,
        id: &str,
        deadline: Instant,
    ) -> Result<Self, StartFailure> {
        let path = socket.with_file_name(format!("{id}.exec"));
        let listener = runtime::bind(&path)
            .map_err(|_| StartFailure::own("cannot bind command startup socket"))?;
        let startup = Self {
            listener,
            path,
            deadline,
        };
        startup
            .listener
            .set_nonblocking(true)
            .map_err(|_| StartFailure::own("cannot configure command startup socket"))?;
        Ok(startup)
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    /// Waits on `clock` until the helper confirmed the command started, or
    /// said it could not.
    pub(super) fn confirm(&self, clock: &impl Clock) -> Result<(), StartFailure> {
        let mut stream = self.accept(clock)?;
        stream
            .set_nonblocking(true)
            .map_err(|_| StartFailure::own("cannot configure command startup confirmation"))?;
        confirm_exec(&mut stream, self.deadline, clock)
    }

    fn accept(&self, clock: &impl Clock) -> Result<runtime::SocketStream, StartFailure> {
        while !passed(self.deadline, clock.now()) {
            if let Some(stream) = unless_would_block(peer::accept(&self.listener))
                .map_err(|_| StartFailure::own("command startup connection failed"))?
            {
                return Ok(stream);
            }
            clock.look_again(LOOK);
        }
        Err(StartFailure::own("command startup deadline exceeded"))
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Whether `deadline` has passed by `now`; a deadline reached exactly has passed.
fn passed(deadline: Instant, now: Instant) -> bool {
    deadline.saturating_duration_since(now).is_zero()
}

/// Nonblocking I/O: `WouldBlock` is no progress yet (`None`), never a failure.
fn unless_would_block<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(error) => Err(error),
    }
}

fn confirm_exec(
    stream: &mut runtime::SocketStream,
    deadline: Instant,
    clock: &impl Clock,
) -> Result<(), StartFailure> {
    let mut bytes = [u8::default(); 2];
    let mut length = 0;
    while !passed(deadline, clock.now()) {
        let code = confirmation_read(stream, &mut bytes, &mut length)
            .map_err(|_| StartFailure::own("command startup confirmation failed"))?;
        if let Some(code) = code {
            return launched(code);
        }
        clock.look_again(LOOK);
    }
    Err(StartFailure::own("command startup deadline exceeded"))
}

fn launched(code: u8) -> Result<(), StartFailure> {
    if code == 0 {
        return Ok(());
    }
    Err(StartFailure::launch(u32::from(code)))
}

/// A 0-byte read is EOF: the helper's CLOEXEC connection closed.
fn confirmation_read(
    stream: &mut impl Read,
    bytes: &mut [u8; 2],
    length: &mut usize,
) -> io::Result<Option<u8>> {
    match unless_would_block(stream.read(&mut bytes[*length..]))? {
        Some(count) => {
            *length += count;
            confirmation(&bytes[..*length], count == 0)
        }
        None => Ok(None),
    }
}

fn confirmation(bytes: &[u8], eof: bool) -> io::Result<Option<u8>> {
    match (eof, bytes) {
        (false, [] | [0]) => Ok(None),
        (true, [0]) => Ok(Some(0)),
        (_, [0, code @ (126 | 127)]) => Ok(Some(*code)),
        _ => Err(io::Error::other("invalid command confirmation")),
    }
}

/// The exec helper, given the startup socket, the shell policy, the working
/// directory, the command and its arguments: returns only when the command
/// did not start, with 125 for an invalid invocation or a startup socket it
/// cannot reach, else 126 or 127.
pub(in crate::pty) fn exec_helper(arguments: &[OsString]) -> u8 {
    exec(arguments).unwrap_or(125)
}

fn exec(arguments: &[OsString]) -> io::Result<u8> {
    if arguments.len() < 4 {
        return Err(io::Error::other("invalid command invocation"));
    }
    let mut stream = runtime::SocketStream::connect(&arguments[0])?;
    peer::authenticate(&stream)?;
    stream.write_all(&[0])?;
    execute(arguments, &mut stream)
}

/// Returns only when exec failed; success replaces this process.
fn execute(arguments: &[OsString], stream: &mut runtime::SocketStream) -> io::Result<u8> {
    let error = command(arguments).exec();
    let code = launch_code(&error, Path::new(&arguments[2]));
    stream.write_all(&[code])?;
    Ok(code)
}

fn command(arguments: &[OsString]) -> Command {
    let mut command = Command::new(&arguments[3]);
    command.args(&arguments[4..]);
    command.current_dir(&arguments[2]);
    if arguments[1] == "unset-shell" {
        command.env_remove("SHELL");
    }
    command
}

/// 127 only for a missing command in a usable cwd; any other exec failure is 126.
fn launch_code(error: &io::Error, cwd: &Path) -> u8 {
    if error.kind() == io::ErrorKind::NotFound && cwd.is_dir() {
        return 127;
    }
    126
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, ffi::OsStr};

    /// A clock that moves only when the code under test looks away.
    struct Turns {
        now: Cell<Instant>,
        looks: Cell<u32>,
    }

    impl Turns {
        fn new() -> Self {
            Self {
                now: Cell::new(crate::clock::epoch()),
                looks: Cell::new(0),
            }
        }
    }

    impl Clock for Turns {
        fn now(&self) -> Instant {
            self.now.get()
        }

        fn look_again(&self, period: Duration) {
            assert_eq!(period, LOOK);
            self.looks.set(self.looks.get() + 1);
            self.now.set(self.now.get() + period);
        }
    }

    #[test]
    fn a_deadline_reached_exactly_has_passed() {
        let now = crate::clock::epoch();
        assert!(!passed(now + LOOK, now));
        assert!(passed(now, now));
        assert!(passed(now, now + LOOK));
    }

    #[test]
    fn only_would_block_is_no_progress() {
        assert_eq!(unless_would_block(Ok(3)).unwrap(), Some(3));
        let blocked: io::Result<u8> = Err(io::ErrorKind::WouldBlock.into());
        assert_eq!(unless_would_block(blocked).unwrap(), None);
        let failed: io::Result<u8> = Err(io::Error::other("bad"));
        assert!(unless_would_block(failed).is_err());
    }

    #[test]
    fn the_helpers_bytes_confirm_a_start_or_name_its_failure() {
        assert_eq!(confirmation(&[], false).unwrap(), None);
        assert_eq!(confirmation(&[0], false).unwrap(), None);
        assert_eq!(confirmation(&[0], true).unwrap(), Some(0));
        assert_eq!(confirmation(&[0, 126], false).unwrap(), Some(126));
        assert_eq!(confirmation(&[0, 127], true).unwrap(), Some(127));
        assert!(confirmation(&[], true).is_err());
        assert!(confirmation(&[0, 125], false).is_err());
        assert!(confirmation(&[1], false).is_err());
    }

    /// A read the helper's socket gives in pieces adds up; an empty one is
    /// its end.
    #[test]
    fn confirmation_reads_add_up_until_the_end() {
        let (mut bytes, mut length) = ([0u8; 2], 0);
        let mut first: &[u8] = &[0];
        assert_eq!(
            confirmation_read(&mut first, &mut bytes, &mut length).unwrap(),
            None
        );
        assert_eq!(length, 1);
        let mut rest: &[u8] = &[127];
        assert_eq!(
            confirmation_read(&mut rest, &mut bytes, &mut length).unwrap(),
            Some(127)
        );
        let (mut bytes, mut length) = ([0, 0], 1);
        let mut end: &[u8] = &[];
        assert_eq!(
            confirmation_read(&mut end, &mut bytes, &mut length).unwrap(),
            Some(0)
        );
    }

    struct Blocked;

    impl Read for Blocked {
        fn read(&mut self, _bytes: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::WouldBlock.into())
        }
    }

    #[test]
    fn a_read_that_would_block_confirms_nothing_yet() {
        let (mut bytes, mut length) = ([0u8; 2], 0);
        assert_eq!(
            confirmation_read(&mut Blocked, &mut bytes, &mut length).unwrap(),
            None
        );
        assert_eq!(length, 0);
    }

    #[test]
    fn a_launch_code_is_a_start_or_its_failure() {
        assert_eq!(launched(0), Ok(()));
        assert_eq!(launched(127), Err(StartFailure::launch(127)));
        assert_eq!(launched(126), Err(StartFailure::launch(126)));
    }

    #[test]
    fn only_a_missing_command_in_a_usable_directory_is_not_found() {
        let directory = tempfile::tempdir().unwrap();
        let missing = io::Error::from(io::ErrorKind::NotFound);
        assert_eq!(launch_code(&missing, directory.path()), 127);
        let gone = directory.path().join("gone");
        assert_eq!(launch_code(&missing, &gone), 126);
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(launch_code(&denied, directory.path()), 126);
    }

    #[test]
    fn the_helper_runs_the_command_in_its_directory_and_keeps_shell_unless_told() {
        let arguments: Vec<OsString> = ["socket", "unset-shell", "/work", "program", "a", "b"]
            .into_iter()
            .map(OsString::from)
            .collect();
        let unset = command(&arguments);
        assert_eq!(unset.get_program(), "program");
        let given: Vec<&OsStr> = unset.get_args().collect();
        assert_eq!(given, ["a", "b"]);
        assert_eq!(unset.get_current_dir(), Some(Path::new("/work")));
        let envs: Vec<_> = unset.get_envs().collect();
        assert_eq!(envs, [(OsStr::new("SHELL"), None)]);
        let mut kept = arguments;
        kept[1] = "keep-shell".into();
        assert_eq!(command(&kept).get_envs().count(), 0);
    }

    #[test]
    fn an_invocation_short_of_a_command_is_invalid() {
        let three: Vec<OsString> = ["a", "b", "c"].into_iter().map(OsString::from).collect();
        assert_eq!(exec_helper(&three), 125);
        let unreachable: Vec<OsString> = ["/nonexistent/climon2.exec", "keep-shell", "/", "true"]
            .into_iter()
            .map(OsString::from)
            .collect();
        assert_eq!(exec_helper(&unreachable), 125);
    }

    /// No helper connects, so the accept gives up at the deadline, looking
    /// away between looks.
    #[test]
    fn a_startup_no_helper_reaches_ends_at_its_deadline() {
        let directory = tempfile::tempdir().unwrap();
        let clock = Turns::new();
        let deadline = clock.now() + LOOK * 3;
        let startup = Startup::bind(&directory.path().join("s.sock"), "id", deadline).unwrap();
        assert_eq!(startup.path(), directory.path().join("id.exec"));
        assert!(startup.path().exists());
        let failure = startup.confirm(&clock).unwrap_err();
        assert_eq!(
            failure,
            StartFailure::own("command startup deadline exceeded")
        );
        assert_eq!(clock.looks.get(), 3);
        drop(startup);
        assert!(!directory.path().join("id.exec").exists());
    }

    /// A helper that connects but never says how its exec went leaves the
    /// confirmation to give up at the deadline.
    #[test]
    fn a_silent_helper_ends_at_the_deadline() {
        let directory = tempfile::tempdir().unwrap();
        let clock = Turns::new();
        let deadline = clock.now() + LOOK * 2;
        let startup = Startup::bind(&directory.path().join("s.sock"), "id", deadline).unwrap();
        let helper = runtime::SocketStream::connect(startup.path()).unwrap();
        let failure = startup.confirm(&clock).unwrap_err();
        assert_eq!(
            failure,
            StartFailure::own("command startup deadline exceeded")
        );
        assert_eq!(clock.looks.get(), 2);
        drop(helper);
    }

    /// A helper that says its exec failed with 127 is a command not found.
    #[test]
    fn a_helper_that_names_a_failure_fails_the_start() {
        let directory = tempfile::tempdir().unwrap();
        let clock = Turns::new();
        let deadline = clock.now() + LOOK * 100;
        let startup = Startup::bind(&directory.path().join("s.sock"), "id", deadline).unwrap();
        let mut helper = runtime::SocketStream::connect(startup.path()).unwrap();
        helper.write_all(&[0, 127]).unwrap();
        assert_eq!(startup.confirm(&clock), Err(StartFailure::launch(127)));
    }

    #[test]
    fn a_startup_socket_that_cannot_be_bound_fails_the_start() {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("missing").join("s.sock");
        let failure = Startup::bind(&socket, "id", crate::clock::epoch()).err();
        assert_eq!(
            failure,
            Some(StartFailure::own("cannot bind command startup socket"))
        );
    }
}
