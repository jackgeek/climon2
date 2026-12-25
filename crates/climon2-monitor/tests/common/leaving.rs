//! How a test's monitor leaves: on a shutdown clock that stands still, so
//! no time the machine takes over a shutdown makes it unconfirmed (#2238).
//! A shutdown that hangs is ended by the give-up limit, which says what it
//! waited for. A test about the shutdown's deadline moves a clock of its
//! own instead, and leaves with [`left_on`].

use super::give_up;
use climon2_monitor::{Clock, Monitor, System, Verdict};
use std::time::{Instant, SystemTime};

/// The clock a test's monitor has its shutdown deadline on unless the test
/// is about that deadline: it stands still for good.
pub struct Standing;

impl Clock for Standing {
    fn now(&self) -> Instant {
        climon2_platform::clock::epoch()
    }

    fn wall(&self) -> SystemTime {
        System.wall()
    }
}

/// Shuts `monitor`, whose shutdown runs on [`Standing`], down, a round at a
/// time, and gives its verdict: the relays' links close once its supervisor
/// has reported.
pub fn leave(monitor: &mut Monitor) -> Verdict {
    monitor.shut_down();
    left_on(monitor, &Standing)
}

/// The rest of a shutdown `monitor` has begun, its deadline on `clock`, the
/// clock `monitor` was given for it.
pub fn left_on(monitor: &mut Monitor, clock: &dyn Clock) -> Verdict {
    // Each round after the first is waited, as a terminal consumer waits
    // its tick, on the clock the shutdown's deadline runs on.
    let mut rounds = 0;
    let left = give_up::poll_for(|| {
        if rounds > 0 {
            monitor.waited();
        }
        rounds += 1;
        monitor.waiting(clock.now()).is_none().then_some(())
    });
    let verdict = monitor.left();
    assert!(left.is_some(), "gave up on a shutdown: {verdict:?}");
    verdict
}
