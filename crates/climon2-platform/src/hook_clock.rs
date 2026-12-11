//! The clock a test build's hook file moves: compiled only with
//! `test-hooks`, which release builds never enable (ADR 0004).
//!
//! A packaged scenario names a file to a process in a hook variable, and
//! what the file holds says how that process's clock reads:
//!
//! - **A number**, such as `60000`: the system's clock, moved on by that
//!   many milliseconds. Real time still runs underneath.
//! - **`=` and a number**, such as `=9000`: the clock stands still. It
//!   reads that many milliseconds past its origin, and moves only when the
//!   file names another number. The origin is what the clock read when the
//!   process first found this form in the file, so `=0` in the file before
//!   the process starts stops its clock from its first reading, and
//!   `=9000` is then 9 seconds later. Once it stands still it stands still
//!   for the rest of the process: a plain number no longer moves it.
//!
//! A file that is missing, or holds neither form, changes nothing: the
//! clock reads as the file last said, and as the system's before the file
//! said anything. A scenario replaces the file by renaming a new one over
//! it, so no reading finds it half written.
use std::{
    cell::Cell,
    path::PathBuf,
    sync::{Mutex, PoisonError},
    time::Duration,
};

/// What a hook file says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Said {
    /// The system's clock, moved on by this much.
    Moved(Duration),
    /// The clock stands still, this far past its origin.
    Still(Duration),
}

/// What `text`, a hook file's content, says: nothing unless it is a number
/// of milliseconds, or `=` and one.
fn said(text: &str) -> Option<Said> {
    let text = text.trim();
    let (form, millis): (fn(Duration) -> Said, &str) = match text.strip_prefix('=') {
        Some(millis) => (Said::Still, millis),
        None => (Said::Moved, text),
    };
    let millis = millis.parse().ok()?;
    Some(form(Duration::from_millis(millis)))
}

/// What the file has said so far.
#[derive(Default)]
struct Held {
    /// How far the system's clock is moved on while it runs.
    moved: Duration,
    /// What the clock read when it first stood still, once it has.
    origin: Option<Duration>,
    /// How far past its origin it stands.
    still: Duration,
}

impl Held {
    /// Takes what the file says now, the system's clock reading `system`,
    /// and gives the reading.
    fn take(&mut self, said: Option<Said>, system: Duration) -> Reading {
        self.hear(said, system);
        self.reading(system)
    }

    /// Keeps what the file says now, the system's clock reading `system`: a
    /// standstill from then on, or a move of a clock that still runs.
    fn hear(&mut self, said: Option<Said>, system: Duration) {
        match (self.origin, said) {
            (_, Some(Said::Still(at))) => {
                self.origin = self.origin.or(Some(system.saturating_add(self.moved)));
                self.still = at;
            }
            (None, Some(Said::Moved(by))) => self.moved = by,
            _ => {}
        }
    }

    /// The reading while the system's clock reads `system`.
    fn reading(&self, system: Duration) -> Reading {
        match self.origin {
            Some(origin) => Reading {
                time: origin.saturating_add(self.still),
                still: Some(self.still),
            },
            None => Reading {
                time: system.saturating_add(self.moved),
                still: None,
            },
        }
    }
}

/// One reading of a [`HookClock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The time it reads, counted as the system's reading it was given is.
    pub time: Duration,
    /// How far past its origin the clock stands, while it stands still.
    pub still: Option<Duration>,
}

/// A clock that reads as the file a hook variable names says.
pub struct HookClock {
    file: Option<PathBuf>,
    held: Mutex<Held>,
}

impl HookClock {
    /// The clock of the file the environment variable `variable` names;
    /// without the variable, the system's clock.
    pub fn named_by(variable: &str) -> Self {
        Self::of(std::env::var_os(variable).map(PathBuf::from))
    }

    /// The clock of `file`; without one, the system's clock.
    pub fn of(file: Option<PathBuf>) -> Self {
        Self {
            file,
            held: Mutex::default(),
        }
    }

    /// What the clock reads while the system's reads `system`.
    pub fn read(&self, system: Duration) -> Reading {
        let text = self.file.as_ref().and_then(|file| {
            let text = std::fs::read_to_string(file);
            text.ok()
        });
        let said = text.as_deref().and_then(said);
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.take(said, system)
    }
}

thread_local! {
    /// How far past its origin the clock stood when this thread last
    /// stepped a link, if it stood still.
    static STEPPED: Cell<Option<Duration>> = const { Cell::new(None) };
    /// The line this thread last said of what it kept.
    static KEPT: Cell<Option<String>> = const { Cell::new(None) };
}

/// This thread steps a link at a reading that stands `still` past the
/// clock's origin, or at one of a clock that runs.
pub fn step(still: Option<Duration>) {
    STEPPED.set(still);
}

/// What [`step`] was last told on this thread.
pub fn stepped() -> Option<Duration> {
    STEPPED.get()
}

/// This thread evaluated the timers of `what` at a reading of a clock
/// standing `still` past its origin, and they kept it: the line that says
/// so, once for each reading, and none for a clock that runs.
pub fn kept_line(what: &'static str, still: Option<Duration>) -> Option<String> {
    let millis = still?.as_millis();
    once(format!(
        "test hook: {what} kept at {millis} ms on a clock standing still"
    ))
}

/// This thread stepped a link at a reading of a clock standing `still`
/// past its origin, and the link, established and `quiet` for that long,
/// was kept: the line that says so and when the link last heard a unit
/// (#807), past the same origin, or at it when that was before it. It is
/// said once for each reading and last unit heard, and not for a clock
/// that runs or a link that is not established.
pub fn link_kept_line(still: Option<Duration>, quiet: Option<Duration>) -> Option<String> {
    let (still, quiet) = (still?, quiet?);
    let (millis, heard) = (still.as_millis(), still.saturating_sub(quiet).as_millis());
    once(format!(
        "test hook: link kept at {millis} ms, last heard at {heard} ms, on a clock standing still"
    ))
}

/// `line`, unless it is the line this thread said last.
fn once(line: String) -> Option<String> {
    let last = KEPT.replace(Some(line.clone()));
    (last.as_ref() != Some(&line)).then_some(line)
}

/// Logs [`kept_line`], so that a packaged scenario sees that a timer was
/// evaluated at the reading it set and had not run out.
pub fn kept(what: &'static str, still: Option<Duration>) {
    log(kept_line(what, still));
}

/// Logs [`link_kept_line`], so that a packaged scenario sees that a link's
/// silence was checked at the reading it set, and when the link last heard
/// a unit.
pub fn link_kept(still: Option<Duration>, quiet: Option<Duration>) {
    log(link_kept_line(still, quiet));
}

fn log(line: Option<String>) {
    if let Some(line) = line {
        tracing::info!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn moved(time: Duration) -> Reading {
        Reading { time, still: None }
    }

    fn still(time: Duration, at: Duration) -> Reading {
        Reading {
            time,
            still: Some(at),
        }
    }

    /// A clock whose file holds `text`, and the file's folder.
    fn holding(text: &str) -> (HookClock, PathBuf, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clock");
        std::fs::write(&file, text).unwrap();
        (HookClock::of(Some(file.clone())), file, folder)
    }

    #[test]
    fn a_hook_file_says_a_move_or_a_standstill_in_milliseconds() {
        assert_eq!(said("1500\n"), Some(Said::Moved(SECOND * 3 / 2)));
        assert_eq!(said(" =9000 "), Some(Said::Still(SECOND * 9)));
        assert_eq!(said("=0"), Some(Said::Still(Duration::ZERO)));
        for nothing in ["", "=", "soon", "=soon", "-5", "=-5", "==5", "1.5"] {
            assert_eq!(said(nothing), None, "{nothing:?}");
        }
    }

    #[test]
    fn without_a_file_the_clock_is_the_systems() {
        let clock = HookClock::of(None);
        assert_eq!(clock.read(SECOND * 7), moved(SECOND * 7));
        let missing = tempfile::tempdir().unwrap();
        let clock = HookClock::of(Some(missing.path().join("none")));
        assert_eq!(clock.read(SECOND * 7), moved(SECOND * 7));
    }

    #[test]
    fn a_number_moves_the_running_clock_on_by_that_many_milliseconds() {
        let (clock, file, _folder) = holding("60000");
        assert_eq!(clock.read(SECOND), moved(SECOND * 61));
        assert_eq!(clock.read(SECOND * 2), moved(SECOND * 62));
        std::fs::write(&file, "0").unwrap();
        assert_eq!(clock.read(SECOND * 3), moved(SECOND * 3));
    }

    /// From the reading that first finds the standing-still form, the clock
    /// reads its origin and the milliseconds named, whatever the system's
    /// clock reads, until the file names another number.
    #[test]
    fn a_standstill_reads_its_origin_and_what_the_file_names() {
        let (clock, file, _folder) = holding("=0");
        assert_eq!(clock.read(SECOND * 5), still(SECOND * 5, Duration::ZERO));
        assert_eq!(clock.read(SECOND * 50), still(SECOND * 5, Duration::ZERO));
        std::fs::write(&file, "=9000").unwrap();
        assert_eq!(clock.read(SECOND * 51), still(SECOND * 14, SECOND * 9));
        assert_eq!(clock.read(SECOND * 99), still(SECOND * 14, SECOND * 9));
    }

    /// A clock that ran moved on stands still from what it then read.
    #[test]
    fn a_moved_clock_stands_still_from_its_moved_reading() {
        let (clock, file, _folder) = holding("60000");
        assert_eq!(clock.read(SECOND), moved(SECOND * 61));
        std::fs::write(&file, "=2000").unwrap();
        assert_eq!(clock.read(SECOND * 3), still(SECOND * 65, SECOND * 2));
    }

    /// A missing file, or one that holds neither form, changes nothing, and
    /// a clock that stands still never runs again.
    #[test]
    fn the_clock_reads_as_the_file_last_said() {
        let (clock, file, _folder) = holding("60000");
        assert_eq!(clock.read(SECOND), moved(SECOND * 61));
        std::fs::write(&file, "soon").unwrap();
        assert_eq!(clock.read(SECOND * 2), moved(SECOND * 62));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(clock.read(SECOND * 3), moved(SECOND * 63));

        std::fs::write(&file, "=1000").unwrap();
        assert_eq!(clock.read(SECOND * 4), still(SECOND * 65, SECOND));
        for unsaid in ["", "5000", "soon"] {
            std::fs::write(&file, unsaid).unwrap();
            assert_eq!(clock.read(SECOND * 9), still(SECOND * 65, SECOND));
        }
        std::fs::remove_file(&file).unwrap();
        assert_eq!(clock.read(SECOND * 9), still(SECOND * 65, SECOND));
    }

    /// The largest number a file can name reads as the latest time there
    /// is, and ends no process.
    #[test]
    fn a_number_too_large_reads_as_the_latest_time() {
        let (clock, file, _folder) = holding("18446744073709551615");
        assert_eq!(clock.read(Duration::MAX), moved(Duration::MAX));
        std::fs::write(&file, "=18446744073709551615").unwrap();
        assert_eq!(clock.read(Duration::MAX).time, Duration::MAX);
    }

    #[test]
    fn the_variable_names_the_clocks_file() {
        let unset = HookClock::named_by("CLIMON2_NO_SUCH_HOOK_CLOCK");
        assert_eq!(unset.file, None);
        // Set for every process by the system.
        let set = HookClock::named_by("PATH");
        assert_eq!(set.file, std::env::var_os("PATH").map(PathBuf::from));
        assert!(set.file.is_some());
    }

    /// A thread says once what it kept at each reading of a clock that
    /// stands still, and nothing of a clock that runs.
    #[test]
    fn what_was_kept_is_said_once_for_each_reading_that_stands_still() {
        assert_eq!(stepped(), None);
        step(Some(SECOND * 9));
        assert_eq!(stepped(), Some(SECOND * 9));
        let line = "test hook: link kept at 9000 ms on a clock standing still";
        assert_eq!(kept_line("link", stepped()).as_deref(), Some(line));
        assert_eq!(kept_line("link", stepped()), None);
        kept("link", stepped());
        let other = "test hook: redial wait kept at 9000 ms on a clock standing still";
        assert_eq!(kept_line("redial wait", stepped()).as_deref(), Some(other));
        assert_eq!(kept_line("link", stepped()).as_deref(), Some(line));
        step(Some(SECOND * 15));
        let later = "test hook: link kept at 15000 ms on a clock standing still";
        assert_eq!(kept_line("link", stepped()).as_deref(), Some(later));
        step(None);
        assert_eq!(kept_line("link", stepped()), None);
        assert_eq!(kept_line("link", Some(SECOND * 15)), None, "still said");
    }

    /// A link's line says also when the link last heard a unit, past the
    /// same origin: the reading less how long it had heard nothing, or the
    /// origin when it heard nothing since before it. It is said again when
    /// a unit arrives at the same reading (#807), and not at all for a link
    /// that is not established or a clock that runs.
    #[test]
    fn a_kept_link_says_when_it_last_heard_a_unit() {
        let millis = Duration::from_millis;
        step(Some(millis(14_999)));
        let first =
            "test hook: link kept at 14999 ms, last heard at 0 ms, on a clock standing still";
        assert_eq!(
            link_kept_line(stepped(), Some(millis(14_999))).as_deref(),
            Some(first)
        );
        assert_eq!(link_kept_line(stepped(), Some(millis(14_999))), None);
        link_kept(stepped(), Some(millis(14_999)));
        let heard =
            "test hook: link kept at 14999 ms, last heard at 14999 ms, on a clock standing still";
        assert_eq!(
            link_kept_line(stepped(), Some(Duration::ZERO)).as_deref(),
            Some(heard)
        );
        let before =
            "test hook: link kept at 14999 ms, last heard at 0 ms, on a clock standing still";
        assert_eq!(
            link_kept_line(stepped(), Some(SECOND * 20)).as_deref(),
            Some(before)
        );
        assert_eq!(link_kept_line(stepped(), None), None, "not established");
        assert_eq!(
            link_kept_line(None, Some(Duration::ZERO)),
            None,
            "a clock that runs"
        );
    }
}
