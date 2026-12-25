//! Where a page goes that its user opens or reloads (#1370; resolution
//! #239, item 5; #1137): to the session that its paired browser showed
//! last, which the loop that serves the browsers remembers and names here
//! ([`crate::showing::Ask::Opens`]).
//!
//! - It takes the session from another web view, as a choice does, and
//!   never from another client: a session that somebody else controls
//!   shows the take control screen. Which of the two holds is the monitor
//!   library's to say (`climon2_monitor`, `Choice::Reopen`).
//! - A session that has ended, is being deleted or is not listed is not
//!   gone to: the web
//!   view then shows none, and is told nothing of it. One that ended stays
//!   so while it is listed with its history (`super::history`), which a
//!   user reads by choosing it.
//! - A page that a tap on a notification opened goes to that
//!   notification's session, which the loop names too
//!   ([`crate::showing::Ask::Taps`]; #1424; resolution #927, item 26). The
//!   tap is its user's choice, as a tap on a toast is: the session is
//!   chosen as `session_select` chooses it, taken, and shown with its
//!   history when it has ended. Nobody is answered, and a session that is
//!   not listed is not gone to. The notification itself proves nothing:
//!   only a web view that signed in comes here.
//! - A web monitor that has just started may not have found the session
//!   yet. The page goes to it once the monitor's first look for sessions
//!   is over, unless its user chose a session meanwhile, or the user of
//!   another web view chose that one.
use super::{
    View,
    library::{SessionAt, SessionState},
    reference,
    viewers::{Sessions, Viewers},
};
use crate::showing::Viewing;

/// The session of `rows` with the reference `session` that a page can go
/// to: one that has not ended and is not being deleted.
pub(super) fn going(rows: Vec<View>, session: &str) -> Option<SessionAt> {
    let mut rows = rows.into_iter();
    let row = rows.find(|row| reference(&row.id) == session)?;
    match row.state {
        SessionState::Succeeded | SessionState::FailedExit | SessionState::FailedSignal => None,
        SessionState::Terminating | SessionState::Removing => None,
        _ => Some(row.id),
    }
}

impl<H: Copy + Eq> Viewers<H> {
    /// The user of the web view `view` opened its page, which is to go to
    /// `session`.
    pub(super) fn opens(&mut self, view: Viewing, session: String) {
        if let Some(viewer) = self.views.get_mut(&view) {
            viewer.opening = Some(session);
        }
    }

    /// The page of the web view `view`, the library's `holder`, goes to
    /// the session it is still to go to, if there is one and it is known
    /// whether it can. That is done once.
    pub(super) fn goes<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        sessions: &mut S,
    ) {
        let opening = self
            .views
            .get(&view)
            .and_then(|viewer| viewer.opening.clone());
        let gone = opening.is_some_and(|session| sessions.reopen(holder, &session, self));
        if let Some(viewer) = self.views.get_mut(&view) {
            viewer.opening.take_if(|_| gone);
        }
    }
}

#[cfg(test)]
mod tests {
    // WSEL-03 of the web monitor acceptance documents, in the crate,
    // against a monitor library that the test plays and against a monitor
    // of a home of the test's own. Each expectation is written from that
    // row, from resolutions #239 (items 5 and 9) and #1137, and from the
    // web view protocol's Hello section. Who a session is taken from is the
    // library's to decide, and is proved in its own crate.
    use super::super::{
        library::HolderId,
        stepped::Stepped,
        tests::{LOCAL, monitor, uncertain},
        viewers::{
            Standing,
            tests::{BUDGET, OTHER, SESSION, SIZE, Shown, controlled, restored, selection, show},
        },
    };
    use super::*;
    use crate::{
        asked::Code,
        showing::{Ask, Exchange, Request, Said, tests::VIEWED},
    };
    use climon2_test_term::give_up;

    fn opens(session: &str) -> Ask {
        Ask::Opens(session.to_owned())
    }

    fn select(session: &str) -> Ask {
        Ask::Request(Request::Select(session.to_owned()))
    }

    /// A session that another client controls.
    fn elsewhere(session: &str) -> Standing {
        Standing {
            session: Some(session.to_owned()),
            view: "placeholder",
            control: Some("not_controlling"),
            message: Some("This session is not controlled here.".to_owned()),
            period: None,
            restoring: false,
        }
    }

    /// WSEL-03: the page goes to the session it is to go to, once, and is
    /// told its `selection` and sent a `show` as after a choice of its
    /// own. The web view that the session was taken from has no picture
    /// of it any more.
    #[test]
    fn wsel_03_a_page_goes_to_its_session_and_is_shown_it() {
        let mut shown = Shown::painted();
        let second = shown.exchange.line(VIEWED);
        second.ask(opens(SESSION));
        let pass = vec![(1, elsewhere(SESSION)), (2, controlled(SESSION, (1, 1)))];
        shown.played.passes.push_back(pass);
        shown.played.restores.insert(2, restored(SIZE, b"second"));
        shown.turn();
        let asked = shown.played.asked();
        assert_eq!(
            asked,
            [
                "join 2",
                "resize 2: Undrawn true Some((80, 24))",
                "reopen 2 0b7c",
                &format!("restoration 2 {BUDGET}"),
            ]
        );
        assert_eq!(selection(&shown.line)["view"], "placeholder");
        assert_eq!(selection(&second)["session"], SESSION);
        assert_eq!(selection(&second)["view"], "live");
        let Some(Said::Show { message, .. }) = second.next(usize::MAX) else {
            panic!("no show");
        };
        assert_eq!(message, show(1, SESSION, SIZE));
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0], "it goes there once");
    }

    /// WPUSH-09 (N26): a tap on a notification chooses its session as a
    /// choice of its user does, so the web view is told its `selection`
    /// and sent a `show`. It was no request, and has no answer.
    #[test]
    fn wpush_09_a_tap_chooses_its_session_as_a_choice_does_and_has_no_answer() {
        let mut shown = Shown::new();
        assert_eq!(
            shown.asks([Ask::Taps(SESSION.to_owned())]),
            ["select 1 0b7c"]
        );
        assert_eq!(shown.line.answer(), None, "it was no request");
        shown.stands(SESSION, (1, 1), SIZE, "restored");
        shown.turn();
        assert_eq!(shown.played.asked(), [format!("restoration 1 {BUDGET}")]);
        assert_eq!(selection(&shown.line)["session"], SESSION);
        assert_eq!(
            shown.said(),
            [show(1, SESSION, SIZE), "restored".to_owned()]
        );
    }

    /// WPUSH-09 (N27): a tap on a notification of a session that is gone
    /// goes nowhere: the web view shows what it showed, nobody is
    /// answered, and nothing is asked for.
    #[test]
    fn wpush_09_a_tap_for_a_session_that_is_gone_goes_nowhere() {
        let mut shown = Shown::painted();
        shown.played.refuses = Some(Code::Gone);
        assert_eq!(shown.asks([Ask::Taps(OTHER.to_owned())]), ["select 1 0b7d"]);
        assert_eq!(shown.line.answer(), None, "it was no request");
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(selection(&shown.line)["session"], SESSION);
        assert_eq!(shown.said(), [""; 0]);
    }

    /// WPUSH-09 (N26-27), with the monitor library itself: a tap for a
    /// session that is listed has it selected, and one for a session that
    /// is not listed selects nothing. Neither is answered.
    #[test]
    fn wpush_09_a_tap_goes_to_a_listed_session_and_to_none_that_is_not_listed() {
        for (session, selected) in [(LOCAL, true), (SESSION, false)] {
            let (_folder, monitor) = monitor(uncertain);
            let mut stepped = Stepped::new(monitor);
            let mut views = Viewers::<HolderId>::new(BUDGET);
            let exchange = Exchange::default();
            give_up::wait_for("the first look for sessions to end", || {
                views.turn(&mut stepped, &exchange);
                stepped.monitor.starting().is_none().then_some(())
            });
            let line = exchange.line(VIEWED);
            line.ask(Ask::Taps(session.to_owned()));
            views.turn(&mut stepped, &exchange);
            let told = selection(&line);
            assert_eq!(told["session"] == LOCAL, selected, "{told}");
            assert_eq!(told["view"] == "none", !selected, "{told}");
            assert_eq!(line.answer(), None, "it was no request");
        }
    }

    /// WSEL-03: a session that another client controls is not asked for:
    /// the page shows the take control screen, then and later, until its
    /// user takes control.
    #[test]
    fn wsel_03_a_page_takes_its_session_from_no_other_client() {
        let mut shown = Shown::new();
        let pass = vec![(1, elsewhere(SESSION))];
        shown.played.passes.push_back(pass);
        assert_eq!(shown.asks([opens(SESSION)]), ["reopen 1 0b7c"]);
        assert_eq!(selection(&shown.line)["view"], "placeholder");
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0], "no control is taken");
        assert_eq!(shown.line.answer(), None, "it was no request");
    }

    /// While the monitor still looks for its sessions the page waits, and
    /// goes to its session once that is over. A choice made meanwhile
    /// comes first: its own user's of any session, and another web view's
    /// user's of that session, but not of another one.
    #[test]
    fn wsel_03_a_page_waits_for_its_session_until_somebody_chooses() {
        for (chooses, session, goes) in [
            (None, OTHER, true),
            (Some(1), OTHER, false),
            (Some(2), SESSION, false),
            (Some(2), OTHER, true),
        ] {
            let mut shown = Shown::new();
            let second = shown.exchange.line(VIEWED);
            shown.played.looks = true;
            shown.line.ask(opens(SESSION));
            shown.turn();
            let asked = shown.played.asked();
            assert_eq!(asked.last().unwrap(), "reopen 1 0b7c");
            shown.turn();
            assert_eq!(shown.played.asked(), ["reopen 1 0b7c"], "asked again");
            assert_eq!(selection(&shown.line)["view"], "none");

            match chooses {
                Some(1) => shown.line.ask(select(session)),
                Some(_) => second.ask(select(session)),
                None => {}
            }
            shown.played.looks = false;
            shown.turn();
            let asked = shown.played.asked();
            let went = asked.contains(&"reopen 1 0b7c".to_owned());
            assert_eq!(went, goes, "{chooses:?} {session}: {asked:?}");
            shown.turn();
            assert_eq!(shown.played.asked(), [""; 0]);
        }
    }

    /// A page can go to a session that is listed, has not ended and is not
    /// being deleted (WSEL-11), whatever else it does.
    #[test]
    fn wsel_03_a_session_that_ended_or_is_not_listed_is_not_gone_to() {
        let id = SessionAt::local(LOCAL.parse().unwrap());
        for state in SessionState::ALL {
            let row = || View {
                id: id.clone(),
                status: String::new(),
                state,
                machine: None,
                label: String::new(),
                since: std::time::UNIX_EPOCH,
                annotations: Default::default(),
            };
            let ended = [
                SessionState::Succeeded,
                SessionState::FailedExit,
                SessionState::FailedSignal,
                SessionState::Terminating,
                SessionState::Removing,
            ];
            let to = (!ended.contains(&state)).then(|| id.clone());
            assert_eq!(going(vec![row()], LOCAL), to, "{state:?}");
            assert_eq!(going(vec![row()], SESSION), None);
        }
    }

    /// With the monitor library itself: nothing is decided before its
    /// first look for sessions is over. Then the web view has the session
    /// selected, or none when it is not listed, and hears of no error.
    #[test]
    fn wsel_03_a_page_goes_to_a_listed_session_once_the_monitor_has_looked() {
        for (session, selected) in [(LOCAL, true), (SESSION, false)] {
            let (_folder, monitor) = monitor(uncertain);
            let mut stepped = Stepped::new(monitor);
            let mut views = Viewers::<HolderId>::new(BUDGET);
            let exchange = Exchange::default();
            assert!(stepped.monitor.starting().is_some());
            assert!(!stepped.reopen(HolderId::SOLE, session, &views));
            let line = exchange.line(VIEWED);
            line.ask(opens(session));
            give_up::wait_for("the first look for sessions to end", || {
                views.turn(&mut stepped, &exchange);
                stepped.monitor.starting().is_none().then_some(())
            });
            views.turn(&mut stepped, &exchange);
            let told = selection(&line);
            assert_eq!(told["session"] == LOCAL, selected, "{told}");
            assert_eq!(told["view"] == "none", !selected, "{told}");
            // It is decided then, also for a session that is not listed.
            assert!(stepped.reopen(HolderId::SOLE, session, &views));
        }
    }
}
