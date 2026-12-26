//! The library's part of a stop (#1414; resolution #238, items 4 and 7).
//! The sessions are left by the monitor's own coordinated shutdown, as the
//! terminal interface leaves them, and this module adds no rule of its
//! own: a session that has another attachment or a monitor that shows it
//! is handed on, and any other runs on.
//!
//! Before that, what the users of the web views gave the web monitor to do
//! for a session is handed over, so that a stop costs none of it:
//!
//! - What a web view typed, pasted or saved and the loop took, and this
//!   thread had not come to. A web view that then chose a session or asked
//!   for control of one is read no further: the web monitor takes no
//!   session any more, and what follows was made for that one. A Delete
//!   that this thread had not come to is not begun, and what follows it is
//!   read on: it is for the session that the web view shows (#1373).
//! - Keys that wait for a change of size, the parts of a paste that are
//!   still to go, and the answer to a save. The monitor is stepped until
//!   there is none, for as long as one operation may take
//!   (`deadlines.operation_ms`) at most: a session that takes nothing
//!   holds the stop up no longer.
use super::{
    TICK,
    library::{self, Clock, HolderId, System},
    stepped::Stepped,
    viewers::{Sessions, Viewers},
};
use crate::showing::{Act, Ask, Exchange, Listed, Request};
use std::time::Duration;

/// Whether `ask` takes a session.
fn takes(ask: &Ask) -> bool {
    matches!(
        ask,
        Ask::Opens(_)
            | Ask::Taps(_)
            | Ask::Returns(_)
            | Ask::Request(
                Request::Select(_) | Request::Jump | Request::OfSelected(Act::TakeControl, _)
            )
    )
}

/// Whether `ask` begins a Delete.
fn deletes(ask: &Ask) -> bool {
    matches!(ask, Ask::Request(Request::Listed(Listed::Delete(_))))
}

impl<H: Copy + Eq> Viewers<H> {
    /// Does what the web views asked on `exchange` before the web monitor
    /// stopped, up to where one asked for a session to be taken. A web
    /// view that this thread had not met yet had nothing to ask it for. A
    /// Delete is begun no more, since nobody would be told how it went.
    fn last<S: Sessions<Holder = H>>(&mut self, sessions: &mut S, exchange: &Exchange) {
        for asked in exchange.asked() {
            let Some(viewer) = self.views.get(&asked.view) else {
                continue;
            };
            let holder = viewer.holder;
            let asks = asked.asks.into_iter().take_while(|ask| !takes(ask));
            for ask in asks.filter(|ask| !deletes(ask)) {
                self.asks(asked.view, holder, ask, sessions, exchange);
            }
        }
    }
}

impl Stepped {
    /// Whether something that the web views gave for a session is still to
    /// go to it, or a save to be answered.
    fn owes(&self) -> bool {
        self.monitor.sending() || self.saves.wait()
    }
}

/// Hands over what `views` gave the monitor of `sessions` to do, for
/// `within` at most.
pub(super) fn hands_over(
    sessions: &mut Stepped,
    views: &mut Viewers<HolderId>,
    exchange: &Exchange,
    within: Duration,
) {
    views.last(sessions, exchange);
    let step = || {
        sessions.step(views);
        // No web view is told any more what the sessions say.
        drop(sessions.heard());
        sessions.owes()
    };
    settled(step, &library::Shutdown, within, || System.pause(TICK));
}

/// Makes one `step` after another, and pauses between them with `pause`,
/// for as long as each says that something is owed and `within` is not
/// over by `clock`.
pub(super) fn settled(
    mut step: impl FnMut() -> bool,
    clock: &dyn Clock,
    within: Duration,
    mut pause: impl FnMut(),
) {
    let began = clock.now();
    while step() && clock.now().saturating_duration_since(began) < within {
        pause();
    }
}

#[cfg(test)]
mod tests {
    // WLIFE-02 of the web monitor acceptance documents, in the crate: what
    // is still done for a session once the web monitor stops, against a
    // monitor library that the test plays and against a monitor of a home
    // of the test's own. That real sessions get it, and how they are left,
    // is proved at the Web layer (`climon2-e2e/tests/web_stop.rs`). Each
    // expectation is written from that row and from resolution #238, items
    // 4 and 7.
    use super::{
        super::{
            tests::{LOCAL, monitor, uncertain},
            viewers::tests::{OTHER, SESSION, Shown, keys},
        },
        *,
    };
    use crate::{
        annotating::Save,
        asked::Code,
        deleting::{Delete, Offered},
        showing::{Pasted, tests::VIEWED},
    };
    use climon2_monitor::annotations::Change;
    use climon2_test_term::give_up;
    use std::{
        cell::Cell,
        time::{Instant, SystemTime},
    };

    fn select(session: &str) -> Ask {
        Ask::Request(Request::Select(session.to_owned()))
    }

    fn paste(text: &str) -> Ask {
        Ask::Request(Request::Paste(Pasted {
            session: SESSION.to_owned(),
            restoration: 1,
            bytes: text.into(),
        }))
    }

    fn save(session: &str) -> Ask {
        Ask::Request(Request::Listed(Listed::Save(Save {
            session: session.to_owned(),
            change: Change::new(Some(None), None, None).unwrap(),
        })))
    }

    /// The last that is asked of the library, with `asks` waiting as the
    /// web monitor stops and closes its web view.
    fn last(asks: impl IntoIterator<Item = Ask>) -> Vec<String> {
        let Shown {
            mut played,
            mut views,
            exchange,
            line,
        } = Shown::painted();
        asks.into_iter().for_each(|ask| line.ask(ask));
        exchange.stops();
        drop(line);
        // A web view that said `hello` as the web monitor stopped.
        let late = exchange.line(VIEWED);
        views.last(&mut played, &exchange);
        drop(late);
        assert_eq!(views.views.len(), 1);
        played.asked()
    }

    /// WLIFE-02 (PS4, PS7): what a web view typed, pasted and saved before
    /// the stop still goes to its session, in order. The web view parts
    /// from nothing, though its connection is closed, so its session is
    /// neither yielded nor handed to another web view.
    #[test]
    fn wlife_02_what_was_typed_before_the_stop_is_still_handed_over() {
        assert_eq!(
            last([keys(1, "a"), paste("b"), save(SESSION), keys(1, "c")]),
            [
                "Keys 1 a: Viewed true Some((80, 24))",
                "paste 1 b",
                "save 1 0b7c",
                "Keys 1 c: Viewed true Some((80, 24))",
            ]
        );
    }

    /// WLIFE-02 (PS7): a web monitor that stops takes no session: a choice,
    /// a Take control, the opening of a page on a session and the tap on
    /// a notification of one that it had
    /// not come to are not done, nor is
    /// what the web view asked after them, which was made for that
    /// session. What it typed before them is.
    #[test]
    fn wlife_02_no_session_is_taken_once_the_web_monitor_stops() {
        let take = Ask::Request(Request::OfSelected(Act::TakeControl, SESSION.to_owned()));
        let (opens, taps) = (Ask::Opens(OTHER.to_owned()), Ask::Taps(OTHER.to_owned()));
        for taking in [
            select(OTHER),
            Ask::Request(Request::Jump),
            take,
            opens,
            taps,
        ] {
            assert_eq!(
                last([keys(1, "a"), taking, keys(1, "b")]),
                ["Keys 1 a: Viewed true Some((80, 24))"]
            );
        }
    }

    /// WSEL-11, WLIFE-02: a web monitor that stops begins no Delete, whose
    /// end it would not see. What the web view typed after it is for the
    /// session it shows, and still goes there.
    #[test]
    fn wsel_11_no_delete_is_begun_once_the_web_monitor_stops() {
        let delete = Ask::Request(Request::Listed(Listed::Delete(Delete {
            session: OTHER.to_owned(),
            offer: Offered::Terminate,
        })));
        assert_eq!(
            last([keys(1, "a"), delete, keys(1, "b")]),
            [
                "Keys 1 a: Viewed true Some((80, 24))",
                "Keys 1 b: Viewed true Some((80, 24))",
            ]
        );
    }

    /// WLIFE-02 (PS7), with the monitor library itself: a save that was
    /// asked for before the stop is handed over and has its answer.
    #[test]
    fn wlife_02_a_save_before_the_stop_is_handed_over() {
        let (_folder, monitor) = monitor(uncertain);
        let mut sessions = Stepped::new(monitor);
        let exchange = Exchange::default();
        let line = exchange.line(VIEWED);
        let mut views = Viewers::new(4096);
        give_up::wait_for("the session to be listed", || {
            views.turn(&mut sessions, &exchange);
            (!sessions.monitor.rows().is_empty()).then_some(())
        });
        line.ask(save(LOCAL));
        exchange.stops();
        hands_over(&mut sessions, &mut views, &exchange, Duration::ZERO);
        let answers: Vec<_> = sessions.saved().into_iter().map(|(_, one)| one).collect();
        let [Err(refused)] = answers.as_slice() else {
            panic!("{answers:?}");
        };
        assert_eq!(refused.code, Code::Unavailable);
        assert!(!sessions.owes());
        // One whose answer has not come is owed.
        let holder = sessions.join();
        let id = sessions.monitor.rows()[0].id.clone();
        let change = Change::new(Some(None), None, None).unwrap();
        sessions.saves.awaits(holder, id, change);
        assert!(sessions.owes());
    }

    /// A clock that is a second later at each reading.
    struct Passing {
        began: Instant,
        read: Cell<u32>,
    }

    impl Clock for Passing {
        fn now(&self) -> Instant {
            let read = self.read.get();
            self.read.set(read + 1);
            self.began + Duration::from_secs(1) * read
        }

        fn wall(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH
        }
    }

    /// How many steps are made, and how many pauses, when something is
    /// owed after each of the first `owed` steps and 3 seconds are given.
    fn stepped(owed: u32) -> (u32, u32) {
        let clock = Passing {
            began: climon2_platform::clock::epoch(),
            read: Cell::default(),
        };
        let (mut steps, mut pauses) = (0, 0);
        let step = || {
            steps += 1;
            steps <= owed
        };
        settled(step, &clock, Duration::from_secs(3), || pauses += 1);
        (steps, pauses)
    }

    /// WLIFE-02 (PS4): the monitor is stepped until nothing is owed, once
    /// at least, and for the time that is given at most: a session that
    /// takes nothing holds the stop up no longer.
    #[test]
    fn wlife_02_the_monitor_is_stepped_until_nothing_is_owed_or_the_time_is_over() {
        assert_eq!(stepped(0), (1, 0));
        assert_eq!(stepped(2), (3, 2));
        assert_eq!(stepped(100), (3, 2), "not at the third second");
    }
}
