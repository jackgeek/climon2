//! The clock every deadline of the library, and the client executable's
//! wait for a session's result, is set and checked on: the
//! system's, or in a test build the hook clock that the file
//! `CLIMON2_CLIENT_CLOCK` names says (`climon2_platform::hook_clock`, ADR
//! 0004). A scenario whose client must not give up because the machine is
//! slow stands that clock still with `=0`; the hello's two seconds and
//! every other limit then pass only when the file moves it (#1599). A wait
//! on a clock that stands still looks at it again every [`LOOK`], so a
//! test that moves it past a deadline sees that deadline pass (#1608).
//! While it stands still, a test build's log also says when the bridge's
//! wait ran its course at a reading with nothing to do (#1703): a client
//! that waits there is idle, and one that spins never says so.
//!
//! The feature `test-clock` compiles the hook clock and nothing else;
//! `test-hooks` turns it on. The second-release fixture, which has none of
//! the faults, has the clock alone (#2167).

/// Now, on the system's clock.
#[cfg(not(feature = "test-clock"))]
pub(crate) fn now() -> std::time::Instant {
    std::time::Instant::now()
}

/// A deadline of `what` had not passed at `now`: a test build's log says
/// so when the clock stands still.
#[cfg(not(feature = "test-clock"))]
pub(crate) fn kept(_what: &'static str, _now: std::time::Instant) {}

#[cfg(feature = "test-clock")]
pub(crate) use hooked::{kept, now, waited};

/// For the client executable's bridge, which only its own package has.
#[cfg(feature = "test-hooks")]
pub(crate) use hooked::resting;

/// The longest a wait lasts, while the clock stands still, before it looks
/// at the clock again.
#[cfg(feature = "test-clock")]
const LOOK: std::time::Duration = std::time::Duration::from_millis(20);

#[cfg(feature = "test-clock")]
#[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
mod hooked {
    use super::LOOK;
    use climon2_platform::hook_clock::{self, HookClock};
    use std::{
        cell::Cell,
        sync::{
            OnceLock,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    /// The variable that names the clock's file.
    const VARIABLE: &str = "CLIMON2_CLIENT_CLOCK";

    thread_local! {
        /// The reading the clock last gave this thread, and how far past
        /// its origin it stood then, if it stood still.
        static READ: Cell<Option<(Instant, Option<Duration>)>> = const { Cell::new(None) };
        /// The still reading this thread last said it rested at.
        static RESTED: Cell<Option<Duration>> = const { Cell::new(None) };
    }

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

        /// How far past its origin the clock stands now, if it stands
        /// still.
        fn still(&self) -> Option<Duration> {
            self.now();
            READ.get().and_then(|(_, still)| still)
        }

        /// Runs `wait`, of at most `timeout`, and says when it ran its
        /// course with nothing ready while the clock stood still at one
        /// reading from before it began to after it ended.
        fn resting(
            &self,
            timeout: Duration,
            wait: impl FnOnce() -> std::io::Result<usize>,
        ) -> std::io::Result<usize> {
            let before = self.still();
            let waited = wait();
            let idle = matches!(waited, Ok(0)) && !timeout.is_zero();
            if idle && before.is_some() && self.still() == before {
                log(rested_line(before));
            }
            waited
        }

        /// How long a wait for something `left` away lasts: all of it on a
        /// clock that ran at its last reading, at most [`LOOK`] on one that
        /// stood still.
        fn waited(&self, left: Duration) -> Duration {
            if self.still.load(Ordering::Relaxed) {
                left.min(LOOK)
            } else {
                left
            }
        }
    }

    /// The line that says this thread rested at a reading standing `still`
    /// past the clock's origin: once for each reading.
    fn rested_line(still: Option<Duration>) -> Option<String> {
        let still = still?;
        let said = RESTED.replace(Some(still));
        (said != Some(still)).then(|| {
            format!(
                "test hook: rested at {} ms on a clock standing still",
                still.as_millis()
            )
        })
    }

    fn log(line: Option<String>) {
        if let Some(line) = line {
            tracing::info!("{line}");
        }
    }

    /// The process's clock, made at its first use.
    fn clock() -> &'static Moved {
        static CLOCK: OnceLock<Moved> = OnceLock::new();
        CLOCK.get_or_init(|| Moved::new(HookClock::named_by(VARIABLE)))
    }

    /// Now, on the clock the file `CLIMON2_CLIENT_CLOCK` names says, read
    /// from the process's first reading on; without the variable, the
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

    /// Runs `wait`, a wait of at most `timeout` that gives how many of its
    /// watches were ready. When it ran its course with nothing ready, while
    /// the clock stood still at one reading throughout, the log says so,
    /// once for each reading: "test hook: rested at N ms on a clock
    /// standing still". A test that sets a reading and sees the line knows
    /// the client waited idle after it; one that spins never says so.
    pub(crate) fn resting(
        timeout: Duration,
        wait: impl FnOnce() -> std::io::Result<usize>,
    ) -> std::io::Result<usize> {
        clock().resting(timeout, wait)
    }

    /// How long a wait for something `left` away, as the last [`now`]
    /// found, lasts before it looks at the clock again.
    pub(crate) fn waited(left: Duration) -> Duration {
        clock().waited(left)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::Duration;

        /// The clock of a file that holds `text`, the file and its folder.
        fn holding(text: &str) -> (Moved, std::path::PathBuf, tempfile::TempDir) {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("clock");
            std::fs::write(&file, text).unwrap();
            (Moved::new(HookClock::of(Some(file.clone()))), file, folder)
        }

        /// No unit test sets the variable, so the library's clock is the
        /// system's: it never reads before its making, nor goes back.
        #[test]
        fn without_the_variable_the_clock_is_the_systems() {
            assert_eq!(std::env::var_os(VARIABLE), None);
            let clock = Moved::new(HookClock::of(None));
            let first = clock.now();
            assert!(first >= clock.made);
            assert!(clock.now() >= first);
            let first = now();
            assert!(now() >= first);
            kept("nothing", first);
        }

        /// A clock that stands still reads the same until the file names
        /// another number, then that much later.
        #[test]
        fn a_standstill_holds_the_clock_until_the_file_moves_it() {
            let (clock, file, _folder) = holding("=0");
            let origin = clock.now();
            assert!(origin >= clock.made);
            assert_eq!(clock.now(), origin);
            assert_eq!(READ.get(), Some((origin, Some(Duration::ZERO))));
            std::fs::write(&file, "=2001").unwrap();
            assert_eq!(clock.now() - origin, Duration::from_millis(2001));
        }

        /// A wait that ran its course with nothing ready, on a clock that
        /// stood still at one reading throughout, is a rest; said once for
        /// each reading.
        #[test]
        fn an_idle_wait_on_a_standstill_is_a_rest_said_once_a_reading() {
            let (clock, file, _folder) = holding("=0");
            assert_eq!(clock.resting(LOOK, || Ok(0)).unwrap(), 0);
            assert_eq!(RESTED.get(), Some(Duration::ZERO));
            assert_eq!(rested_line(Some(Duration::ZERO)), None, "said once");
            std::fs::write(&file, "=7").unwrap();
            assert_eq!(
                rested_line(Some(Duration::from_millis(7))).as_deref(),
                Some("test hook: rested at 7 ms on a clock standing still")
            );
            assert_eq!(rested_line(None), None);
        }

        /// A wait that found something ready, failed, had no time to run,
        /// ran on a clock that runs, or saw the clock move is no rest.
        #[test]
        fn a_busy_short_running_or_moved_wait_is_no_rest() {
            let (still, file, _folder) = holding("=0");
            assert_eq!(still.resting(LOOK, || Ok(1)).unwrap(), 1);
            assert!(
                still
                    .resting(LOOK, || Err(std::io::ErrorKind::Interrupted.into()))
                    .is_err()
            );
            still.resting(Duration::ZERO, || Ok(0)).unwrap();
            still
                .resting(LOOK, || {
                    std::fs::write(&file, "=1").unwrap();
                    Ok(0)
                })
                .unwrap();
            let (running, _file, _folder) = holding("0");
            running.resting(LOOK, || Ok(0)).unwrap();
            assert_eq!(RESTED.get(), None);
            assert_eq!(
                resting(LOOK, || Ok(0)).unwrap(),
                0,
                "the system's clock runs"
            );
            assert_eq!(RESTED.get(), None);
        }

        /// A clock not yet read has not stood still: a wait on it lasts as
        /// long as asked. (The process's own clock cannot show this: other
        /// tests may have read it first.)
        #[test]
        fn a_wait_before_the_first_reading_lasts_as_long_as_asked() {
            let (clock, _file, _folder) = holding("=0");
            assert_eq!(clock.waited(LOOK * 100), LOOK * 100);
        }

        /// A wait on a clock that stood still at its last reading looks at
        /// it again within [`LOOK`]; on one that ran, it lasts as long as
        /// asked.
        #[test]
        fn a_wait_on_a_standstill_looks_at_the_clock_again_within_a_look() {
            let long = LOOK * 100;
            let (still, _file, _folder) = holding("=0");
            still.now();
            assert_eq!(still.waited(long), LOOK);
            assert_eq!(still.waited(LOOK / 2), LOOK / 2);
            let (running, _file, _folder) = holding("0");
            running.now();
            assert_eq!(running.waited(long), long);
            assert_eq!(waited(long), long, "the system's clock runs");
        }
    }
}
