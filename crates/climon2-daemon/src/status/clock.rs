//! The detector's clock and random source in the daemon. Released daemons
//! use the real clock; test builds can substitute a controllable one.
use super::{Now, Random};
use climon2_core::wire::{Counter, Utc};
#[cfg(unix)]
use std::os::fd::BorrowedFd;
use std::{
    io,
    time::{Duration, Instant, SystemTime},
};

/// The clock a daemon turn reads once, at its start.
pub trait Clock {
    /// A turn is about to start.
    fn turn_starting(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn now(&mut self) -> Now;

    /// The monotonic reading as the turn goes on: the real clock's moves,
    /// a controllable one keeps the reading its turn took.
    fn elapsed(&self) -> Duration;

    /// A handle that turns readable when the session loop should take a
    /// turn to read the clock again; the real clock needs none.
    #[cfg(unix)]
    fn wake(&self) -> Option<BorrowedFd<'_>> {
        None
    }

    /// How long the loop sleeps when its next deadline is `remaining`
    /// away on this clock.
    #[cfg(unix)]
    fn rest(&mut self, remaining: Duration) -> Duration {
        remaining
    }

    /// The turn that read the clock ended: its effects are queued.
    fn turn_ended(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Monotonic time since the daemon's initialization, and the system's UTC.
pub struct RealClock {
    origin: Instant,
}

impl Clock for RealClock {
    fn now(&mut self) -> Now {
        let since_epoch = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        let utc = u64::try_from(since_epoch.as_millis())
            .ok()
            .and_then(Utc::from_unix_millis)
            .expect("the system clock is before year 10000");
        Now {
            monotonic: self.origin.elapsed(),
            utc,
        }
    }

    fn elapsed(&self) -> Duration {
        self.origin.elapsed()
    }
}

/// Random draws from the operating system's generator.
pub struct SystemRandom;

impl Random for SystemRandom {
    fn next(&mut self) -> u64 {
        uuid::Uuid::new_v4().as_u128() as u64
    }
}

/// The daemon's clock: the real one, or with `test-hooks` the controllable
/// one `CLIMON2_DAEMON_CLOCK` names.
pub fn daemon_clock() -> Box<dyn Clock> {
    #[cfg(feature = "test-hooks")]
    if let Some(path) = std::env::var_os("CLIMON2_DAEMON_CLOCK") {
        return Box::new(hooked::HookedClock::new(path.into()));
    }
    Box::new(RealClock {
        origin: Instant::now(),
    })
}

/// The first attention episode: 1, or with `test-hooks` the counter
/// `CLIMON2_DAEMON_FIRST_EPISODE` gives, to reach exhaustion.
pub fn first_episode() -> Counter {
    #[cfg(feature = "test-hooks")]
    if let Some(first) = std::env::var("CLIMON2_DAEMON_FIRST_EPISODE")
        .ok()
        .and_then(|text| text.parse().ok())
    {
        return first;
    }
    Counter::new(1).expect("1 is a counter")
}

#[cfg(feature = "test-hooks")]
mod hooked {
    use super::{Clock, Now};
    use climon2_core::wire::Utc;
    #[cfg(unix)]
    use std::os::fd::BorrowedFd;
    use std::{
        ffi::OsString,
        fs, io,
        path::{Path, PathBuf},
        time::Duration,
    };

    /// A clock the test sets: the file holds milliseconds, both the
    /// monotonic reading and the UTC time since the Unix epoch. Each turn
    /// reads it; an unreadable value keeps the previous reading. Once a
    /// turn that read a new value ends, the value is written to the file's
    /// `.ack` sibling, so the test knows that turn's effects are queued.
    /// While a `.hold` sibling exists the next turn does not start, and a
    /// `.held` sibling says so: whatever arrives meanwhile is served in the
    /// same turn, at the clock the test sets before removing `.hold`.
    /// The turns started so far, and on Unix the sleeps the loop took with
    /// nothing under way, are written to a `.turns` sibling just before
    /// `.ack`. A test that sends a datagram to the `.wake` sibling
    /// socket whenever it changes the clock or sets `.hold` lets the daemon
    /// sleep between turns while idle, as time moves only when the test
    /// sets it (#1461); until its first datagram the daemon looks at the
    /// file every [`PAUSE`], for tests that set the clock without waking it.
    pub struct HookedClock {
        path: PathBuf,
        millis: u64,
        acknowledged: Option<u64>,
        /// The turns started so far.
        turns: u64,
        /// The sleeps the loop took with nothing under way, until its next
        /// deadline.
        #[cfg(unix)]
        sleeps: u64,
        /// The test woke the daemon at least once.
        #[cfg(unix)]
        woken: bool,
        #[cfg(unix)]
        wake: Option<std::os::unix::net::UnixDatagram>,
    }

    /// The pause between two looks for the `.hold` file, and between two
    /// turns of a daemon its test never woke.
    const PAUSE: Duration = Duration::from_millis(2);

    /// The nonblocking wake-up socket bound at `path`, replacing any left
    /// there; none where it cannot be bound, as when the path is too long
    /// for a socket, and the daemon then reads the clock every [`PAUSE`].
    #[cfg(unix)]
    fn bound(path: &Path) -> Option<std::os::unix::net::UnixDatagram> {
        let _ = fs::remove_file(path);
        let socket = std::os::unix::net::UnixDatagram::bind(path).ok()?;
        socket.set_nonblocking(true).ok()?;
        Some(socket)
    }

    /// `path` with `suffix` appended to its file name.
    fn sibling(path: &Path, suffix: &str) -> PathBuf {
        let mut name = OsString::from(path);
        name.push(suffix);
        name.into()
    }

    impl HookedClock {
        pub fn new(path: PathBuf) -> Self {
            Self {
                #[cfg(unix)]
                wake: bound(&sibling(&path, ".wake")),
                path,
                millis: u64::default(),
                acknowledged: None,
                turns: 0,
                #[cfg(unix)]
                sleeps: 0,
                #[cfg(unix)]
                woken: false,
            }
        }

        /// The turns started so far and, on Unix, the sleeps taken with
        /// nothing under way.
        fn counts(&self) -> String {
            #[cfg(unix)]
            return format!("{} {}", self.turns, self.sleeps);
            #[cfg(not(unix))]
            self.turns.to_string()
        }

        /// Takes every wake-up datagram already received.
        #[cfg(unix)]
        fn drain(&mut self) {
            let Some(wake) = &self.wake else {
                return;
            };
            // A datagram longer than the empty buffer is still taken whole.
            while wake.recv(&mut []).is_ok() {
                self.woken = true;
            }
        }

        fn read(&self) -> Option<u64> {
            let millis = fs::read_to_string(&self.path).ok()?.trim().parse().ok()?;
            Utc::from_unix_millis(millis).map(|_| millis)
        }
    }

    impl Clock for HookedClock {
        fn turn_starting(&mut self) -> io::Result<()> {
            #[cfg(unix)]
            self.drain();
            while sibling(&self.path, ".hold").try_exists()? {
                fs::write(sibling(&self.path, ".held"), b"")?;
                std::thread::sleep(PAUSE);
            }
            self.turns += 1;
            Ok(())
        }

        fn now(&mut self) -> Now {
            self.millis = self.read().unwrap_or(self.millis);
            Now {
                monotonic: Duration::from_millis(self.millis),
                utc: Utc::from_unix_millis(self.millis).expect("a value read as a UTC time"),
            }
        }

        fn elapsed(&self) -> Duration {
            Duration::from_millis(self.millis)
        }

        #[cfg(unix)]
        fn wake(&self) -> Option<BorrowedFd<'_>> {
            use std::os::fd::AsFd;
            self.wake.as_ref().map(AsFd::as_fd)
        }

        /// Time moves only when the test sets it, and a test that wakes the
        /// daemon wakes it then: until then no deadline on this clock can
        /// come.
        #[cfg(unix)]
        fn rest(&mut self, _remaining: Duration) -> Duration {
            self.sleeps += 1;
            if self.woken { Duration::MAX } else { PAUSE }
        }

        fn turn_ended(&mut self) -> io::Result<()> {
            if self.acknowledged != Some(self.millis) {
                fs::write(sibling(&self.path, ".turns"), self.counts())?;
                fs::write(sibling(&self.path, ".ack"), self.millis.to_string())?;
                self.acknowledged = Some(self.millis);
            }
            Ok(())
        }
    }

    /// #1461: before any readable value the clock reads zero; the turns
    /// and the idle sleeps are counted from none and written just before
    /// each acknowledgement; and the loop sleeps until woken only once the
    /// test woke it, reading the clock every pause until then.
    #[cfg(all(test, unix))]
    mod tests {
        use super::{Clock, HookedClock, PAUSE, sibling};
        use std::{fs, os::unix::net::UnixDatagram, time::Duration};

        fn turn(clock: &mut HookedClock, path: &std::path::Path, millis: &str) {
            fs::write(path, millis).unwrap();
            clock.turn_starting().unwrap();
            clock.now();
            clock.turn_ended().unwrap();
        }

        #[test]
        fn the_clock_counts_its_turns_and_sleeps_and_sleeps_until_woken_once_woken() {
            let home = tempfile::tempdir().unwrap();
            let path = home.path().join("clock");
            let mut clock = HookedClock::new(path.clone());
            assert_eq!(clock.now().monotonic, Duration::ZERO);
            turn(&mut clock, &path, "1000");
            assert_eq!(fs::read_to_string(sibling(&path, ".turns")).unwrap(), "1 0");
            assert_eq!(clock.rest(Duration::from_secs(9)), PAUSE);
            let socket = UnixDatagram::unbound().unwrap();
            socket.send_to(b"wake", sibling(&path, ".wake")).unwrap();
            turn(&mut clock, &path, "2000");
            assert_eq!(fs::read_to_string(sibling(&path, ".turns")).unwrap(), "2 1");
            assert_eq!(clock.rest(Duration::from_secs(9)), Duration::MAX);
        }
    }
}
