//! The Unix half of the `process` seam, and the exception module
//! `process::unix` (ADR 0003): Unix code with no counterpart on Windows that
//! only Unix platform files, the test terminal and tests reach.
//!
//! - `pub` items are the exception module: exact wait status, signalling a
//!   process group, a terminal by its device, the terminal session's leave
//!   policy, and the step before a fork.
//! - `pub(crate)` items are for this crate's other Unix platform files:
//!   among them how a forked child keeps its descriptors from the program
//!   it execs.
//! - `pub(super)` items are the bodies of the neutral interface that Linux
//!   and macOS share; each hands them on as `os::…`.
//!
//! Linux (`process.linux.rs`, procfs) and macOS (`process.macos.rs`,
//! libproc) each say how a process is identified and listed, reached here as
//! `super::os::…`.
use super::os;
use climon2_core::{exit::ExitStatus, protocol::HANGUP_GRACE};
use std::{
    io,
    num::NonZeroU32,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::Path,
    time::Duration,
};

/// `libproc.h` listing kinds: processes of one process group, or of one controlling
/// terminal. Session kills never enumerate all processes.
#[derive(Clone, Copy)]
#[repr(u32)]
pub(super) enum ProcessList {
    Group = 2,
    Terminal = 3,
}
/// SIGKILL rounds (each followed by `KILL_SETTLE`) before members count as survivors.
const KILL_ROUNDS: usize = 100;
const KILL_SETTLE: Duration = Duration::from_millis(10);

pub(super) fn pid(value: u32) -> io::Result<i32> {
    let value = i32::try_from(value).map_err(io::Error::other)?;
    if value == 0 {
        return Err(io::Error::other("PID must be positive"));
    }
    Ok(value)
}

/// Errors (including permission failures) are deliberately not evidence of death.
pub(super) fn is_same_process(pid: u32, expected_start: u64) -> io::Result<bool> {
    Ok(os::start_time(pid)? == Some(expected_start))
}

/// When the process started, in a unit that tells it apart from a later one
/// with its PID; `None` when it's gone.
pub(crate) fn stable_start(pid: u32) -> io::Result<Option<u64>> {
    os::stable_start(pid)
}

/// The device number of the process's controlling terminal; `None` when it
/// has none or is gone.
pub(crate) fn controlling_device(pid: u32) -> io::Result<Option<u32>> {
    os::controlling_device(pid)
}

pub fn validate_cwd(path: &Path) -> io::Result<()> {
    if !std::fs::metadata(path)?.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            "command cwd is not a directory",
        ));
    }
    searchable(path)
}

fn searchable(path: &Path) -> io::Result<()> {
    let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
        .map_err(|_| io::Error::other("invalid command cwd"))?;
    if unsafe { libc::access(path.as_ptr(), libc::X_OK) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Called before each fork of a process that will not exec at once. On
/// macOS it waits out libnotify's initialisation, whose fork handler would
/// otherwise run half-initialised; on Linux there is nothing to wait for.
pub fn before_fork() {
    os::before_fork();
}

/// Marks every descriptor of this process past stdio close-on-exec. It is
/// called in a forked child, before its exec, so that the program started
/// inherits none of them: it makes only async-signal-safe calls.
pub(crate) fn close_all_on_exec() {
    os::close_all_on_exec();
}

pub fn wait(pid: u32) -> io::Result<ExitStatus> {
    reap(pid, 0)?.ok_or_else(|| io::Error::other("missing child exit status"))
}

pub fn try_wait(pid: u32) -> io::Result<Option<ExitStatus>> {
    reap(pid, libc::WNOHANG)
}

fn reap(value: u32, options: i32) -> io::Result<Option<ExitStatus>> {
    let pid = pid(value)?;
    let mut status = Default::default();
    if wait_raw(pid, &mut status, options)? == 0 {
        return Ok(None);
    }
    decode_status(status).map(Some)
}

fn wait_raw(pid: i32, status: &mut i32, options: i32) -> io::Result<i32> {
    loop {
        let result = unsafe { libc::waitpid(pid, status, options) };
        if result != -1 {
            return Ok(result);
        }
        crate::syscall::retry_if_interrupted(io::Error::last_os_error())?;
    }
}

fn decode_status(status: i32) -> io::Result<ExitStatus> {
    if libc::WIFEXITED(status) {
        return Ok(ExitStatus::Command(
            u32::try_from(libc::WEXITSTATUS(status)).map_err(io::Error::other)?,
        ));
    }
    let signal = u32::try_from(libc::WTERMSIG(status)).map_err(io::Error::other)?;
    let signal = NonZeroU32::new(signal).ok_or_else(|| io::Error::other("invalid wait status"))?;
    Ok(ExitStatus::Signal(signal))
}

#[derive(Clone, Copy, Debug)]
#[repr(i32)]
pub enum Signal {
    Hangup = libc::SIGHUP,
    Interrupt = libc::SIGINT,
    Terminate = libc::SIGTERM,
    Kill = libc::SIGKILL,
}

impl Signal {
    fn raw(self) -> i32 {
        self as i32
    }
}

/// Group 1 is launchd's and 0 means the caller's own group; refusing both also keeps
/// `kill(-1)` (every permitted process) unreachable from here.
pub fn signal_group(group: u32, signal: Signal) -> io::Result<()> {
    deliver(group_target(group)?, signal)
}

/// The `kill(2)` target for a whole process group, which is never group 0 or 1.
fn group_target(group: u32) -> io::Result<i32> {
    let group = i32::try_from(group).map_err(io::Error::other)?;
    if group <= 1 {
        return Err(io::Error::other("invalid process group"));
    }
    Ok(-group)
}

fn deliver(target: i32, signal: Signal) -> io::Result<()> {
    send(target, signal.raw())
}

/// `kill(2)`; a vanished target is not an error.
fn send(target: i32, signal: i32) -> io::Result<()> {
    match crate::syscall::checked(unsafe { libc::kill(target, signal) }) {
        Err(error) if error.raw_os_error() == Some(libc::ESRCH) => Ok(()),
        result => result.map(drop),
    }
}

/// A terminal device (e.g. a PTY slave), identified by its device number.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Terminal(u32);

impl Terminal {
    /// Only a character device names a terminal; anything else is refused.
    pub fn from_path(path: &Path) -> io::Result<Self> {
        Self::described(&std::fs::metadata(path)?)
    }

    /// The terminal `file` is open on; refused as [`Self::from_path`] does.
    pub fn from_file(file: &std::fs::File) -> io::Result<Self> {
        Self::described(&file.metadata()?)
    }

    pub fn device(self) -> u32 {
        self.0
    }

    fn described(metadata: &std::fs::Metadata) -> io::Result<Self> {
        if !metadata.file_type().is_char_device() {
            return Err(io::Error::other("not a terminal device"));
        }
        u32::try_from(metadata.rdev())
            .map(Self)
            .map_err(io::Error::other)
    }
}

/// The terminal session a command leads (its session ID is the leader's PID) on its PTY,
/// and the job-control process groups seen in it. macOS detaches the terminal from the
/// session when the leader exits, so `observe` must record job groups while it lives.
#[derive(Debug)]
pub struct TerminalSession {
    id: i32,
    terminal: Terminal,
    groups: Vec<NonZeroU32>,
}

impl TerminalSession {
    pub fn leader(&self) -> u32 {
        self.id.unsigned_abs()
    }

    /// Looks at the terminal at once, so the leader's own group is recorded while the
    /// leader is still on it: members left in that group are killed even if the leader
    /// exits before any later look.
    pub fn new(leader: u32, terminal: Terminal) -> io::Result<Self> {
        let mut session = Self::unobserved(leader, terminal)?;
        session.observe()?;
        Ok(session)
    }

    /// The session before any look at its terminal: only a `leader` that
    /// cannot be a PID is refused. [`Self::observe`] follows at once, as in
    /// [`Self::new`].
    pub(crate) fn unobserved(leader: u32, terminal: Terminal) -> io::Result<Self> {
        Ok(Self {
            id: pid(leader)?,
            terminal,
            groups: Vec::new(),
        })
    }

    /// Records the process groups of members currently on the terminal.
    pub fn observe(&mut self) -> io::Result<()> {
        let listed = os::listed_pids(ProcessList::Terminal, self.terminal.0, self.id)?;
        for member in self.members(listed) {
            if let Some(group) = group_of(member)
                && !self.groups.contains(&group)
            {
                self.groups.push(group);
            }
        }
        Ok(())
    }

    /// SIGKILLs, in rounds until none remain, every process of this session that is on its
    /// terminal or in a recorded job group. Candidates come only from those kernel lists and
    /// must also be in this session, so processes that started their own session, other
    /// terminals and the calling process are never signalled. Works after the leader was
    /// reaped; only the caller's own children (e.g. the leader) are left to reap.
    pub fn kill(&mut self) -> io::Result<()> {
        self.observe()?;
        self.kill_rounds()
    }

    /// Kills the session, then its leader by its PID, and reaps the leader,
    /// the caller's child. The leader dies even when the session's processes
    /// could not be listed (#1881). One that cannot be signalled either, as
    /// it runs as another user, is left rather than waited for.
    pub(crate) fn end(&mut self) {
        let _ = self.kill();
        let _ = end_child(self.leader());
    }

    fn kill_rounds(&self) -> io::Result<()> {
        for _ in std::iter::repeat_n((), KILL_ROUNDS) {
            if !self.kill_members()? {
                return Ok(());
            }
            crate::clock::rest(KILL_SETTLE);
        }
        Err(io::Error::other("session processes survived SIGKILL"))
    }

    /// Returns whether any member was found (and signalled).
    fn kill_members(&self) -> io::Result<bool> {
        let members = self.members(self.candidates()?);
        for member in &members {
            kill_process(*member)?;
        }
        Ok(!members.is_empty())
    }

    fn candidates(&self) -> io::Result<Vec<NonZeroU32>> {
        let mut candidates = os::listed_pids(ProcessList::Terminal, self.terminal.0, self.id)?;
        for group in &self.groups {
            candidates.extend(os::listed_pids(ProcessList::Group, group.get(), self.id)?);
        }
        Ok(candidates)
    }

    fn members(&self, candidates: Vec<NonZeroU32>) -> Vec<NonZeroU32> {
        let caller = std::process::id();
        candidates
            .into_iter()
            .filter(|pid| pid.get() != caller && in_session(*pid, self.id))
            .collect()
    }
}

/// Zombies are already dead and only await their parent's reap.
fn in_session(pid: NonZeroU32, session: i32) -> bool {
    unsafe { libc::getsid(pid.get() as i32) == session }
}

fn group_of(member: NonZeroU32) -> Option<NonZeroU32> {
    let group = unsafe { libc::getpgid(member.get() as i32) };
    u32::try_from(group).ok().and_then(NonZeroU32::new)
}

/// The processes that run in the process group `group` of this process's own
/// session.
pub(crate) fn running_in_group(group: u32) -> io::Result<Vec<NonZeroU32>> {
    // getsid reads this process's own entry.
    let session = unsafe { libc::getsid(0) };
    os::listed_pids(ProcessList::Group, group, session)
}

/// Takes a non-zero PID, so neither `kill(0)` (the caller's group) nor a negative target
/// (a group, or `-1`: every permitted process) is expressible here.
fn kill_process(member: NonZeroU32) -> io::Result<()> {
    let member = i32::try_from(member.get()).map_err(io::Error::other)?;
    send(member, libc::SIGKILL)
}

/// Kills and reaps the caller's child `child`. Until it is reaped its PID
/// names no other process; once it was, the first look fails and nothing is
/// signalled.
fn end_child(child: u32) -> io::Result<()> {
    if try_wait(child)?.is_none() {
        kill_child(child)?;
    }
    Ok(())
}

/// Kills the caller's child `child`, not yet reaped, and reaps it. One that
/// cannot be signalled is not waited for.
fn kill_child(child: u32) -> io::Result<()> {
    send(pid(child)?, libc::SIGKILL)?;
    wait(child).map(drop)
}

/// Caller closes every PTY-master handle here. Even if the leader exits, every
/// process still in its terminal session gets the full grace period, which
/// `grace` is asked to let pass, then SIGKILL.
pub fn hangup(
    session: &mut TerminalSession,
    close_master: impl FnOnce(),
    grace: impl FnOnce(Duration),
) -> io::Result<ExitStatus> {
    session.observe()?;
    close_master();
    grace(HANGUP_GRACE);
    end_hangup(session)
}

/// Ends a hang-up whose grace has elapsed: SIGKILL for whatever remains of the
/// terminal session, then the leader's status (as it exited, or as killed).
pub fn end_hangup(session: &mut TerminalSession) -> io::Result<ExitStatus> {
    let leader = session.leader();
    let exited = try_wait(leader)?;
    session.kill()?;
    leader_status(leader, exited)
}

fn leader_status(leader: u32, exited: Option<ExitStatus>) -> io::Result<ExitStatus> {
    match exited {
        Some(status) => Ok(status),
        None => wait(leader),
    }
}

/// The operating system's soft limit on this process's descriptors, read
/// afresh so that a raised limit admits more. A limit that cannot be read
/// reads as none left, so nothing more is admitted.
pub(super) fn descriptor_limit() -> u64 {
    let mut limit = libc::rlimit {
        rlim_cur: u64::MIN,
        rlim_max: u64::MIN,
    };
    // SAFETY: getrlimit writes only `limit`.
    unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) };
    limit.rlim_cur
}

/// The process or the system ran out of descriptors.
pub(super) fn out_of_descriptors(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::EMFILE | libc::ENFILE))
}

/// Ends the process with `status` as a Unix exit status holds it: its
/// low eight bits.
pub(super) fn exit(status: u32) -> ! {
    std::process::exit(i32::from(status as u8))
}

/// Ends the process with `code` at once: no exit handlers and no
/// flushing, so whatever must be seen is flushed first.
pub(super) fn exit_immediately(code: i32) -> ! {
    // SAFETY: `_exit` only ends the process.
    unsafe { libc::_exit(code) }
}

#[cfg(test)]
mod tests {
    use super::{Terminal, controlling_device, stable_start};
    use std::{
        fs::File,
        io,
        os::{fd::FromRawFd, unix::process::CommandExt},
        process::{Child, Command, Stdio},
    };

    /// Checked without signalling: group 0 is the caller's own and `kill(-1)` reaches
    /// every process the user may signal.
    #[test]
    fn only_real_process_groups_are_signal_targets() {
        for group in [0, 1, u32::MAX] {
            assert!(super::group_target(group).is_err(), "{group}");
        }
        assert_eq!(super::group_target(2).unwrap(), -2);
    }

    /// #1881: a child still running is killed and reaped, and one that
    /// exited is reaped. Once reaped it is no child: nothing is signalled.
    #[test]
    fn a_child_is_ended_whether_it_runs_or_exited_and_only_once() {
        let mut children = [leader(Stdio::null()), leader(Stdio::null())];
        children[1].kill().unwrap();
        for child in &mut children {
            super::end_child(child.id()).unwrap();
            let again = [super::end_child(child.id()), child.wait().map(drop)];
            let codes = again.map(|end| end.unwrap_err().raw_os_error());
            assert_eq!(codes, [Some(libc::ECHILD); 2]);
        }
    }

    /// The two sides of a new pseudoterminal: the main side, then the
    /// terminal. Neither is passed on to a program this test starts but as
    /// its standard input.
    fn pty_pair() -> (File, File) {
        let (mut main, mut terminal) = (-1, -1);
        let allocation = crate::pty::allocation().unwrap();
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
        drop(allocation);
        for descriptor in [main, terminal] {
            // A live descriptor of this test's own.
            let set = unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) };
            assert_ne!(set, -1, "close-on-exec: {}", io::Error::last_os_error());
        }
        // openpty returned both descriptors, which nothing else owns.
        unsafe { (File::from_raw_fd(main), File::from_raw_fd(terminal)) }
    }

    /// A sleeper that leads a new session. Its controlling terminal is its
    /// standard input when that is a terminal, and otherwise it has none.
    /// `spawn` returns only once the sleeper has replaced the forked child.
    fn leader(input: Stdio) -> Child {
        let mut command = Command::new("sleep");
        command.arg("60").stdin(input).stdout(Stdio::null());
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
        super::before_fork();
        command.spawn().unwrap()
    }

    fn end(child: &mut Child) {
        child.kill().unwrap();
        child.wait().unwrap();
    }

    /// #681: a process's controlling terminal is told by its device number,
    /// the one [`Terminal`] gives for the same terminal. A process with no
    /// controlling terminal has none, and neither has one that is gone.
    #[test]
    fn a_processs_controlling_device_is_that_of_the_terminal_its_session_took() {
        let (_main, terminal) = pty_pair();
        let device = Terminal::from_file(&terminal).unwrap().device();
        let mut on = leader(terminal.into());
        let mut off = leader(Stdio::null());
        let found = [on.id(), off.id()].map(controlling_device);
        end(&mut on);
        end(&mut off);
        let gone = controlling_device(on.id());
        assert_eq!(found.map(Result::unwrap), [Some(device), None]);
        assert_eq!(gone.unwrap(), None);
        assert!(controlling_device(0).is_err());
    }

    /// #681: a running process's stable start is one number at every read;
    /// a process that is gone has none, and PID 0 names no process.
    #[test]
    fn a_processs_stable_start_holds_while_it_runs_and_is_none_once_it_is_gone() {
        let mut child = leader(Stdio::null());
        let reads = [child.id(), child.id()].map(stable_start);
        end(&mut child);
        let gone = stable_start(child.id());
        let [first, second] = reads.map(Result::unwrap);
        assert!(first.is_some_and(|started| started > 1), "{first:?}");
        assert_eq!(first, second);
        assert_eq!(gone.unwrap(), None);
        assert!(stable_start(0).is_err());
    }
}
