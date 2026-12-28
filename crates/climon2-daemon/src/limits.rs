//! The clocks two of a session's limits run on: its command's start-up,
//! four seconds inside its starter's five, and its wait for a first client,
//! five seconds. Outside tests the first is the system's clock and the
//! second the session's own. In a test build each runs, when its variable
//! names a file, on the hook clock that file says
//! (`climon2_platform::hook_clock`, ADR 0004): the start-up on
//! `CLIMON2_DAEMON_STARTUP_CLOCK`, which the daemon's starter reads too,
//! and the wait for a first client on `CLIMON2_DAEMON_ATTACH_CLOCK`. A test
//! stands them still, so that a slow machine cannot end a session it tests
//! for something else, and moves one past its limit to see it pass. While
//! one stands still, the log says at each reading that its limit was
//! checked there and kept: "test hook: first attach kept at 4999 ms on a
//! clock standing still".
use climon2_platform::{clock, pty};
use std::time::{Duration, Instant};

/// The clock the command's start-up runs on.
pub(crate) struct Startup;

impl pty::Clock for Startup {
    fn now(&self) -> Instant {
        clock::epoch() + read(Limit::Startup).unwrap_or_else(clock::monotonic)
    }

    /// A look again follows a reading that found the deadline ahead.
    fn look_again(&self, period: Duration) {
        kept(Limit::Startup);
        clock::rest(looked(Limit::Startup, period));
    }
}

/// Now on the clock of the wait for a first client: `session`, the
/// session's own reading, unless a test build names that wait a clock.
pub(crate) fn attach_now(session: Duration) -> Duration {
    read(Limit::Attach).unwrap_or(session)
}

/// Whether the wait for a first client, which ends at `deadline` on its
/// clock ([`attach_now`]), is over at `session`, the session's own reading.
pub(crate) fn attach_over(deadline: Duration, session: Duration) -> bool {
    let over = attach_now(session) >= deadline;
    if !over {
        kept(Limit::Attach);
    }
    over
}

/// Whether the wait for a first client runs on a clock of its own, which
/// only a look at its file sees move.
pub(crate) fn attach_watched() -> bool {
    read(Limit::Attach).is_some()
}

/// A limit with a clock of its own.
#[derive(Clone, Copy)]
enum Limit {
    Startup,
    Attach,
}

/// The time on `_limit`'s own clock, which outside tests it has not.
#[cfg(not(feature = "test-hooks"))]
fn read(_limit: Limit) -> Option<Duration> {
    None
}

/// `_limit` had not passed at its clock's last reading.
#[cfg(not(feature = "test-hooks"))]
fn kept(_limit: Limit) {}

/// How long a look for something `period` away lasts.
#[cfg(not(feature = "test-hooks"))]
fn looked(_limit: Limit, period: Duration) -> Duration {
    period
}

#[cfg(feature = "test-hooks")]
use hooked::{kept, looked, read};

#[cfg(feature = "test-hooks")]
mod hooked {
    use super::{Duration, Limit};
    use climon2_platform::{
        daemon::{ATTACH_CLOCK, STARTUP_CLOCK},
        hook_clock::{self, HookClock},
    };
    use std::sync::{Mutex, OnceLock, PoisonError};

    /// The longest a look lasts, while the clock stands still, before it
    /// reads the clock again.
    const LOOK: Duration = Duration::from_millis(20);

    /// A limit's hook clock.
    struct Hooked {
        clock: HookClock,
        /// What the log calls the limit.
        what: &'static str,
        /// How far past its origin the clock stood at its last reading, if
        /// it stood still.
        still: Mutex<Option<Duration>>,
    }

    impl Hooked {
        fn new(clock: HookClock, what: &'static str) -> Self {
            Self {
                clock,
                what,
                still: Mutex::default(),
            }
        }

        fn still(&self) -> std::sync::MutexGuard<'_, Option<Duration>> {
            self.still.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn read(&self) -> Duration {
            let reading = self.clock.read(climon2_platform::clock::monotonic());
            *self.still() = reading.still;
            reading.time
        }

        fn kept(&self) {
            hook_clock::kept(self.what, *self.still());
        }

        /// All of `period` on a clock that ran at its last reading, at most
        /// a [`LOOK`] on one that stood still.
        fn looked(&self, period: Duration) -> Duration {
            match self.still().is_some() {
                true => period.min(LOOK),
                false => period,
            }
        }
    }

    /// `limit`'s hook clock, made at its first use from the file its
    /// variable names; none without the variable.
    fn hooked(limit: Limit) -> Option<&'static Hooked> {
        static STARTUP: OnceLock<Option<Hooked>> = OnceLock::new();
        static ATTACH: OnceLock<Option<Hooked>> = OnceLock::new();
        let (made, variable, what) = match limit {
            Limit::Startup => (&STARTUP, STARTUP_CLOCK, "command start-up"),
            Limit::Attach => (&ATTACH, ATTACH_CLOCK, "first attach"),
        };
        made.get_or_init(|| {
            let file = std::env::var_os(variable)?;
            Some(Hooked::new(HookClock::of(Some(file.into())), what))
        })
        .as_ref()
    }

    /// The time on `limit`'s hook clock, if it has one.
    pub(super) fn read(limit: Limit) -> Option<Duration> {
        hooked(limit).map(Hooked::read)
    }

    /// `limit` had not passed at its hook clock's last reading: while that
    /// clock stood still, the log says so, once for each reading.
    pub(super) fn kept(limit: Limit) {
        if let Some(hooked) = hooked(limit) {
            hooked.kept();
        }
    }

    /// How long a look for something `period` away lasts on `limit`'s
    /// clock.
    pub(super) fn looked(limit: Limit, period: Duration) -> Duration {
        hooked(limit).map_or(period, |hooked| hooked.looked(period))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The hook clock of a file that holds `text`, the file and its
        /// folder.
        fn holding(text: &str) -> (Hooked, std::path::PathBuf, tempfile::TempDir) {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("clock");
            std::fs::write(&file, text).unwrap();
            let clock = HookClock::of(Some(file.clone()));
            (Hooked::new(clock, "a limit"), file, folder)
        }

        /// No unit test names either clock, so neither limit has one: the
        /// start-up runs on the system's clock, the wait for a first client
        /// on the session's, and a look lasts as long as asked.
        #[test]
        fn without_the_variables_neither_limit_has_a_clock_of_its_own() {
            for variable in [STARTUP_CLOCK, ATTACH_CLOCK] {
                assert_eq!(std::env::var_os(variable), None);
            }
            for limit in [Limit::Startup, Limit::Attach] {
                assert_eq!(read(limit), None);
                kept(limit);
                assert_eq!(looked(limit, LOOK * 100), LOOK * 100);
            }
        }

        /// A clock that stands still reads the same until its file moves
        /// it, and a look on it lasts a [`LOOK`] at most; one that runs
        /// reads the system's clock moved on, and a look lasts all it is
        /// asked.
        #[test]
        fn a_standstill_holds_the_reading_and_shortens_the_look() {
            let (hooked, file, _folder) = holding("60000");
            assert!(hooked.read() >= Duration::from_secs(60));
            assert_eq!(hooked.looked(LOOK * 100), LOOK * 100);
            hooked.kept();
            std::fs::write(&file, "=0").unwrap();
            let origin = hooked.read();
            assert_eq!(hooked.read(), origin);
            assert_eq!(*hooked.still(), Some(Duration::ZERO));
            assert_eq!(hooked.looked(LOOK * 100), LOOK);
            assert_eq!(hooked.looked(LOOK / 2), LOOK / 2);
            std::fs::write(&file, "=4999").unwrap();
            assert_eq!(hooked.read() - origin, Duration::from_millis(4999));
            assert_eq!(*hooked.still(), Some(Duration::from_millis(4999)));
            hooked.kept();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_platform::pty::Clock;

    /// Without a clock of its own, the wait for a first client reads the
    /// session's: it is over at its deadline, not 1 ms before.
    #[test]
    fn without_its_own_clock_the_first_client_wait_reads_the_sessions() {
        let deadline = Duration::from_secs(5);
        assert_eq!(attach_now(deadline), deadline);
        let short = deadline - Duration::from_millis(1);
        assert!(!attach_over(deadline, short));
        assert!(attach_over(deadline, deadline));
        assert!(!attach_watched());
    }

    /// Without a clock of its own, the start-up reads the system's, which
    /// never goes back, and a look rests for all it is asked.
    #[test]
    fn without_its_own_clock_the_start_up_reads_the_systems() {
        let first = Startup.now();
        assert!(first >= clock::epoch());
        assert!(Startup.now() >= first);
        Startup.look_again(Duration::ZERO);
    }
}
