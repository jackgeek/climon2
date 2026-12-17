//! Give-up code: the one place a test touches real time. A test waits for
//! an effect with [`wait_for`], which polls until the effect is there. The
//! limit is minutes long and only ends a hung test: a test that is merely
//! slow, on a machine that gives it little CPU, never reaches it, and no
//! caller can choose a shorter one. `cargo test -p xtask --test
//! test_timing` holds this file to that.

use std::{
    thread,
    time::{Duration, Instant},
};

/// How long a wait lasts before its test is given up as hung.
const LIMIT: Duration = Duration::from_secs(300);

/// The pause between two polls.
const PAUSE: Duration = Duration::from_millis(10);

/// The variable, and its value, that give a session daemon the same limit to
/// become ready, in place of the product's five seconds: one that a loaded
/// machine starts late is no failure of a test about something else (#1226).
/// It goes in the environment of `c2 exec`, which passes it on, or in that of
/// a daemon the test starts itself. A release archive has no such hook, and a
/// test of the five seconds themselves removes the variable.
pub fn daemon_startup() -> (&'static str, String) {
    let milliseconds = LIMIT.as_millis().to_string();
    (climon2_platform::daemon::STARTUP_MS, milliseconds)
}

/// What `poll` finds, polled until it finds something.
///
/// # Panics
///
/// When `poll` has found nothing after five minutes, naming `what` as the
/// thing waited for.
pub fn wait_for<T>(what: &str, poll: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    waiting(what, poll, || started.elapsed())
}

/// [`wait_for`] on the clock `waited` reads. The poll comes before the
/// limit, so a test starved past the limit still gets its last look.
fn waiting<T>(what: &str, mut poll: impl FnMut() -> Option<T>, waited: impl Fn() -> Duration) -> T {
    loop {
        if let Some(found) = poll() {
            return found;
        }
        assert!(
            waited() < LIMIT,
            "gave up waiting for {what} after {} s",
            LIMIT.as_secs()
        );
        thread::sleep(PAUSE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_wait_returns_what_its_poll_finds() {
        let polls = Cell::new(0);
        let found = wait_for("the third poll", || {
            polls.set(polls.get() + 1);
            (polls.get() == 3).then_some("found")
        });
        assert_eq!((found, polls.get()), ("found", 3));
    }

    #[test]
    fn a_daemon_has_five_minutes_to_start() {
        let expected = ("CLIMON2_DAEMON_STARTUP_MS", "300000".to_owned());
        assert_eq!(daemon_startup(), expected);
    }

    #[test]
    fn a_wait_just_short_of_five_minutes_goes_on() {
        let polls = Cell::new(0);
        let short = Duration::from_secs(300) - Duration::from_nanos(1);
        let found = waiting(
            "the second poll",
            || {
                polls.set(polls.get() + 1);
                (polls.get() == 2).then_some(polls.get())
            },
            || short,
        );
        assert_eq!(found, 2);
    }

    #[test]
    #[should_panic(expected = "gave up waiting for the prompt after 300 s")]
    fn a_wait_is_given_up_at_five_minutes_naming_what_it_waited_for() {
        waiting::<()>("the prompt", || None, || Duration::from_secs(300));
    }

    #[test]
    fn a_starved_wait_still_takes_what_its_poll_finds() {
        let found = waiting("a late effect", || Some(7), || Duration::MAX);
        assert_eq!(found, 7);
    }
}
