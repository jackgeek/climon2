//! The clock the daemon's own deadlines run on: the hang-up grace, the
//! final flush, the command's start-up and the loop's pauses. It is the
//! system's, or in a test build the hook clock that the file
//! `CLIMON2_DAEMON_TIMERS_CLOCK` names says (`climon2_platform::hook_clock`,
//! ADR 0004). A test that stands it still with `=0` holds every one of
//! these deadlines until it moves the file past it, so it checks the
//! product's own five-second grace without waiting five seconds. The status
//! detector's clock is another one (`status::clock`).
use std::time::{Duration, Instant};

/// Now, on the system's clock.
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn now() -> Instant {
    Instant::now()
}

/// Waits `period` before a loop looks again at what it waits on.
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn look_again(period: Duration) {
    std::thread::sleep(period);
}

/// Waits until the clock has moved `period` on: all at once on a clock
/// that runs, a look at a time on one that stands still.
pub(crate) fn pause(period: Duration) {
    let until = now() + period;
    loop {
        let left = until.saturating_duration_since(now());
        if left.is_zero() {
            return;
        }
        look_again(left);
    }
}
/// A deadline of `what`, compared with `now`, had not passed: a test
/// build's log says so when the clock stands still.
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn kept(_what: &'static str, _now: Instant) {}

#[cfg(feature = "test-hooks")]
pub(crate) use hooked::{kept, look_again, now};

#[cfg(feature = "test-hooks")]
mod hooked {
    use super::{Duration, Instant};
    use climon2_platform::hook_clock::{self, HookClock};
    use std::{
        cell::Cell,
        sync::{
            OnceLock,
            atomic::{AtomicBool, Ordering},
        },
    };

    thread_local! {
        /// The reading the clock last gave this thread, and how far past
        /// its origin it stood then, if it stood still.
        static READ: Cell<Option<(Instant, Option<Duration>)>> = const { Cell::new(None) };
    }

    /// The variable that names the clock's file.
    const VARIABLE: &str = "CLIMON2_DAEMON_TIMERS_CLOCK";

    /// The longest a pause lasts, while the clock stands still, before it
    /// looks at the clock again.
    const LOOK: Duration = Duration::from_millis(20);

    /// The system's clock, as a hook file says.
    struct Moved {
        /// When it was made: the hook clock counts the system's time from
        /// then.
        made: Instant,
        clock: HookClock,
        /// Whether it stood still at its last reading.
        still: AtomicBool,
    }

    impl Moved {
        fn new(clock: HookClock) -> Self {
            Self {
                made: Instant::now(),
                clock,
                still: AtomicBool::new(false),
            }
        }

        fn now(&self) -> Instant {
            let reading = self.clock.read(self.made.elapsed());
            self.still.store(reading.still.is_some(), Ordering::Relaxed);
            // A file may name a time no clock reaches.
            let now = self.made.checked_add(reading.time).unwrap_or(self.made);
            READ.set(Some((now, reading.still)));
            now
        }

        /// Waits `period` before a loop looks again: at most a [`LOOK`]
        /// while the clock stood still at its last reading.
        fn look_again(&self, period: Duration) {
            if self.still.load(Ordering::Relaxed) {
                std::thread::sleep(period.min(LOOK));
            } else {
                std::thread::sleep(period);
            }
        }
    }

    /// The process's clock, made at its first use.
    fn clock() -> &'static Moved {
        static CLOCK: OnceLock<Moved> = OnceLock::new();
        CLOCK.get_or_init(|| Moved::new(HookClock::named_by(VARIABLE)))
    }

    /// Now, on the clock the file `CLIMON2_DAEMON_TIMERS_CLOCK` names says,
    /// read from the process's first reading on; without the variable, the
    /// system's.
    pub(crate) fn now() -> Instant {
        clock().now()
    }

    /// A deadline of `what` had not passed at `now`. When `now` is the
    /// reading this thread last took and the clock stood still then, the
    /// log says so, once for each reading (`hook_clock::kept`): a test
    /// sees the deadline was checked at the time it set, and kept.
    pub(crate) fn kept(what: &'static str, now: Instant) {
        let still = READ
            .get()
            .and_then(|(read, still)| still.filter(|_| read == now));
        hook_clock::kept(what, still);
    }

    /// Waits `period`, or at most a [`LOOK`] while that clock stands still,
    /// before a loop looks again at what it waits on.
    pub(crate) fn look_again(period: Duration) {
        clock().look_again(period);
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The clock of a file that holds `text`, the file and its folder.
        fn holding(text: &str) -> (Moved, std::path::PathBuf, tempfile::TempDir) {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("clock");
            std::fs::write(&file, text).unwrap();
            (Moved::new(HookClock::of(Some(file.clone()))), file, folder)
        }

        /// No unit test sets the variable, so the timers' clock is the
        /// system's: it never reads before its making, nor goes back.
        #[test]
        fn without_the_variable_the_clock_is_the_systems() {
            assert_eq!(std::env::var_os(VARIABLE), None);
            let first = now();
            assert!(now() >= first);
            crate::timers::pause(Duration::ZERO);
            kept("nothing", first);
            look_again(Duration::ZERO);
        }

        /// A clock that stands still reads the same until the file names
        /// another number, then that much later.
        #[test]
        fn a_standstill_holds_the_clock_until_the_file_moves_it() {
            let (clock, file, _folder) = holding("=0");
            let origin = clock.now();
            assert_eq!(clock.now(), origin);
            assert_eq!(READ.get(), Some((origin, Some(Duration::ZERO))));
            std::fs::write(&file, "=5000").unwrap();
            assert_eq!(clock.now() - origin, Duration::from_secs(5));
        }

        /// A look again on a clock that stands still lasts a [`LOOK`] at
        /// most, so a pause sees the file move the clock.
        #[test]
        fn a_look_on_a_standstill_is_short() {
            let (clock, _file, _folder) = holding("=0");
            clock.now();
            clock.look_again(Duration::from_secs(3_600));
        }
    }
}
