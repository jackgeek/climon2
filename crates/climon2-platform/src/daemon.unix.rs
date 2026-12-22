//! Starting the daemon on Unix: fork and exec into a session of its own,
//! keeping of the starter's descriptors past stdio only the readiness pipe
//! (#158), whose reply is read only once poll has reported it readable.
//! Each kernel closes the rest its own way: `super::os::close_all_on_exec`.
use super::{Deadline, Readiness};
use crate::{
    process::unix::{self as process, Signal},
    waiting::{self, Interest, Watch},
};
use std::{
    fs::File,
    io::{self, Read},
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    process::{Child, Command, Stdio},
    time::Duration,
};

/// How long a stopped daemon's group has to end after `SIGTERM` before it
/// is killed.
const GRACE: Duration = Duration::from_secs(6);

/// The pause between looks at whether a stopped daemon has ended.
const PAUSE: Duration = Duration::from_millis(10);

/// # Safety
/// `fd` must be the inherited readiness pipe, owned exclusively by the
/// caller and not represented by another Rust I/O owner.
pub(super) unsafe fn inherited(fd: u32) -> io::Result<File> {
    let fd = i32::try_from(fd).map_err(io::Error::other)?;
    if fd < 3 {
        return Err(io::Error::other("invalid readiness descriptor"));
    }
    close_on_exec(fd, true)?;
    // As the caller guarantees.
    Ok(unsafe { File::from_raw_fd(fd) })
}

/// Configure the daemon's readiness-fd argument in `configure`, never the
/// eventual PTY command's environment. stderr is preserved for
/// diagnostics. `started` is told just before the fork.
pub(super) fn spawn(
    mut command: Command,
    configure: impl FnOnce(&mut Command, u32),
    started: impl FnOnce(&Command),
) -> io::Result<PendingDaemon> {
    let (reader, writer) = pipe()?;
    let descriptor = writer.as_raw_fd();
    configure(
        &mut command,
        u32::try_from(descriptor).map_err(io::Error::other)?,
    );
    command.stdin(Stdio::null()).stdout(Stdio::null());
    detach_on_exec(&mut command, descriptor);
    started(&command);
    process::before_fork();
    let child = command.spawn()?;
    drop(writer);
    Ok(PendingDaemon {
        pid: child.id(),
        child: Some(child),
        reader,
    })
}

/// Runs in the forked child: a new session, and of every descriptor past
/// stdio only the readiness pipe survives exec (#158). Spawn's own error
/// pipe is already close-on-exec, so it still reports a failed exec.
fn detach_on_exec(command: &mut Command, descriptor: i32) {
    // The hook makes only async-signal-safe calls.
    unsafe {
        command.pre_exec(move || {
            crate::syscall::checked(libc::setsid())?;
            super::os::close_all_on_exec();
            close_on_exec(descriptor, false)
        });
    }
}

/// Both ends close on exec.
pub(super) fn pipe() -> io::Result<(File, File)> {
    let (reader, writer) = io::pipe()?;
    Ok((
        File::from(OwnedFd::from(reader)),
        File::from(OwnedFd::from(writer)),
    ))
}

fn close_on_exec(fd: i32, enabled: bool) -> io::Result<()> {
    let flags = if enabled { libc::FD_CLOEXEC } else { 0 };
    // fcntl takes no pointers.
    crate::syscall::checked(unsafe { libc::fcntl(fd, libc::F_SETFD, flags) }).map(drop)
}

pub(super) struct PendingDaemon {
    pid: u32,
    /// Present until the daemon is ready or aborted; dropping kills and reaps it.
    child: Option<Child>,
    reader: File,
}

impl PendingDaemon {
    pub(super) fn id(&self) -> u32 {
        self.pid
    }

    pub(super) fn readiness(&mut self, deadline: &mut Deadline<'_>) -> io::Result<Readiness> {
        read_readiness(&mut self.reader, deadline)
    }

    /// A ready daemon runs on: dropping its handle neither kills nor reaps it.
    pub(super) fn release(&mut self) {
        self.child.take();
    }

    pub(super) fn abort(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for PendingDaemon {
    fn drop(&mut self) {
        self.abort();
    }
}

fn read_readiness(reader: &mut File, deadline: &mut Deadline<'_>) -> io::Result<Readiness> {
    super::decode(&mut |bytes| read_deadline(reader, bytes, deadline))
}

fn read_deadline(
    reader: &mut File,
    mut bytes: &mut [u8],
    deadline: &mut Deadline<'_>,
) -> io::Result<()> {
    while !bytes.is_empty() {
        deadline.wait(&mut |timeout| readable(reader, timeout))?;
        let count = read_once(reader, bytes)?;
        bytes = &mut bytes[count..];
    }
    Ok(())
}

/// Reads only once poll has reported the pipe readable, so the read cannot
/// block and no signal can interrupt it. EOF before the whole reply is a
/// failure.
fn read_once(reader: &mut File, bytes: &mut [u8]) -> io::Result<usize> {
    match reader.read(bytes)? {
        0 => Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "daemon readiness pipe closed",
        )),
        count => Ok(count),
    }
}

/// Whether the pipe became readable within `timeout`. A wait a signal
/// interrupted tells that it did not.
fn readable(reader: &File, timeout: Duration) -> io::Result<bool> {
    let mut watches = [Watch::new(reader.as_fd(), Interest::Read)];
    match waiting::wait(&mut watches, timeout) {
        Ok(_) => Ok(watches[0].ready()),
        Err(error) => crate::syscall::retry_if_interrupted(error).map(|()| false),
    }
}

/// How a stopped daemon ended.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    /// It ended, or was already gone, within its grace.
    InGrace,
    /// It was killed once its grace was over.
    Killed,
}

pub(super) fn stop(pid: u32) {
    let start = crate::clock::monotonic();
    stop_paced(
        pid,
        || crate::clock::monotonic().saturating_sub(start),
        || crate::clock::rest(PAUSE),
    );
}

/// [`stop`], with `waited` telling how long since `SIGTERM` and `pause`
/// waiting between looks.
fn stop_paced(pid: u32, mut waited: impl FnMut() -> Duration, mut pause: impl FnMut()) -> Ended {
    let _ = process::signal_group(pid, Signal::Terminate);
    while waited() <= GRACE {
        match process::try_wait(pid) {
            Ok(None) => pause(),
            _ => return Ended::InGrace,
        }
    }
    let _ = process::signal_group(pid, Signal::Kill);
    let _ = process::wait(pid);
    Ended::Killed
}

#[cfg(test)]
mod tests {
    use super::{super::Pace as _, *};
    use std::{collections::VecDeque, io::Write, os::fd::IntoRawFd, process::ChildStdin};

    /// A pace that never waits: before each look it writes the next of its
    /// pieces to the pipe, and with no reply its clock moves by all it was
    /// asked to wait.
    struct Feeding {
        now: Duration,
        writer: File,
        pieces: VecDeque<&'static [u8]>,
    }

    impl super::super::Pace for Feeding {
        fn now(&mut self) -> Duration {
            self.now
        }

        fn wait(
            &mut self,
            timeout: Duration,
            look: &mut dyn FnMut(Duration) -> io::Result<bool>,
        ) -> io::Result<bool> {
            if let Some(piece) = self.pieces.pop_front() {
                self.writer.write_all(piece)?;
            }
            let replied = look(Duration::ZERO)?;
            if !replied {
                self.now += timeout;
            }
            Ok(replied)
        }
    }

    /// The reply read from `reader` by the deadline `at`, the time being
    /// `now`, with `pieces` written to `writer` one before each look.
    fn read_by(
        (mut reader, writer): (File, File),
        pieces: &[&'static [u8]],
        at: Duration,
        now: Duration,
    ) -> io::Result<Readiness> {
        let mut pace = Feeding {
            now,
            writer,
            pieces: pieces.iter().copied().collect(),
        };
        let mut deadline = Deadline {
            at,
            pace: &mut pace,
        };
        read_readiness(&mut reader, &mut deadline)
    }

    const SECOND: Duration = Duration::from_secs(1);

    /// #158: a reply already in the pipe when the deadline has passed is
    /// read, not timed out: a daemon that answered is not killed for its
    /// spawn's slowness.
    #[test]
    fn a_reply_waiting_past_the_deadline_is_read() {
        let passed = read_by(pipe().unwrap(), &[b"R"], Duration::ZERO, SECOND);
        assert_eq!(passed.unwrap(), Readiness::Ready);
    }

    /// With nothing to read, a passed deadline is a timeout at once: the
    /// writer stays open, so a read that waited for it would never end.
    #[test]
    fn no_reply_past_the_deadline_times_out_at_once() {
        let passed = read_by(pipe().unwrap(), &[], Duration::ZERO, SECOND);
        assert_eq!(passed.unwrap_err().kind(), io::ErrorKind::TimedOut);
    }

    /// A reply arriving in pieces is read whole, each piece once poll has
    /// reported it.
    #[test]
    fn a_reply_is_read_across_its_pieces() {
        let pieces: [&[u8]; 4] = [b"F", b"\0\0\0\x7e", b"\0\0\0\x02n", b"o"];
        let read = read_by(pipe().unwrap(), &pieces, SECOND * 5, Duration::ZERO);
        let failed = Readiness::Failed {
            code: 126,
            message: "no".into(),
        };
        assert_eq!(read.unwrap(), failed);
    }

    /// A reply cut short by its writer's end is a failure, not a wait. The
    /// wait is a real one: a child another test forks may hold the writer
    /// until it execs.
    #[test]
    fn a_reply_cut_short_is_a_failure() {
        let (mut reader, mut writer) = pipe().unwrap();
        writer.write_all(b"F\0").unwrap();
        drop(writer);
        let mut pace = super::super::Monotonic;
        let mut deadline = Deadline {
            at: pace.now() + SECOND * 60,
            pace: &mut pace,
        };
        let error = read_readiness(&mut reader, &mut deadline).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(error.to_string(), "daemon readiness pipe closed");
    }

    /// Only a descriptor past stdio can be the readiness pipe, and it is
    /// marked close-on-exec.
    #[test]
    fn a_readiness_descriptor_is_past_stdio_and_closes_on_exec() {
        for fd in [0, 1, 2] {
            // A refused number is never adopted.
            let error = unsafe { inherited(fd) }.unwrap_err();
            assert_eq!(error.to_string(), "invalid readiness descriptor");
        }
        // A number no descriptor can have is refused before it is used.
        let error = unsafe { inherited(u32::MAX) }.unwrap_err();
        assert!(error.raw_os_error().is_none(), "{error}");
        let (_reader, writer) = pipe().unwrap();
        let fd = OwnedFd::from(writer);
        close_on_exec(fd.as_raw_fd(), false).unwrap();
        let raw = fd.into_raw_fd();
        // `raw` is open and owned by nothing else.
        let adopted = unsafe { inherited(u32::try_from(raw).unwrap()) }.unwrap();
        // fcntl takes no pointers.
        let flags = unsafe { libc::fcntl(adopted.as_raw_fd(), libc::F_GETFD) };
        assert_eq!(flags & libc::FD_CLOEXEC, libc::FD_CLOEXEC);
    }

    /// A child leading a process group of its own, which runs `script`
    /// with its standard input a pipe that stays open while the returned
    /// writer lives. It is returned once the script has said `ready` on its
    /// standard output, so what the script set up before then holds.
    #[allow(
        clippy::zombie_processes,
        reason = "the test reaps it through stop, by its PID"
    )]
    fn group(script: &str) -> (u32, ChildStdin) {
        let mut child = Command::new("/bin/sh")
            .args(["-c", &format!("{script}; echo ready; read line")])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .process_group(0)
            .spawn()
            .unwrap();
        let mut said = String::new();
        let output = child.stdout.take().unwrap();
        io::BufRead::read_line(&mut io::BufReader::new(output), &mut said).unwrap();
        assert_eq!(said, "ready\n");
        (child.id(), child.stdin.take().unwrap())
    }

    /// Whether `pid` is no longer a child of this process to reap.
    fn reaped(pid: u32) -> bool {
        let pid = i32::try_from(pid).unwrap();
        let mut status = 0;
        // WNOHANG: never waits.
        let found = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        found == -1 && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD)
    }

    /// A daemon that ignores `SIGTERM` is killed once its grace is over,
    /// and reaped. Each look before that is followed by a pause.
    #[test]
    fn a_daemon_that_outlasts_its_grace_is_killed_and_reaped() {
        let (pid, _input) = group("trap '' TERM");
        let mut readings = [Duration::ZERO, GRACE, GRACE + PAUSE].into_iter();
        let mut pauses = 0;
        let ended = stop_paced(pid, || readings.next().unwrap(), || pauses += 1);
        assert_eq!(ended, Ended::Killed);
        assert_eq!(pauses, 2);
        assert!(reaped(pid));
    }

    /// A daemon that ends on `SIGTERM` is reaped within its grace; one
    /// already gone is left alone.
    #[test]
    fn a_daemon_that_ends_on_terminate_is_reaped_in_its_grace() {
        let (pid, _input) = group(":");
        let ended = stop_paced(pid, || Duration::ZERO, std::thread::yield_now);
        assert_eq!(ended, Ended::InGrace);
        assert!(reaped(pid));
        let gone = stop_paced(
            pid,
            || Duration::ZERO,
            || panic!("a gone daemon is not waited for"),
        );
        assert_eq!(gone, Ended::InGrace);
    }

    /// Stop measures the grace on the monotonic clock from when it signals.
    #[test]
    fn stop_ends_a_daemon_and_reaps_it() {
        let (pid, _input) = group(":");
        stop(pid);
        assert!(reaped(pid));
    }
}
