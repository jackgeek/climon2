//! A test build's startup pace: the hook clock that a starting daemon's
//! environment names in [`STARTUP_CLOCK`] (`hook_clock`, ADR 0004). While
//! it stands still the five seconds pass only when the test moves its
//! file, and a wait looks at it again at least every [`LOOK`].
use super::{Pace, STARTUP_CLOCK};
use crate::hook_clock::HookClock;
use std::{io, path::PathBuf, process::Command, time::Duration};

/// The longest a wait lasts, while the clock stands still, before it reads
/// the clock again.
const LOOK: Duration = Duration::from_millis(20);

/// The pace of the hook clock `command`'s environment names in
/// [`STARTUP_CLOCK`]; none when it names none. A variable `command` removes
/// names no file, so its clock is the system's.
pub(super) fn pace(command: &Command) -> Option<Box<dyn Pace>> {
    let (_, file) = command
        .get_envs()
        .find(|(name, _)| *name == STARTUP_CLOCK)?;
    let clock = HookClock::of(file.map(PathBuf::from));
    Some(Box::new(Hooked {
        clock,
        still: false,
    }))
}

/// A startup's pace on a hook clock.
struct Hooked {
    clock: HookClock,
    /// Whether the clock stood still at its last reading.
    still: bool,
}

impl Pace for Hooked {
    fn now(&mut self) -> Duration {
        let reading = self.clock.read(crate::clock::monotonic());
        self.still = reading.still.is_some();
        reading.time
    }

    /// All of `timeout` on a clock that ran at its last reading, at most a
    /// [`LOOK`] on one that stood still.
    fn wait(
        &mut self,
        timeout: Duration,
        look: &mut dyn FnMut(Duration) -> io::Result<bool>,
    ) -> io::Result<bool> {
        match self.still {
            true => look(timeout.min(LOOK)),
            false => look(timeout),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::Deadline;
    use climon2_core::protocol::STARTUP_TIMEOUT;
    use std::path::Path;

    /// A command whose environment names `file` as its startup clock, and
    /// another variable before it.
    fn naming(file: &Path) -> Command {
        let mut command = Command::new("climon2-daemon");
        command.env("ANOTHER", "unrelated");
        command.env(STARTUP_CLOCK, file);
        command
    }

    /// The startup's five seconds on a clock standing still: 1 ms short of
    /// them a look waits for the millisecond left, and at them the last
    /// look waits for nothing and the startup times out.
    #[test]
    fn the_five_seconds_pass_only_when_the_clock_is_moved_past_them() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clock");
        std::fs::write(&file, "=0").unwrap();
        let mut pace = pace(&naming(&file)).unwrap();
        let at = pace.now() + STARTUP_TIMEOUT;
        std::fs::write(&file, "=4999").unwrap();
        let mut asked = Vec::new();
        let mut look = |timeout: Duration| {
            asked.push(timeout);
            std::fs::write(&file, "=5000")?;
            Ok(false)
        };
        let mut deadline = Deadline {
            at,
            pace: &mut *pace,
        };
        let error = deadline.wait(&mut look).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        let millisecond = Duration::from_millis(1);
        assert_eq!(asked, [millisecond, Duration::ZERO]);
    }

    /// While the clock stands still a wait looks for a [`LOOK`] at most;
    /// while it runs, for all it is asked.
    #[test]
    fn a_wait_on_a_clock_standing_still_is_short() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clock");
        std::fs::write(&file, "60000").unwrap();
        let mut pace = pace(&naming(&file)).unwrap();
        let hour = Duration::from_secs(3_600);
        let mut asked = Vec::new();
        let mut look = |timeout: Duration| {
            asked.push(timeout);
            Ok(true)
        };
        assert!(pace.now() >= Duration::from_secs(60));
        assert!(pace.wait(hour, &mut look).unwrap());
        std::fs::write(&file, "=0").unwrap();
        pace.now();
        assert!(pace.wait(hour, &mut look).unwrap());
        assert!(pace.wait(LOOK / 2, &mut look).unwrap());
        assert_eq!(asked, [hour, LOOK, LOOK / 2]);
    }

    /// Only the startup clock's variable gives a hook pace, and one the
    /// command removes gives the system's clock.
    #[test]
    fn only_the_startup_clock_gives_a_hook_pace() {
        let mut command = Command::new("climon2-daemon");
        command.env("ANOTHER", "unrelated");
        assert!(pace(&command).is_none());
        command.env_remove(STARTUP_CLOCK);
        let mut removed = pace(&command).unwrap();
        let first = removed.now();
        assert!(removed.now() >= first);
        let mut asked = Vec::new();
        let hour = Duration::from_secs(3_600);
        removed
            .wait(hour, &mut |timeout| {
                asked.push(timeout);
                Ok(true)
            })
            .unwrap();
        assert_eq!(asked, [hour]);
    }
}
