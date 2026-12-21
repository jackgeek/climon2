//! Detached daemon startup with a bounded inherited readiness pipe: on Unix
//! by exec, on Windows by one `CreateProcessW` (#317,
//! docs/for-humans/windows/lifecycle.md, "Starting the daemon"). The readiness reply is
//! the same bytes on both.
use climon2_core::protocol::STARTUP_TIMEOUT;
use std::{
    fs::File,
    io::{self, Write},
    process::Command,
    time::Duration,
};

pub use native::*;

#[cfg(any(target_os = "macos", target_os = "linux"))]
use unix as native;

#[cfg(windows)]
#[path = "daemon/windows.rs"]
mod native;

const MAX_MESSAGE: usize = 4096;

/// Test hook: a variable in a starting daemon's environment that gives the
/// milliseconds it has to become ready, in place of [`STARTUP_TIMEOUT`], and
/// that it gives its command to start, so that a slow machine cannot fail a
/// test of something else (#1226).
#[cfg(feature = "test-hooks")]
pub const STARTUP_MS: &str = "CLIMON2_DAEMON_STARTUP_MS";

/// Test hook: a variable in a session daemon's environment that gives the
/// milliseconds a session waits for its first client, in place of the
/// daemon's five seconds (#1247). Apart from [`STARTUP_MS`], so that a test
/// of one limit keeps the other long.
#[cfg(feature = "test-hooks")]
pub const ATTACH_MS: &str = "CLIMON2_DAEMON_ATTACH_MS";

/// Test hook: a variable in the environment of `c2 kill` that gives the
/// milliseconds it waits for its client, in place of the CLI's thirty
/// seconds (#1260).
#[cfg(feature = "test-hooks")]
pub const CLI_KILL_MS: &str = "CLIMON2_CLI_KILL_MS";

/// Test hook: a variable in the environment of `c2 kill` that gives the
/// milliseconds its client waits for the Kill's answer, in place of the
/// client's ten seconds (#1260). Apart from [`CLI_KILL_MS`], so that a test
/// of one limit keeps the other long.
#[cfg(feature = "test-hooks")]
pub const CLIENT_KILL_MS: &str = "CLIMON2_CLIENT_KILL_MS";

/// How long the daemon `_command` starts has to become ready.
fn startup_timeout(_command: &Command) -> Duration {
    #[cfg(feature = "test-hooks")]
    if let Some((_, value)) = _command.get_envs().find(|(name, _)| *name == STARTUP_MS) {
        return hooked_timeout(value).unwrap_or(STARTUP_TIMEOUT);
    }
    STARTUP_TIMEOUT
}

/// The time that `value`, what a variable such as [`STARTUP_MS`] holds,
/// gives when it is a number.
#[cfg(feature = "test-hooks")]
pub fn hooked_timeout(value: Option<&std::ffi::OsStr>) -> Option<Duration> {
    let milliseconds = value?.to_str()?.parse().ok()?;
    Some(Duration::from_millis(milliseconds))
}

/// How long `c2 kill` waits for its client: `limit`, unless a test hook
/// replaces it (`CLI_KILL_MS`).
pub fn cli_kill(limit: Duration) -> Duration {
    #[cfg(feature = "test-hooks")]
    let limit = hooked_limit(CLI_KILL_MS, limit);
    limit
}

/// How long the client of `c2 kill` waits for the Kill's answer: `limit`,
/// unless a test hook replaces it (`CLIENT_KILL_MS`).
pub fn client_kill(limit: Duration) -> Duration {
    #[cfg(feature = "test-hooks")]
    let limit = hooked_limit(CLIENT_KILL_MS, limit);
    limit
}

/// The time `variable` gives in this process's environment, or `limit`.
#[cfg(feature = "test-hooks")]
fn hooked_limit(variable: &str, limit: Duration) -> Duration {
    hooked_timeout(std::env::var_os(variable).as_deref()).unwrap_or(limit)
}

#[derive(Debug, Eq, PartialEq)]
pub enum Readiness {
    Ready,
    Failed { code: u32, message: String },
}

pub struct ReadinessWriter(File);

impl ReadinessWriter {
    pub fn send(&mut self, readiness: &Readiness) -> io::Result<()> {
        let bytes = encode(readiness)?;
        self.0.write_all(&bytes)
    }
}

fn encode(readiness: &Readiness) -> io::Result<Vec<u8>> {
    let Readiness::Failed { code, message } = readiness else {
        return Ok(vec![b'R']);
    };
    valid_code(*code)?;
    if message.len() > MAX_MESSAGE {
        return Err(io::Error::other("readiness failure message too long"));
    }
    let mut bytes = vec![b'F'];
    bytes.extend(code.to_be_bytes());
    bytes.extend(
        u32::try_from(message.len())
            .map_err(io::Error::other)?
            .to_be_bytes(),
    );
    bytes.extend(message.as_bytes());
    Ok(bytes)
}

fn valid_code(code: u32) -> io::Result<()> {
    if !matches!(code, 125..=127) {
        return Err(io::Error::other("invalid readiness failure code"));
    }
    Ok(())
}

/// One reply, read through `read`, which fills its whole buffer or fails.
fn decode(read: &mut impl FnMut(&mut [u8]) -> io::Result<()>) -> io::Result<Readiness> {
    let mut tag = [u8::default()];
    read(&mut tag)?;
    match tag[0] {
        b'R' => Ok(Readiness::Ready),
        b'F' => decode_failure(read),
        _ => Err(io::Error::other("invalid daemon readiness reply")),
    }
}

fn decode_failure(read: &mut impl FnMut(&mut [u8]) -> io::Result<()>) -> io::Result<Readiness> {
    let mut header = [u8::default(); 8];
    read(&mut header)?;
    let [c0, c1, c2, c3, l0, l1, l2, l3] = header;
    let code = u32::from_be_bytes([c0, c1, c2, c3]);
    valid_code(code)?;
    let length = usize::try_from(u32::from_be_bytes([l0, l1, l2, l3])).map_err(io::Error::other)?;
    decode_message(read, code, length)
}

fn decode_message(
    read: &mut impl FnMut(&mut [u8]) -> io::Result<()>,
    code: u32,
    length: usize,
) -> io::Result<Readiness> {
    if length > MAX_MESSAGE {
        return Err(io::Error::other("readiness failure message too long"));
    }
    let mut message = vec![u8::default(); length];
    read(&mut message)?;
    let message =
        String::from_utf8(message).map_err(|_| io::Error::other("invalid readiness message"))?;
    Ok(Readiness::Failed { code, message })
}

#[cfg(all(test, feature = "test-hooks"))]
mod tests {
    use super::*;

    /// #1260: a limit of this process gives way to a number in its own
    /// environment alone. Cargo sets both of these for a test.
    #[test]
    fn only_a_number_in_the_environment_replaces_a_limit() {
        let limit = Duration::from_secs(10);
        let major: u64 = env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap();
        assert_eq!(
            hooked_limit("CARGO_PKG_VERSION_MAJOR", limit),
            Duration::from_millis(major)
        );
        assert_eq!(hooked_limit("CARGO_PKG_NAME", limit), limit);
        assert_eq!(hooked_limit("CLIMON2_NO_SUCH_VARIABLE", limit), limit);
    }

    /// #1226: only a number in the daemon's own environment replaces the
    /// five seconds.
    #[test]
    fn only_a_number_replaces_the_startup_timeout() {
        let mut command = Command::new("climon2-daemon");
        assert_eq!(startup_timeout(&command), STARTUP_TIMEOUT);
        command.env("ANOTHER", "1");
        assert_eq!(startup_timeout(&command), STARTUP_TIMEOUT);
        command.env(STARTUP_MS, "soon");
        assert_eq!(startup_timeout(&command), STARTUP_TIMEOUT);
        command.env(STARTUP_MS, "300000");
        assert_eq!(startup_timeout(&command), Duration::from_secs(300));
        command.env_remove(STARTUP_MS);
        assert_eq!(startup_timeout(&command), STARTUP_TIMEOUT);
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix {
    use super::{Readiness, ReadinessWriter, startup_timeout};
    use crate::waiting::{self, Interest, Watch};
    use std::{
        fs::File,
        io::{self, Read},
        os::{
            fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
            unix::process::CommandExt,
        },
        path::Path,
        process::{Child, Command, Stdio},
        time::{Duration, Instant},
    };

    impl ReadinessWriter {
        /// # Safety
        /// `fd` must be the inherited readiness pipe, owned exclusively by the
        /// caller and not represented by another Rust I/O owner.
        pub unsafe fn from_inherited(fd: u32) -> io::Result<Self> {
            let fd = i32::try_from(fd).map_err(io::Error::other)?;
            if fd < 3 {
                return Err(io::Error::other("invalid readiness descriptor"));
            }
            close_on_exec(fd, true)?;
            Ok(Self(unsafe { File::from_raw_fd(fd) }))
        }
    }

    /// Configure the daemon's readiness-fd argument in `configure`, never the
    /// eventual PTY command's environment. stderr is preserved for diagnostics.
    pub fn spawn(
        mut command: Command,
        configure: impl FnOnce(&mut Command, u32),
    ) -> io::Result<PendingDaemon> {
        let (reader, writer) = pipe()?;
        let descriptor = writer.as_raw_fd();
        configure(
            &mut command,
            u32::try_from(descriptor).map_err(io::Error::other)?,
        );
        command.stdin(Stdio::null()).stdout(Stdio::null());
        detach_on_exec(&mut command, descriptor);
        let deadline = Instant::now() + startup_timeout(&command);
        crate::process::unix::before_fork();
        let child = command.spawn()?;
        drop(writer);
        Ok(PendingDaemon {
            pid: child.id(),
            child: Some(child),
            reader,
            deadline,
        })
    }

    /// Runs in the forked child: a new session, and of every descriptor past
    /// stdio only the readiness pipe survives exec (#158). Spawn's own error
    /// pipe is already close-on-exec, so it still reports a failed exec.
    fn detach_on_exec(command: &mut Command, descriptor: i32) {
        unsafe {
            command.pre_exec(move || {
                crate::syscall::checked(libc::setsid())?;
                close_all_on_exec();
                close_on_exec(descriptor, false)
            });
        }
    }

    /// Marks every descriptor past stdio close-on-exec. A descriptor that
    /// another thread made just as this process forked may not be marked yet:
    /// macOS has no atomic close-on-exec pipe, and such a descriptor would
    /// otherwise live as long as the daemon (#158).
    ///
    /// Linux std already makes its descriptors close-on-exec atomically, so a
    /// kernel or sandbox without close_range starts the daemon as before.
    #[cfg(target_os = "linux")]
    fn close_all_on_exec() {
        let flags = libc::CLOSE_RANGE_CLOEXEC as libc::c_int;
        unsafe { libc::close_range(3, libc::c_uint::MAX, flags) };
    }

    /// macOS has no close_range, so each descriptor the process could hold is
    /// marked: getdtablesize is the soft limit, capped by the kernel's
    /// per-process maximum. One that is not open is skipped.
    #[cfg(target_os = "macos")]
    fn close_all_on_exec() {
        (3..unsafe { libc::getdtablesize() }).for_each(|fd| {
            unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
        });
    }

    /// Both ends close on exec.
    pub(crate) fn pipe() -> io::Result<(File, File)> {
        let (reader, writer) = io::pipe()?;
        Ok((
            File::from(OwnedFd::from(reader)),
            File::from(OwnedFd::from(writer)),
        ))
    }

    fn close_on_exec(fd: i32, enabled: bool) -> io::Result<()> {
        let flags = if enabled { libc::FD_CLOEXEC } else { 0 };
        crate::syscall::checked(unsafe { libc::fcntl(fd, libc::F_SETFD, flags) }).map(drop)
    }

    pub struct PendingDaemon {
        pid: u32,
        /// Present until the daemon is ready or aborted; dropping kills and reaps it.
        child: Option<Child>,
        reader: File,
        deadline: Instant,
    }

    impl PendingDaemon {
        pub fn id(&self) -> u32 {
            self.pid
        }

        /// Supply metadata then socket as cleanup paths. Success leaves the
        /// daemon running; every failure kills/reaps it before deleting files.
        pub fn wait_ready(mut self, cleanup: &[&Path]) -> io::Result<Readiness> {
            let result = read_readiness(&mut self.reader, self.deadline);
            if matches!(result, Ok(Readiness::Ready)) {
                // A ready daemon runs on: dropping its handle neither kills nor reaps it.
                self.child.take();
                return result;
            }
            self.abort();
            for path in cleanup {
                let _ = std::fs::remove_file(path);
            }
            result
        }

        fn abort(&mut self) {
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

    fn read_readiness(reader: &mut File, deadline: Instant) -> io::Result<Readiness> {
        super::decode(&mut |bytes| read_deadline(reader, bytes, deadline))
    }

    fn read_deadline(reader: &mut File, mut bytes: &mut [u8], deadline: Instant) -> io::Result<()> {
        while !bytes.is_empty() {
            readable(reader, deadline)?;
            let count = read_once(reader, bytes)?;
            bytes = &mut bytes[count..];
        }
        Ok(())
    }

    /// Reads only once poll has reported the pipe readable, so the read cannot block and
    /// no signal can interrupt it. EOF before the whole reply is a failure.
    fn read_once(reader: &mut File, bytes: &mut [u8]) -> io::Result<usize> {
        match reader.read(bytes)? {
            0 => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "daemon readiness pipe closed",
            )),
            count => Ok(count),
        }
    }

    /// The wait rounds the time left up, so the deadline's last fraction of a
    /// millisecond is waited, not spun. The last look is one that does not wait: a
    /// reply already waiting is read even once the deadline has passed, as when
    /// spawn itself returned late (#158).
    fn readable(reader: &File, deadline: Instant) -> io::Result<()> {
        let mut watches = [Watch::new(reader.as_fd(), Interest::Read)];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if poll_once(&mut watches, remaining)? {
                return Ok(());
            }
            if remaining.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "daemon readiness timed out",
                ));
            }
        }
    }

    fn poll_once(watches: &mut [Watch<'_>; 1], timeout: Duration) -> io::Result<bool> {
        match waiting::wait(watches, timeout) {
            Ok(_) => Ok(watches[0].ready()),
            Err(error) => crate::syscall::retry_if_interrupted(error).map(|()| false),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::Write;

        /// #158: a reply already in the pipe when the deadline has passed is read, not
        /// timed out: a daemon that answered is not killed for its spawn's slowness.
        #[test]
        fn a_reply_waiting_past_the_deadline_is_read() {
            let (mut reader, mut writer) = pipe().unwrap();
            writer.write_all(b"R").unwrap();
            let passed = Instant::now() - Duration::from_secs(1);
            assert_eq!(
                read_readiness(&mut reader, passed).unwrap(),
                Readiness::Ready
            );
        }

        /// With nothing to read, a passed deadline is a timeout at once: the
        /// writer stays open, so a read that waited for it would never end.
        #[test]
        fn no_reply_past_the_deadline_times_out_at_once() {
            let (mut reader, _writer) = pipe().unwrap();
            let passed = Instant::now() - Duration::from_secs(1);
            let error = read_readiness(&mut reader, passed).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        }
    }
}
