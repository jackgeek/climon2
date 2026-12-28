//! Test-only hooks: compiled only with `test-hooks`, which release builds
//! never enable (ADR 0004).
//!
//! The relay's clock reads as the file `CLIMON2_RELAY_CLOCK` names says
//! (`climon2_platform::hook_clock`). A number moves the relay's long timers
//! on by that many milliseconds (#515), so that a packaged scenario can
//! wait out a minute or a day (monitor-link acceptance, Durations); each
//! connection's link, and its session streams' waits for credit or room,
//! keep the system's clock. `=` and a number makes the long timers and
//! every connection's link and streams stand still that many milliseconds
//! past what the clock read when it first found that form, so that a
//! scenario can hold the silence threshold, or a stream's fall-behind
//! wait, on a clock no slow machine moves. Without the variable, or before the file says either,
//! nothing is moved.
//!
//! `CLIMON2_RELAY_LONG_CLOCK` names the long timers a file of their own, in
//! the same forms, so that a scenario passes a day under links that stand
//! still (#1883). Without it they read the relay's.
//!
//! `CLIMON2_RELAY_WALL`, a number of seconds since the Unix epoch, puts the
//! relay's wall clock there and keeps it there: what the relay shows,
//! remembers and logs is dated then, so that a scenario knows the date and
//! time of day it will see, whenever it runs.
use climon2_link::MonitorInstance;
use climon2_platform::hook_clock::{self, HookClock};
use std::{cell::Cell, sync::OnceLock, time::Duration};

/// The relay's hook clock.
fn clock() -> &'static HookClock {
    static CLOCK: OnceLock<HookClock> = OnceLock::new();
    CLOCK.get_or_init(|| HookClock::named_by("CLIMON2_RELAY_CLOCK"))
}

/// The hook clock of the relay's long timers: their own, if one is named,
/// and otherwise the relay's.
fn long_clock() -> &'static HookClock {
    const OWN: &str = "CLIMON2_RELAY_LONG_CLOCK";
    static CLOCK: OnceLock<HookClock> = OnceLock::new();
    let own = || CLOCK.get_or_init(|| HookClock::named_by(OWN));
    std::env::var_os(OWN).map_or_else(clock, |_| own())
}

/// The relay's wall clock while this process's reads `system`: where
/// `CLIMON2_RELAY_WALL` puts it, if it does.
pub(crate) fn wall(system: Duration) -> Duration {
    put_wall().map_or(system, Duration::from_secs)
}

/// The second since the Unix epoch `CLIMON2_RELAY_WALL` puts the relay's
/// wall clock at, if it does: a moment, not a period.
fn put_wall() -> Option<u64> {
    static PUT: OnceLock<Option<u64>> = OnceLock::new();
    *PUT.get_or_init(|| seconds(std::env::var("CLIMON2_RELAY_WALL").ok().as_deref()))
}

/// The number of seconds `text` holds, if it holds one.
fn seconds(text: Option<&str>) -> Option<u64> {
    text?.parse().ok()
}

thread_local! {
    /// How far past its origin the clock stood when this thread last read
    /// it for the long timers, if it stood still.
    static LONG: Cell<Option<Duration>> = const { Cell::new(None) };
}

/// The time the relay's long timers run on while this process's clock
/// reads `system`.
pub(crate) fn long_time(system: Duration) -> Duration {
    long(long_clock(), system)
}

fn long(clock: &HookClock, system: Duration) -> Duration {
    let reading = clock.read(system);
    LONG.set(reading.still);
    reading.time
}

/// This thread evaluated the long timers at the time [`long_time`] last
/// gave it, and has written every record then due. On a clock that stands
/// still the log says so, once for each reading: no record comes after the
/// line until the clock is moved or another connection fails (#1237).
pub(crate) fn long_kept() {
    hook_clock::kept("long timers", LONG.get());
}

/// The time the calling thread steps its connection's link at while this
/// process's clock reads `system`.
pub(crate) fn link_time(system: Duration) -> Duration {
    link(clock(), system)
}

/// `system`, unless `clock` stands still: a number in its file moves the
/// long timers only, since a link moved on 15 seconds is lost.
fn link(clock: &HookClock, system: Duration) -> Duration {
    let reading = clock.read(system);
    hook_clock::step(reading.still);
    reading.still.map_or(system, |_| reading.time)
}

/// The step this thread just made left its link established, having heard
/// nothing for `quiet`, or not established when `quiet` is nothing. On a
/// clock that stands still the log says so, and when the link last heard a
/// unit, once for each reading and last unit heard: the step ends a link
/// that has heard nothing for too long at its reading, so the line shows
/// that the link's timers were evaluated at that reading and kept the link.
/// A connection whose link is not established yet is said to be kept, once
/// for each reading: its deadlines, such as its opening request's, were
/// evaluated at that reading and had not passed (#1701).
/// The line names the `monitor` whose Hello the link heard, as the relay's
/// other records of a link do, so that a scenario with several links tells
/// one link's line from another's (#834).
pub(crate) fn link_kept(quiet: Option<Duration>, monitor: Option<&MonitorInstance>) {
    let stepped = hook_clock::stepped();
    let line = match quiet {
        Some(_) => hook_clock::link_kept_line(stepped, quiet),
        None => hook_clock::kept_line("connection", stepped),
    };
    let Some(line) = line else {
        return;
    };
    let monitor = monitor.map(MonitorInstance::short);
    tracing::info!(monitor, "{line}");
}

/// What a stream's next event waits for: its hub monitor's credit, or room
/// on the link, whose socket has not yet taken what it was given before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wanting {
    Credit,
    Room,
}

impl Wanting {
    /// What the next event wants in a pass that has `room` left.
    pub(crate) fn with(room: usize) -> Self {
        [Self::Credit, Self::Room][usize::from(room == 0)]
    }

    /// What a kept line calls it.
    fn word(self) -> &'static str {
        match self {
            Self::Credit => "credit",
            Self::Room => "room",
        }
    }
}

/// What a stream's last kept line said: the clock's reading, the reading
/// its wait began at, and what it waited for.
pub(crate) type Kept = (u128, u128, Wanting);

/// The line a link's thread says of a stream whose events have `waited`
/// and that the step it served them at kept: when it stepped at a reading
/// of a clock standing still, the line says that reading and the one the
/// wait began at, past the clock's origin, so that a packaged scenario
/// moves the clock to the millisecond before the stream falls behind and
/// then to it. It also says what the next event is `wanting`: a wait for
/// room ends as the link's bytes go out, and the next begins afresh, while
/// one for credit lasts until the hub monitor grants some (#2180). It is
/// said once for each such line, as `last` remembers, and not for a clock
/// that runs or a stream whose events wait for nothing.
pub(crate) fn stream_kept(
    last: &mut Option<Kept>,
    waited: Option<Duration>,
    wanting: Wanting,
) -> Option<String> {
    let still = hook_clock::stepped()?;
    let since = still.saturating_sub(waited?);
    let said = (still.as_millis(), since.as_millis(), wanting);
    if last.replace(said) == Some(said) {
        return None;
    }
    let (at, since, _) = said;
    let what = wanting.word();
    Some(format!(
        "test hook: session stream kept at {at} ms, waiting for {what} since {since} ms, \
         on a clock standing still"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    /// A stream kept at a reading of a clock standing still is said once
    /// for each reading, start of its wait and thing waited for; nothing is
    /// said of a stream that waits for nothing or of a clock that runs.
    #[test]
    fn a_kept_stream_is_said_once_for_each_reading_and_start_of_its_wait() {
        let (clock, _folder) = holding("=1499");
        let mut last = None;
        link(&clock, SECOND);
        let waited = Some(Duration::from_millis(1499));
        let line = "test hook: session stream kept at 1499 ms, waiting for credit since 0 ms, \
                    on a clock standing still";
        let credit = Wanting::Credit;
        assert_eq!(
            stream_kept(&mut last, waited, credit).as_deref(),
            Some(line)
        );
        assert_eq!(stream_kept(&mut last, waited, credit), None, "said already");
        assert_eq!(stream_kept(&mut last, None, credit), None);
        let later = "test hook: session stream kept at 1499 ms, waiting for credit since 1000 ms, \
                     on a clock standing still";
        let waited = Some(Duration::from_millis(499));
        assert_eq!(
            stream_kept(&mut last, waited, credit).as_deref(),
            Some(later)
        );
        let too_long = Some(SECOND * 2);
        let from_origin = "test hook: session stream kept at 1499 ms, waiting for credit since 0 ms, \
                           on a clock standing still";
        assert_eq!(
            stream_kept(&mut last, too_long, credit).as_deref(),
            Some(from_origin)
        );
        let room = from_origin.replace("credit", "room");
        assert_eq!(
            stream_kept(&mut last, too_long, Wanting::Room),
            Some(room),
            "the same readings, for something else"
        );
        hook_clock::step(None);
        assert_eq!(
            stream_kept(&mut None, waited, credit),
            None,
            "a clock that runs"
        );
    }

    /// A clock whose file holds `text`, and the file's folder.
    fn holding(text: &str) -> (HookClock, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("clock");
        std::fs::write(&file, text).unwrap();
        (HookClock::of(Some(file)), folder)
    }

    /// Without `CLIMON2_RELAY_CLOCK`, which no unit test sets, neither the
    /// relay's long timers nor its links are moved at all.
    #[test]
    fn without_the_variable_nothing_is_moved() {
        assert_eq!(std::env::var_os("CLIMON2_RELAY_CLOCK"), None);
        assert_eq!(std::env::var_os("CLIMON2_RELAY_WALL"), None);
        assert_eq!(wall(SECOND * 3), SECOND * 3);
        assert_eq!(long_time(SECOND * 3), SECOND * 3);
        assert_eq!(link_time(SECOND * 3), SECOND * 3);
        assert_eq!(hook_clock::stepped(), None);
    }

    /// `CLIMON2_RELAY_WALL` holds a number of seconds, or puts nothing.
    #[test]
    fn the_wall_is_put_at_a_number_of_seconds() {
        assert_eq!(seconds(Some("1795860000")), Some(1_795_860_000));
        assert_eq!(seconds(Some("noon")), None);
        assert_eq!(seconds(None), None);
    }

    /// A number moves the long timers on and leaves each link the system's
    /// clock.
    #[test]
    fn a_number_moves_only_the_long_timers() {
        let (clock, _folder) = holding("60000");
        assert_eq!(long(&clock, SECOND), SECOND * 61);
        assert_eq!(link(&clock, SECOND), SECOND);
        assert_eq!(hook_clock::stepped(), None);
    }

    /// A standstill stops the long timers and every link at the same
    /// reading, and a link's thread knows how far past the origin it
    /// stepped.
    #[test]
    fn a_standstill_stops_the_long_timers_and_the_links() {
        let (clock, _folder) = holding("=14999");
        let stood = SECOND + Duration::from_millis(14_999);
        assert_eq!(long(&clock, SECOND), stood);
        assert_eq!(long(&clock, SECOND * 40), stood);
        assert_eq!(link(&clock, SECOND * 50), stood);
        assert_eq!(hook_clock::stepped(), Some(Duration::from_millis(14_999)));
        link_kept(Some(SECOND), None);
        let again = hook_clock::link_kept_line(hook_clock::stepped(), Some(SECOND));
        assert_eq!(again, None, "said by link_kept");
    }

    /// The long timers' thread says once, for each reading of a clock that
    /// stands still, that it evaluated them there, and nothing of a clock
    /// that runs (#1237).
    #[test]
    fn evaluated_long_timers_are_said_once_for_each_reading_that_stands_still() {
        let (running, _folder) = holding("60000");
        let (clock, folder) = holding("=59999");
        let log = crate::tests::logged(|| {
            long(&running, SECOND);
            long_kept();
            for text in ["=59999", "=59999", "=60000"] {
                std::fs::write(folder.path().join("clock"), text).unwrap();
                long(&clock, SECOND);
                long_kept();
            }
        });
        let said: Vec<_> = log
            .lines()
            .filter_map(|line| line.split_once("test hook: "))
            .map(|(_, said)| said)
            .collect();
        assert_eq!(
            said,
            [
                "long timers kept at 59999 ms on a clock standing still",
                "long timers kept at 60000 ms on a clock standing still",
            ],
            "{log}"
        );
    }

    /// The line a link's thread says of what it kept names the monitor
    /// whose Hello it heard, and none before one did (#834). Before its
    /// link is established it says the connection was kept (#1701).
    #[test]
    fn a_kept_link_names_its_monitor() {
        let (clock, _folder) = holding("=14999");
        let monitor = MonitorInstance::from_bytes([0xd7; 16]);
        let log = crate::tests::logged(|| {
            link(&clock, SECOND);
            link_kept(None, Some(&monitor));
            link_kept(Some(Duration::ZERO), None);
            link_kept(Some(SECOND), Some(&monitor));
            link_kept(Some(SECOND), Some(&monitor));
        });
        let lines: Vec<_> = log
            .lines()
            .filter_map(|line| line.split_once("test hook: "))
            .collect();
        let said: Vec<_> = lines.iter().map(|(_, said)| *said).collect();
        assert_eq!(
            said,
            [
                "connection kept at 14999 ms on a clock standing still monitor=\"d7d7d7d7\"",
                "link kept at 14999 ms, last heard at 14999 ms, on a clock standing still",
                "link kept at 14999 ms, last heard at 13999 ms, on a clock standing still \
                 monitor=\"d7d7d7d7\"",
            ],
            "{log}"
        );
    }
}
