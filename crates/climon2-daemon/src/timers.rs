//! The clock the daemon's own deadlines run on: the hang-up grace, the
//! final flush and the loop's pauses. It is the
//! system's, or in a test build the hook clock that the file
//! `CLIMON2_DAEMON_TIMERS_CLOCK` names says (`climon2_platform::hook_clock`,
//! ADR 0004). A test that stands it still with `=0` holds every one of
//! these deadlines until it moves the file past it, so it checks the
//! product's own five-second grace without waiting five seconds. The status
//! detector's clock is another one (`status::clock`), and so are those of
//! the command's start-up and the wait for a first client (`limits`).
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

/// How long until the clock reads `deadline`: how long the session loop may
/// sleep when nothing else is due before it.
#[cfg(not(feature = "test-hooks"))]
pub(crate) fn left(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(now())
}

/// Waits until the clock has moved `period` on: all at once on a clock
/// that runs, a look at a time on one that stands still.
pub(crate) fn pause(period: Duration) {
    pause_on(period, now, look_again);
}

/// Waits until the clock `now` reads has moved `period` on, looking again
/// with `look_again` while it has not.
fn pause_on(period: Duration, now: impl Fn() -> Instant, mut look_again: impl FnMut(Duration)) {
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
pub(crate) use hooked::{kept, left, look_again, now};

#[cfg(feature = "test-hooks")]
mod hooked {
    use super::{Duration, Instant};
    use climon2_platform::hook_clock::{self, HookClock};
    use std::{cell::Cell, sync::OnceLock};

    thread_local! {
        /// The reading the clock last gave this thread, and how far past
        /// its origin it stood then, if it stood still.
        static READ: Cell<Option<(Instant, Option<Duration>)>> = const { Cell::new(None) };
        /// How long this thread last asked to wait before it looked again
        /// while the clock stood still.
        static LOOKED: Cell<Option<Duration>> = const { Cell::new(None) };
    }

    /// The variable that names the clock's file.
    const VARIABLE: &str = "CLIMON2_DAEMON_TIMERS_CLOCK";

    /// The longest a pause lasts, while the clock stands still, before it
    /// looks at the clock again.
    const LOOK: Duration = Duration::from_millis(20);

    /// This thread waits `period` before it looks again, on a clock standing
    /// still: the line that says so, unless its last such wait was as long.
    fn looked_line(period: Duration) -> Option<String> {
        let last = LOOKED.replace(Some(period));
        (last != Some(period)).then(|| {
            let millis = period.as_millis();
            format!("test hook: looks again after {millis} ms on a clock standing still")
        })
    }

    /// The system's clock, as a hook file says.
    struct Moved {
        /// When it was made: the hook clock counts the system's time from
        /// then.
        made: Instant,
        clock: HookClock,
    }

    impl Moved {
        fn new(clock: HookClock) -> Self {
            Self {
                made: Instant::now(),
                clock,
            }
        }

        fn now(&self) -> Instant {
            let reading = self.clock.read(self.made.elapsed());
            // A file may name a time no clock reaches.
            let now = self.made.checked_add(reading.time).unwrap_or(self.made);
            READ.set(Some((now, reading.still)));
            now
        }

        /// How long until the clock reads `deadline`: for ever while it
        /// stands still short of it, as only its file moves it.
        fn left(&self, deadline: Instant) -> Duration {
            let left = deadline.saturating_duration_since(self.now());
            let still = self.clock.read(self.made.elapsed()).still.is_some();
            if still && !left.is_zero() {
                return Duration::MAX;
            }
            left
        }

        /// Waits `period` before a loop looks again: at most a [`LOOK`]
        /// while the clock stands still. That cap hides a `period` that is
        /// too long, so the log says how long the loop asked for (#1874).
        fn look_again(&self, period: Duration) {
            if self.clock.read(self.made.elapsed()).still.is_some() {
                if let Some(line) = looked_line(period) {
                    tracing::info!("{line}");
                }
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

    /// How long until that clock reads `deadline`: for ever while it stands
    /// still short of it, so a test that moves it to a deadline of an idle
    /// session wakes the daemon too (`status::clock`).
    pub(crate) fn left(deadline: Instant) -> Duration {
        clock().left(deadline)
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

        /// What is left until a deadline is all of it on a clock that
        /// runs, nothing once it passed, and for ever on one that stands
        /// still before it.
        #[test]
        fn a_deadline_ahead_of_a_standstill_never_comes_by_itself() {
            let (clock, file, _folder) = holding("0");
            let hour = Duration::from_secs(3_600);
            let ahead = clock.now() + hour;
            let left = clock.left(ahead);
            assert!(!left.is_zero() && left <= hour, "{left:?}");
            std::fs::write(&file, "=0").unwrap();
            let origin = clock.now();
            assert_eq!(clock.left(origin), Duration::ZERO);
            assert_eq!(clock.left(origin + hour), Duration::MAX);
            std::fs::write(&file, "=3600000").unwrap();
            assert_eq!(clock.left(origin + hour), Duration::ZERO);
            assert_eq!(left_of_the_system(), Duration::ZERO);
        }

        /// No unit test names a file, so this is the system's clock.
        fn left_of_the_system() -> Duration {
            left(climon2_platform::clock::epoch())
        }

        /// A thread says how long it waits when that changes, not at every
        /// look.
        #[test]
        fn a_look_on_a_standstill_says_how_long_it_asked_for() {
            let says = |millis: u64| looked_line(Duration::from_millis(millis));
            let line = |millis: u64| {
                format!("test hook: looks again after {millis} ms on a clock standing still")
            };
            assert_eq!(says(2), Some(line(2)));
            assert_eq!(says(2), None);
            assert_eq!(says(3_600_000), Some(line(3_600_000)));
            assert_eq!(says(2), Some(line(2)));
        }

        /// A look again on a clock that stands still lasts a [`LOOK`] at
        /// most, so a pause sees the file move the clock: even a look
        /// before the clock's first reading.
        #[test]
        fn a_look_on_a_standstill_is_short() {
            let (clock, _file, _folder) = holding("=0");
            clock.look_again(Duration::from_secs(3_600));
            clock.now();
            clock.look_again(Duration::from_secs(3_600));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A pause lasts until the clock has moved its whole period on, and
    /// no longer: each look waits what is left, here on a clock that a
    /// look moves two seconds at most.
    #[test]
    fn a_pause_lasts_until_the_clock_has_moved_its_period_on() {
        let start = climon2_platform::clock::epoch();
        let at = Cell::new(start);
        let looks = RefCell::new(Vec::new());
        let look = |left: Duration| {
            looks.borrow_mut().push(left);
            at.set(at.get() + left.min(Duration::from_secs(2)));
        };
        pause_on(Duration::from_secs(5), || at.get(), look);
        assert_eq!(at.get() - start, Duration::from_secs(5));
        let seconds = [5, 3, 1].map(Duration::from_secs);
        assert_eq!(looks.into_inner(), seconds);
    }
}
