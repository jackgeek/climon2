//! The library's part of an upgrade restart (#1415; ADR 0019; resolution
//! #915, item 9; #238, items 9 and 13).
//!
//! A web monitor that restarts in place gives every session up first, at
//! once and with no grace: each web view's holder parts, also one that is
//! away for its 15 seconds, so each session that was shown is yielded. The
//! monitor is stepped until every Yield is answered, for as long as one
//! operation may take (`deadlines.operation_ms`) at most. Only then are
//! the sessions left, so a session daemon hands a session on as one that
//! was yielded, and promotes nobody for it. What the web views typed
//! before the restart was handed over before that, as when the web monitor
//! stops (`leaving`).
//!
//! The control period that each session was last shown under is what the
//! web monitor remembers ([`Remembered`]), and all that it passes on. The
//! web monitor that takes its place is told them once each session is
//! listed ([`Stepped::recalls`]), before any web view comes back to one,
//! and the library retakes a session by its period when a web view comes
//! back to it by itself (`climon2_monitor`, `Monitor::recall`). Whether
//! that is granted is the session daemon's to say: only when nobody
//! controlled the session since.
use super::{
    TICK,
    leaving::settled,
    library::{self, Clock, HolderId, System},
    reference,
    stepped::Stepped,
    viewers::{Sessions, Viewers},
};
use crate::remembered::Remembered;
use std::time::Duration;

impl Stepped {
    /// The control periods that the monitor remembers, each by its
    /// session's reference.
    fn remembers(&self) -> Remembered {
        let remembered = self.monitor.remembered().into_iter();
        Remembered::of(
            remembered
                .map(|(id, period)| (reference(&id), period))
                .collect(),
        )
    }

    /// Tells the monitor each period that the web monitor before this one
    /// remembered, once its session is listed. One whose session is not
    /// listed waits: a relay's session is listed once its link is up.
    pub(super) fn recalls(&mut self) {
        if self.recalled.is_empty() {
            return;
        }
        let rows = self.monitor.rows();
        let monitor = &mut self.monitor;
        self.recalled.retain(|(session, period)| {
            let listed = rows.iter().find(|row| reference(&row.id) == *session);
            listed.is_none_or(|row| {
                monitor.recall(&row.id, *period);
                false
            })
        });
    }
}

/// Gives up every session of `sessions` that a web view of `views` shows,
/// waits for the answers for `within` at most by `clock`, pausing with
/// `pause`, and says what the monitor remembers then.
pub(super) fn yields(
    sessions: &mut Stepped,
    views: &Viewers<HolderId>,
    clock: &dyn Clock,
    within: Duration,
    pause: impl FnMut(),
) -> Remembered {
    for holder in sessions.monitor.holders() {
        sessions.part(holder);
    }
    let step = || {
        sessions.step(views);
        // No web view is told any more what the sessions say.
        drop(sessions.heard());
        sessions.monitor.yielding()
    };
    settled(step, clock, within, pause);
    sessions.remembers()
}

/// [`yields`] as the library's thread does it: by the clock of the
/// monitor's shutdown, a tick between two steps.
pub(super) fn gives_up(
    sessions: &mut Stepped,
    views: &Viewers<HolderId>,
    within: Duration,
) -> Remembered {
    yields(sessions, views, &library::Shutdown, within, || {
        System.pause(TICK);
    })
}

#[cfg(test)]
mod tests {
    // WLIFE-03 of the web monitor acceptance documents, in the crate,
    // against a monitor of a home of the test's own. Each expectation is
    // written from that row and from resolutions #915 (item 9) and #238
    // (items 9 and 13). That a real session is yielded before it is left,
    // and retaken by the web monitor that takes the place of this one, is
    // proved at the Web layer (`climon2-e2e/tests/web_restart.rs`).
    use super::{
        super::tests::{LOCAL, monitor, uncertain},
        *,
    };
    use climon2_test_term::give_up;

    /// A monitor whose one session is listed.
    fn listing() -> (climon2_test_home::TempHome, Stepped, Viewers<HolderId>) {
        let (folder, monitor) = monitor(uncertain);
        let mut sessions = Stepped::new(monitor);
        let views = Viewers::new(4096);
        give_up::wait_for("the session to be listed", || {
            sessions.step(&views);
            (!sessions.monitor.rows().is_empty()).then_some(())
        });
        (folder, sessions, views)
    }

    fn remembered(periods: &[(&str, u64)]) -> Remembered {
        let owned = |(session, period): &(&str, u64)| ((*session).to_owned(), *period);
        Remembered::of(periods.iter().map(owned).collect())
    }

    /// PS13: the web monitor that takes another's place tells its monitor
    /// each period that one remembered, by the session's reference, once
    /// the session is listed. One whose session is not listed waits.
    #[test]
    fn wlife_03_a_period_is_recalled_once_its_session_is_listed() {
        let (_folder, mut sessions, views) = listing();
        assert_eq!(sessions.remembers(), Remembered::default());
        let absent = "0d5c0000-0000-4000-8000-0000000000ff";
        sessions.recalled = remembered(&[(absent, 9), (LOCAL, 4)]).periods();
        sessions.step(&views);
        assert_eq!(sessions.remembers(), remembered(&[(LOCAL, 4)]));
        assert_eq!(sessions.recalled, [(absent.to_owned(), 9)], "it waits");
        sessions.step(&views);
        assert_eq!(sessions.remembers(), remembered(&[(LOCAL, 4)]));
    }

    /// A clock that is a second later at each reading.
    struct Passing(std::cell::Cell<u32>);

    impl Clock for Passing {
        fn now(&self) -> std::time::Instant {
            let read = self.0.get();
            self.0.set(read + 1);
            climon2_platform::clock::epoch() + Duration::from_secs(1) * read
        }

        fn wall(&self) -> std::time::SystemTime {
            std::time::SystemTime::UNIX_EPOCH
        }
    }

    /// Y9: every holder parts at once, the monitor is stepped, and what it
    /// remembers is said by each session's reference. With no Yield to be
    /// answered nothing is waited for.
    #[test]
    fn wlife_03_every_holder_parts_and_what_is_remembered_is_said() {
        let (_folder, mut sessions, views) = listing();
        let holders = [sessions.join(), sessions.join()];
        // The holder that the monitor starts with is no web view's.
        assert_eq!(sessions.monitor.holders()[1..], holders);
        sessions.recalled = remembered(&[(LOCAL, 4)]).periods();
        let clock = Passing(std::cell::Cell::new(0));
        let mut pauses = 0;
        let within = Duration::from_secs(5);
        let said = yields(&mut sessions, &views, &clock, within, || pauses += 1);
        assert_eq!(sessions.monitor.holders(), []);
        assert_eq!(said, remembered(&[(LOCAL, 4)]), "recalled by that step");
        assert_eq!(pauses, 0);
        let again = gives_up(&mut sessions, &views, Duration::ZERO);
        assert_eq!(again, remembered(&[(LOCAL, 4)]));
    }
}
