//! The web monitor's clock, read once in each turn of its loop, when the
//! turn's wait is over. A shipped web monitor reads the system's clocks. A test build
//! reads the clock a test sets through the file `CLIMON2_WEB_CLOCK` names,
//! as the session daemon reads `CLIMON2_DAEMON_CLOCK`: compiled only with
//! `test-hooks`, which release builds never enable (ADR 0004).
use climon2_platform::clock;
use std::{io, time::Duration};

/// One reading of the clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Now {
    /// Measures deadlines and intervals: it never goes back, and readings
    /// of one web monitor compare.
    pub(crate) monotonic: Duration,
    /// The date, as the time since the Unix epoch: it dates what is
    /// remembered and never measures a deadline.
    pub(crate) wall: Duration,
}

/// The clock a turn reads once, when its wait is over.
pub(crate) trait Clock {
    fn now(&mut self) -> Now;

    /// The turn that read the clock ended: its effects are done.
    fn turn_ended(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The system's clocks, each read by a function of its own.
struct System {
    monotonic: fn() -> Duration,
    wall: fn() -> Duration,
}

impl Clock for System {
    fn now(&mut self) -> Now {
        Now {
            monotonic: (self.monotonic)(),
            wall: (self.wall)(),
        }
    }
}

/// The web monitor's clock: the system's, or with `test-hooks` the one
/// `CLIMON2_WEB_CLOCK` names.
pub(crate) fn web_clock() -> Box<dyn Clock> {
    #[cfg(feature = "test-hooks")]
    if let Some(path) = std::env::var_os("CLIMON2_WEB_CLOCK") {
        return Box::new(hooked::Hooked::new(path.into(), clock::wall()));
    }
    Box::new(System {
        monotonic: clock::monotonic,
        wall: clock::wall,
    })
}

#[cfg(feature = "test-hooks")]
mod hooked {
    use super::{Clock, Now};
    use std::{
        ffi::OsString,
        fs, io,
        path::{Path, PathBuf},
        time::Duration,
    };

    /// A clock the test sets: the file holds how many milliseconds the
    /// clock has moved since the web monitor started, and it stands still
    /// between the values the test writes. Each turn reads it; a missing
    /// file or one that holds no number keeps the previous reading, 0
    /// before the first. Both readings move together: the date is the
    /// system's at the start, moved on as far.
    ///
    /// Once a turn that read a new value ends, the value is written to the
    /// file's `.ack` sibling, so the test knows that the turn's effects at
    /// that reading are done.
    pub(super) struct Hooked {
        path: PathBuf,
        /// The system's date when the clock was made.
        started: Duration,
        millis: u64,
        acknowledged: Option<u64>,
    }

    /// `path` with `suffix` appended to its file name.
    fn sibling(path: &Path, suffix: &str) -> PathBuf {
        let mut name = OsString::from(path);
        name.push(suffix);
        name.into()
    }

    impl Hooked {
        pub(super) fn new(path: PathBuf, started: Duration) -> Self {
            Self {
                path,
                started,
                millis: 0,
                acknowledged: None,
            }
        }

        fn read(&self) -> Option<u64> {
            fs::read_to_string(&self.path).ok()?.trim().parse().ok()
        }
    }

    impl Clock for Hooked {
        fn now(&mut self) -> Now {
            self.millis = self.read().unwrap_or(self.millis);
            let moved = Duration::from_millis(self.millis);
            Now {
                monotonic: moved,
                wall: self.started.saturating_add(moved),
            }
        }

        fn turn_ended(&mut self) -> io::Result<()> {
            if self.acknowledged != Some(self.millis) {
                fs::write(sibling(&self.path, ".ack"), self.millis.to_string())?;
                self.acknowledged = Some(self.millis);
            }
            Ok(())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const STARTED: Duration = Duration::from_secs(1_797_498_720);

        fn at(millis: u64) -> Now {
            let moved = Duration::from_millis(millis);
            Now {
                monotonic: moved,
                wall: STARTED + moved,
            }
        }

        fn acknowledged(file: &Path) -> Option<String> {
            fs::read_to_string(sibling(file, ".ack")).ok()
        }

        /// The clock stands at 0 until its file names a time, then reads
        /// each time the file names, and keeps its reading while the file
        /// holds no number or is gone. The date moves with it from the
        /// system's date at the start.
        #[test]
        fn the_clock_reads_what_its_file_last_said() {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("clock");
            let mut clock = Hooked::new(file.clone(), STARTED);
            assert_eq!(clock.now(), at(0));
            for (text, reading) in [
                ("86399999", 86_399_999),
                (" 86400000\n", 86_400_000),
                ("soon", 86_400_000),
                ("-5", 86_400_000),
                ("1500", 1_500),
            ] {
                fs::write(&file, text).unwrap();
                assert_eq!(clock.now(), at(reading), "{text:?}");
            }
            fs::remove_file(&file).unwrap();
            assert_eq!(clock.now(), at(1_500));
        }

        /// A turn that read a new value acknowledges it when it ends, once:
        /// the test's next write is not acknowledged until a turn reads it.
        #[test]
        fn a_turn_that_read_a_new_value_acknowledges_it_when_it_ends() {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("clock");
            let mut clock = Hooked::new(file.clone(), STARTED);
            clock.now();
            assert_eq!(acknowledged(&file), None);
            clock.turn_ended().unwrap();
            assert_eq!(acknowledged(&file).as_deref(), Some("0"));

            fs::write(&file, "60000").unwrap();
            clock.turn_ended().unwrap();
            assert_eq!(acknowledged(&file).as_deref(), Some("0"), "not read yet");
            clock.now();
            clock.turn_ended().unwrap();
            assert_eq!(acknowledged(&file).as_deref(), Some("60000"));

            // The same reading is not written again.
            fs::remove_file(sibling(&file, ".ack")).unwrap();
            clock.now();
            clock.turn_ended().unwrap();
            assert_eq!(acknowledged(&file), None);
        }

        /// An acknowledgement that cannot be written fails the turn.
        #[test]
        fn an_acknowledgement_that_cannot_be_written_fails() {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("gone").join("clock");
            let mut clock = Hooked::new(file, STARTED);
            clock.now();
            assert!(clock.turn_ended().is_err());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each reading comes from its own clock.
    #[test]
    fn each_reading_comes_from_its_own_clock() {
        let mut clock = System {
            monotonic: || Duration::from_secs(1),
            wall: || Duration::from_secs(2),
        };
        let read = Now {
            monotonic: Duration::from_secs(1),
            wall: Duration::from_secs(2),
        };
        assert_eq!(clock.now(), read);
        clock.turn_ended().unwrap();
    }

    /// No unit test sets `CLIMON2_WEB_CLOCK`, so the web monitor's date is
    /// the system's: past the start of 2025, where a hook clock that stood
    /// at zero would not be.
    #[test]
    fn without_the_hook_the_date_is_the_systems() {
        assert_eq!(std::env::var_os("CLIMON2_WEB_CLOCK"), None);
        assert!(web_clock().now().wall > Duration::from_secs(1_735_689_600));
    }
}
