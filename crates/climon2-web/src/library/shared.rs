//! Web views share the sessions (#1368; resolution #239, items 3, 4, 8 and
//! 9; #1137): one web view at a time shows a session and drives it, the
//! holding web view, and any other that selected it shows the take control
//! screen, with nothing of the session.
//!
//! The monitor library decides who holds a session
//! (`climon2_monitor`, `monitor/sharing.rs`): a choice of the user's, in
//! whichever web view, takes it from the web view that holds it. This
//! module is the web monitor's part of the take control screen, the
//! request its button sends, and of a return to the session, which
//! acknowledges its attention (`climon2_monitor`, `monitor/attending.rs`).
//! What follows from a session passing to another web view is in
//! [`super::viewers`]: the web view that lost it lets go of its screen
//! before anything else is judged or handed on, so it is sent no byte more
//! and nothing it typed reaches a session.
use super::viewers::{Sessions, Viewers};
use crate::{
    asked::{Answer, Code, Refusal},
    showing::{Act, Exchange, Viewing},
};

impl<H: Copy + Eq> Viewers<H> {
    /// The user of the web view `view`, the library's `holder`, asked `act`
    /// of `session`. When that is the session the web view selected, the
    /// library is asked. For any other the request was made on a screen
    /// that is there no longer: it is not available, and nothing changes.
    ///
    /// The library takes control only where the web view shows the take
    /// control screen, so asking again changes nothing. It acknowledges the
    /// session's attention, once it is viewed, only where the web view
    /// shows the session, so nothing comes of that on the take control
    /// screen.
    pub(super) fn acts<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        act: Act,
        session: &str,
        sessions: &mut S,
        exchange: &Exchange,
    ) -> Answer {
        let selected = sessions.standing(holder).session;
        if selected.as_deref() != Some(session) {
            return Err(Refusal {
                code: Code::Unavailable,
                text: None,
            });
        }
        match act {
            Act::TakeControl => {
                sessions.take(holder, self);
                self.outranks(view, session);
            }
            Act::Acknowledge => sessions.acknowledge(holder, self),
            Act::Copy => return self.copies(view, holder, session, sessions, exchange),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    // Contract tests of the arbitration between web views: WSEL-01 and
    // WSEL-09 of the web monitor acceptance documents, in the crate,
    // against a monitor library that the test plays. Each expectation is
    // written from resolution #239 (items 3, 4 and 8), #1137 and the web
    // view protocol's pages for `selection`, `session_select` and
    // `session_take_control`. Who holds a session is the library's to
    // decide, and is proved in its own crate.
    use super::super::viewers::{
        Heard, Standing,
        tests::{BUDGET, OTHER, SESSION, SIZE, Shown, controlled, keys, pointer, restored, show},
    };
    use super::*;
    use crate::showing::{Ask, Drew, LIVE_MOST, Line, Presence, Request, Said, tests::VIEWED};
    use serde_json::{Value, json};

    const ELSEWHERE: &str = "This session is being viewed elsewhere.";

    /// A session that another web view took from this one.
    fn lost(session: &str) -> Standing {
        Standing {
            session: Some(session.to_owned()),
            view: "placeholder",
            control: Some("not_controlling"),
            message: Some(ELSEWHERE.to_owned()),
            period: None,
            restoring: false,
        }
    }

    fn live(bytes: &str) -> Heard {
        Heard::Bytes(SESSION.to_owned(), bytes.into())
    }

    fn unavailable() -> Answer {
        Err(Refusal {
            code: Code::Unavailable,
            text: None,
        })
    }

    /// The `selection` of a web view that lost [`SESSION`] to another.
    fn taken() -> Value {
        json!({
            "type": "selection", "session": SESSION, "view": "placeholder",
            "control": "not_controlling", "message": ELSEWHERE, "older_omitted": false,
        })
    }

    fn told(line: &Line) -> Value {
        serde_json::from_str(&line.selection()).unwrap()
    }

    /// Everything that waits for `line` of its session, as text.
    fn said(line: &Line) -> Vec<String> {
        let said = std::iter::from_fn(|| line.next(usize::MAX));
        said.map(|said| match said {
            Said::Show { message, .. } => message,
            Said::Bytes(bytes) => String::from_utf8(bytes).unwrap(),
        })
        .collect()
    }

    /// The session passes at the next choice or take: `from` loses it and
    /// `to` controls it, in the control period it was in, and is restored
    /// to `bytes`.
    fn passes(shown: &mut Shown, from: u32, to: u32, bytes: &str) {
        let pass = vec![(from, lost(SESSION)), (to, controlled(SESSION, (1, 1)))];
        shown.played.passes.push_back(pass);
        shown
            .played
            .restores
            .insert(to, restored(SIZE, bytes.as_bytes()));
    }

    /// Two web views. The second, the library's holder 2, chose
    /// [`SESSION`] and drew it whole: it is the holding web view. The
    /// first chose nothing.
    fn held_by_the_second() -> (Shown, Line) {
        let mut shown = Shown::new();
        let second = shown.exchange.line(VIEWED);
        second.ask(Ask::Request(Request::Select(SESSION.to_owned())));
        shown.played.stands.insert(2, controlled(SESSION, (1, 1)));
        shown.played.restores.insert(2, restored(SIZE, b"restored"));
        shown.turn();
        assert_eq!(said(&second), [show(1, SESSION, SIZE), "restored".into()]);
        second.ask(Ask::Drew(Drew::Whole(1)));
        shown.turn();
        shown.played.asked();
        assert_eq!(second.answer(), Some(Ok(())));
        (shown, second)
    }

    /// WSEL-01 (H3, H4, H8): a web view's user chooses the session that
    /// another web view holds. The choice is answered without an error
    /// and brings its `show`. The web view that lost the session is told
    /// the take control screen, and is sent nothing more of the session:
    /// not what still waited for it, and not what the session wrote
    /// since. What the session writes from then on is the new holder's.
    #[test]
    fn wsel_01_a_web_view_that_lost_its_session_is_sent_nothing_more_of_it() {
        let mut shown = Shown::painted();
        let second = shown.exchange.line(VIEWED);
        shown.played.heard.push(live("waits"));
        shown.turn();
        shown.played.asked();

        second.ask(Ask::Request(Request::Select(SESSION.to_owned())));
        passes(&mut shown, 1, 2, "all of it");
        shown.played.heard.push(live("after"));
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            ["select 2 0b7c", &format!("restoration 2 {BUDGET}")]
        );
        assert_eq!(second.answer(), Some(Ok(())));
        assert_eq!(shown.said(), [""; 0], "nothing of the session");
        assert_eq!(told(&shown.line), taken());
        assert_eq!(said(&second), [show(1, SESSION, SIZE), "all of it".into()]);
        assert_eq!(told(&second)["view"], "live");

        shown.played.heard.push(live("more"));
        shown.turn();
        assert_eq!(shown.said(), [""; 0]);
        assert_eq!(said(&second), ["more"]);
        // Nothing takes it back: the web view that lost it asks nothing.
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
    }

    /// WSEL-01: a web view whose session is lost by no request of a web
    /// view, as when another client takes it, lets go of its screen before
    /// it is handed what the session said in that turn.
    #[test]
    fn wsel_01_a_lost_session_is_let_go_of_before_its_bytes_are_handed_on() {
        let mut shown = Shown::painted();
        shown.played.heard.push(live("waits"));
        shown.turn();
        shown.played.stands.insert(1, lost(SESSION));
        shown.played.heard.push(live("after"));
        shown.turn();
        assert_eq!(shown.said(), [""; 0]);
        assert_eq!(told(&shown.line), taken());
    }

    /// WSEL-09 (H8): what the web view that lost a session typed reaches
    /// no session, from the turn in which it lost it: keys and a mouse
    /// report made on the picture it had, then and later. The web view
    /// that took it types once it has drawn its own picture.
    #[test]
    fn wsel_09_input_of_a_web_view_that_lost_its_session_reaches_no_session() {
        let (mut shown, second) = held_by_the_second();
        second.ask(keys(1, "held"));
        shown.turn();
        assert_eq!(shown.played.asked().len(), 1, "it drives its session");

        // In one turn: the first web view takes it, and the second types.
        shown
            .line
            .ask(Ask::Request(Request::Select(SESSION.to_owned())));
        passes(&mut shown, 2, 1, "mine");
        second.ask(keys(1, "late"));
        second.ask(pointer(1, "late"));
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            ["select 1 0b7c", &format!("restoration 1 {BUDGET}")]
        );
        let seen = shown.played.seen.len();
        second.ask(keys(1, "later"));
        second.ask(Ask::Drew(Drew::Whole(1)));
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(shown.played.seen.len(), seen, "it has drawn no picture");
        let presences: Vec<_> = shown
            .views
            .views
            .values()
            .map(|view| view.presence())
            .collect();
        assert_eq!(presences, [Presence::Undrawn, Presence::Undrawn]);

        assert_eq!(shown.said(), [show(1, SESSION, SIZE), "mine".into()]);
        assert_eq!(
            shown
                .asks([Ask::Drew(Drew::Whole(1)), keys(1, "now")])
                .len(),
            1
        );
    }

    /// WSEL-09 with WTERM-06: when a session could not take some of its
    /// input, only the web view that shows it is told `input_discarded`.
    /// One that has the session selected and shows the take control screen
    /// typed nothing that could be lost, and is told nothing.
    #[test]
    fn wsel_09_only_the_web_view_that_shows_a_session_hears_that_input_was_lost() {
        let (mut shown, second) = held_by_the_second();
        shown
            .line
            .ask(Ask::Request(Request::Select(SESSION.to_owned())));
        passes(&mut shown, 2, 1, "mine");
        shown.turn();
        shown.played.asked();
        assert_eq!(shown.asks([Ask::Drew(Drew::Whole(1))]), [""; 0]);
        assert_eq!(told(&second), taken());

        shown.played.heard.push(Heard::Unsent(SESSION.to_owned()));
        shown.turn();
        assert_eq!(second.discarded(), None, "it shows the take control screen");
        assert_eq!(shown.line.discarded(), Some(()));
        assert_eq!(shown.line.discarded(), None);

        shown.played.asked();
        for session in [OTHER, SESSION] {
            let doubt = Heard::Unconfirmed(session.to_owned());
            shown.played.heard.push(doubt);
        }
        shown.turn();
        let first = format!("doubts 1 {SESSION}");
        assert_eq!(shown.played.asked(), [first], "the one that typed says it");
    }

    /// WSEL-09: `session_take_control` asks the library to take control
    /// for the session that the web view selected, and is answered without
    /// an error. For any other session, and with none selected, it is not
    /// available and the library is asked nothing.
    #[test]
    fn wsel_09_take_control_is_asked_for_the_selected_session_alone() {
        let mut shown = Shown::new();
        let takes = |session: &str| {
            [Ask::Request(Request::OfSelected(
                Act::TakeControl,
                session.to_owned(),
            ))]
        };
        assert_eq!(shown.asks(takes(SESSION)), [""; 0]);
        assert_eq!(shown.line.answer(), Some(unavailable()));
        shown.played.stands.insert(1, lost(SESSION));
        assert_eq!(shown.asks(takes(OTHER)), [""; 0]);
        assert_eq!(shown.line.answer(), Some(unavailable()));
        assert_eq!(shown.line.answer(), None);

        passes(&mut shown, 2, 1, "back");
        assert_eq!(
            shown.asks(takes(SESSION)),
            ["take 1", &format!("restoration 1 {BUDGET}")]
        );
        assert_eq!(shown.line.answer(), Some(Ok(())));
        assert_eq!(shown.said(), [show(1, SESSION, SIZE), "back".into()]);
    }

    /// WSEL-07 (H12): `session_acknowledge` asks the library to acknowledge
    /// the attention of the session that the web view selected, and is
    /// answered without an error. For any other session, and with none
    /// selected, it is not available and the library is asked nothing.
    #[test]
    fn wsel_07_attention_is_acknowledged_for_the_selected_session_alone() {
        let back = |session: &str| {
            [Ask::Request(Request::OfSelected(
                Act::Acknowledge,
                session.to_owned(),
            ))]
        };
        let mut none = Shown::new();
        assert_eq!(none.asks(back(SESSION)), [""; 0]);
        assert_eq!(none.line.answer(), Some(unavailable()));
        let mut shown = Shown::painted();
        assert_eq!(shown.asks(back(OTHER)), [""; 0]);
        assert_eq!(shown.line.answer(), Some(unavailable()));
        let asked = "acknowledge 1: Viewed true Some((80, 24))";
        assert_eq!(shown.asks(back(SESSION)), [asked]);
        assert_eq!(shown.line.answer(), Some(Ok(())));
        assert_eq!(shown.line.answer(), None);
    }

    /// WSEL-09: a take that changes nothing, as when the session is held
    /// elsewhere again before this web view could be told. The request has
    /// its one answer, and the `selection` is word for word the one from
    /// before: a web view is told a `selection` only when it changed, so
    /// the answer is all that says the request is over.
    #[test]
    fn wsel_09_a_take_that_changes_nothing_has_its_answer_and_no_new_selection() {
        let mut shown = Shown::new();
        shown.played.stands.insert(1, lost(SESSION));
        shown.turn();
        let before = shown.line.selection();
        assert_eq!(told(&shown.line), taken());

        let takes = [Ask::Request(Request::OfSelected(
            Act::TakeControl,
            SESSION.to_owned(),
        ))];
        assert_eq!(shown.asks(takes), ["take 1"]);
        assert_eq!(shown.line.answer(), Some(Ok(())));
        assert_eq!(shown.line.answer(), None);
        shown.turn();
        assert_eq!(shown.line.selection(), before);
        assert_eq!(shown.said(), [""; 0]);
    }

    /// WSEL-09: two web views take a session from each other within one
    /// turn. Each take is done once, in the order asked, and the last one
    /// wins: the web view that has it back draws a new `show`, and input
    /// made on its picture from before reaches no session.
    #[test]
    fn wsel_09_two_web_views_take_a_session_from_each_other_in_one_turn() {
        let (mut shown, second) = held_by_the_second();
        shown
            .line
            .ask(Ask::Request(Request::Select(SESSION.to_owned())));
        passes(&mut shown, 2, 1, "first");
        second.ask(Ask::Request(Request::OfSelected(
            Act::TakeControl,
            SESSION.to_owned(),
        )));
        passes(&mut shown, 1, 2, "second");
        second.ask(keys(1, "old"));
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            [
                "select 1 0b7c",
                "take 2",
                &format!("restoration 2 {BUDGET}")
            ]
        );
        assert_eq!(shown.said(), [""; 0]);
        assert_eq!(told(&shown.line), taken());
        assert_eq!(said(&second), [show(2, SESSION, SIZE), "second".into()]);
        for _ in 0..3 {
            shown.turn();
        }
        assert_eq!(shown.played.asked(), [""; 0], "neither takes it again");
    }

    /// WSEL-09: a choice that still waits to take its session, which was
    /// not connected when it was made, is over once another web view's
    /// user chooses that session or asks for control of it: the last
    /// choice is the one that takes it. A choice that waits for another
    /// session is not touched.
    #[test]
    fn wsel_09_a_later_choice_ends_one_that_still_waited_for_the_session() {
        let waiting = |session: &str| Standing {
            view: "empty",
            control: None,
            message: Some("Starting".to_owned()),
            ..lost(session)
        };
        let unheld = |session: &str| Standing {
            message: None,
            ..lost(session)
        };
        for takes in [false, true] {
            let mut shown = Shown::new();
            let second = shown.exchange.line(VIEWED);
            let third = shown.exchange.line(VIEWED);
            for (holder, session) in [(1, SESSION), (2, SESSION), (3, OTHER)] {
                shown.played.stands.insert(holder, waiting(session));
            }
            shown
                .line
                .ask(Ask::Request(Request::Select(SESSION.to_owned())));
            third.ask(Ask::Request(Request::Select(OTHER.to_owned())));
            shown.turn();
            if takes {
                second.ask(Ask::Request(Request::OfSelected(
                    Act::TakeControl,
                    SESSION.to_owned(),
                )));
            } else {
                second.ask(Ask::Request(Request::Select(SESSION.to_owned())));
            }
            shown.turn();
            shown.played.asked();
            // The sessions connect: each shows the placeholder.
            for (holder, session) in [(1, SESSION), (2, SESSION), (3, OTHER)] {
                shown.played.stands.insert(holder, unheld(session));
            }
            shown.turn();
            let expected: &[&str] = if takes {
                &["take 3"]
            } else {
                &["take 2", "take 3"]
            };
            assert_eq!(shown.played.asked(), expected, "takes: {takes}");
        }
    }

    /// WSEL-09: a choice that got its session is over at once. When the
    /// session is lost again later in the same turn, as to another client,
    /// the web view does not take it back by that choice.
    #[test]
    fn wsel_09_a_choice_that_got_its_session_takes_nothing_back() {
        let mut shown = Shown::new();
        shown
            .line
            .ask(Ask::Request(Request::Select(SESSION.to_owned())));
        let got = vec![(1, controlled(SESSION, (1, 1)))];
        shown.played.passes.push_back(got);
        shown.played.steps.push((1, lost(SESSION)));
        shown.turn();
        assert_eq!(shown.played.asked(), ["select 1 0b7c"]);
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(told(&shown.line), taken());
    }

    /// WSEL-01 with a full queue: a web view that fell behind loses its
    /// session. While it is behind and holds the session its keys reach
    /// it (owner's decision, 2026-12-24); from the moment another web view
    /// has the session they reach none, whatever picture they name. When it
    /// acknowledges again it is sent nothing of the session, and is told
    /// the take control screen. A restoration of the session that is
    /// superseded for the web view that holds it brings that one its new
    /// `show`, and the one that lost it none.
    #[test]
    fn wsel_01_a_web_view_that_is_behind_loses_its_session_and_is_sent_nothing() {
        let (mut shown, second) = held_by_the_second();
        let much = Heard::Bytes(SESSION.to_owned(), vec![b'x'; LIVE_MOST + 1]);
        shown.played.heard.push(much);
        shown.turn();
        second.ask(keys(1, "behind"));
        shown.turn();
        assert_eq!(shown.played.asked().len(), 1, "keys of one that is behind");

        shown
            .line
            .ask(Ask::Request(Request::Select(SESSION.to_owned())));
        passes(&mut shown, 2, 1, "mine");
        second.ask(keys(1, "late"));
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            ["select 1 0b7c", &format!("restoration 1 {BUDGET}")]
        );
        second.ask(keys(1, "later"));
        second.resumes();
        shown.played.heard.push(live("after"));
        shown.turn();
        second.ask(keys(1, "last"));
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(said(&second), [""; 0]);
        assert_eq!(told(&second), taken());
        assert_eq!(
            shown.said(),
            [show(1, SESSION, SIZE), "mine".into(), "after".into()]
        );

        // Superseded for the holder: its `show`, and none for the other.
        shown.played.restores.insert(1, restored(SIZE, b"again"));
        assert_eq!(
            shown.superseded(SESSION),
            [format!("restoration 1 {BUDGET}")]
        );
        shown.turn();
        assert_eq!(shown.said(), [show(2, SESSION, SIZE), "again".into()]);
        second.ask(keys(1, "still"));
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(said(&second), [""; 0]);
        assert_eq!(told(&second), taken());
    }
}
