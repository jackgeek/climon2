use crate::{args::Options, startup::Failure};
use climon2_core::{enclosing::TERMINAL_VARIABLE, exit::ExitStatus, wire::CommandResult};
use climon2_platform::{
    enclosing, peer, process, runtime,
    waiting::{self, Interest, Watch},
};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read, Write},
    os::{fd::BorrowedFd, unix::process::CommandExt},
    path::PathBuf,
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

pub(crate) struct Pty {
    master: Option<Box<dyn MasterPty + Send>>,
    /// The command's output and input, through an owned duplicate of the master. Not
    /// portable-pty's writer, whose drop types a newline and end-of-file key.
    master_io: Option<File>,
    pid: u32,
    session: process::TerminalSession,
    job_looks: JobLooks,
    /// The reaped command's result; `None` until it is reaped.
    status: Option<CommandResult>,
}

impl Pty {
    pub fn spawn(options: &Options, startup: ExecListener) -> Result<Self, Failure> {
        let (pair, terminal) = open_pair(options.size)?;
        let pid = start_command(pair.slave.as_ref(), options, &startup.path, terminal)?;
        drop(pair.slave);
        let pty = Self::from_master(pair.master, pid, terminal)?;
        tracing::debug!(command_pid = pid, "command terminal created");
        startup.confirm().map(|()| pty)
    }

    fn from_master(
        master: Box<dyn MasterPty + Send>,
        pid: u32,
        terminal: process::Terminal,
    ) -> Result<Self, Failure> {
        let session = process::TerminalSession::new(pid, terminal)
            .map_err(|_| Failure::own("cannot identify command session"))?;
        let mut pty = Self {
            master: Some(master),
            master_io: None,
            pid,
            session,
            job_looks: JobLooks::new(),
            status: None,
        };
        // The master stays open as long as `pty` holds it, so the borrow is valid.
        let master = unsafe { BorrowedFd::borrow_raw(pty.fd()) };
        pty.master_io = Some(File::from(
            master
                .try_clone_to_owned()
                .map_err(|_| Failure::own("cannot open terminal input"))?,
        ));
        climon2_platform::pty::set_nonblocking(master)
            .map_err(|_| Failure::own("cannot configure command terminal"))?;
        Ok(pty)
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }
    fn master(&self) -> &dyn MasterPty {
        self.master.as_ref().expect("live PTY").as_ref()
    }
    fn fd(&self) -> i32 {
        self.master().as_raw_fd().expect("macOS PTY descriptor")
    }
    /// After hang-up there is no terminal left to resize.
    pub fn resize(&self, value: climon2_core::protocol::TerminalSize) -> io::Result<()> {
        let Some(master) = &self.master else {
            return Ok(());
        };
        master
            .resize(size(value))
            .map_err(|_| super::io_error("terminal resize failed"))
    }
    /// Never reached: without `break-v1` no Open selects it (#326).
    pub fn send_break(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        #[cfg(feature = "test-hooks")]
        if crate::startup::selected_fault("pty-write") {
            return Err(super::io_error("controlled PTY write fault"));
        }
        #[cfg(feature = "test-hooks")]
        let bytes = trickle(bytes);
        // After hang-up nothing reads the terminal; pending bytes are dropped.
        let Some(master_io) = &mut self.master_io else {
            return Ok(bytes.len());
        };
        let written = master_io.write(bytes);
        self.job_looks.carried(&written);
        written
    }
    /// Waits at most `timeout` for output (or hangup) without reading it:
    /// the session loop's wait while a test hook it polls is configured.
    #[cfg(feature = "test-hooks")]
    pub fn wait_readable(&self, timeout: std::time::Duration) {
        if self.master.is_none() {
            std::thread::sleep(timeout);
            return;
        }
        // The master stays open while `self` holds it, so the borrow is valid.
        let master = unsafe { BorrowedFd::borrow_raw(self.fd()) };
        // An interrupted or failed wait only ends this wait early; the next read reports errors.
        let _ = waiting::wait(&mut [Watch::new(master, Interest::Read)], timeout);
    }
    /// Only the session output pump calls this, while the terminal is open. Reading through
    /// the input duplicate adds no master handle that hanging up would have to close.
    pub fn read_output(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let mut master_io = self.master_io.as_ref().expect("live PTY");
        let read = master_io.read(bytes);
        self.job_looks.carried(&read);
        read
    }
    pub fn try_wait(&mut self) -> io::Result<Option<CommandResult>> {
        if self.status.is_none() {
            self.reap()?;
        }
        Ok(self.status.clone())
    }
    /// The reaped command's result, without reaping.
    pub fn result(&self) -> Option<CommandResult> {
        self.status.clone()
    }
    fn reap(&mut self) -> io::Result<()> {
        if let Some(status) = process::try_wait(self.pid)? {
            self.exited(status)?;
        }
        Ok(())
    }
    /// Records the reaped command's result.
    fn exited(&mut self, status: ExitStatus) -> io::Result<CommandResult> {
        let result = command_result(status)?;
        self.status = Some(result.clone());
        Ok(result)
    }
    fn close_master(&mut self) {
        close(&mut self.master, &mut self.master_io);
    }
    /// Closes the terminal without waiting; `end_hangup` follows once the
    /// hang-up grace has elapsed.
    pub fn hang_up(&mut self) -> io::Result<()> {
        if self.status.is_none() {
            self.session.observe()?;
        }
        self.close_master();
        Ok(())
    }

    /// Kills what remains of the command session; the command's result.
    pub fn end_hangup(&mut self) -> io::Result<CommandResult> {
        #[cfg(feature = "test-hooks")]
        if crate::startup::selected_fault("end-hangup") {
            return Err(super::io_error("controlled hang-up fault"));
        }
        match self.status.clone() {
            Some(result) => self.session.kill().map(|()| result),
            None => self.reap_hung_up(),
        }
    }

    fn reap_hung_up(&mut self) -> io::Result<CommandResult> {
        let status = process::end_hangup(&mut self.session)?;
        self.exited(status)
    }

    /// The daemon loop failed, so the command session gets its grace here.
    pub fn abandon(&mut self) {
        let _ = self.hang_up();
        std::thread::sleep(climon2_core::protocol::HANGUP_GRACE);
        let _ = self.end_hangup();
    }

    pub fn finish(&mut self) -> io::Result<()> {
        self.close_master();
        self.session.kill()
    }

    /// Records the command session's job groups while its leader may still hold the terminal;
    /// paced by [`JobLooks`] on the turn `clock`, as each look lists the terminal's processes.
    pub fn observe_jobs(&mut self, clock: impl Fn() -> Duration) -> io::Result<()> {
        let session = &mut self.session;
        self.job_looks.run(clock, || session.observe())
    }

    /// When the next job look is due, on the turn clock.
    pub fn next_look(&self) -> Duration {
        self.job_looks.due()
    }

    /// The command's output, for the session loop's wait; none after hang-up.
    pub fn watch(&self) -> Option<Watch<'_>> {
        let master = self.master.as_ref()?.as_raw_fd()?;
        // The master stays open while `self` holds it, so the borrow is valid.
        Some(Watch::new(
            unsafe { BorrowedFd::borrow_raw(master) },
            Interest::Read,
        ))
    }
}

/// A reaped command's result: a normal exit keeps its raw status and a
/// signal its number, never folded together.
fn command_result(status: ExitStatus) -> io::Result<CommandResult> {
    match status {
        ExitStatus::Command(code) => Ok(CommandResult::Exit { code }),
        ExitStatus::Signal(number) => Ok(CommandResult::Signal { number, name: None }),
        _ => Err(super::io_error("not a command's wait status")),
    }
}

/// Closes every master handle, the input duplicate first, without writing to it.
fn close(master: &mut Option<Box<dyn MasterPty + Send>>, master_io: &mut Option<File>) {
    master_io.take();
    master.take();
}

/// The allocation lock is held only while the pair is opened. The slave's device is
/// captured now, while it exists, to scope every later session kill to this terminal.
fn open_pair(
    terminal: climon2_core::protocol::TerminalSize,
) -> Result<(portable_pty::PtyPair, process::Terminal), Failure> {
    let pair = {
        let _allocation = climon2_platform::pty::allocation()
            .map_err(|_| Failure::own("cannot lock terminal allocation"))?;
        native_pty_system().openpty(size(terminal))
    }
    .map_err(|_| Failure::own("cannot allocate command terminal"))?;
    let device = slave_terminal(pair.master.as_ref())?;
    Ok((pair, device))
}

fn slave_terminal(master: &dyn MasterPty) -> Result<process::Terminal, Failure> {
    let path = master
        .tty_name()
        .ok_or_else(|| Failure::own("cannot identify command terminal"))?;
    process::Terminal::from_path(&path)
        .map_err(|_| Failure::own("cannot identify command terminal"))
}

fn start_command(
    slave: &dyn portable_pty::SlavePty,
    options: &Options,
    startup_path: &std::path::Path,
    terminal: process::Terminal,
) -> Result<u32, Failure> {
    let mut command = command_builder(options, startup_path)?;
    let terminal = enclosing::terminal(terminal.device())
        .map_err(|_| Failure::own("cannot identify command terminal"))?;
    command.env(TERMINAL_VARIABLE, terminal.to_string());
    spawn_child(slave, command, options)
}

fn command_builder(
    options: &Options,
    startup_path: &std::path::Path,
) -> Result<CommandBuilder, Failure> {
    let mut command = CommandBuilder::new(
        std::env::current_exe().map_err(|_| Failure::own("cannot locate daemon executable"))?,
    );
    command.args([
        "--exec-command",
        startup_path
            .to_str()
            .ok_or_else(|| Failure::own("invalid startup path"))?,
        shell_policy(),
    ]);
    command.arg(&options.cwd);
    command.arg(&options.command);
    command.args(&options.arguments);
    command.cwd(&options.cwd);
    command.env_clear();
    for (key, value) in std::env::vars_os() {
        command.env(key, value);
    }
    Ok(command)
}

/// portable-pty always supplies SHELL, so the helper must know whether it was really set.
fn shell_policy() -> &'static str {
    if std::env::var_os("SHELL").is_none() {
        return "unset-shell";
    }
    "keep-shell"
}

fn spawn_child(
    slave: &dyn portable_pty::SlavePty,
    command: CommandBuilder,
    options: &Options,
) -> Result<u32, Failure> {
    process::validate_cwd(&options.cwd).map_err(|_| Failure {
        code: 126,
        message: "command working directory is not accessible",
    })?;
    process::before_fork();
    let child = slave
        .spawn_command(command)
        .map_err(|_| Failure::own("cannot start command terminal"))?;
    let pid = child
        .process_id()
        .ok_or_else(|| Failure::own("command process identity unavailable"))?;
    drop(child);
    Ok(pid)
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.close_master();
        if self.status.is_none() {
            let _ = self.session.kill();
            let _ = process::wait(self.pid);
        }
    }
}

fn size(value: climon2_core::protocol::TerminalSize) -> PtySize {
    PtySize {
        rows: value.rows,
        cols: value.cols,
        pixel_width: 0,
        pixel_height: 0,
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

pub(crate) struct ExecListener {
    listener: runtime::SocketListener,
    path: PathBuf,
    deadline: Instant,
}

impl ExecListener {
    /// Beside the session's socket, in the directory [`Resources::prepare`]
    /// found private.
    ///
    /// [`Resources::prepare`]: super::startup::Resources::prepare
    pub fn bind(options: &Options) -> Result<Self, Failure> {
        let path = options
            .socket
            .with_file_name(format!("{}.exec", options.id));
        let listener =
            runtime::bind(&path).map_err(|_| Failure::own("cannot bind command startup socket"))?;
        let startup = Self {
            listener,
            path,
            deadline: Instant::now() + command_timeout(),
        };
        startup
            .listener
            .set_nonblocking(true)
            .map_err(|_| Failure::own("cannot configure command startup socket"))?;
        Ok(startup)
    }

    fn confirm(&self) -> Result<(), Failure> {
        let mut stream = self.accept()?;
        stream
            .set_nonblocking(true)
            .map_err(|_| Failure::own("cannot configure command startup confirmation"))?;
        confirm_exec(&mut stream, self.deadline)
    }

    fn accept(&self) -> Result<runtime::SocketStream, Failure> {
        while !super::passed(self.deadline, Instant::now()) {
            if let Some(stream) = super::unless_would_block(peer::accept(&self.listener))
                .map_err(|_| Failure::own("command startup connection failed"))?
            {
                return Ok(stream);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        Err(Failure::own("command startup deadline exceeded"))
    }
}

impl Drop for ExecListener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn exec_command(arguments: &[OsString]) -> u8 {
    exec(arguments).unwrap_or(125)
}

/// Unix terminals have no Ctrl+Break, so hello never advertises `break-v1`
/// (#326).
pub(crate) const BREAK: Option<climon2_core::wire::Family> = None;

/// Windows' Ctrl+Break helper; nothing starts the daemon this way on Unix.
pub fn break_command(_arguments: &[OsString]) -> u8 {
    125
}

fn exec(arguments: &[OsString]) -> io::Result<u8> {
    if arguments.len() < 4 {
        return Err(super::io_error("invalid command invocation"));
    }
    let mut stream = runtime::SocketStream::connect(&arguments[0])?;
    peer::authenticate(&stream)?;
    stream.write_all(&[0])?;
    execute(arguments, &mut stream)
}

/// Returns only when exec failed; success replaces this process.
fn execute(arguments: &[OsString], stream: &mut runtime::SocketStream) -> io::Result<u8> {
    let error = command(arguments).exec();
    let code = launch_code(&error, std::path::Path::new(&arguments[2]));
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
fn launch_code(error: &io::Error, cwd: &std::path::Path) -> u8 {
    if error.kind() == io::ErrorKind::NotFound && cwd.is_dir() {
        return 127;
    }
    126
}

fn confirm_exec(stream: &mut runtime::SocketStream, deadline: Instant) -> Result<(), Failure> {
    let mut bytes = [u8::default(); 2];
    let mut length = 0;
    while !super::passed(deadline, Instant::now()) {
        let code = confirmation_read(stream, &mut bytes, &mut length)
            .map_err(|_| Failure::own("command startup confirmation failed"))?;
        if let Some(code) = code {
            return launched(code);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Err(Failure::own("command startup deadline exceeded"))
}

fn launched(code: u8) -> Result<(), Failure> {
    if code == 0 {
        return Ok(());
    }
    Err(Failure::launch(u32::from(code)))
}

/// A 0-byte read is EOF: the helper's CLOEXEC connection closed.
fn confirmation_read(
    stream: &mut runtime::SocketStream,
    bytes: &mut [u8; 2],
    length: &mut usize,
) -> io::Result<Option<u8>> {
    match super::unless_would_block(stream.read(&mut bytes[*length..]))? {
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
        _ => Err(super::io_error("invalid command confirmation")),
    }
}

/// The `pty-write-partial` fault: every PTY write takes one byte, slowly.
#[cfg(feature = "test-hooks")]
fn trickle(bytes: &[u8]) -> &[u8] {
    if !crate::startup::selected_fault("pty-write-partial") {
        return bytes;
    }
    std::thread::sleep(std::time::Duration::from_millis(5));
    &bytes[..bytes.len().min(1)]
}

/// When the command session's job groups are looked at, on the turn clock
/// (#1461). While the terminal carried input or output within `ACTIVE`, as
/// when a shell starts the jobs it was told to, a look follows the last
/// one's end by `OBSERVE_JOBS`; once it has been quiet, by `QUIET_LOOKS`,
/// so a session that prints nothing wakes its daemon rarely. Either period
/// counts from when the last look ended: a look slower than its period, as
/// on a loaded machine, still leaves a period without one (#645).
struct JobLooks {
    ended: Duration,
    active_until: Duration,
    /// The terminal carried bytes since the last [`JobLooks::run`].
    touched: bool,
}

impl JobLooks {
    /// The terminal counts as active from the clock's start, as its
    /// command just started.
    fn new() -> Self {
        Self {
            ended: Duration::ZERO,
            active_until: ACTIVE,
            touched: false,
        }
    }

    /// A read or write of the terminal: bytes it carried make the next
    /// run note the terminal active.
    fn carried(&mut self, result: &io::Result<usize>) {
        self.touched |= matches!(result, Ok(count) if *count > 0);
    }

    /// When the next look is due. Bytes not yet noted keep the terminal
    /// active.
    fn due(&self) -> Duration {
        let soon = self.ended + OBSERVE_JOBS;
        if self.touched || soon <= self.active_until {
            return soon;
        }
        self.ended + QUIET_LOOKS
    }

    /// Runs `look` if it is due by `clock`, returning its result.
    fn run(
        &mut self,
        clock: impl Fn() -> Duration,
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
    use super::{ACTIVE, JobLooks, OBSERVE_JOBS, QUIET_LOOKS};
    use std::{
        cell::{Cell, RefCell},
        io,
        time::Duration,
    };

    const TICK: Duration = Duration::from_nanos(1);

    /// A turn clock the test moves, and the times at which a look ran.
    #[derive(Default)]
    struct Turns {
        now: Cell<Duration>,
        runs: RefCell<Vec<Duration>>,
    }

    impl Turns {
        fn at(&self, now: Duration) {
            self.now.set(now);
        }

        /// One turn whose look, if it runs, takes `lasting`.
        fn turn(&self, looks: &mut JobLooks, lasting: Duration) {
            looks
                .run(
                    || self.now.get(),
                    || {
                        self.runs.borrow_mut().push(self.now.get());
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

    /// A terminal that carried `count` bytes.
    fn carried(looks: &mut JobLooks, count: usize) {
        looks.carried(&Ok(count));
    }

    /// While the command has just started, a look is due once its period
    /// has passed, and not again within the next.
    #[test]
    fn an_active_terminal_is_looked_at_once_per_period() {
        let turns = Turns::default();
        let mut looks = JobLooks::new();
        assert_eq!(looks.due(), OBSERVE_JOBS);
        turns.at(OBSERVE_JOBS - TICK);
        turns.turn(&mut looks, Duration::ZERO);
        assert!(turns.runs().is_empty());
        turns.at(OBSERVE_JOBS);
        turns.turn(&mut looks, Duration::ZERO);
        turns.turn(&mut looks, Duration::ZERO);
        assert_eq!(turns.runs(), [OBSERVE_JOBS]);
        assert_eq!(looks.due(), OBSERVE_JOBS * 2);
    }

    /// #645: a job look slower than its period, as the /proc scan is under
    /// load, still leaves a whole period of turns without a look after it.
    #[test]
    fn a_look_slower_than_its_period_waits_a_period_after_it_ended() {
        let turns = Turns::default();
        let mut looks = JobLooks::new();
        turns.at(OBSERVE_JOBS);
        turns.turn(&mut looks, OBSERVE_JOBS * 3);
        let ended = OBSERVE_JOBS * 4;
        turns.turn(&mut looks, Duration::ZERO);
        turns.at(ended + OBSERVE_JOBS - TICK);
        turns.turn(&mut looks, Duration::ZERO);
        assert_eq!(turns.runs(), [OBSERVE_JOBS]);
        turns.at(ended + OBSERVE_JOBS);
        turns.turn(&mut looks, Duration::ZERO);
        assert_eq!(turns.runs(), [OBSERVE_JOBS, ended + OBSERVE_JOBS]);
    }

    /// #1461: once the terminal carried nothing for `ACTIVE`, looks follow
    /// each other by `QUIET_LOOKS`; bytes it carries, read or written, bring
    /// the short period back for `ACTIVE` from the turn that notes them,
    /// and an empty read or a failed one does not.
    #[test]
    fn a_quiet_terminal_is_looked_at_rarely_until_it_carries_bytes() {
        let turns = Turns::default();
        let mut looks = JobLooks::new();
        turns.at(ACTIVE);
        turns.turn(&mut looks, Duration::ZERO);
        assert_eq!(looks.due(), ACTIVE + QUIET_LOOKS);
        carried(&mut looks, 0);
        looks.carried(&Err(io::ErrorKind::WouldBlock.into()));
        assert_eq!(looks.due(), ACTIVE + QUIET_LOOKS);

        carried(&mut looks, 1);
        assert_eq!(looks.due(), ACTIVE + OBSERVE_JOBS);
        let noted = ACTIVE + QUIET_LOOKS * 5;
        turns.at(noted);
        turns.turn(&mut looks, Duration::ZERO);
        assert_eq!(looks.due(), noted + OBSERVE_JOBS);
        turns.at(noted + ACTIVE - OBSERVE_JOBS);
        turns.turn(&mut looks, Duration::ZERO);
        assert_eq!(looks.due(), noted + ACTIVE);
        turns.at(noted + ACTIVE);
        turns.turn(&mut looks, Duration::ZERO);
        assert_eq!(looks.due(), noted + ACTIVE + QUIET_LOOKS);
        assert_eq!(
            turns.runs(),
            [ACTIVE, noted, noted + ACTIVE - OBSERVE_JOBS, noted + ACTIVE]
        );
    }

    #[test]
    fn a_failed_look_is_returned() {
        let mut looks = JobLooks::new();
        let error = looks
            .run(|| ACTIVE, || Err(io::Error::other("look failed")))
            .unwrap_err();
        assert_eq!(error.to_string(), "look failed");
    }
}
