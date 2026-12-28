//! #19, #158: starting a daemon on Unix, each one a fresh process of this
//! test binary in a fixture role. Deadlines are read on a clock each test
//! moves (`Stepping`), so no test waits them out.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;

use climon2_platform::daemon::{self, Pace, Readiness, ReadinessWriter};
use std::{
    fs::File,
    io::{self, Read},
    os::fd::FromRawFd,
    process::Command,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// What `waitpid` found for the child `pid`: its status once it has ended,
/// `None` while it runs (unless `block`). Reaps it.
fn reap(pid: u32, block: bool) -> io::Result<Option<libc::c_int>> {
    let flags = if block { 0 } else { libc::WNOHANG };
    let mut status = 0;
    // `status` is a valid place for the call to write.
    match unsafe { libc::waitpid(i32::try_from(pid).unwrap(), &mut status, flags) } {
        -1 => Err(io::Error::last_os_error()),
        0 => Ok(None),
        _ => Ok(Some(status)),
    }
}

/// A clock that moves only by what its startup waits, shared with the test.
#[derive(Clone, Default)]
struct Stepping {
    now: Arc<Mutex<Duration>>,
    /// Whether a look has been cut short by a signal: until then each look
    /// is a real one that a signal cuts short as it would one second in.
    interrupted: Option<Arc<AtomicBool>>,
}

impl Stepping {
    fn reading(&self) -> Duration {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn advance(&self, by: Duration) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) += by;
    }

    /// `look`, given `timeout`, while another thread signals this one until
    /// it returns.
    fn interrupted_look(
        timeout: Duration,
        look: &mut dyn FnMut(Duration) -> io::Result<bool>,
    ) -> io::Result<bool> {
        let waiter = unsafe { libc::pthread_self() } as usize;
        let looked = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !looked.load(Ordering::SeqCst) {
                    // The waiting thread outlives this scope, so its handle stays valid.
                    unsafe { libc::pthread_kill(waiter as libc::pthread_t, libc::SIGUSR1) };
                    std::thread::yield_now();
                }
            });
            let replied = look(timeout);
            looked.store(true, Ordering::SeqCst);
            replied
        })
    }
}

impl Pace for Stepping {
    fn now(&mut self) -> Duration {
        self.reading()
    }

    fn wait(
        &mut self,
        timeout: Duration,
        look: &mut dyn FnMut(Duration) -> io::Result<bool>,
    ) -> io::Result<bool> {
        if let Some(interrupted) = self
            .interrupted
            .as_ref()
            .filter(|cut| !cut.load(Ordering::SeqCst))
        {
            let replied = Self::interrupted_look(timeout, look)?;
            if !replied {
                interrupted.store(true, Ordering::SeqCst);
                self.advance(Duration::from_secs(1));
            }
            return Ok(replied);
        }
        let replied = look(Duration::ZERO)?;
        if !replied {
            self.advance(timeout);
        }
        Ok(replied)
    }
}

/// #19: the readiness pipe goes no further than the daemon, whose own children never inherit it.
#[test]
fn issue19_an_inherited_readiness_pipe_closes_on_exec() {
    let mut descriptors = [-1; 2];
    assert_eq!(unsafe { libc::pipe(descriptors.as_mut_ptr()) }, 0);
    let _reader = unsafe { File::from_raw_fd(descriptors[0]) };
    let writer =
        unsafe { ReadinessWriter::from_inherited(u32::try_from(descriptors[1]).unwrap()) }.unwrap();
    let flags = unsafe { libc::fcntl(descriptors[1], libc::F_GETFD) };
    assert_eq!(flags & libc::FD_CLOEXEC, libc::FD_CLOEXEC);
    drop(writer);
}

/// #19: descriptor 3, the first after stdio, is a valid readiness descriptor.
#[test]
fn issue19_descriptor_3_carries_readiness() {
    use std::os::{
        fd::{AsRawFd, OwnedFd},
        unix::process::CommandExt,
    };
    let (mut reader, writer) = std::io::pipe().unwrap();
    let writer = OwnedFd::from(writer);
    let inherited = writer.as_raw_fd();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(fixture::fixture_args("owned_daemon_fixture"))
        .env("CLIMON2_DAEMON_FIXTURE", "ready")
        .env("CLIMON2_READINESS_FIXTURE_FD", "3")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null());
    unsafe {
        command.pre_exec(move || {
            // dup2 leaves the copy open across exec; the fixture expects its own session.
            if libc::dup2(inherited, 3) == -1
                || libc::fcntl(3, libc::F_SETFD, 0) == -1
                || libc::setsid() == -1
            {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    climon2_platform::process::unix::before_fork();
    let mut child = command.spawn().unwrap();
    drop(writer);
    child.wait().unwrap();
    let mut reply = Vec::new();
    reader.read_to_end(&mut reply).unwrap();
    assert_eq!(reply, b"R");
}

/// #19: a pending startup dropped before its readiness is read kills and reaps the daemon.
#[test]
fn issue19_dropping_a_pending_daemon_kills_and_reaps_it() {
    let daemon = launch("partial");
    let pid = daemon.id();
    drop(daemon);
    let reaped = reap(pid, false);
    if matches!(reaped, Ok(None)) {
        unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        let _ = reap(pid, true);
    }
    assert_eq!(
        reaped.err().and_then(|error| error.raw_os_error()),
        Some(libc::ECHILD),
        "the dropped daemon was not killed and reaped"
    );
}

/// #19: an inherited readiness descriptor that is not open is refused, not adopted.
#[test]
fn issue19_a_readiness_descriptor_that_is_not_open_is_refused() {
    let refused = unsafe { ReadinessWriter::from_inherited(i32::MAX as u32) };
    assert_eq!(
        refused.err().and_then(|error| error.raw_os_error()),
        Some(libc::EBADF)
    );
}

#[test]
fn issue19_readiness_failure_writer_preserves_all_launch_codes_over_real_pipe() {
    for (code, encoded_code) in [(125, 0x7d), (126, 0x7e), (127, 0x7f)] {
        let mut descriptors = [-1; 2];
        assert_eq!(unsafe { libc::pipe(descriptors.as_mut_ptr()) }, 0);
        let mut reader = unsafe { File::from_raw_fd(descriptors[0]) };
        let mut writer =
            unsafe { ReadinessWriter::from_inherited(u32::try_from(descriptors[1]).unwrap()) }
                .unwrap();
        writer
            .send(&Readiness::Failed {
                code,
                message: "cannot start".into(),
            })
            .unwrap();
        drop(writer);

        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        let mut expected = vec![b'F', 0, 0, 0, encoded_code, 0, 0, 0, 12];
        expected.extend_from_slice(b"cannot start");
        assert_eq!(bytes, expected);
    }
}

fn launch(mode: &str) -> daemon::PendingDaemon {
    daemon::spawn(fixture_daemon(mode), configure).unwrap()
}

/// The fixture daemon in `mode`, its deadline read on `pace`.
fn launch_paced(mode: &str, pace: Stepping) -> daemon::PendingDaemon {
    daemon::spawn_paced(fixture_daemon(mode), configure, Box::new(pace)).unwrap()
}

/// This test binary as a daemon in `mode`.
fn fixture_daemon(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(fixture::fixture_args("owned_daemon_fixture"));
    command.env("CLIMON2_DAEMON_FIXTURE", mode);
    command
}

fn configure(command: &mut Command, fd: u32) {
    command.env("CLIMON2_READINESS_FIXTURE_FD", fd.to_string());
}

#[test]
#[ignore = "owned subprocess fixture"]
fn owned_daemon_fixture() {
    let fd = std::env::var("CLIMON2_READINESS_FIXTURE_FD")
        .unwrap()
        .parse()
        .unwrap();
    let mut writer = unsafe { ReadinessWriter::from_inherited(fd) }.unwrap();
    assert_eq!(
        unsafe { libc::getsid(0) },
        i32::try_from(std::process::id()).unwrap()
    );
    match std::env::var("CLIMON2_DAEMON_FIXTURE").unwrap().as_str() {
        "ready" => writer.send(&Readiness::Ready).unwrap(),
        "fail" => writer
            .send(&Readiness::Failed {
                code: 126,
                message: "cannot run command".into(),
            })
            .unwrap(),
        "longest" => writer
            .send(&Readiness::Failed {
                code: 125,
                message: "x".repeat(LONGEST_MESSAGE),
            })
            .unwrap(),
        "empty" => return,
        "partial" => {
            assert_eq!(
                unsafe { libc::write(i32::try_from(fd).unwrap(), b"F".as_ptr().cast(), 1) },
                1
            );
            std::mem::forget(writer);
        }
        "invalid" => {
            assert_eq!(
                unsafe { libc::write(i32::try_from(fd).unwrap(), b"X".as_ptr().cast(), 1) },
                1
            );
            std::mem::forget(writer);
        }
        _ => unreachable!(),
    }
    if std::env::var("CLIMON2_DAEMON_FIXTURE").unwrap() == "ready" {
        return;
    }
    // Held until its starter ends it.
    loop {
        std::thread::park();
    }
}

/// The readiness protocol's longest failure message, in bytes.
const LONGEST_MESSAGE: usize = 4096;

/// #19: a failure message of the protocol's maximum length is written and read whole.
#[test]
fn issue19_the_longest_readiness_failure_message_arrives_whole() {
    assert_eq!(
        launch("longest").wait_ready(&[]).unwrap(),
        Readiness::Failed {
            code: 125,
            message: "x".repeat(LONGEST_MESSAGE)
        }
    );
}

#[test]
fn issue19_daemon_exec_is_detached_and_readiness_preserves_launch_failure() {
    let daemon = launch("ready");
    let pid = daemon.id();
    assert_eq!(daemon.wait_ready(&[]).unwrap(), Readiness::Ready);
    reap(pid, true).unwrap();
    assert_eq!(
        launch("fail").wait_ready(&[]).unwrap(),
        Readiness::Failed {
            code: 126,
            message: "cannot run command".into()
        }
    );
}

#[test]
fn issue19_empty_readiness_kills_daemon_and_cleans_metadata_before_socket() {
    let root = tempfile::Builder::new().prefix(".dr").tempdir().unwrap();
    let metadata = root.path().join("metadata");
    let socket = root.path().join("socket");
    std::fs::write(&metadata, b"").unwrap();
    std::fs::write(&socket, b"").unwrap();
    assert!(launch("empty").wait_ready(&[&metadata, &socket]).is_err());
    assert!(!metadata.exists());
    assert!(!socket.exists());
}

/// #19: an unknown readiness reply is a startup failure: the daemon is killed and its files removed.
#[test]
fn issue19_invalid_readiness_reply_kills_daemon_and_cleans_files() {
    let root = tempfile::Builder::new().prefix(".dr").tempdir().unwrap();
    let metadata = root.path().join("metadata");
    std::fs::write(&metadata, b"").unwrap();
    let daemon = launch("invalid");
    let pid = daemon.id();
    let error = daemon.wait_ready(&[&metadata]).unwrap_err();
    assert_eq!(error.to_string(), "invalid daemon readiness reply");
    assert!(!metadata.exists());
    assert!(
        climon2_platform::process::start_time(pid)
            .unwrap()
            .is_none()
    );
}

/// #19: the reply is waited for five seconds from just before the daemon
/// starts, on the clock its deadline is read on.
#[test]
fn issue19_readiness_uses_a_five_second_absolute_deadline() {
    let clock = Stepping::default();
    let daemon = launch_paced("partial", clock.clone());
    let pid = daemon.id();
    let error = daemon.wait_ready(&[]).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(clock.reading() >= Duration::from_secs(5));
    assert!(clock.reading() < Duration::from_secs(8));
    assert!(
        climon2_platform::process::start_time(pid)
            .unwrap()
            .is_none()
    );
}

/// #158: the daemon keeps none of its starter's other descriptors open. On macOS a pipe
/// gets close-on-exec only after it is made, so another thread's fork can catch one
/// without it, as this fixture's leaked pipe stands for. Held by a daemon, a starter's
/// spawn waiting for its own child's exec waited the daemon's whole life instead. A
/// fresh process, so no other test's child holds the leaked pipe too.
#[test]
fn issue158_a_daemon_holds_no_leaked_descriptor_of_its_starter() {
    let status = Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args("owned_leak_fixture"))
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(
        status.success(),
        "the daemon kept the leaked descriptor open"
    );
}

/// Starts a daemon while holding a pipe whose write end lacks close-on-exec, then
/// closes its own copy: exits 0 only if the pipe then reads end of file.
#[test]
#[ignore = "owned subprocess fixture"]
fn owned_leak_fixture() {
    use std::os::fd::AsRawFd;
    let mut descriptors = [-1; 2];
    assert_eq!(unsafe { libc::pipe(descriptors.as_mut_ptr()) }, 0);
    let mut reader = unsafe { File::from_raw_fd(descriptors[0]) };
    let leaked = unsafe { File::from_raw_fd(descriptors[1]) };
    assert_ne!(
        unsafe { libc::fcntl(reader.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) },
        -1
    );
    let pending = daemon::spawn(Command::new("/bin/sh"), |command, fd| {
        command
            .arg("-c")
            .arg(format!("printf R >&{fd}; exec sleep 20"));
    })
    .unwrap();
    let pid = pending.id();
    assert_eq!(pending.wait_ready(&[]).unwrap(), Readiness::Ready);
    drop(leaked);
    let mut watch = libc::pollfd {
        fd: reader.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // Every other writer is gone already, so a pipe the daemon does not hold
    // has ended by now: the look need not wait.
    let closed =
        unsafe { libc::poll(&mut watch, 1, 0) } == 1 && reader.read(&mut [0; 1]).unwrap() == 0;
    unsafe { libc::kill(i32::try_from(pid).unwrap(), libc::SIGKILL) };
    reap(pid, true).unwrap();
    std::process::exit(if closed { 0 } else { 1 });
}

extern "C" fn ignore_signal(_: libc::c_int) {}

/// #19: a signal interrupting the readiness wait (EINTR) neither ends it early nor
/// leaves it blocked past the five-second absolute deadline.
#[test]
fn issue19_interrupted_readiness_wait_keeps_its_deadline() {
    // No SA_RESTART: the delivery interrupts the waiting thread's poll.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = ignore_signal as *const () as libc::sighandler_t;
    assert_eq!(
        unsafe { libc::sigaction(libc::SIGUSR1, &action, std::ptr::null_mut()) },
        0
    );
    let clock = Stepping {
        interrupted: Some(Arc::default()),
        ..Stepping::default()
    };
    let error = launch_paced("partial", clock.clone())
        .wait_ready(&[])
        .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(clock.reading() >= Duration::from_secs(5));
    assert!(clock.reading() < Duration::from_secs(8));
}
