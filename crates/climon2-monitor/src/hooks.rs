//! Test-only fault injection: compiled only with `test-hooks`, which release
//! builds never enable (ADR 0004).
use climon2_platform::hook_clock::{self, HookClock};
use std::{
    cell::Cell,
    io,
    path::Path,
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

/// The most bytes one read of host input takes: `CLIMON2_MONITOR_HOST_READ`,
/// or `usual` without it. At 1 every read ends inside each key sequence and
/// report, as a busy host's reads now and then do (#2316).
pub fn host_read(usual: usize) -> usize {
    let most = std::env::var("CLIMON2_MONITOR_HOST_READ").ok();
    most.and_then(|most| most.parse().ok()).unwrap_or(usual)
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

/// Holds back that the client of the session `id` is destroyed, while the
/// file that `CLIMON2_MONITOR_FAULT=hold-done:<file>` names holds that ID:
/// a scenario has a session's last steps come as late as it likes (#2253).
pub(crate) fn hold_done(id: &climon2_core::SessionId) {
    let fault = std::env::var("CLIMON2_MONITOR_FAULT").unwrap_or_default();
    hold_while_named(fault.strip_prefix("hold-done:").map(Path::new), id);
}

/// Returns once the file at `path` does not hold `id`, or at once without
/// one; says in the log that it waits.
fn hold_while_named(path: Option<&Path>, id: &climon2_core::SessionId) {
    let read = || path.and_then(|path| std::fs::read_to_string(path).ok());
    let held = || read().is_some_and(|named| named == id.as_str());
    if held() {
        tracing::info!(session = %id, "test hook: client's end held");
    }
    while held() {
        // The pace of the look, never a deadline: the clock seam's rest.
        climon2_platform::clock::rest(LOOK);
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

/// The clock the terminal interface paints, animates and acts by in a
/// test build, as the file `CLIMON2_MONITOR_INTERFACE_CLOCK` names says,
/// read as [`link_clock`] reads its file: standing still, no frame comes
/// due by the cadence until the file moves it, so a scenario counts the
/// frames each move allows, however slow the machine (#1797).
pub fn interface_clock() -> std::sync::Arc<dyn crate::Clock + Send + Sync> {
    let clock = HookClock::named_by("CLIMON2_MONITOR_INTERFACE_CLOCK");
    std::sync::Arc::new(Moved::new(clock))
}

/// The clock the client supervisor schedules by in a test build, as the
/// file `CLIMON2_MONITOR_SUPERVISOR_CLOCK` names says, read as
/// [`link_clock`] reads its file: standing still, no admission interval,
/// backoff or delivery stall runs out until the file moves it (#1797).
pub fn supervisor_clock() -> std::sync::Arc<dyn crate::Clock + Send + Sync> {
    let clock = HookClock::named_by("CLIMON2_MONITOR_SUPERVISOR_CLOCK");
    std::sync::Arc::new(Moved::new(clock))
}

/// The clock discovery's cadence runs on in a test build, as the file
/// `CLIMON2_MONITOR_DISCOVERY_CLOCK` names says, read as [`link_clock`]
/// reads its file: standing still, the pause after a pass ends only when
/// the file moves it a second past the reading the pass ended at.
pub(crate) fn discovery_clock() -> std::sync::Arc<dyn crate::Clock + Send + Sync> {
    let clock = HookClock::named_by("CLIMON2_MONITOR_DISCOVERY_CLOCK");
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

/// The longest a wait on a [`Moved`] clock that stands still waits before
/// it reads the clock again.
const LOOK: Duration = Duration::from_millis(20);

/// The system's clock, as a hook file says.
struct Moved {
    /// When it was made: the hook clock counts the system's time from then.
    made: Instant,
    clock: HookClock,
    /// The system's clock: [`crate::System`], or a unit test's own.
    system: std::sync::Arc<dyn crate::Clock + Send + Sync>,
}

thread_local! {
    /// The reading [`Moved`] last gave this thread, and how far past its
    /// origin the clock stood then, if it stood still.
    static READ: Cell<Option<(Instant, Option<Duration>)>> = const { Cell::new(None) };
}

impl Moved {
    fn new(clock: HookClock) -> Self {
        Self::on(clock, std::sync::Arc::new(crate::System))
    }

    /// How long the system's clock has run since this clock was made.
    fn run(&self) -> Duration {
        self.system.now().saturating_duration_since(self.made)
    }

    /// The clock `clock` says, counting from `system`'s readings.
    fn on(clock: HookClock, system: std::sync::Arc<dyn crate::Clock + Send + Sync>) -> Self {
        let made = system.now();
        Self {
            made,
            clock,
            system,
        }
    }
}

impl crate::Clock for Moved {
    fn now(&self) -> Instant {
        let reading = self.clock.read(self.run());
        // A file may name a time no clock reaches.
        let now = self.made.checked_add(reading.time).unwrap_or(self.made);
        READ.set(Some((now, reading.still)));
        now
    }

    fn wall(&self) -> std::time::SystemTime {
        self.system.wall()
    }

    /// On a clock that stands still the log says that the wait was kept,
    /// once for each reading at which its moment had not come.
    fn kept(&self, what: &'static str, now: Instant) {
        hook_clock::kept(what, stood(now));
    }

    /// A [`LOOK`] while the clock stands still, whatever is left: only the
    /// file moves it.
    fn look(&self, left: Duration) -> Duration {
        let still = self.clock.read(self.run()).still;
        if still.is_some() { LOOK } else { left }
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

/// Whether to take control of the session `id` back was settled, `taken`
/// or not, as its new client opened: the log says so, so that a packaged
/// scenario knows the monitor takes nothing more of it by itself until
/// another client of it opens (#1797).
pub(crate) fn take_back(id: &climon2_core::SessionId, taken: bool) {
    tracing::info!(session = %id, taken, "test hook: take-back settled");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Clock;

    /// A settled take-back is logged with its session and whether it took.
    #[test]
    fn a_settled_take_back_is_logged() {
        let id: climon2_core::SessionId = "0d5c0000-0000-4000-8000-000000000001".parse().unwrap();
        let log = crate::tests::logged(|| take_back(&id, true));
        let line = "test hook: take-back settled session=0d5c0000-0000-4000-8000-000000000001 \
                    taken=true";
        assert!(log.contains(line), "{log}");
    }

    /// A client's end is held back only while the named file holds its
    /// session's ID: not with no file named, none there or another's ID.
    #[test]
    fn a_clients_end_is_held_only_while_the_file_names_its_session() {
        let [id, other]: [climon2_core::SessionId; 2] = [1, 2].map(|last| {
            format!("0d5c0000-0000-4000-8000-00000000000{last}")
                .parse()
                .unwrap()
        });
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("held");
        hold_while_named(None, &id);
        hold_while_named(Some(&file), &id);
        std::fs::write(&file, other.as_str()).unwrap();
        hold_while_named(Some(&file), &id);
        std::fs::write(&file, id.as_str()).unwrap();
        let (said, says) = std::sync::mpsc::channel();
        let held = {
            let (file, id) = (file.clone(), id.clone());
            std::thread::spawn(move || {
                hold_while_named(Some(&file), &id);
                said.send(()).unwrap();
            })
        };
        assert_eq!(says.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
        std::fs::remove_file(&file).unwrap();
        held.join().unwrap();
        assert_eq!(says.try_recv(), Ok(()));
    }

    /// The system's clock of a test: it stands still until the test moves
    /// it.
    struct Base(std::sync::Mutex<Instant>);

    impl Base {
        fn new() -> std::sync::Arc<Self> {
            let epoch = climon2_platform::clock::epoch();
            std::sync::Arc::new(Self(std::sync::Mutex::new(epoch)))
        }

        fn advance(&self, by: Duration) {
            *self.0.lock().unwrap() += by;
        }
    }

    impl Clock for Base {
        fn now(&self) -> Instant {
            *self.0.lock().unwrap()
        }

        fn wall(&self) -> std::time::SystemTime {
            let run = self.now() - climon2_platform::clock::epoch();
            std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000) + run
        }
    }

    /// The links' clock of a file that holds `text`, counting from `base`,
    /// the file and its folder.
    fn holding_on(
        text: &str,
        base: &std::sync::Arc<Base>,
    ) -> (Moved, std::path::PathBuf, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clock");
        std::fs::write(&file, text).unwrap();
        let system = std::sync::Arc::clone(base) as std::sync::Arc<dyn Clock + Send + Sync>;
        let clock = Moved::on(HookClock::of(Some(file.clone())), system);
        (clock, file, folder)
    }

    /// The links' clock of a file that holds `text`, the file and its
    /// folder.
    fn holding(text: &str) -> (Moved, std::path::PathBuf, tempfile::TempDir) {
        holding_on(text, &Base::new())
    }

    /// No unit test sets `CLIMON2_MONITOR_LINK_CLOCK`, so the links' clock
    /// is the system's: it reads what the system's clock reads, as it
    /// moves, and the system's date.
    #[test]
    fn without_the_variable_the_links_clock_is_the_systems() {
        assert_eq!(std::env::var_os("CLIMON2_MONITOR_LINK_CLOCK"), None);
        assert_eq!(stood(link_clock().now()), None);
        let base = Base::new();
        let system = std::sync::Arc::clone(&base) as std::sync::Arc<dyn Clock + Send + Sync>;
        let clock = Moved::on(HookClock::named_by("CLIMON2_MONITOR_LINK_CLOCK"), system);
        let now = clock.now();
        assert_eq!(now, base.now());
        assert_eq!(stood(now), None);
        base.advance(Duration::from_millis(1500));
        assert_eq!(clock.now(), now + Duration::from_millis(1500));
        assert_eq!(clock.wall(), base.wall());
    }

    #[test]
    fn a_number_moves_the_links_clock_on() {
        let base = Base::new();
        let (clock, _file, _folder) = holding_on("3600000", &base);
        let hour = Duration::from_secs(3600);
        let now = clock.now();
        assert_eq!(now, base.now() + hour);
        assert_eq!(stood(now), None);
        base.advance(Duration::from_secs(1));
        assert_eq!(clock.now(), base.now() + hour);
    }

    /// A clock that stands still reads the same until the file names
    /// another number, then that much later.
    #[test]
    fn a_standstill_stops_the_links_clock_until_the_file_moves_it() {
        let base = Base::new();
        base.advance(Duration::from_secs(7));
        let (clock, file, _folder) = holding_on("=0", &base);
        base.advance(Duration::from_secs(2));
        let origin = clock.now();
        assert_eq!(origin, base.now(), "it stands where it first stood still");
        assert_eq!(stood(origin), Some(Duration::ZERO));
        base.advance(Duration::from_secs(1));
        assert_eq!(clock.now(), origin);
        std::fs::write(&file, "=14999").unwrap();
        let later = clock.now();
        assert_eq!(later - origin, Duration::from_millis(14_999));
        assert_eq!(stood(later), Some(Duration::from_millis(14_999)));
        assert_eq!(stood(origin), None, "not the reading it last gave");
    }

    /// A wait on the links' clock looks again when all that is left has
    /// gone while the clock runs, and after a [`LOOK`] while it stands
    /// still, so it sees the file move the clock.
    #[test]
    fn a_wait_on_a_standstill_looks_again_soon() {
        let hour = Duration::from_secs(3600);
        let (clock, file, _folder) = holding("5");
        assert_eq!(clock.look(hour), hour);
        std::fs::write(&file, "=0").unwrap();
        assert_eq!(clock.look(hour), LOOK);
        assert_eq!(clock.look(Duration::ZERO), LOOK);
    }

    /// No unit test sets `CLIMON2_MONITOR_DISCOVERY_CLOCK`, so discovery's
    /// clock is the system's: it runs, and a wait on it waits what is left.
    #[test]
    fn without_the_variable_discoverys_clock_is_the_systems() {
        assert_eq!(std::env::var_os("CLIMON2_MONITOR_DISCOVERY_CLOCK"), None);
        let clock = discovery_clock();
        let now = clock.now();
        assert_eq!(stood(now), None);
        assert!(clock.now() >= now);
        let hour = Duration::from_secs(3600);
        assert_eq!(clock.look(hour), hour);
    }

    /// No unit test sets `CLIMON2_MONITOR_INTERFACE_CLOCK`, so the
    /// interface's clock is the system's: it runs, and a wait on it waits
    /// what is left.
    #[test]
    fn without_the_variable_the_interfaces_clock_is_the_systems() {
        assert_eq!(std::env::var_os("CLIMON2_MONITOR_INTERFACE_CLOCK"), None);
        let clock = interface_clock();
        let now = clock.now();
        assert_eq!(stood(now), None);
        assert!(clock.now() >= now);
        let hour = Duration::from_secs(3600);
        assert_eq!(clock.look(hour), hour);
    }

    /// No unit test sets `CLIMON2_MONITOR_SUPERVISOR_CLOCK`, so the
    /// supervisor's clock is the system's: it runs, and a wait on it waits
    /// what is left.
    #[test]
    fn without_the_variable_the_supervisors_clock_is_the_systems() {
        assert_eq!(std::env::var_os("CLIMON2_MONITOR_SUPERVISOR_CLOCK"), None);
        let clock = supervisor_clock();
        let now = clock.now();
        assert_eq!(stood(now), None);
        assert!(clock.now() >= now);
        let hour = Duration::from_secs(3600);
        assert_eq!(clock.look(hour), hour);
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
    /// established, and a wait kept at one, are each said once;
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
        clock.kept("redial wait", now + Duration::from_millis(1));
        let unsaid = hook_clock::kept_line("redial wait", stood(now));
        assert!(unsaid.is_some(), "a reading the clock did not give");
        assert!(hook_clock::kept_line("probe", stood(now)).is_some());
        clock.kept("redial wait", now);
        let again = hook_clock::kept_line("redial wait", stood(now));
        assert_eq!(again, None, "said by kept");
    }
}
