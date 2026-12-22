//! Detached daemon startup with a bounded inherited readiness pipe: on Unix
//! by exec (`daemon.unix.rs`, with each kernel's way of closing the
//! starter's descriptors in `daemon.linux.rs` and `daemon.macos.rs`), on
//! Windows by one `CreateProcessW` (`daemon.windows.rs`; #317,
//! docs/for-humans/windows/lifecycle.md, "Starting the daemon"). The
//! readiness reply is the same bytes on both, and so is the deadline it is
//! waited for: five seconds from just before the daemon is created, on the
//! system's monotonic clock.
use climon2_core::protocol::STARTUP_TIMEOUT;
use std::{
    fs::File,
    io::{self, Write},
    path::Path,
    process::Command,
    time::Duration,
};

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

/// The daemon's end of its readiness pipe.
pub struct ReadinessWriter(File);

impl ReadinessWriter {
    /// Adopts the readiness pipe the daemon inherited, whose number its
    /// starter gave it (the `configure` argument of [`spawn`]). On Unix the
    /// number is a file descriptor, at least 3, which this marks
    /// close-on-exec; on Windows it is a handle value, which this makes
    /// uninheritable. Either way nothing the daemon starts inherits the
    /// pipe, and a number that names no open descriptor or handle is
    /// refused.
    ///
    /// # Safety
    /// `number` must name the inherited readiness pipe, owned exclusively by
    /// the caller and not represented by another Rust I/O owner.
    pub unsafe fn from_inherited(number: u32) -> io::Result<Self> {
        // As the caller guarantees.
        unsafe { os::inherited(number) }.map(Self)
    }

    pub fn send(&mut self, readiness: &Readiness) -> io::Result<()> {
        let bytes = encode(readiness)?;
        self.0.write_all(&bytes)
    }
}

/// What a startup's deadline is read on and how it waits for the reply:
/// the system's monotonic clock and a real wait, unless a test gives its
/// own (`spawn_paced`, with `test-hooks`).
pub trait Pace: Send {
    /// The time now. It never goes back.
    fn now(&mut self) -> Duration;

    /// Waits up to `timeout` for the reply through `look`, which waits that
    /// long and tells whether the reply came; what `look` tells.
    fn wait(
        &mut self,
        timeout: Duration,
        look: &mut dyn FnMut(Duration) -> io::Result<bool>,
    ) -> io::Result<bool>;
}

/// The pace of every startup outside tests.
struct Monotonic;

impl Pace for Monotonic {
    fn now(&mut self) -> Duration {
        crate::clock::monotonic()
    }

    fn wait(
        &mut self,
        timeout: Duration,
        look: &mut dyn FnMut(Duration) -> io::Result<bool>,
    ) -> io::Result<bool> {
        look(timeout)
    }
}

/// When a startup stops waiting for its reply, and its pace.
struct Deadline<'a> {
    at: Duration,
    pace: &'a mut dyn Pace,
}

impl Deadline<'_> {
    /// Waits through `look` until it tells that the reply came, or fails as
    /// timed out. The wait asks for the time left, and the last look is one
    /// that waits for nothing: a reply already waiting is taken even once
    /// the deadline has passed, as when spawn itself returned late (#158).
    /// A look cut short (`look` tells of no reply with time left, as when
    /// a signal interrupts it) is made again for the time then left.
    fn wait(&mut self, look: &mut dyn FnMut(Duration) -> io::Result<bool>) -> io::Result<()> {
        loop {
            let remaining = self.at.saturating_sub(self.pace.now());
            if self.pace.wait(remaining, look)? {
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
}

/// Starts the daemon `command` names, detached from this process: in a
/// session of its own on Unix, outside every job on Windows. It runs with
/// null standard input and output; its standard error is as `command` sets
/// it. `configure` is given the number of the readiness pipe's write end
/// (see [`ReadinessWriter::from_inherited`]) to pass on as an argument,
/// never in the environment of the command the daemon starts in turn.
///
/// On Windows the daemon gets exactly the variables set on `command`, which
/// callers clear first, and starts in its program's folder. A starter in a
/// job that refuses to let it leave, or a daemon still in a job once it has
/// left the innermost one, is an error saying that it "cannot leave the
/// job", and the daemon is ended before it runs.
pub fn spawn(
    command: Command,
    configure: impl FnOnce(&mut Command, u32),
) -> io::Result<PendingDaemon> {
    spawn_on(command, configure, pace())
}

/// The pace of a startup: the system's, or in a test build the hook clock
/// the file [`STARTUP_CLOCK`] names says, so that a packaged scenario holds
/// the five seconds on a clock it moves (#1797).
fn pace() -> Box<dyn Pace> {
    #[cfg(feature = "test-hooks")]
    if let Some(file) = std::env::var_os(STARTUP_CLOCK) {
        let clock = crate::hook_clock::HookClock::of(Some(file.into()));
        return Box::new(Hooked(clock));
    }
    Box::new(Monotonic)
}

/// Test hook: a variable in the starter's environment that names the hook
/// clock file its startups' deadlines are read on
/// (`climon2_platform::hook_clock`).
#[cfg(feature = "test-hooks")]
pub const STARTUP_CLOCK: &str = "CLIMON2_DAEMON_STARTUP_CLOCK";

/// A startup's pace on a hook clock: a wait on one that stands still
/// looks again after [`LOOK`], and says in the log that the deadline kept
/// the startup waiting at that reading.
#[cfg(feature = "test-hooks")]
struct Hooked(crate::hook_clock::HookClock);

/// How long a wait on a [`Hooked`] clock that stands still waits before it
/// reads the clock again.
#[cfg(feature = "test-hooks")]
const LOOK: Duration = Duration::from_millis(20);

#[cfg(feature = "test-hooks")]
impl Pace for Hooked {
    fn now(&mut self) -> Duration {
        self.0.read(crate::clock::monotonic()).time
    }

    fn wait(
        &mut self,
        timeout: Duration,
        look: &mut dyn FnMut(Duration) -> io::Result<bool>,
    ) -> io::Result<bool> {
        let still = self.0.read(crate::clock::monotonic()).still;
        if still.is_none() || timeout.is_zero() {
            return look(timeout);
        }
        crate::hook_clock::kept("daemon startup", still);
        look(timeout.min(LOOK))
    }
}

/// Test hook: [`spawn`], with its deadline read on `pace`, which also waits
/// for the reply.
#[cfg(feature = "test-hooks")]
pub fn spawn_paced(
    command: Command,
    configure: impl FnOnce(&mut Command, u32),
    pace: Box<dyn Pace>,
) -> io::Result<PendingDaemon> {
    spawn_on(command, configure, pace)
}

/// The deadline is read just before the daemon is created.
fn spawn_on(
    command: Command,
    configure: impl FnOnce(&mut Command, u32),
    mut pace: Box<dyn Pace>,
) -> io::Result<PendingDaemon> {
    let mut deadline = Duration::ZERO;
    let daemon = os::spawn(command, configure, |command| {
        deadline = pace.now() + startup_timeout(command);
    })?;
    Ok(PendingDaemon {
        daemon,
        deadline,
        pace,
    })
}

/// A daemon started and not yet ready. Dropping it ends the daemon (on
/// Unix kills and reaps it).
pub struct PendingDaemon {
    daemon: os::PendingDaemon,
    deadline: Duration,
    pace: Box<dyn Pace>,
}

impl PendingDaemon {
    pub fn id(&self) -> u32 {
        self.daemon.id()
    }

    /// Supply metadata then socket as cleanup paths. Success leaves the
    /// daemon running; every failure ends it (on Unix kills and reaps it)
    /// before deleting the files, in order.
    pub fn wait_ready(mut self, cleanup: &[&Path]) -> io::Result<Readiness> {
        let mut deadline = Deadline {
            at: self.deadline,
            pace: &mut *self.pace,
        };
        let result = self.daemon.readiness(&mut deadline);
        if matches!(result, Ok(Readiness::Ready)) {
            self.daemon.release();
            return result;
        }
        self.daemon.abort();
        for path in cleanup {
            let _ = std::fs::remove_file(path);
        }
        result
    }
}

/// Ends the ready daemon `pid` that this process started, when its session
/// must not outlive it, and waits until it has ended; a daemon already gone
/// is left alone. On Unix its process group is asked to terminate, given
/// six seconds, then killed, and the daemon is reaped. On Windows it is
/// ended at once, and its session job closes with it, which ends the
/// command.
pub fn stop(pid: u32) {
    os::stop(pid);
}

/// A pipe, reader first, neither of whose ends a program this process
/// starts inherits.
pub(crate) fn pipe() -> io::Result<(File, File)> {
    os::pipe()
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

#[cfg(target_os = "linux")]
#[path = "daemon.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "daemon.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "daemon.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "daemon.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;

#[cfg(test)]
mod tests {
    use super::*;

    /// A pace whose clock moves only by what it waits: each wait looks once
    /// without waiting, then, with no reply, has waited all it was asked,
    /// but for the first `cut_short` waits, which end at once.
    #[derive(Default)]
    struct Stepping {
        now: Duration,
        asked: Vec<Duration>,
        cut_short: usize,
    }

    impl Pace for Stepping {
        fn now(&mut self) -> Duration {
            self.now
        }

        fn wait(
            &mut self,
            timeout: Duration,
            look: &mut dyn FnMut(Duration) -> io::Result<bool>,
        ) -> io::Result<bool> {
            self.asked.push(timeout);
            let replied = look(Duration::ZERO)?;
            if replied || self.cut_short > 0 {
                self.cut_short = self.cut_short.saturating_sub(1);
                return Ok(replied);
            }
            self.now += timeout;
            Ok(false)
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    /// With no reply the wait asks for the time left, then looks once more
    /// without waiting, and times out at the deadline, not before.
    #[test]
    fn with_no_reply_the_wait_ends_at_the_deadline() {
        let mut pace = Stepping {
            now: SECOND,
            ..Stepping::default()
        };
        let mut deadline = Deadline {
            at: SECOND * 6,
            pace: &mut pace,
        };
        let error = deadline.wait(&mut |_| Ok(false)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(error.to_string(), "daemon readiness timed out");
        assert_eq!(pace.asked, [SECOND * 5, Duration::ZERO]);
        assert_eq!(pace.now, SECOND * 6);
    }

    /// #158: a reply already waiting when the deadline has passed is taken.
    #[test]
    fn a_reply_waiting_past_the_deadline_is_taken() {
        let mut pace = Stepping {
            now: SECOND * 9,
            ..Stepping::default()
        };
        let mut deadline = Deadline {
            at: SECOND,
            pace: &mut pace,
        };
        deadline.wait(&mut |_| Ok(true)).unwrap();
        assert_eq!(pace.asked, [Duration::ZERO]);
    }

    /// A look cut short with time left, as by a signal, is made again for
    /// the time then left; a failed look ends the wait with its error.
    #[test]
    fn a_look_cut_short_is_made_again() {
        let mut pace = Stepping {
            cut_short: 2,
            ..Stepping::default()
        };
        let mut deadline = Deadline {
            at: SECOND * 5,
            pace: &mut pace,
        };
        let mut looks = 0;
        deadline
            .wait(&mut |_| {
                looks += 1;
                Ok(looks == 3)
            })
            .unwrap();
        assert_eq!(pace.asked, [SECOND * 5; 3]);

        let mut deadline = Deadline {
            at: SECOND * 5,
            pace: &mut pace,
        };
        let error = deadline
            .wait(&mut |_| Err(io::Error::other("look failed")))
            .unwrap_err();
        assert_eq!(error.to_string(), "look failed");
    }

    /// Outside tests the deadline is read on the monotonic clock, which has
    /// run since this process first read it, and a look is asked to wait
    /// all of the time given.
    #[test]
    fn the_usual_pace_is_the_monotonic_clock() {
        let before = crate::clock::monotonic();
        let now = Monotonic.now();
        assert!(now > Duration::ZERO);
        assert!(now >= before);
        let mut asked = None;
        let replied = Monotonic
            .wait(SECOND * 7, &mut |timeout| {
                asked = Some(timeout);
                Ok(true)
            })
            .unwrap();
        assert!(replied);
        assert_eq!(asked, Some(SECOND * 7));
        assert!(!Monotonic.wait(SECOND, &mut |_| Ok(false)).unwrap());
    }

    /// The reply's bytes: one tag, then for a failure its code and length,
    /// big-endian, and the message.
    #[test]
    fn a_reply_is_written_as_the_protocol_says() {
        assert_eq!(encode(&Readiness::Ready).unwrap(), b"R");
        let failed = Readiness::Failed {
            code: 126,
            message: "no".into(),
        };
        assert_eq!(encode(&failed).unwrap(), b"F\0\0\0\x7e\0\0\0\x02no");
        for code in [124, 128] {
            let failed = Readiness::Failed {
                code,
                message: String::new(),
            };
            let error = encode(&failed).unwrap_err();
            assert_eq!(error.to_string(), "invalid readiness failure code");
        }
        let longest = Readiness::Failed {
            code: 125,
            message: "x".repeat(MAX_MESSAGE),
        };
        assert_eq!(encode(&longest).unwrap().len(), 9 + MAX_MESSAGE);
        let longer = Readiness::Failed {
            code: 125,
            message: "x".repeat(MAX_MESSAGE + 1),
        };
        let error = encode(&longer).unwrap_err();
        assert_eq!(error.to_string(), "readiness failure message too long");
    }

    /// What `bytes` decode to, read through a reader that fills each buffer
    /// whole or fails at the end.
    fn decoded(bytes: &[u8]) -> io::Result<Readiness> {
        let mut rest = bytes;
        decode(&mut |buffer| {
            if buffer.len() > rest.len() {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let (head, tail) = rest.split_at(buffer.len());
            buffer.copy_from_slice(head);
            rest = tail;
            Ok(())
        })
    }

    #[test]
    fn a_reply_is_read_as_the_protocol_says() {
        assert_eq!(decoded(b"R").unwrap(), Readiness::Ready);
        assert_eq!(
            decoded(b"F\0\0\0\x7f\0\0\0\x02no").unwrap(),
            Readiness::Failed {
                code: 127,
                message: "no".into()
            }
        );
        let longest = [b"F\0\0\0\x7d\0\0\x10\0".as_slice(), &[b'x'; MAX_MESSAGE]].concat();
        assert_eq!(
            decoded(&longest).unwrap(),
            Readiness::Failed {
                code: 125,
                message: "x".repeat(MAX_MESSAGE)
            }
        );
        for (bytes, error) in [
            (b"X".as_slice(), "invalid daemon readiness reply"),
            (b"F\0\0\0\x80\0\0\0\0", "invalid readiness failure code"),
            (b"F\0\0\0\x7c\0\0\0\0", "invalid readiness failure code"),
            (
                b"F\0\0\0\x7d\0\0\x10\x01",
                "readiness failure message too long",
            ),
            (b"F\0\0\0\x7d\0\0\0\x01\xff", "invalid readiness message"),
        ] {
            assert_eq!(decoded(bytes).unwrap_err().to_string(), error, "{bytes:?}");
        }
        assert_eq!(
            decoded(b"F\0\0").unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    /// #1260: a limit of this process gives way to a number in its own
    /// environment alone. Cargo sets both of these for a test.
    #[cfg(feature = "test-hooks")]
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

    /// #1797: a startup's pace on a hook clock that stands still reads
    /// where it stands, and each wait looks again soon, but a last look,
    /// which waits for nothing, waits for nothing; on one that runs, a wait
    /// waits all it is given.
    #[cfg(feature = "test-hooks")]
    #[test]
    fn a_hooked_pace_reads_its_clock_and_looks_again_soon_while_it_stands_still() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clock");
        std::fs::write(&file, "=4999").unwrap();
        let mut pace = Hooked(crate::hook_clock::HookClock::of(Some(file.clone())));
        let first = pace.now();
        assert_eq!(pace.now(), first, "it stands still");
        let mut asked = Vec::new();
        let mut look = |timeout| {
            asked.push(timeout);
            Ok(false)
        };
        assert!(!pace.wait(Duration::from_secs(5), &mut look).unwrap());
        assert!(!pace.wait(Duration::from_millis(7), &mut look).unwrap());
        assert!(!pace.wait(Duration::ZERO, &mut look).unwrap());
        std::fs::write(&file, "=5000").unwrap();
        assert_eq!(pace.now(), first + Duration::from_millis(1));
        let mut running = Hooked(crate::hook_clock::HookClock::of(None));
        assert!(!running.wait(Duration::from_secs(5), &mut look).unwrap());
        let millis = Duration::from_millis;
        assert_eq!(
            asked,
            [LOOK, millis(7), Duration::ZERO, Duration::from_secs(5)]
        );
    }

    /// #1226: only a number in the daemon's own environment replaces the
    /// five seconds.
    #[cfg(feature = "test-hooks")]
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
