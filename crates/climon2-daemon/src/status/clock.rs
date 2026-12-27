//! The detector's clock and random source in the daemon. Released daemons
//! use the real clock; test builds can substitute a controllable one.
use super::{Now, Random};
use climon2_core::wire::{Counter, Utc};
use climon2_platform::waiting::Watch;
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

    /// Ready when the session loop should take a turn to read the clock
    /// again; the real clock needs no such wake.
    fn wake(&self) -> Option<Watch<'_>> {
        None
    }

    /// How long the loop may sleep, with nothing under way, when its next
    /// deadline on this clock is `left` away.
    fn rest(&mut self, left: Duration) -> Duration {
        left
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
    use climon2_platform::{
        runtime::{self, SocketListener},
        waiting::{Interest, Watch},
    };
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
    ///
    /// The daemon listens on the socket `.wake`. A test that connects to it
    /// whenever it changes a clock or sets `.hold` lets the daemon sleep
    /// while idle, as time moves only when the test moves it (#1461). Until
    /// its first connection the daemon reads the file every [`PAUSE`], for
    /// tests that set the clock without waking it. The turns started so far
    /// and the sleeps the loop took with nothing under way are written to a
    /// `.turns` sibling just before `.ack`, and how far away the next
    /// deadline was at the last of those sleeps, in milliseconds, to a
    /// `.rest` sibling.
    pub struct HookedClock {
        path: PathBuf,
        millis: u64,
        acknowledged: Option<u64>,
        /// The turns started so far.
        turns: u64,
        /// The sleeps the loop took with nothing under way.
        sleeps: u64,
        /// How far away the next deadline was at the last of them.
        rest: Duration,
        /// The test woke the daemon at least once.
        woken: bool,
        wake: Option<SocketListener>,
    }

    /// The pause between two looks for the `.hold` file, and between two
    /// turns of an idle daemon its test never woke.
    const PAUSE: Duration = Duration::from_millis(2);

    /// `path` with `suffix` appended to its file name.
    fn sibling(path: &Path, suffix: &str) -> PathBuf {
        let mut name = OsString::from(path);
        name.push(suffix);
        name.into()
    }

    /// The wake-up socket at `path`; none where it cannot be made, as when
    /// the path is too long or another daemon reads the same clock, and the
    /// daemon then reads the clock every [`PAUSE`].
    fn listening(path: &Path) -> Option<SocketListener> {
        let listener = runtime::bind(path).ok()?;
        listener.set_nonblocking(true).ok()?;
        Some(listener)
    }

    impl HookedClock {
        pub fn new(path: PathBuf) -> Self {
            Self {
                wake: listening(&sibling(&path, ".wake")),
                turns: u64::default(),
                sleeps: u64::default(),
                rest: Duration::default(),
                woken: false,
                path,
                millis: u64::default(),
                acknowledged: None,
            }
        }

        fn read(&self) -> Option<u64> {
            let millis = fs::read_to_string(&self.path).ok()?.trim().parse().ok()?;
            Utc::from_unix_millis(millis).map(|_| millis)
        }
    }

    impl Clock for HookedClock {
        fn turn_starting(&mut self) -> io::Result<()> {
            while self.wake.as_ref().is_some_and(|wake| wake.accept().is_ok()) {
                self.woken = true;
            }
            while sibling(&self.path, ".hold").try_exists()? {
                fs::write(sibling(&self.path, ".held"), b"")?;
                std::thread::sleep(PAUSE);
            }
            self.turns += 1;
            Ok(())
        }

        fn wake(&self) -> Option<Watch<'_>> {
            let wake = self.wake.as_ref()?;
            Some(Watch::new(wake, Interest::Read))
        }

        /// Time moves only when the test moves it, and one that woke the
        /// daemon wakes it then: no deadline here comes by itself.
        fn rest(&mut self, left: Duration) -> Duration {
            self.sleeps += 1;
            self.rest = left;
            if self.woken { Duration::MAX } else { PAUSE }
        }

        fn now(&mut self) -> Now {
            self.millis = self.read().unwrap_or(self.millis);
            Now {
                monotonic: Duration::from_millis(self.millis),
                utc: Utc::from_unix_millis(self.millis).expect("a value read as a UTC time"),
            }
        }

        fn turn_ended(&mut self) -> io::Result<()> {
            if self.acknowledged != Some(self.millis) {
                let counts = format!("{} {}", self.turns, self.sleeps);
                fs::write(sibling(&self.path, ".turns"), counts)?;
                let rest = self.rest.as_millis().to_string();
                fs::write(sibling(&self.path, ".rest"), rest)?;
                fs::write(sibling(&self.path, ".ack"), self.millis.to_string())?;
                self.acknowledged = Some(self.millis);
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use climon2_platform::{runtime::SocketStream, waiting};

        fn turn(clock: &mut HookedClock, millis: &str) -> String {
            fs::write(&clock.path, millis).unwrap();
            clock.turn_starting().unwrap();
            clock.now();
            clock.turn_ended().unwrap();
            fs::read_to_string(sibling(&clock.path, ".turns")).unwrap()
        }

        /// #1461: the turns and the idle sleeps are counted from none and
        /// written with each acknowledgement, and the loop sleeps until
        /// woken only once the test woke it, reading the clock every pause
        /// until then. A wake is ready until the next turn takes it.
        #[test]
        fn the_clock_counts_turns_and_sleeps_until_woken_once_woken() {
            let home = tempfile::tempdir().unwrap();
            let path = home.path().join("clock");
            let mut clock = HookedClock::new(path.clone());
            assert_eq!(clock.now().monotonic, Duration::ZERO);
            assert_eq!(turn(&mut clock, "1000"), "1 0");
            assert_eq!(clock.rest(Duration::from_secs(9)), PAUSE);
            let ready = |clock: &HookedClock| {
                waiting::wait(&mut [clock.wake().unwrap()], Duration::ZERO).unwrap()
            };
            assert_eq!(ready(&clock), 0);
            SocketStream::connect(sibling(&path, ".wake")).unwrap();
            assert_eq!(ready(&clock), 1);
            assert_eq!(turn(&mut clock, "2000"), "2 1");
            let rest = fs::read_to_string(sibling(&path, ".rest")).unwrap();
            assert_eq!(rest, "9000");
            assert_eq!(ready(&clock), 0);
            assert_eq!(clock.rest(Duration::from_secs(9)), Duration::MAX);
        }
    }
}
