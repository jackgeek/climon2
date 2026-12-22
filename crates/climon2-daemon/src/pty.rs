//! The session's command on its terminal, the same on every platform: the
//! mechanism is `climon2_platform::pty`'s `Hosted` (#1659; the decision on
//! where native code lives, #1587). The daemon keeps its policy here: the
//! fault hooks and the test trickle, the command's result as the wire carries
//! it, the pacing of job looks, the hang-up grace when the loop fails, the
//! log lines, and how a start failure ends the session. The command inherits
//! the daemon's environment, the session's that `exec` built, and the
//! platform adds the session's terminal.
use crate::{args::Options, startup::Failure};
use climon2_core::{
    exit::ExitStatus,
    protocol::TerminalSize,
    wire::{CommandResult, Family},
};
use climon2_platform::pty::{self, Hosted, Start, StartFailure};
use std::{
    io,
    process::Command,
    time::{Duration, Instant},
};

const OBSERVE_JOBS: Duration = Duration::from_millis(100);
/// How long a command has to start, inside the launcher's five seconds.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(4);

/// Hello advertises `break-v1` only where a console has Ctrl+Break: on
/// Windows, never on Unix (#326).
pub(crate) const BREAK: Option<Family> = if pty::CTRL_BREAK {
    Some(Family::BreakV1)
} else {
    None
};

pub(crate) struct Pty {
    hosted: Hosted,
    job_looks: Paced,
    /// The command's result; `None` until its leader has exited.
    status: Option<CommandResult>,
}

impl Pty {
    pub fn spawn(options: &Options, startup: ExecListener) -> Result<Self, Failure> {
        let start = Start {
            command: &options.command,
            arguments: &options.arguments,
            cwd: &options.cwd,
            rows: options.size.rows,
            cols: options.size.cols,
            helper: own_executable()?,
        };
        let hosted = Hosted::start(start, startup.0, &Timers).map_err(failure)?;
        tracing::debug!(command_pid = hosted.pid(), "command terminal created");
        Ok(Self {
            hosted,
            job_looks: Paced::new(OBSERVE_JOBS, crate::timers::now()),
            status: None,
        })
    }

    pub fn pid(&self) -> u32 {
        self.hosted.pid()
    }

    pub fn resize(&self, value: TerminalSize) -> io::Result<()> {
        self.hosted.resize(value.rows, value.cols)
    }

    /// Ctrl+Break for the command's console, through the daemon's own
    /// executable as the helper. A console without one, as on Unix, where
    /// hello never offers `break-v1` (#326), answers that it is unsupported.
    pub fn send_break(&self) -> io::Result<()> {
        self.hosted.breaker().map_or_else(no_break, send_break)
    }

    pub fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        #[cfg(feature = "test-hooks")]
        if crate::startup::selected_fault("pty-write") {
            return Err(super::io_error("controlled PTY write fault"));
        }
        #[cfg(feature = "test-hooks")]
        let bytes = trickle(bytes);
        self.hosted.write(bytes)
    }

    /// Waits at most `open` for output (or hangup) without reading it;
    /// after hang-up, with no terminal to wait on and so no output to end
    /// the wait, `closed` on the daemon's clock.
    pub fn wait_readable(&self, open: Duration, closed: Duration) {
        if self.hosted.wait_readable(open) {
            return;
        }
        crate::timers::look_again(closed);
    }

    /// Only the session output pump calls this, while the terminal is open.
    pub fn read_output(&self, bytes: &mut [u8]) -> io::Result<usize> {
        self.hosted.read(bytes)
    }

    pub fn try_wait(&mut self) -> io::Result<Option<CommandResult>> {
        if self.status.is_none()
            && let Some(status) = self.hosted.try_wait()?
        {
            self.exited(status)?;
        }
        Ok(self.status.clone())
    }

    /// The reaped command's result, without reaping.
    pub fn result(&self) -> Option<CommandResult> {
        self.status.clone()
    }

    /// Records the command's result.
    fn exited(&mut self, status: ExitStatus) -> io::Result<CommandResult> {
        let result = command_result(status)?;
        self.status = Some(result.clone());
        Ok(result)
    }

    /// Closes the terminal without waiting; `end_hangup` follows once the
    /// hang-up grace has elapsed.
    pub fn hang_up(&mut self) -> io::Result<()> {
        self.hosted.hang_up()
    }

    /// Kills what remains of the command session; the command's result.
    pub fn end_hangup(&mut self) -> io::Result<CommandResult> {
        #[cfg(feature = "test-hooks")]
        if crate::startup::selected_fault("end-hangup") {
            return Err(super::io_error("controlled hang-up fault"));
        }
        let status = self.hosted.end_hangup()?;
        self.exited(status)
    }

    /// The daemon loop failed, so the command session gets its grace here.
    pub fn abandon(&mut self) {
        let _ = self.hang_up();
        crate::timers::pause(climon2_core::protocol::HANGUP_GRACE);
        let _ = self.end_hangup();
    }

    pub fn finish(&mut self) -> io::Result<()> {
        self.hosted.finish()
    }

    /// Records the command session's job groups while its leader may still hold the terminal;
    /// at most every `OBSERVE_JOBS`, as each look lists the terminal's processes.
    pub fn observe_jobs(&mut self) -> io::Result<()> {
        let hosted = &mut self.hosted;
        self.job_looks
            .run(crate::timers::now, || hosted.observe_jobs())
    }
}

/// The daemon's own executable, which the platform runs as its helpers.
fn own_executable() -> Result<Command, Failure> {
    std::env::current_exe()
        .map(Command::new)
        .map_err(|_| Failure::own("cannot locate daemon executable"))
}

/// Ctrl+Break through a console's breaker, with the daemon's own executable
/// as the helper.
fn send_break(breaker: pty::Breaker<'_>) -> io::Result<()> {
    let sent = std::env::current_exe()
        .map(Command::new)
        .and_then(|helper| breaker.send(helper));
    sent.inspect_err(|error| tracing::error!(%error, "the Ctrl+Break helper cannot start"))
}

/// The answer of a console that has no Ctrl+Break.
fn no_break() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the command's console has no Ctrl+Break",
    ))
}

/// A start failure ends the session with the platform's status and message.
fn failure(failure: StartFailure) -> Failure {
    Failure {
        code: failure.status,
        message: failure.message,
    }
}

/// A reaped command's result: a normal exit keeps its raw status, logged in
/// full, and a signal its number, never folded together.
fn command_result(status: ExitStatus) -> io::Result<CommandResult> {
    match status {
        ExitStatus::Command(code) => {
            tracing::info!(status = format!("{code:#010x}"), "command exited");
            Ok(CommandResult::Exit { code })
        }
        ExitStatus::Signal(number) => Ok(CommandResult::Signal { number, name: None }),
        _ => Err(super::io_error("not a command's wait status")),
    }
}

/// [`COMMAND_TIMEOUT`], or the time the test hook that replaces the launcher's
/// five seconds gives (`climon2_platform::daemon::STARTUP_MS`).
fn command_timeout() -> Duration {
    #[cfg(feature = "test-hooks")]
    {
        use climon2_platform::daemon::{STARTUP_MS, hooked_timeout};
        if let Some(timeout) = hooked_timeout(std::env::var_os(STARTUP_MS).as_deref()) {
            return timeout;
        }
    }
    COMMAND_TIMEOUT
}

/// What the command's start waits on, made before the daemon's diagnostics
/// are captured: the command must have started within [`command_timeout`]
/// of it.
pub(crate) struct ExecListener(pty::Startup);

impl ExecListener {
    pub fn bind(options: &Options) -> Result<Self, Failure> {
        let deadline = crate::timers::now() + command_timeout();
        pty::Startup::bind(&options.socket, options.id.as_str(), deadline)
            .map(Self)
            .map_err(failure)
    }
}

/// The daemon's clock, which a test build may move.
struct Timers;

impl pty::Clock for Timers {
    fn now(&self) -> Instant {
        crate::timers::now()
    }

    fn look_again(&self, period: Duration) {
        crate::timers::look_again(period);
    }
}

/// The `pty-write-partial` fault: every PTY write takes one byte, slowly.
#[cfg(feature = "test-hooks")]
fn trickle(bytes: &[u8]) -> &[u8] {
    if !crate::startup::selected_fault("pty-write-partial") {
        return bytes;
    }
    crate::timers::look_again(std::time::Duration::from_millis(5));
    &bytes[..bytes.len().min(1)]
}

/// An action paced to once per `period`, counted from when its last run
/// ended: an action slower than its period, as the job look is on a loaded
/// machine, still leaves a period of turns without it (#645).
struct Paced {
    period: Duration,
    ended: Instant,
}

impl Paced {
    fn new(period: Duration, now: Instant) -> Self {
        Self { period, ended: now }
    }

    /// Runs `action` if it is due by `clock`, returning its result.
    fn run(
        &mut self,
        clock: impl Fn() -> Instant,
        action: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if clock().saturating_duration_since(self.ended) < self.period {
            return Ok(());
        }
        let result = action();
        self.ended = clock();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CommandResult, ExitStatus, Paced, StartFailure, command_result, failure, no_break,
    };
    use climon2_platform::clock::epoch;
    use std::{
        cell::{Cell, RefCell},
        io,
        num::NonZeroU32,
        time::{Duration, Instant},
    };

    const PERIOD: Duration = Duration::from_millis(100);
    const TICK: Duration = Duration::from_nanos(1);

    #[test]
    fn a_console_without_ctrl_break_answers_unsupported() {
        let error = no_break().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    }

    /// A clock the test moves, and the times at which the action ran.
    struct Turns {
        start: Instant,
        now: Cell<Instant>,
        runs: RefCell<Vec<Duration>>,
    }

    impl Turns {
        fn new() -> Self {
            let start = epoch();
            Self {
                start,
                now: Cell::new(start),
                runs: RefCell::default(),
            }
        }

        fn at(&self, offset: Duration) {
            self.now.set(self.start + offset);
        }

        /// One turn whose action, if it runs, takes `lasting`.
        fn turn(&self, paced: &mut Paced, lasting: Duration) {
            paced
                .run(
                    || self.now.get(),
                    || {
                        self.runs.borrow_mut().push(self.now.get() - self.start);
                        self.now.set(self.now.get() + lasting);
                        Ok(())
                    },
                )
                .unwrap();
        }

        fn runs(&self) -> Vec<Duration> {
            self.runs.borrow().clone()
        }
    }

    #[test]
    fn an_action_is_due_once_its_period_has_passed() {
        let turns = Turns::new();
        let mut paced = Paced::new(PERIOD, turns.start);
        turns.at(PERIOD - TICK);
        turns.turn(&mut paced, Duration::ZERO);
        assert!(turns.runs().is_empty());
        turns.at(PERIOD);
        turns.turn(&mut paced, Duration::ZERO);
        turns.turn(&mut paced, Duration::ZERO);
        assert_eq!(turns.runs(), [PERIOD]);
    }

    /// #645: a job look slower than its period, as the /proc scan is under
    /// load, still leaves a whole period of turns without a look after it.
    #[test]
    fn an_action_slower_than_its_period_waits_a_period_after_it_ended() {
        let turns = Turns::new();
        let mut paced = Paced::new(PERIOD, turns.start);
        turns.at(PERIOD);
        turns.turn(&mut paced, PERIOD * 3);
        let ended = PERIOD * 4;
        turns.turn(&mut paced, Duration::ZERO);
        turns.at(ended + PERIOD - TICK);
        turns.turn(&mut paced, Duration::ZERO);
        assert_eq!(turns.runs(), [PERIOD]);
        turns.at(ended + PERIOD);
        turns.turn(&mut paced, Duration::ZERO);
        assert_eq!(turns.runs(), [PERIOD, ended + PERIOD]);
    }

    #[test]
    fn a_failed_action_is_returned() {
        let start = epoch();
        let mut paced = Paced::new(PERIOD, start);
        let error = paced
            .run(|| start + PERIOD, || Err(io::Error::other("look failed")))
            .unwrap_err();
        assert_eq!(error.to_string(), "look failed");
    }

    /// An exit keeps its status in full, as Windows reports it, and a
    /// signal its number; nothing else is a command's end.
    #[test]
    fn a_command_ends_with_its_full_status_or_its_signal() {
        assert_eq!(
            command_result(ExitStatus::Command(0xC000_013A)).unwrap(),
            CommandResult::Exit { code: 0xC000_013A }
        );
        let hangup = NonZeroU32::new(1).unwrap();
        assert_eq!(
            command_result(ExitStatus::Signal(hangup)).unwrap(),
            CommandResult::Signal {
                number: hangup,
                name: None
            }
        );
        assert!(command_result(ExitStatus::OwnFailure).is_err());
    }

    #[test]
    fn a_start_failure_keeps_its_status_and_message() {
        let mapped = failure(StartFailure {
            status: 127,
            message: "command not found",
        });
        assert_eq!((mapped.code, mapped.message), (127, "command not found"));
    }
}
