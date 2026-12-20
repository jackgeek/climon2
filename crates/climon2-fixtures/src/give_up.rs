//! Give-up code: the one place the fixtures touch real time. A fixture
//! waits for a command, or for its own input, at most [`BOUND`], which only
//! ends one left hung; `cargo test -p xtask --test test_timing` holds this
//! file to that.
use std::{
    fs::{self, File},
    io::{self, Read},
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
