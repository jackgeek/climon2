//! Test-only fault injection: compiled only with `test-hooks`, which release
//! builds never enable (ADR 0004).
use climon2_platform::hook_clock::{self, HookClock};
use std::{
    cell::Cell,
    io,
    sync::OnceLock,
    time::{Duration, Instant},
};

/// Whether `CLIMON2_MONITOR_FAULT=<point>` selects this point.
fn selected(point: &str) -> bool {
    std::env::var_os("CLIMON2_MONITOR_FAULT").is_some_and(|fault| fault == point)
}

/// Fails the selected point.
pub fn fail(point: &str) -> io::Result<()> {
    if selected(point) {
        return Err(io::Error::other(format!("injected {point} failure")));
    }
    Ok(())
}

/// Panics at the selected point, as a bug would, so the packaged monitor
/// shows what a panic releases.
pub fn panic(point: &str) {
    if selected(point) {
        panic!("injected {point} panic");
    }
}

/// The `poll` fault fails the wait for host input as the kernel fails a wait
/// given no descriptor table: with EFAULT, which is 14 on Linux and macOS.
pub fn wait_failure() -> io::Result<()> {
    const EFAULT: i32 = 14;
    if selected("poll") {
        return Err(io::Error::from_raw_os_error(EFAULT));
    }
    Ok(())
}

/// The monitor's identifiers starting where `CLIMON2_MONITOR_FIRST_GENERATION`
/// and `CLIMON2_MONITOR_FIRST_REQUEST` say, near exhaustion (LIM-05),
/// otherwise as `defaults` start them.
pub(crate) fn identifiers(
    defaults: crate::supervisor::Identifiers,
) -> crate::supervisor::Identifiers {
    let first = |name: &str, default: u64| {
        let value = std::env::var(name).ok();
        value
            .and_then(|value| value.parse().ok())
            .unwrap_or(default)
    };
    crate::supervisor::Identifiers {
        generation: first("CLIMON2_MONITOR_FIRST_GENERATION", defaults.generation),
        request: first("CLIMON2_MONITOR_FIRST_REQUEST", defaults.request),
    }
}

/// Stalls the selected point for good: a thread that never finishes, for
/// the fail-stop (#118).
pub fn stall(point: &str) {
    while selected(point) {
        std::thread::park();
    }
}

/// The clock the relays' links run on in a test build: the system's, as
/// the file that `CLIMON2_MONITOR_LINK_CLOCK` names says
/// (`climon2_platform::hook_clock`). A number moves it on by that many
/// milliseconds, so that a packaged scenario can wait out a duration over
/// 15 seconds (monitor-link acceptance, Durations). `=` and a number makes
/// it stand still that many milliseconds past what it read when it first
/// found that form, so that a scenario can hold a time bound on a clock no
/// slow machine moves. Without the variable, or before the file says
/// either, it is the system's clock.
pub fn link_clock() -> std::sync::Arc<dyn crate::Clock + Send + Sync> {
    let clock = HookClock::named_by("CLIMON2_MONITOR_LINK_CLOCK");
    std::sync::Arc::new(Moved::new(clock))
}

/// The clock the terminal interface's wait for its host's answers runs on
/// in a test build, as the file `CLIMON2_MONITOR_QUERY_CLOCK` names says,
/// read as [`link_clock`] reads its file: standing still, the wait ends
/// only when the file moves it 1 second on.
pub fn query_clock() -> std::sync::Arc<dyn crate::Clock + Send + Sync> {
    let clock = HookClock::named_by("CLIMON2_MONITOR_QUERY_CLOCK");
    std::sync::Arc::new(Moved::new(clock))
}

/// Now on the clock the shutdown deadline runs on in a test build, as the
/// file `CLIMON2_MONITOR_SHUTDOWN_CLOCK` names says, read as [`link_clock`]
/// reads its file. The supervisor and the terminal interface's exit screen
/// keep the same deadline, so they read one clock, with one origin.
pub(crate) fn shutdown_now() -> Instant {
    static CLOCK: OnceLock<Moved> = OnceLock::new();
    let clock =
        CLOCK.get_or_init(|| Moved::new(HookClock::named_by("CLIMON2_MONITOR_SHUTDOWN_CLOCK")));
    crate::Clock::now(clock)
}

/// The shutdown deadline had not passed at the reading of its clock this
/// thread last took. On a clock that stands still the log says so, once
/// for each reading.
pub(crate) fn shutdown_waits() {
    let still = READ.get().and_then(|(_, still)| still);
    hook_clock::kept("shutdown", still);
}

/// The system's clock, as a hook file says.
struct Moved {
    /// When it was made: the hook clock counts the system's time from then.
    made: Instant,
    clock: HookClock,
}

thread_local! {
    /// The reading [`Moved`] last gave this thread, and how far past its
    /// origin the clock stood then, if it stood still.
    static READ: Cell<Option<(Instant, Option<Duration>)>> = const { Cell::new(None) };
}

impl Moved {
    fn new(clock: HookClock) -> Self {
        let made = Instant::now();
        Self { made, clock }
    }
}

impl crate::Clock for Moved {
    fn now(&self) -> Instant {
        let reading = self.clock.read(self.made.elapsed());
        // A file may name a time no clock reaches.
        let now = self.made.checked_add(reading.time).unwrap_or(self.made);
        READ.set(Some((now, reading.still)));
        now
    }

    fn wall(&self) -> std::time::SystemTime {
        std::time::SystemTime::now()
    }
}

/// How far past its origin the links' clock stood when it gave this thread
/// `reading`, if that is the reading it last gave it and it stood still.
fn stood(reading: Instant) -> Option<Duration> {
    let (read, still) = READ.get()?;
    still.filter(|_| read == reading)
}

/// This thread steps a relay's link at `now`, a reading of the links'
/// clock.
pub(crate) fn stepped(now: Instant) {
    hook_clock::step(stood(now));
}

/// The step this thread just made left its link established, having heard
/// nothing for `quiet`, or not established when `quiet` is nothing. On a
/// clock that stands still the log says so, and when the link last heard a
/// unit, once for each reading and last unit heard: the step ends a link
/// that has heard nothing for too long at its reading, so the line shows
/// that the link's timers were evaluated at that reading and kept the link.
pub(crate) fn link_kept(quiet: Option<Duration>) {
    hook_clock::link_kept(hook_clock::stepped(), quiet);
}

/// This thread compared `now`, a reading of the links' clock, with the
/// moment to dial a relay again, which was `due` or not. On a clock that
/// stands still the log says that the wait was kept, once for each reading
/// at which the moment had not come.
pub(crate) fn redial_evaluated(now: Instant, due: bool) {
    let waits = stood(now).filter(|_| !due);
    hook_clock::kept("redial wait", waits);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Clock;

    /// The links' clock of a file that holds `text`, the file and its
    /// folder.
    fn holding(text: &str) -> (Moved, std::path::PathBuf, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clock");
        std::fs::write(&file, text).unwrap();
        let clock = Moved::new(HookClock::of(Some(file.clone())));
        (clock, file, folder)
    }

    /// No unit test sets `CLIMON2_MONITOR_LINK_CLOCK`, so the links' clock
    /// is the system's.
    #[test]
    fn without_the_variable_the_links_clock_is_the_systems() {
        assert_eq!(std::env::var_os("CLIMON2_MONITOR_LINK_CLOCK"), None);
        let clock = link_clock();
        let before = Instant::now();
        let now = clock.now();
        assert!(before <= now && now <= Instant::now());
        assert_eq!(stood(now), None);
        let wall = std::time::SystemTime::now();
        assert!(clock.wall() >= wall);
    }

    #[test]
    fn a_number_moves_the_links_clock_on() {
        let (clock, _file, _folder) = holding("3600000");
        let before = Instant::now() + Duration::from_secs(3600);
        let now = clock.now();
        assert!(before <= now, "{:?}", now - Instant::now());
        assert!(now <= Instant::now() + Duration::from_secs(3600));
        assert_eq!(stood(now), None);
    }

    /// A clock that stands still reads the same until the file names
    /// another number, then that much later.
    #[test]
    fn a_standstill_stops_the_links_clock_until_the_file_moves_it() {
        let (clock, file, _folder) = holding("=0");
        let origin = clock.now();
        assert!(origin <= Instant::now());
        assert_eq!(stood(origin), Some(Duration::ZERO));
        while Instant::now() == origin {}
        assert_eq!(clock.now(), origin);
        std::fs::write(&file, "=14999").unwrap();
        let later = clock.now();
        assert_eq!(later - origin, Duration::from_millis(14_999));
        assert_eq!(stood(later), Some(Duration::from_millis(14_999)));
        assert_eq!(stood(origin), None, "not the reading it last gave");
    }

    /// No unit test sets `CLIMON2_MONITOR_SHUTDOWN_CLOCK`, so the shutdown's
    /// clock is the system's, which never stands still.
    #[test]
    fn without_the_variable_the_shutdowns_clock_runs() {
        let now = shutdown_now();
        assert_eq!(stood(now), None);
        assert!(shutdown_now() >= now);
    }

    /// A shutdown deadline that has not passed at a reading of a clock
    /// standing still is said once for that reading.
    #[test]
    fn a_shutdown_that_waits_on_a_standstill_is_said_once() {
        let (clock, _file, _folder) = holding("=3999");
        let now = clock.now();
        shutdown_waits();
        let again = hook_clock::kept_line("shutdown", stood(now));
        assert_eq!(again, None, "said by shutdown_waits");
    }

    /// A step at a reading that stands still, which leaves its link
    /// established, and a redial not yet due at one, are each said once;
    /// at a reading the clock did not give, nothing is.
    #[test]
    fn what_a_standstill_kept_is_said_once() {
        let (clock, _file, _folder) = holding("=250");
        let now = clock.now();
        let said = |what| hook_clock::kept_line(what, hook_clock::stepped());
        stepped(now + Duration::from_millis(1));
        assert_eq!(said("probe"), None);
        stepped(now);
        assert_eq!(hook_clock::stepped(), Some(Duration::from_millis(250)));
        let quiet = Some(Duration::from_millis(50));
        link_kept(quiet);
        let again = hook_clock::link_kept_line(hook_clock::stepped(), quiet);
        assert_eq!(again, None, "said by link_kept");
        redial_evaluated(now, true);
        redial_evaluated(now + Duration::from_millis(1), false);
        let unsaid = hook_clock::kept_line("redial wait", stood(now));
        assert!(unsaid.is_some(), "a redial that is due waits for nothing");
        assert!(hook_clock::kept_line("probe", stood(now)).is_some());
        redial_evaluated(now, false);
        let again = hook_clock::kept_line("redial wait", stood(now));
        assert_eq!(again, None, "said by redial_evaluated");
    }
}
