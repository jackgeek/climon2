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
use climon2_platform::{
    pty::{self, Clock as _, Hosted, Start, StartFailure},
    waiting::Watch,
};
use std::{
    io,
    process::Command,
    time::{Duration, Instant},
};

/// How soon job looks follow each other while the terminal is active.
const OBSERVE_JOBS: Duration = Duration::from_millis(100);
/// How long after its last input or output the terminal stays active.
const ACTIVE: Duration = Duration::from_secs(1);
/// How soon job looks follow each other once the terminal is quiet.
const QUIET_LOOKS: Duration = Duration::from_secs(1);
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
    job_looks: JobLooks,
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
        let hosted = Hosted::start(start, startup.0, &crate::limits::Startup).map_err(failure)?;
        tracing::debug!(command_pid = hosted.pid(), "command terminal created");
        Ok(Self {
            hosted,
            job_looks: JobLooks::new(crate::timers::now()),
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
        let written = self.hosted.write(bytes);
        self.job_looks.carried(&written);
        written
    }

    /// Waits at most `timeout` for output (or hangup) without reading it,
    /// or for any of `others`; on Windows also for the command's end
    /// ([`Hosted::wait`]); and, when `room` is wanted, once the terminal
    /// takes input again.
    pub fn wait<'a>(&'a self, others: Vec<Watch<'a>>, room: bool, timeout: Duration) {
        if room {
            return self.hosted.wait_for_room(others, timeout);
        }
        self.hosted.wait(others, timeout);
    }

    /// The session loop's wait while a test hook that it finds by looking
    /// at a file is set: at most `open` for output or for `signals`, which on
    /// Unix tell of the command's end (#2142); after hang-up, with no
    /// terminal to wait on and so no output to end the wait, `closed` on the
    /// daemon's clock.
    #[cfg(feature = "test-hooks")]
    pub fn wait_readable(&self, signals: Watch<'_>, open: Duration, closed: Duration) {
        if self.hosted.wait_readable(vec![signals], open) {
            return;
        }
        crate::timers::look_again(closed);
    }

    /// Only the session output pump calls this, while the terminal is open.
    pub fn read_output(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let read = self.hosted.read(bytes);
        self.job_looks.carried(&read);
        read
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
    /// paced by [`JobLooks`], as each look lists the terminal's processes.
    pub fn observe_jobs(&mut self) -> io::Result<()> {
        let hosted = &mut self.hosted;
        self.job_looks
            .run(crate::timers::now, || hosted.observe_jobs())
    }

    /// When the next job look is due, on the daemon's clock.
    pub fn next_look(&self) -> Instant {
        self.job_looks.due()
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

/// What the command's start waits on, made before the daemon's diagnostics
/// are captured: the command must have started within [`COMMAND_TIMEOUT`]
/// of it, on the start-up's clock (`limits::Startup`).
pub(crate) struct ExecListener(pty::Startup);

impl ExecListener {
    pub fn bind(options: &Options) -> Result<Self, Failure> {
        let deadline = crate::limits::Startup.now() + COMMAND_TIMEOUT;
        pty::Startup::bind(&options.socket, options.id.as_str(), deadline)
            .map(Self)
            .map_err(failure)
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

/// When the command session's job groups are looked at (#1461). While the
/// terminal carried input or output within [`ACTIVE`], as when a shell
/// starts the jobs it was told to, a look follows the last one's end by
/// [`OBSERVE_JOBS`]; once it has been quiet, by [`QUIET_LOOKS`], so a session
/// that prints nothing wakes its daemon rarely. Either period counts from
/// when the last look ended: a look slower than its period, as on a loaded
/// machine, still leaves a period of turns without one (#645).
struct JobLooks {
    ended: Instant,
    active_until: Instant,
    /// The terminal carried bytes since the last [`JobLooks::run`].
    touched: bool,
}

impl JobLooks {
    /// The terminal counts as active at `now`, as its command just started.
    fn new(now: Instant) -> Self {
        Self {
            ended: now,
            active_until: now + ACTIVE,
            touched: false,
        }
    }

    /// A read or write of the terminal: bytes it carried make the next run
    /// note the terminal active.
    fn carried(&mut self, result: &io::Result<usize>) {
        self.touched |= matches!(result, Ok(count) if *count > 0);
    }

    /// When the next look is due. Bytes not yet noted keep the terminal
    /// active.
    fn due(&self) -> Instant {
        let soon = self.ended + OBSERVE_JOBS;
        if self.touched || soon <= self.active_until {
            return soon;
        }
        self.ended + QUIET_LOOKS
    }

    /// Runs `look` if it is due by `clock`, returning its result.
    fn run(
        &mut self,
        clock: impl Fn() -> Instant,
        look: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        let now = clock();
        if std::mem::take(&mut self.touched) {
            self.active_until = now + ACTIVE;
        }
        if now < self.due() {
            return Ok(());
        }
        let result = look();
        self.ended = clock();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ACTIVE, CommandResult, ExitStatus, JobLooks, OBSERVE_JOBS, QUIET_LOOKS, StartFailure,
        command_result, failure, no_break,
    };
    use climon2_platform::clock::epoch;
    use std::{
        cell::{Cell, RefCell},
        io,
        num::NonZeroU32,
        time::Duration,
    };

    const TICK: Duration = Duration::from_nanos(1);

    #[test]
    fn a_console_without_ctrl_break_answers_unsupported() {
        let error = no_break().unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
    }

    /// A clock the test moves, and the times at which a look ran, both
    /// counted from the clock's start.
    struct Turns {
        now: Cell<Duration>,
        runs: RefCell<Vec<Duration>>,
        looks: RefCell<JobLooks>,
    }

    impl Turns {
        fn new() -> Self {
            Self {
                now: Cell::default(),
                runs: RefCell::default(),
                looks: RefCell::new(JobLooks::new(epoch())),
            }
        }

        /// One turn at `now` whose look, if it runs, takes `lasting`.
        fn turn(&self, now: Duration, lasting: Duration) {
            self.now.set(now);
            let look = || {
                self.runs.borrow_mut().push(self.now.get());
                self.now.set(self.now.get() + lasting);
                Ok(())
            };
            let clock = || epoch() + self.now.get();
            self.looks.borrow_mut().run(clock, look).unwrap();
        }

        /// The terminal's last read or write came to `result`.
        fn carried(&self, result: io::Result<usize>) {
            self.looks.borrow_mut().carried(&result);
        }

        fn due(&self) -> Duration {
            self.looks.borrow().due() - epoch()
        }

        fn runs(&self) -> Vec<Duration> {
            self.runs.borrow().clone()
        }
    }

    /// While the command has just started, a look is due once its period
    /// has passed, and not again within the next.
    #[test]
    fn an_active_terminal_is_looked_at_once_per_period() {
        let turns = Turns::new();
        assert_eq!(turns.due(), OBSERVE_JOBS);
        turns.turn(OBSERVE_JOBS - TICK, Duration::ZERO);
        assert!(turns.runs().is_empty());
        turns.turn(OBSERVE_JOBS, Duration::ZERO);
        turns.turn(OBSERVE_JOBS, Duration::ZERO);
        assert_eq!(turns.runs(), [OBSERVE_JOBS]);
        assert_eq!(turns.due(), OBSERVE_JOBS * 2);
    }

    /// #645: a job look slower than its period, as the /proc scan is under
    /// load, still leaves a whole period of turns without a look after it.
    #[test]
    fn a_look_slower_than_its_period_waits_a_period_after_it_ended() {
        let turns = Turns::new();
        turns.turn(OBSERVE_JOBS, OBSERVE_JOBS * 3);
        let ended = OBSERVE_JOBS * 4;
        turns.turn(ended, Duration::ZERO);
        turns.turn(ended + OBSERVE_JOBS - TICK, Duration::ZERO);
        assert_eq!(turns.runs(), [OBSERVE_JOBS]);
        turns.turn(ended + OBSERVE_JOBS, Duration::ZERO);
        assert_eq!(turns.runs(), [OBSERVE_JOBS, ended + OBSERVE_JOBS]);
    }

    /// #1461: once the terminal carried nothing for `ACTIVE`, looks follow
    /// each other by `QUIET_LOOKS`; bytes it carries, read or written, bring
    /// the short period back for `ACTIVE` from the turn that notes them,
    /// and an empty read or a failed one does not.
    #[test]
    fn a_quiet_terminal_is_looked_at_rarely_until_it_carries_bytes() {
        let turns = Turns::new();
        turns.turn(ACTIVE, Duration::ZERO);
        assert_eq!(turns.due(), ACTIVE + QUIET_LOOKS);
        turns.carried(Ok(0));
        turns.carried(Err(io::ErrorKind::WouldBlock.into()));
        assert_eq!(turns.due(), ACTIVE + QUIET_LOOKS);

        turns.carried(Ok(1));
        assert_eq!(turns.due(), ACTIVE + OBSERVE_JOBS);
        let noted = ACTIVE + QUIET_LOOKS * 5;
        turns.turn(noted, Duration::ZERO);
        assert_eq!(turns.due(), noted + OBSERVE_JOBS);
        let last = noted + ACTIVE - OBSERVE_JOBS;
        turns.turn(last, Duration::ZERO);
        assert_eq!(turns.due(), noted + ACTIVE);
        turns.turn(noted + ACTIVE, Duration::ZERO);
        assert_eq!(turns.due(), noted + ACTIVE + QUIET_LOOKS);
        assert_eq!(turns.runs(), [ACTIVE, noted, last, noted + ACTIVE]);
    }

    #[test]
    fn a_failed_look_is_returned() {
        let mut looks = JobLooks::new(epoch());
        let failed = || Err(io::Error::other("look failed"));
        let error = looks.run(|| epoch() + ACTIVE, failed).unwrap_err();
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
