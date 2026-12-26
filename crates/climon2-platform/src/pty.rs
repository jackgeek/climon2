//! The session's terminal and the command it hosts: the mechanism of the
//! session daemon's PTY (#1659; ADR 0003; the decision on where native code
//! lives, #1587). The daemon keeps its policy (the fault hooks, the pacing of
//! job looks, the hang-up grace and how a start failure is reported) and
//! passes plain values here.
//!
//! On Unix the terminal is a pseudo-terminal pair, whose allocation every
//! climon2 process (and test harness) serializes with a per-user lock,
//! because concurrent `posix_openpt` calls on Darwin can fail with the
//! kernel-internal EREDRIVEOPEN (-6). The command starts through the exec
//! helper, the daemon's own executable run on the terminal, which confirms
//! over a startup socket that its exec started the command; the daemon reaps
//! the command, hangs up its terminal and kills what is left of its terminal
//! session, job groups included (`pty.unix.rs`, `pty.startup.unix.rs`).
//!
//! On Windows it is a pseudoconsole of the bundled ConPTY loaded from the
//! daemon's own folder, inside the session job; the command is found through
//! the session's `PATH` and `PATHEXT` and started with `CreateProcessW`,
//! which reports a command that cannot start, so there is no exec helper and
//! no startup socket. Ctrl+Break reaches the command's console through the
//! daemon's own executable, started as a short-lived helper (#317, #326;
//! `pty.windows.rs`, `pty.start.windows.rs`).
use crate::waiting::Watch;
use climon2_core::exit::ExitStatus;
use std::{
    ffi::{OsStr, OsString},
    io,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

/// Whether a failed read of the command's output is the end of that output:
/// the command's side of the terminal is gone. That is `EIO` on Unix and a
/// broken pipe on Windows, and it repeats on every later read. A read that
/// would block, or any other error, is not the end.
pub fn output_ended(error: &io::Error) -> bool {
    os::output_ended(error)
}

/// Whether the command's console can be given Ctrl+Break: true on Windows,
/// false on Unix, whose terminals have none (#326). [`Hosted::breaker`]
/// answers the same.
pub const CTRL_BREAK: bool = os::CTRL_BREAK;

/// Held while a terminal is being allocated; dropping it releases the lock.
/// On Unix it is this user's PTY allocation lock, which a test harness that
/// opens its own pairs takes too; Windows allocates without one, so it holds
/// nothing there.
pub struct Allocation(#[allow(dead_code, reason = "held for its drop")] os::Allocation);

/// Takes this user's terminal allocation lock, waiting while another process
/// holds it. On Windows there is none to take.
pub fn allocation() -> io::Result<Allocation> {
    os::allocation().map(Allocation)
}

/// The clock the start-up waits run on: the daemon's own, which a test build
/// may move.
pub trait Clock {
    /// Now, on this clock.
    fn now(&self) -> Instant;
    /// Waits `period` before looking again at what is being waited on.
    fn look_again(&self, period: Duration);
}

/// Why the command did not start: the status the session ends with and a
/// fixed message. 125 is climon2's own failure, 126 a command that cannot be
/// executed and 127 one that is not found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StartFailure {
    pub status: u32,
    pub message: &'static str,
}

impl StartFailure {
    /// climon2's own failure to start the command: 125.
    pub(crate) fn own(message: &'static str) -> Self {
        Self {
            status: 125,
            message,
        }
    }

    /// The command could not be started: 127 when it was not found, and any
    /// other `status` when it cannot be executed.
    pub(crate) fn launch(status: u32) -> Self {
        let message = if status == 127 {
            "command not found"
        } else {
            "command cannot be executed"
        };
        Self { status, message }
    }
}

/// What the daemon starts, as plain values. The command inherits the
/// daemon's environment, the session's that `exec` built, and gets the
/// session's terminal (`climon2_core::enclosing::TERMINAL_VARIABLE`), which
/// this seam sets once it knows the terminal.
pub struct Start<'a> {
    /// The command as typed.
    pub command: &'a OsStr,
    /// The command's arguments.
    pub arguments: &'a [OsString],
    /// The command's working directory.
    pub cwd: &'a Path,
    /// The terminal's rows.
    pub rows: u16,
    /// The terminal's columns.
    pub cols: u16,
    /// The daemon's own executable. On Unix the exec helper runs it with the
    /// helper's arguments added; on Windows the bundled ConPTY is loaded from
    /// its folder.
    pub helper: Command,
}

/// Made before the daemon's diagnostics are captured, so a failure to make it
/// is reported as any start failure is: on Unix the startup socket over which
/// the exec helper confirms the command started, beside the session's
/// `socket` and named for the session `id`; on Windows nothing.
pub struct Startup(os::Startup);

impl Startup {
    /// The command must have started by `deadline`, on the clock given to
    /// [`Hosted::start`].
    pub fn bind(socket: &Path, id: &str, deadline: Instant) -> Result<Self, StartFailure> {
        os::Startup::bind(socket, id, deadline).map(Self)
    }
}

/// The command running on the session's terminal.
pub struct Hosted(os::Hosted);

impl Hosted {
    /// Opens the terminal and starts the command on it. On Unix it waits
    /// for the exec helper's confirmation on `clock`.
    pub fn start(
        start: Start<'_>,
        startup: Startup,
        clock: &impl Clock,
    ) -> Result<Self, StartFailure> {
        os::Hosted::start(start, startup.0, clock).map(Self)
    }

    /// The leader: the process started with the command.
    pub fn pid(&self) -> u32 {
        self.0.pid()
    }

    /// After hang-up there is no terminal left to resize.
    pub fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        self.0.resize(rows, cols)
    }

    /// Writes what the command's input takes of `bytes` without waiting:
    /// `WouldBlock` when it takes none. After hang-up nothing reads the
    /// terminal: on Unix the bytes are dropped, and on Windows refused as a
    /// broken pipe.
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    /// Reads the command's output without waiting: `WouldBlock` when there
    /// is none yet, and an error [`output_ended`] knows once it ended. Only
    /// while the terminal is open. A command that closed its terminal and
    /// goes on may open it again, so its output ends only once
    /// [`Self::try_wait`] reported its status.
    pub fn read(&self, bytes: &mut [u8]) -> io::Result<usize> {
        self.0.read(bytes)
    }

    /// Waits at most `timeout` for output, or its end, without reading it, or
    /// for any of `others`; on Windows also for the command's end. False, at
    /// once, when there is no terminal left to wait on, on Unix after hang-up:
    /// the caller then waits on its own clock. On Windows, after hang-up, the wait passes `timeout`
    /// itself, unless the command ends.
    pub fn wait_readable<'a>(&'a self, others: Vec<Watch<'a>>, timeout: Duration) -> bool {
        self.0.wait_readable(others, timeout)
    }

    /// Waits at most `timeout` for output or its end, without reading it, or
    /// for any of `others`: everything the session loop's next turn may have
    /// work from (#1461). A failed or interrupted wait only ends early. After
    /// hang-up only `others` are watched, and on Windows the command's end,
    /// which there is announced here, as no signal tells of it (#1926). It
    /// ends the next wait even when it came before that began. On Windows
    /// `others` are sockets.
    pub fn wait<'a>(&'a self, others: Vec<Watch<'a>>, timeout: Duration) {
        self.0.wait(others, timeout);
    }

    /// As [`Self::wait`], and ends too once the terminal has room again for
    /// input: the caller's last [`Self::write`] was `WouldBlock`. So input
    /// that the command does not read costs its caller no turn until then.
    pub fn wait_for_room<'a>(&'a self, others: Vec<Watch<'a>>, timeout: Duration) {
        self.0.wait_for_room(others, timeout);
    }

    /// The command's status once its leader has exited, without waiting.
    /// Windows only ever reports a plain exit, of all 32 bits.
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.0.try_wait()
    }

    /// Hang-up's first step: on Unix the terminal session's job groups are
    /// recorded, unless the leader was reaped, then every master handle is
    /// closed; on Windows the pseudoconsole is closed. [`Self::end_hangup`]
    /// follows the grace.
    pub fn hang_up(&mut self) -> io::Result<()> {
        self.0.hang_up()
    }

    /// Hang-up's last step: kills what is left of the command's session; the
    /// leader's status, as it exited or as killed.
    pub fn end_hangup(&mut self) -> io::Result<ExitStatus> {
        self.0.end_hangup()
    }

    /// After the leader exited: closes the terminal and kills what is left
    /// of the command's session.
    pub fn finish(&mut self) -> io::Result<()> {
        self.0.finish()
    }

    /// Records the command session's job groups while its leader may still
    /// hold the terminal. On Windows the session job holds every process,
    /// so there is nothing to record.
    pub fn observe_jobs(&mut self) -> io::Result<()> {
        self.0.observe_jobs()
    }

    /// What gives the command's console Ctrl+Break: on Windows, always; on
    /// Unix, never (see [`CTRL_BREAK`]).
    pub fn breaker(&self) -> Option<Breaker<'_>> {
        self.0.breaker().map(Breaker)
    }
}

/// Gives the command's console Ctrl+Break, on Windows only.
pub struct Breaker<'a>(os::Breaker<'a>);

impl Breaker<'_> {
    /// Starts `helper`, the daemon's own executable, as the short-lived
    /// helper that gives the leader's console Ctrl+Break; it is not waited
    /// for.
    pub fn send(self, helper: Command) -> io::Result<()> {
        // Named by pattern, not by number: on Unix no `Breaker` is ever
        // made, so a numbered field would be a mutation site no test can
        // reach (#1613 point 10).
        let Self(breaker) = self;
        breaker.send(helper)
    }
}

/// The daemon's helper entry points, given its whole arguments: the exit
/// status of the helper they name, or `None` when they name none. Each
/// platform knows both names: `--exec-command`, the exec helper, works only
/// on Unix, and `--break-console`, the Ctrl+Break helper, only on Windows;
/// either elsewhere is an invalid invocation, 125.
pub fn helper(arguments: &[OsString]) -> Option<u8> {
    let (name, rest) = arguments.split_first()?;
    let (_, run) = HELPERS.iter().find(|(helper, _)| name == helper)?;
    Some(run(rest))
}

/// A helper: it runs on the arguments after its name and returns its exit
/// status.
type Run = fn(&[OsString]) -> u8;

/// Each helper's argument and the helper it runs.
const HELPERS: [(&str, Run); 2] = [
    (EXEC_HELPER, os::exec_helper),
    (BREAK_HELPER, os::break_helper),
];

/// The argument that makes the daemon the exec helper.
const EXEC_HELPER: &str = "--exec-command";
/// The argument that makes the daemon the Ctrl+Break helper.
const BREAK_HELPER: &str = "--break-console";

#[cfg(unix)]
#[path = "pty.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "pty.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_failure_names_its_status() {
        let own = StartFailure::own("cannot");
        assert_eq!((own.status, own.message), (125, "cannot"));
        let missing = StartFailure::launch(127);
        assert_eq!(
            (missing.status, missing.message),
            (127, "command not found")
        );
        let refused = StartFailure::launch(126);
        assert_eq!(
            (refused.status, refused.message),
            (126, "command cannot be executed")
        );
    }

    /// Either helper given no arguments is an invalid invocation, on every
    /// platform; anything else is no helper.
    #[test]
    fn only_a_helper_argument_names_a_helper() {
        assert_eq!(helper(&[]), None);
        assert_eq!(helper(&["--socket".into()]), None);
        assert_eq!(helper(&[EXEC_HELPER.into()]), Some(125));
        assert_eq!(helper(&[BREAK_HELPER.into()]), Some(125));
    }
}
