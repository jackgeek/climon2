//! The Unix terminal pair and the command on it: the per-user lock around
//! the pair's allocation, starting the command through the exec helper
//! (`pty.startup.unix.rs`), reaping it, hanging up its terminal and killing
//! what is left of its terminal session, job groups included. The lock
//! exists for Darwin, where concurrent `posix_openpt` calls can fail, but
//! Linux takes it too: a test holds it to keep a daemon from starting its
//! command until the test is ready.
use super::{Clock, Start, StartFailure};
use crate::{
    enclosing,
    process::unix as process,
    waiting::{Interest, Watch, wait},
};
use climon2_core::{enclosing::TERMINAL_VARIABLE, exit::ExitStatus};
use portable_pty::{CommandBuilder, MasterPty, PtyPair, PtySize, SlavePty, native_pty_system};
use std::{
    cell::Cell,
    convert::Infallible,
    ffi::OsString,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    marker::PhantomData,
    os::{
        fd::{AsRawFd, BorrowedFd},
        unix::fs::OpenOptionsExt,
    },
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

#[path = "pty.startup.unix.rs"]
mod startup;
pub(super) use startup::{Startup, exec_helper};

/// Unix terminals have no Ctrl+Break (#326).
pub(super) const CTRL_BREAK: bool = false;

/// Held only while a PTY pair is being allocated; dropping releases the lock.
pub(super) struct Allocation(File);

impl Drop for Allocation {
    fn drop(&mut self) {
        // Unlocking releases the lock even while a process forked meanwhile
        // still holds a copy of the descriptor; closing alone would not.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

fn lock_path() -> io::Result<PathBuf> {
    let directory = PathBuf::from(format!("/tmp/climon2-{}-pty", crate::unix::effective_uid()));
    crate::private::private_directory(&directory)?;
    Ok(directory.join("allocation.lock"))
}

fn lock(file: &File) -> io::Result<()> {
    // flock only reads the descriptor owned by `file`.
    while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
        crate::syscall::retry_if_interrupted(io::Error::last_os_error())?;
    }
    Ok(())
}

/// Takes this user's PTY allocation lock, waiting while another process
/// holds it.
pub(super) fn allocation() -> io::Result<Allocation> {
    locked(&lock_path()?)
}

/// The first allocation after boot creates the lock file; nothing is ever written to it.
fn locked(path: &Path) -> io::Result<Allocation> {
    let file = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    lock(&file)?;
    Ok(Allocation(file))
}

/// Makes a PTY master's reads and writes nonblocking, keeping its other status flags.
fn set_nonblocking(master: BorrowedFd<'_>) -> io::Result<()> {
    let fd = master.as_raw_fd();
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The command's output and input: a duplicate of `master`, both nonblocking.
fn terminal_io(master: BorrowedFd<'_>) -> Result<File, StartFailure> {
    let duplicate = master
        .try_clone_to_owned()
        .map_err(|_| StartFailure::own("cannot open terminal input"))?;
    set_nonblocking(master).map_err(|_| StartFailure::own("cannot configure command terminal"))?;
    Ok(File::from(duplicate))
}

/// A master read failing because the command's side of the terminal is
/// gone (EIO): the end of its output.
pub(super) fn output_ended(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::EIO)
}

/// Whether `read` found the command's side of the terminal closed: the
/// error above on Linux, no bytes on macOS.
fn at_end(read: &io::Result<usize>) -> bool {
    read.as_ref()
        .map_or_else(output_ended, |count| *count == usize::MIN)
}

/// Windows' Ctrl+Break helper; nothing starts the daemon this way on Unix.
pub(super) fn break_helper(_arguments: &[OsString]) -> u8 {
    125
}

/// Never made: a Unix terminal has no Ctrl+Break.
pub(super) struct Breaker<'a>(Infallible, PhantomData<&'a ()>);

impl Breaker<'_> {
    /// Unreachable, as no `Breaker` exists; the pattern names no field by
    /// number, so nothing here can be mutated (#1613 point 10).
    pub(super) fn send(self, _helper: Command) -> io::Result<()> {
        let Self(never, _) = self;
        match never {}
    }
}

/// The command on its terminal pair.
pub(super) struct Hosted {
    master: Option<Box<dyn MasterPty + Send>>,
    /// The command's output and input, through an owned duplicate of the master. Not
    /// portable-pty's writer, whose drop types a newline and end-of-file key.
    master_io: Option<File>,
    pid: u32,
    session: process::TerminalSession,
    /// The leader's status once it was reaped.
    ended: Option<ExitStatus>,
    /// The command's side of the terminal, held open for a leader that goes
    /// on after every process closed it ([`Self::hold_open`]).
    held: Cell<Option<File>>,
}

impl Hosted {
    pub(super) fn start(
        start: Start<'_>,
        startup: Startup,
        clock: &impl Clock,
    ) -> Result<Self, StartFailure> {
        let (pair, terminal) = open_pair(start.rows, start.cols)?;
        let pid = start_command(pair.slave.as_ref(), &start, startup.path(), terminal)?;
        drop(pair.slave);
        let hosted = Self::from_master(pair.master, pid, terminal)?;
        startup.confirm(clock).map(|()| hosted)
    }

    /// Once the command started: a failure from here on drops `hosted`, which
    /// kills and reaps it. So everything that can fail for a running command
    /// comes after `hosted` holds it, the first look at its session included
    /// (#1881).
    fn from_master(
        master: Box<dyn MasterPty + Send>,
        pid: u32,
        terminal: process::Terminal,
    ) -> Result<Self, StartFailure> {
        let unidentified = |_| StartFailure::own("cannot identify command session");
        let session = process::TerminalSession::unobserved(pid, terminal).map_err(unidentified)?;
        let mut hosted = Self {
            master: Some(master),
            master_io: None,
            pid,
            session,
            ended: None,
            held: Cell::default(),
        };
        hosted.session.observe().map_err(unidentified)?;
        // The master stays open as long as `hosted` holds it, so the borrow is valid.
        let master = unsafe { BorrowedFd::borrow_raw(hosted.fd()) };
        hosted.master_io = Some(terminal_io(master)?);
        Ok(hosted)
    }

    pub(super) fn pid(&self) -> u32 {
        self.pid
    }

    fn master(&self) -> &dyn MasterPty {
        self.master.as_ref().expect("live PTY").as_ref()
    }

    fn fd(&self) -> i32 {
        self.master().as_raw_fd().expect("PTY master descriptor")
    }

    pub(super) fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        let Some(master) = &self.master else {
            return Ok(());
        };
        master
            .resize(size(rows, cols))
            .map_err(|_| io::Error::other("terminal resize failed"))
    }

    pub(super) fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let Some(master_io) = &mut self.master_io else {
            return Ok(bytes.len());
        };
        master_io.write(bytes)
    }

    /// Reading through the input duplicate adds no master handle that
    /// hanging up would have to close.
    pub(super) fn read(&self, bytes: &mut [u8]) -> io::Result<usize> {
        let mut master_io = self.master_io.as_ref().expect("live PTY");
        let read = master_io.read(bytes);
        if self.ended.is_none() && at_end(&read) && self.hold_open().is_ok() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        read
    }

    /// Opens the command's side of the terminal, until the leader is reaped.
    /// With that side closed by every process, a Linux master stays ready
    /// with nothing to read, so each wait would end at once for as long as
    /// the leader runs (#1909); a macOS daemon was seen to sleep regardless.
    /// Held open, the master is ready again only once a process opens the
    /// terminal and prints. Only reading, and never as this process's
    /// controlling terminal, it takes nothing from the command.
    fn hold_open(&self) -> io::Result<()> {
        let path = self.master().tty_name().ok_or(io::ErrorKind::NotFound)?;
        let slave = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOCTTY)
            .open(path)?;
        self.held.set(Some(slave));
        Ok(())
    }

    /// What `interest` names of the terminal while it is open: the command's
    /// output or its end, to read, and room for its input, to write.
    fn terminal(&self, interest: Interest) -> Option<Watch<'_>> {
        self.master.as_ref()?;
        // The master stays open while `self` holds it, so the borrow is valid.
        let master = unsafe { BorrowedFd::borrow_raw(self.fd()) };
        Some(Watch::new(master, interest))
    }

    pub(super) fn wait_readable<'a>(&'a self, others: Vec<Watch<'a>>, timeout: Duration) -> bool {
        if self.master.is_none() {
            return false;
        }
        self.wait(others, timeout);
        true
    }

    pub(super) fn wait<'a>(&'a self, others: Vec<Watch<'a>>, timeout: Duration) {
        self.wait_on(others, Interest::Read, timeout);
    }

    /// The master is writable once the kernel takes input again.
    pub(super) fn wait_for_room<'a>(&'a self, others: Vec<Watch<'a>>, timeout: Duration) {
        self.wait_on(others, Interest::ReadWrite, timeout);
    }

    fn wait_on<'a>(&'a self, mut watches: Vec<Watch<'a>>, interest: Interest, timeout: Duration) {
        watches.extend(self.terminal(interest));
        // An interrupted or failed wait only ends this wait early; the
        // caller's next turn reports errors.
        let _ = wait(&mut watches, timeout);
    }

    pub(super) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        if self.ended.is_none() {
            self.ended = process::try_wait(self.pid)?;
        }
        if self.ended.is_some() {
            self.held.take();
        }
        Ok(self.ended)
    }

    /// Closes every handle on the terminal, the input duplicate first, without writing to it.
    fn close_master(&mut self) {
        self.held.take();
        self.master_io.take();
        self.master.take();
    }

    pub(super) fn hang_up(&mut self) -> io::Result<()> {
        if self.ended.is_none() {
            self.session.observe()?;
        }
        self.close_master();
        Ok(())
    }

    pub(super) fn end_hangup(&mut self) -> io::Result<ExitStatus> {
        if let Some(status) = self.ended {
            return self.session.kill().map(|()| status);
        }
        let status = process::end_hangup(&mut self.session)?;
        self.ended = Some(status);
        Ok(status)
    }

    pub(super) fn finish(&mut self) -> io::Result<()> {
        self.close_master();
        self.session.kill()
    }

    pub(super) fn observe_jobs(&mut self) -> io::Result<()> {
        self.session.observe()
    }

    pub(super) fn breaker(&self) -> Option<Breaker<'_>> {
        None
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        self.close_master();
        if self.ended.is_none() {
            self.session.end();
        }
    }
}

/// The allocation lock is held only while the pair is opened. The slave's device is
/// captured now, while it exists, to scope every later session kill to this terminal.
fn open_pair(rows: u16, cols: u16) -> Result<(PtyPair, process::Terminal), StartFailure> {
    let pair = {
        let _allocation =
            allocation().map_err(|_| StartFailure::own("cannot lock terminal allocation"))?;
        native_pty_system().openpty(size(rows, cols))
    }
    .map_err(|_| StartFailure::own("cannot allocate command terminal"))?;
    let device = slave_terminal(pair.master.as_ref())?;
    Ok((pair, device))
}

fn slave_terminal(master: &dyn MasterPty) -> Result<process::Terminal, StartFailure> {
    let path = master
        .tty_name()
        .ok_or_else(|| StartFailure::own("cannot identify command terminal"))?;
    process::Terminal::from_path(&path)
        .map_err(|_| StartFailure::own("cannot identify command terminal"))
}

fn start_command(
    slave: &dyn SlavePty,
    start: &Start<'_>,
    startup_path: &Path,
    terminal: process::Terminal,
) -> Result<u32, StartFailure> {
    let mut command = command_builder(start, startup_path)?;
    let terminal = enclosing::terminal(terminal.device())
        .map_err(|_| StartFailure::own("cannot identify command terminal"))?;
    command.env(TERMINAL_VARIABLE, terminal.to_string());
    spawn_child(slave, command, start.cwd)
}

/// The exec helper: the daemon's own executable with its own arguments, then
/// the startup socket, the shell policy, the working directory, the command
/// and its arguments. It inherits the daemon's whole environment.
fn command_builder(start: &Start<'_>, startup_path: &Path) -> Result<CommandBuilder, StartFailure> {
    let mut command = CommandBuilder::new(start.helper.get_program());
    command.args(start.helper.get_args());
    command.args([
        super::EXEC_HELPER,
        startup_path
            .to_str()
            .ok_or_else(|| StartFailure::own("invalid startup path"))?,
        shell_policy(),
    ]);
    command.arg(start.cwd);
    command.arg(start.command);
    command.args(start.arguments);
    command.cwd(start.cwd);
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
    slave: &dyn SlavePty,
    command: CommandBuilder,
    cwd: &Path,
) -> Result<u32, StartFailure> {
    process::validate_cwd(cwd).map_err(|_| StartFailure {
        status: 126,
        message: "command working directory is not accessible",
    })?;
    process::before_fork();
    let child = slave
        .spawn_command(command)
        .map_err(|_| StartFailure::own("cannot start command terminal"))?;
    let pid = child
        .process_id()
        .ok_or_else(|| StartFailure::own("command process identity unavailable"))?;
    drop(child);
    Ok(pid)
}

fn size(rows: u16, cols: u16) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        io::Read as _,
        os::fd::{AsFd, AsRawFd},
        path::PathBuf,
        process::Command,
    };

    /// Hosts a running command that ignores SIGHUP while this process may
    /// open no descriptor, so that the host fails, then says how it failed
    /// and whether the command is still a child to reap.
    #[test]
    #[ignore = "owned subprocess fixture"]
    fn hosting_fixture() {
        let (pair, terminal) = super::open_pair(24, 80).unwrap();
        let mut command = super::CommandBuilder::new("sh");
        command.args(["-c", "trap '' HUP; echo ready; exec sleep 600"]);
        super::process::before_fork();
        let child = pair.slave.spawn_command(command).unwrap();
        let pid = child.process_id().unwrap();
        let mut output = pair.master.try_clone_reader().unwrap();
        output.read_exact(&mut [0; "ready".len()]).unwrap();
        drop(output);
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: getrlimit writes only `limit`, which setrlimit only reads.
        assert_eq!(
            unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) },
            0
        );
        let exhausted = libc::rlimit {
            rlim_cur: 0,
            ..limit
        };
        assert_eq!(
            unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &exhausted) },
            0
        );
        let failure = super::Hosted::from_master(pair.master, pid, terminal).err();
        assert_eq!(unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &limit) }, 0);
        let reaped = super::process::try_wait(pid).map_err(|error| error.raw_os_error());
        println!("\n{failure:?} {reaped:?}");
        assert!(failure.is_some());
        assert_eq!(reaped, Err(Some(libc::ECHILD)));
    }

    /// #1881: a start that fails once the command's process is there, here
    /// for want of a descriptor, kills and reaps that process. In a process
    /// of its own, as the limit is the whole process's.
    #[test]
    fn issue1881_a_start_that_fails_late_kills_and_reaps_the_command() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "pty::unix::tests::hosting_fixture"])
            .args(["--ignored", "--nocapture", "--test-threads=1"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(text.contains("1 passed"), "{text}{errors}");
    }

    #[test]
    fn a_terminal_size_has_no_pixel_size() {
        assert_eq!(
            super::size(24, 80),
            super::PtySize {
                rows: 24,
                cols: 80,
                pixel_width: 0,
                pixel_height: 0,
            }
        );
    }

    #[test]
    fn the_first_allocation_creates_its_lock_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("allocation.lock");
        drop(super::locked(&path).unwrap());
        assert!(path.is_file());
    }

    /// Whether `file` takes the lock at once; it keeps it if so.
    fn takes_the_lock(file: &File) -> bool {
        // flock only reads the descriptor owned by `file`.
        unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
    }

    /// The lock is the file's, so another open of it is refused while an
    /// allocation holds it, even after the allocation's descriptor was
    /// copied, and taken once the allocation is dropped.
    #[test]
    fn an_allocation_holds_the_lock_until_it_is_dropped() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("allocation.lock");
        let allocation = super::locked(&path).unwrap();
        let copy = allocation.0.try_clone().unwrap();
        let other = File::open(&path).unwrap();
        assert!(!takes_the_lock(&other));
        drop(allocation);
        assert!(takes_the_lock(&other));
        drop(copy);
    }

    #[test]
    fn the_lock_is_in_this_users_private_folder_under_tmp() {
        let uid = crate::unix::effective_uid();
        let folder = PathBuf::from(format!("/tmp/climon2-{uid}-pty"));
        assert_eq!(super::lock_path().unwrap(), folder.join("allocation.lock"));
        let mode = std::fs::metadata(&folder).unwrap();
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&mode.permissions()) & 0o777,
            0o700
        );
    }

    /// A read-only descriptor's status flags read as zero, which is not a
    /// failure; making it nonblocking again keeps it so.
    #[test]
    fn a_read_only_descriptor_becomes_nonblocking() {
        let (reader, _writer) = std::io::pipe().unwrap();
        let fd = reader.as_raw_fd();
        assert_eq!(unsafe { libc::fcntl(fd, libc::F_GETFL) }, libc::O_RDONLY);
        super::set_nonblocking(reader.as_fd()).unwrap();
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_GETFL) },
            libc::O_RDONLY | libc::O_NONBLOCK
        );
        super::set_nonblocking(reader.as_fd()).unwrap();
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_GETFL) },
            libc::O_RDONLY | libc::O_NONBLOCK
        );
    }

    #[test]
    fn only_a_lost_terminal_ends_the_output() {
        assert!(super::output_ended(&std::io::Error::from_raw_os_error(
            libc::EIO
        )));
        assert!(!super::output_ended(&std::io::ErrorKind::WouldBlock.into()));
        assert!(!super::output_ended(&std::io::Error::other("bad")));
    }

    /// A Unix daemon is never the Ctrl+Break helper.
    #[test]
    fn the_break_helper_is_an_invalid_invocation() {
        assert_eq!(super::break_helper(&["1".into()]), 125);
    }
}
