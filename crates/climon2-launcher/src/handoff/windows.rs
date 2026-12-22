//! The Windows hand-off (ADR 0002; docs/for-humans/windows/lifecycle.md, "Hand-offs").
//! Windows cannot replace a running process, so the launcher starts the CLI,
//! waits for it and exits with its raw 32-bit status. While it waits it shares
//! the CLI's console: it survives Ctrl+C and Ctrl+Break, which the CLI handles,
//! and on close, logoff or shutdown it gives the CLI three seconds to end.
use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// The CLI's file name in a version folder.
pub(super) const CLI: &str = "climon2-cli.exe";

/// How long a `current` that is missing or denied is retried: an installer
/// renames a new `current` over the old one, and a reader can briefly find it
/// missing (docs/for-humans/windows/distribution.md).
const CURRENT_RETRY: Duration = Duration::from_secs(1);
const CURRENT_POLL: Duration = Duration::from_millis(10);

/// How long a close, logoff or shutdown waits for the CLI to end.
const CLOSE_WAIT: Duration = Duration::from_secs(3);
/// The status when the CLI outlasts that wait, as on Unix for a hang-up.
const HANGUP: u32 = 129;

const CTRL_C_EVENT: u32 = 0;
const CTRL_BREAK_EVENT: u32 = 1;
const TRUE: i32 = 1;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn TerminateProcess(process: *mut c_void, status: u32) -> i32;
}

pub(super) fn read_current(path: &Path) -> io::Result<String> {
    retried(&System::start(), path)
}

/// Reads `path`, again every poll while it is missing or denied, until
/// [`CURRENT_RETRY`] has passed on `clock`.
fn retried(clock: &impl Clock, path: &Path) -> io::Result<String> {
    let deadline = clock.now() + CURRENT_RETRY;
    loop {
        let contents = std::fs::read_to_string(path);
        if !replacing(&contents) || clock.now() >= deadline {
            return contents;
        }
        clock.pause(CURRENT_POLL);
    }
}

/// Whether a failed read can be an installer replacing `current`.
fn replacing(contents: &io::Result<String>) -> bool {
    contents.as_ref().is_err_and(|error| {
        matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
        )
    })
}

/// Runs the CLI with this launcher's arguments, environment, working
/// directory and standard handles, and exits with its status. Returns only
/// the reason it could not.
pub(super) fn hand_off(path: PathBuf) -> io::Error {
    // A handler routine, never the ignore flag, which the CLI would inherit.
    if unsafe { SetConsoleCtrlHandler(Some(console_event), TRUE) } == 0 {
        let error = io::Error::last_os_error();
        return io::Error::new(
            error.kind(),
            format!("cannot handle console events: {error}"),
        );
    }
    match Command::new(&path)
        .args(std::env::args_os().skip(1))
        .status()
    {
        // A Windows status always has a code, all 32 bits of it.
        Ok(status) => exit(status.code().map_or(HANGUP, |code| code as u32)),
        Err(error) => io::Error::new(
            error.kind(),
            format!("cannot execute climon2-cli at {path:?}: {error}"),
        ),
    }
}

/// Ctrl+C and Ctrl+Break are the CLI's to handle. Any other event ends the
/// console session: if the CLI ends within the wait, the waiting main thread
/// exits with its status first; otherwise this exits 129.
unsafe extern "system" fn console_event(event: u32) -> i32 {
    match closing_status(event, &System::start()) {
        None => TRUE,
        Some(status) => exit(status),
    }
}

/// The status the launcher ends with on `event`, after waiting on `clock`
/// for the CLI to end first; none for Ctrl+C and Ctrl+Break, which the
/// launcher survives.
fn closing_status(event: u32, clock: &impl Clock) -> Option<u32> {
    match event {
        CTRL_C_EVENT | CTRL_BREAK_EVENT => None,
        _ => {
            clock.pause(CLOSE_WAIT);
            Some(HANGUP)
        }
    }
}

/// The time the hand-off waits on: [`System`], or a test's own.
trait Clock {
    /// The time since the clock started.
    fn now(&self) -> Duration;
    fn pause(&self, period: Duration);
}

/// The real clock, the one place the launcher reads real time.
struct System {
    started: Instant,
}

impl System {
    fn start() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl Clock for System {
    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn pause(&self, period: Duration) {
        std::thread::sleep(period);
    }
}

/// Ends the launcher with `status` at once. `std::process::exit` sets the
/// status only after unloading the process's libraries, and a close event
/// arriving meanwhile replaces it with `STATUS_CONTROL_C_EXIT`.
fn exit(status: u32) -> ! {
    unsafe { TerminateProcess(GetCurrentProcess(), status) };
    std::process::exit(status as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// A clock that moves only when the code pauses on it, and runs
    /// `on_pause` each time, as another process changing `current` would.
    struct Fake<'a> {
        now: Cell<Duration>,
        slept: RefCell<Vec<Duration>>,
        on_pause: Box<dyn Fn() + 'a>,
    }

    impl<'a> Fake<'a> {
        fn new(on_pause: impl Fn() + 'a) -> Self {
            Self {
                now: Cell::new(Duration::ZERO),
                slept: RefCell::new(Vec::new()),
                on_pause: Box::new(on_pause),
            }
        }

        fn still() -> Self {
            Self::new(|| {})
        }

        fn slept(&self) -> Vec<Duration> {
            self.slept.borrow().clone()
        }
    }

    impl Clock for Fake<'_> {
        fn now(&self) -> Duration {
            self.now.get()
        }

        fn pause(&self, period: Duration) {
            self.now.set(self.now.get() + period);
            self.slept.borrow_mut().push(period);
            (self.on_pause)();
        }
    }

    static NEXT: AtomicU64 = AtomicU64::new(0);

    /// A fresh folder for one test's `current`, removed when the test ends.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!(
                "climon2-launcher-handoff-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        /// Its `current`, which is not there yet.
        fn current(&self) -> PathBuf {
            self.0.join("current")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn polls(count: usize) -> Vec<Duration> {
        vec![Duration::from_millis(10); count]
    }

    #[test]
    fn a_readable_current_is_read_at_once() {
        let folder = Folder::new();
        let path = folder.current();
        fs::write(&path, "1.2.3\r\n").unwrap();
        let clock = Fake::still();
        assert_eq!(retried(&clock, &path).unwrap(), "1.2.3\r\n");
        assert_eq!(clock.slept(), polls(0));
    }

    #[test]
    fn a_current_that_is_not_text_fails_at_once() {
        let folder = Folder::new();
        let path = folder.current();
        fs::write(&path, [0xff]).unwrap();
        let clock = Fake::still();
        let error = retried(&clock, &path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(clock.slept(), polls(0));
    }

    /// docs/for-humans/windows/distribution.md: a reader can find `current`
    /// missing while an installer renames a new one over it.
    #[test]
    fn a_missing_current_is_read_once_it_appears() {
        let folder = Folder::new();
        let path = folder.current();
        let reads = Cell::new(0);
        let clock = Fake::new(|| {
            reads.set(reads.get() + 1);
            if reads.get() == 3 {
                fs::write(&path, "1.0.0").unwrap();
            }
        });
        assert_eq!(retried(&clock, &path).unwrap(), "1.0.0");
        assert_eq!(clock.slept(), polls(3));
    }

    /// ADR 0002: access denied is retried too. Windows denies reading a
    /// folder.
    #[test]
    fn a_denied_current_is_read_once_it_is_allowed() {
        let folder = Folder::new();
        let path = folder.current();
        fs::create_dir(&path).unwrap();
        let clock = Fake::new(|| {
            if fs::remove_dir(&path).is_ok() {
                fs::write(&path, "1.0.0").unwrap();
            }
        });
        assert_eq!(retried(&clock, &path).unwrap(), "1.0.0");
        assert_eq!(clock.slept(), polls(1));
    }

    /// A poll every 10 ms, and a last read when the second is up.
    #[test]
    fn a_current_missing_for_a_second_fails() {
        let folder = Folder::new();
        let path = folder.current();
        let clock = Fake::still();
        let error = retried(&clock, &path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(clock.slept(), polls(100));
        assert_eq!(clock.now(), Duration::from_secs(1));
    }

    #[test]
    fn ctrl_c_and_ctrl_break_are_survived_without_waiting() {
        for event in [CTRL_C_EVENT, CTRL_BREAK_EVENT] {
            let clock = Fake::still();
            assert_eq!(closing_status(event, &clock), None);
            assert_eq!(clock.slept(), polls(0));
        }
    }

    /// docs/for-humans/windows/lifecycle.md: on close, logoff or shutdown
    /// the launcher gives the CLI three seconds to end, then exits 129.
    #[test]
    fn close_logoff_and_shutdown_wait_three_seconds_then_end_129() {
        // CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT and CTRL_SHUTDOWN_EVENT.
        for event in [2, 5, 6] {
            let clock = Fake::still();
            assert_eq!(closing_status(event, &clock), Some(129));
            assert_eq!(clock.slept(), [Duration::from_secs(3)]);
        }
    }
}
