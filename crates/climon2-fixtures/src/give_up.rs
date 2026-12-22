//! Give-up code: the one place the fixtures touch real time. A fixture
//! waits for a command, or for its own input, at most [`BOUND`], which only
//! ends one left hung; `cargo test -p xtask --test test_timing` holds this
//! file to that.
use std::{
    fs::{self, File},
    io::{self, Read},
    ops::ControlFlow,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The longest a fixture waits, for its test or for itself: minutes, as
/// `climon2-test-term`'s give-up limit, so a compile or a fixture that is
/// merely slow on a loaded machine never reaches it; it only ends one left
/// hung, such as a fixture whose test was killed.
pub const BOUND: Duration = Duration::from_secs(300);

/// The pause between two looks at a running command.
const PAUSE: Duration = Duration::from_millis(10);

/// [`PAUSE`] as `poll(2)` takes it: the longest one look at a descriptor
/// waits for it to be readable.
#[cfg(unix)]
const PAUSE_MILLISECONDS: i32 = PAUSE.as_millis() as i32;

/// Runs `command` with its output in `log`, waiting at most `BOUND`; a
/// command still running then is killed and reaped. A failure carries the
/// output.
pub fn run(command: &mut Command, log: &Path) -> io::Result<()> {
    let output = File::create(log)?;
    let mut child = command
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output)
        .spawn()?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= BOUND {
            let _ = child.kill();
            child.wait()?;
            return Err(io::Error::other(format!("{command:?} outlived {BOUND:?}")));
        }
        thread::sleep(PAUSE);
    };
    if !status.success() {
        let output = fs::read_to_string(log)?;
        return Err(io::Error::other(format!("{command:?}: {status}\n{output}")));
    }
    Ok(())
}

/// Reads input in raw mode (see [`RawTerminal`]) until `done` holds for all of
/// it so far, asking before the first read and after every read, for at most
/// [`BOUND`].
pub fn read_until(mut done: impl FnMut(&[u8]) -> io::Result<bool>) -> io::Result<Vec<u8>> {
    let started = Instant::now();
    let mut input = Vec::new();
    while !done(&input)? {
        if started.elapsed() >= BOUND {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "input deadline exceeded",
            ));
        }
        // Raw mode returns from a read after at most 0.1 s without input.
        let mut buffer = [0; 1024];
        let count = io::stdin().read(&mut buffer)?;
        input.extend_from_slice(&buffer[..count]);
    }
    Ok(input)
}

/// What `poll` finds, polled until it finds something, or `None` once
/// [`BOUND`] passed.
pub fn poll_for<T>(mut poll: impl FnMut() -> Option<T>) -> Option<T> {
    let started = Instant::now();
    loop {
        if let Some(found) = poll() {
            return Some(found);
        }
        if started.elapsed() >= BOUND {
            return None;
        }
        thread::sleep(PAUSE);
    }
}

/// What `poll` finds, polled until it finds something; once [`BOUND`]
/// passed, `poll` is told so on its last call, `gave_up` true, so that it
/// can answer with what it saw.
///
/// # Panics
///
/// When `poll` finds nothing even then.
pub fn until<T>(mut poll: impl FnMut(bool) -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        let gave_up = started.elapsed() >= BOUND;
        if let Some(found) = poll(gave_up) {
            return found;
        }
        assert!(!gave_up, "nothing found in {BOUND:?}");
        thread::sleep(PAUSE);
    }
}

/// The next message from `from`.
///
/// # Panics
///
/// When none comes within [`BOUND`], or every sender is gone first,
/// naming `what` as the message waited for.
pub fn received<T>(what: &str, from: &std::sync::mpsc::Receiver<T>) -> T {
    from.recv_timeout(BOUND)
        .unwrap_or_else(|error| panic!("{what}: {error}"))
}

/// Gives each read of `stream` the limit [`BOUND`]: a peer that never
/// answers ends its fixture as hung, and one that is merely slow is waited
/// for.
///
/// # Panics
///
/// When the stream takes no limit.
#[cfg(unix)]
pub fn limit_reads(stream: &std::os::unix::net::UnixStream) {
    stream
        .set_read_timeout(Some(BOUND))
        .expect("limit the stream's reads");
}

/// Whether `condition` came to hold, asked again and again with nothing
/// between but a yield, as a thread racing another asks, until [`BOUND`]
/// passed.
pub fn spin_until(mut condition: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    loop {
        if condition() {
            return true;
        }
        if started.elapsed() >= BOUND {
            return false;
        }
        thread::yield_now();
    }
}

/// Whether `descriptor` became readable before [`BOUND`] passed.
#[cfg(unix)]
pub fn readable(descriptor: std::os::fd::RawFd) -> bool {
    readable_since(descriptor, Instant::now())
}

/// Steps `step` until it is done (`Break`), and after a step that asks
/// (`Continue(true)`) waits for `descriptor` to be readable before the
/// next, as a library's caller drains an instance and waits on its
/// notification descriptor while nothing is ready; for at most [`BOUND`]:
/// whether `step` was done.
#[cfg(unix)]
pub fn step_until_done(
    descriptor: std::os::fd::RawFd,
    mut step: impl FnMut() -> ControlFlow<(), bool>,
) -> bool {
    let started = Instant::now();
    loop {
        let ControlFlow::Continue(wait) = step() else {
            return true;
        };
        if started.elapsed() >= BOUND {
            return false;
        }
        if wait {
            readable_since(descriptor, started);
        }
    }
}

/// Whether `descriptor` became readable before [`BOUND`] passed after
/// `started`, looking at it every [`PAUSE`] at most.
#[cfg(unix)]
fn readable_since(descriptor: std::os::fd::RawFd, started: Instant) -> bool {
    loop {
        let mut entry = libc::pollfd {
            fd: descriptor,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one valid `pollfd`, for the length of the call.
        let ready = unsafe { libc::poll(&mut entry, 1, PAUSE_MILLISECONDS) };
        if ready == 1 && entry.revents & libc::POLLIN != 0 {
            return true;
        }
        if started.elapsed() >= BOUND {
            return false;
        }
    }
}
