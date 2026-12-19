//! The clock every deadline of the library is set and checked on: the
//! system's, or in a test build the hook clock that the file
//! `CLIMON2_CLIENT_CLOCK` names says (`climon2_platform::hook_clock`, ADR
//! 0004). A scenario whose client must not give up because the machine is
//! slow stands that clock still with `=0`; the hello's two seconds and
//! every other limit then pass only when the file moves it (#1599).

/// Now, on the system's clock.
#[cfg(not(feature = "test-hooks"))]
pub(super) fn now() -> std::time::Instant {
    std::time::Instant::now()
}

#[cfg(feature = "test-hooks")]
pub(super) use hooked::now;

#[cfg(feature = "test-hooks")]
mod hooked {
    use climon2_platform::hook_clock::HookClock;
    use std::{sync::OnceLock, time::Instant};

    /// The variable that names the clock's file.
    const VARIABLE: &str = "CLIMON2_CLIENT_CLOCK";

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
            self.made.checked_add(reading.time).unwrap_or(self.made)
        }
    }

    /// Now, on the clock the file `CLIMON2_CLIENT_CLOCK` names says, read
    /// from the process's first reading on; without the variable, the
    /// system's.
    pub(in super::super) fn now() -> Instant {
        static CLOCK: OnceLock<Moved> = OnceLock::new();
        CLOCK
            .get_or_init(|| Moved::new(HookClock::named_by(VARIABLE)))
            .now()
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
        }

        /// A clock that stands still reads the same until the file names
        /// another number, then that much later.
        #[test]
        fn a_standstill_holds_the_clock_until_the_file_moves_it() {
            let (clock, file, _folder) = holding("=0");
            let origin = clock.now();
            assert!(origin >= clock.made);
            assert_eq!(clock.now(), origin);
            std::fs::write(&file, "=2001").unwrap();
            assert_eq!(clock.now() - origin, Duration::from_millis(2001));
        }
    }
}
