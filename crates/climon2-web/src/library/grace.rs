//! The grace of a web view whose connection was lost (#1369; ADR 0019;
//! resolution #238, item 11; #915, item 8; #239, item 7).
//!
//! The loop that serves the browsers keeps the line of such a web view
//! for 15 seconds on the web monitor's clock (`views::lingering`), and
//! says here that the web view is away. Until the line goes, its holder
//! stays one of the library's, so this web monitor still controls the
//! session it holds. Nothing reaches that session meanwhile:
//!
//! - The web view has no picture and reports nothing: for the library
//!   its session is covered, not focused and has no size, so it is not
//!   viewed and takes no input and no change of size.
//! - What the web view had under way is ended as when another web view
//!   takes the session (`Sessions::lapse`): a paste is cut, and keys that
//!   waited are forgotten. A choice that still waited to take a session
//!   is over. None of it is done later, whichever way the grace ends.
//!
//! The grace is for a session that the web view holds. A holder that
//! holds none, or holds its session no longer because another web view's
//! user chose it or another client took control, parts at once: there is
//! nothing to keep. When the line goes the holder parts, and the library
//! gives the session to the web view that held it before and still has
//! it selected, or yields it (`climon2_monitor`, `monitor/succession.rs`).
//! That web view is told its `selection` and sent a `show`, as after a
//! choice of its own, by the same turn that tells every web view how its
//! session stands.
//!
//! A web view that reads what was kept of a session (`history`) holds
//! nothing, but lingers as the others do: one that held the session as it
//! was lost has it back when it is connected again within the 15 seconds.
//! It is one of the library's readers for that long at most.
//!
//! A page that connects again within the 15 seconds gets the holder of its
//! web view that is away, and with it the session (`resuming`, #1388).
//!
//! A web view that was closed by the web monitor, for a revoked pairing
//! or for what the protocol does not allow, has no grace: its line goes
//! at once, and its holder parts in the same turn.
use super::viewers::{Sessions, Standing, Viewer, Viewers};
use crate::showing::{Exchange, Presence, Report, Viewing};

/// What a web view that is away reports: nothing of it is seen.
const AWAY: Report = Report {
    presence: Presence::Covered,
    focused: false,
    size: None,
    visible: false,
};

/// Whether a holder whose session `stands` so holds a session: it
/// selected one, and shows more of it than the take control screen.
fn holds(standing: &Standing) -> bool {
    standing.session.is_some() && standing.view != "placeholder"
}

impl<H> Viewer<H> {
    /// Its connection was lost: it has no picture, reports nothing, and a
    /// choice of its user's that waited is over. Whether that is new.
    fn leaves(&mut self) -> bool {
        let new = !self.away;
        self.away = true;
        self.report = AWAY;
        self.screen = None;
        self.choosing = None;
        new
    }
}

impl<H: Copy + Eq> Viewers<H> {
    /// The web view `view`, the library's `holder`, is away. The first
    /// time, what it had under way is ended. Whether its holder is kept:
    /// only while it holds a session.
    pub(super) fn lingers<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        sessions: &mut S,
    ) -> bool {
        if self.change(view, Viewer::leaves) {
            sessions.lapse(holder);
        }
        holds(&sessions.standing(holder))
    }

    /// The web view `view`, the library's `holder`, is gone: its holder
    /// parts, and nothing is kept for it but which page it was
    /// (`resuming`). The session it held may have gone back to another web
    /// view by that, so the library hears the sizes of the web views that
    /// are left anew: the session has the size of the web view that holds
    /// it now.
    pub(super) fn parts<S: Sessions<Holder = H>>(
        &mut self,
        view: Viewing,
        holder: H,
        sessions: &mut S,
        exchange: &Exchange,
    ) {
        if let Some(viewer) = self.views.remove(&view) {
            self.gone(view, viewer);
        }
        sessions.part(holder);
        exchange.forget(view);
        let left = self.views.values().next().map(|viewer| viewer.holder);
        if let Some(left) = left {
            sessions.resize(left, self);
        }
    }
}

#[cfg(test)]
mod tests {
    // WSEL-04, WSEL-05 and WSEL-06 of the web monitor acceptance
    // documents, in the crate, against a monitor library that the test
    // plays. Each expectation is written from those rows, from ADR 0019,
    // resolution #238 (items 10 and 11), #915 (item 8), #239 (item 7)
    // and #1137. When the grace ends is the loop's to say
    // (`views::lingering`), and who a session goes back to is the
    // library's, proved in its own crate.
    use super::super::viewers::{
        Heard,
        tests::{
            BUDGET, OTHER, SESSION, SIZE, Shown, answered, controlled, keys, restored, selection,
            show,
        },
    };
    use super::*;
    use crate::showing::{Ask, Drew, Line, Request, Said, tests::VIEWED};

    /// A session that this web monitor does not control, or that another
    /// web view holds.
    fn placeholder(session: &str) -> Standing {
        Standing {
            session: Some(session.to_owned()),
            view: "placeholder",
            control: Some("not_controlling"),
            message: Some("This session is not controlled here.".to_owned()),
            period: None,
            restoring: false,
        }
    }

    /// A session that was chosen and is not connected.
    fn unconnected(session: &str) -> Standing {
        Standing {
            session: Some(session.to_owned()),
            view: "empty",
            control: None,
            message: Some("Starting".to_owned()),
            period: None,
            restoring: false,
        }
    }

    fn said(line: &Line) -> Vec<String> {
        let said = std::iter::from_fn(|| line.next(usize::MAX));
        said.map(|said| match said {
            Said::Show { message, .. } => message,
            Said::Bytes(bytes) => String::from_utf8(bytes).unwrap(),
        })
        .collect()
    }

    fn select(session: &str) -> Ask {
        Ask::Request(Request::Select(session.to_owned()))
    }

    /// Two web views: the first held [`SESSION`] and drew it, and the
    /// second's user chose it since, so the second holds it and drew it,
    /// and the first shows the take control screen.
    fn taken_by_the_second() -> (Shown, Line) {
        let mut shown = Shown::painted();
        let second = shown.exchange.line(VIEWED);
        second.ask(select(SESSION));
        let pass = vec![(1, placeholder(SESSION)), (2, controlled(SESSION, (1, 1)))];
        shown.played.passes.push_back(pass);
        shown.played.restores.insert(2, restored(SIZE, b"second"));
        shown.turn();
        assert_eq!(said(&second), [show(1, SESSION, SIZE), "second".into()]);
        second.ask(Ask::Drew(Drew::Whole(1)));
        shown.turn();
        shown.played.asked();
        assert_eq!(selection(&shown.line)["view"], "placeholder");
        (shown, second)
    }

    /// WSEL-04 (Y8, PS11): the connection of the holding web view is
    /// lost. Its holder stays, so the session is still controlled, and
    /// what the web view had under way is ended, once. For the library
    /// the session is covered, without focus and without a size from
    /// then on: it takes no input and no change of size. Nothing more is
    /// kept for the web view, and what its session writes goes nowhere.
    /// However long the web view is away, nothing else happens until its
    /// line goes: then its holder parts.
    #[test]
    fn wsel_04_a_web_view_that_is_away_keeps_its_session_and_sends_it_nothing() {
        let mut shown = Shown::painted();
        shown.asks([keys(1, "before")]);
        shown
            .played
            .heard
            .push(Heard::Bytes(SESSION.to_owned(), b"waits".to_vec()));
        shown.turn();
        shown.line.lingers();
        shown.turn();
        assert_eq!(shown.played.asked(), ["lapse 1"]);
        assert_eq!(answered(&shown.views, 1), "Covered false None");
        assert_eq!(shown.said(), [""; 0], "what waited is dropped");
        for _ in 0..3 {
            shown
                .played
                .heard
                .push(Heard::Bytes(SESSION.to_owned(), b"more".to_vec()));
            shown
                .played
                .heard
                .push(Heard::Superseded(SESSION.to_owned()));
            shown.turn();
            assert_eq!(shown.played.asked(), [""; 0], "nothing is asked");
            assert_eq!(shown.said(), [""; 0]);
        }
        assert_eq!(shown.views.views.len(), 1, "its holder is kept");

        let Shown {
            mut played,
            mut views,
            exchange,
            line,
        } = shown;
        drop(line);
        views.turn(&mut played, &exchange);
        assert_eq!(played.asked(), ["part 1"]);
        assert!(views.views.is_empty());
        views.turn(&mut played, &exchange);
        assert_eq!(played.asked(), [""; 0]);
    }

    /// WSEL-04 (H7, PS10): when the grace of the holding web view ends,
    /// the library gives the session to the web view that held it before
    /// and still has it selected. That web view is told its `selection`
    /// and sent a `show` with a restoration of its own, as after a choice
    /// of its own, and drives the session once it has drawn it.
    #[test]
    fn wsel_04_the_web_view_a_session_goes_back_to_is_told_and_shown_it() {
        let (mut shown, second) = taken_by_the_second();
        second.lingers();
        shown.turn();
        assert_eq!(shown.played.asked(), ["lapse 2"]);
        assert_eq!(selection(&shown.line)["view"], "placeholder");
        assert_eq!(shown.said(), [""; 0]);

        let back = vec![(1, controlled(SESSION, (1, 1)))];
        shown.played.passes.push_back(back);
        shown.played.stands.remove(&2);
        shown.played.restores.insert(1, restored(SIZE, b"back"));
        drop(second);
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            [
                "part 2",
                "resize 1: Undrawn true Some((80, 24))",
                &format!("restoration 1 {BUDGET}")
            ]
        );
        assert_eq!(selection(&shown.line)["view"], "live");
        assert_eq!(selection(&shown.line)["control"], "controlling");
        assert_eq!(shown.said(), [show(2, SESSION, SIZE), "back".into()]);
        assert_eq!(shown.asks([keys(2, "early")]), [""; 0], "not drawn yet");
        let typed = shown.asks([Ask::Drew(Drew::Whole(2)), keys(2, "mine")]);
        assert_eq!(typed, ["Keys 1 mine: Viewed true Some((80, 24))"]);
    }

    /// WSEL-04: the same when the holding web view's user switches away
    /// on purpose. The session goes back at once, with no grace.
    #[test]
    fn wsel_04_a_session_goes_back_at_once_when_its_holder_switches_away() {
        let (mut shown, second) = taken_by_the_second();
        let back = vec![
            (1, controlled(SESSION, (1, 1))),
            (2, controlled(OTHER, (5, 1))),
        ];
        shown.played.passes.push_back(back);
        shown.played.restores.insert(1, restored(SIZE, b"back"));
        shown.played.restores.insert(2, restored(SIZE, b"other"));
        second.ask(select(OTHER));
        shown.turn();
        let asked = shown.played.asked();
        assert_eq!(asked[0], "select 2 0b7d");
        assert!(!asked.iter().any(|asked| asked.starts_with("part")));
        assert_eq!(selection(&shown.line)["view"], "live");
        assert_eq!(shown.said(), [show(2, SESSION, SIZE), "back".into()]);
        assert_eq!(said(&second), [show(2, OTHER, SIZE), "other".into()]);
    }

    /// The grace is for a session that the web view holds. A web view that
    /// shows no session, or only the take control screen, when its
    /// connection is lost has nothing to keep: its holder parts at once,
    /// and nothing is kept for it. When its line goes later, nothing
    /// happens.
    #[test]
    fn wsel_04_a_web_view_that_holds_no_session_has_no_grace() {
        for selected in [false, true] {
            let (mut shown, second) = match selected {
                true => taken_by_the_second(),
                false => {
                    let shown = Shown::new();
                    let second = shown.exchange.line(VIEWED);
                    (shown, second)
                }
            };
            shown.turn();
            shown.played.asked();
            shown.line.lingers();
            shown.turn();
            let asked = shown.played.asked();
            assert_eq!(asked[..2], ["lapse 1", "part 1"], "{selected}");
            assert!(asked[2].starts_with("resize 2: "), "{asked:?}");
            assert_eq!(asked.len(), 3, "{asked:?}");
            assert_eq!(shown.views.views.len(), 1, "the other stays");
            assert!(!shown.line.kept());
            let Shown {
                mut played,
                mut views,
                exchange,
                line,
            } = shown;
            drop(line);
            views.turn(&mut played, &exchange);
            assert_eq!(played.asked(), [""; 0], "{selected}");
            assert!(second.kept());
        }
    }

    /// WSEL-04 (Y8): while the holding web view is away, another web
    /// view's user chooses its session, or another client takes control of
    /// it. There is nothing left to keep: the holder parts in the next
    /// turn, not when its line goes.
    #[test]
    fn wsel_04_a_web_view_that_loses_its_session_while_away_parts_at_once() {
        for by_a_web_view in [true, false] {
            let mut shown = Shown::painted();
            let second = shown.exchange.line(VIEWED);
            shown.line.lingers();
            shown.turn();
            assert_eq!(shown.played.asked()[0], "lapse 1");
            if by_a_web_view {
                second.ask(select(SESSION));
                let pass = vec![(1, placeholder(SESSION)), (2, controlled(SESSION, (1, 1)))];
                shown.played.passes.push_back(pass);
            } else {
                shown.played.steps = vec![(1, placeholder(SESSION))];
            }
            shown.turn();
            shown.played.asked();
            shown.turn();
            let asked = shown.played.asked();
            assert_eq!(asked[0], "part 1", "{by_a_web_view}");
            assert!(asked[1].starts_with("resize 2: "), "{asked:?}");
            assert_eq!(asked.len(), 2, "{asked:?}");
            assert!(!shown.line.kept());
            assert_eq!(shown.views.views.len(), 1);
        }
    }

    /// WSEL-04: a choice that still waited to take its session, because
    /// the session was not connected when it was chosen, is over once the
    /// web view is away. Control is not taken when the session connects:
    /// the holder, which then holds nothing, parts.
    #[test]
    fn wsel_04_a_choice_that_waited_is_over_once_its_web_view_is_away() {
        let mut shown = Shown::new();
        shown.played.stands.insert(1, unconnected(SESSION));
        assert_eq!(shown.asks([select(SESSION)]), ["select 1 0b7c"]);
        shown.line.lingers();
        shown.turn();
        assert_eq!(
            shown.played.asked(),
            ["lapse 1"],
            "it waits for its session"
        );
        shown.played.steps = vec![(1, placeholder(SESSION))];
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0], "no control is taken");
        shown.turn();
        assert_eq!(shown.played.asked(), ["part 1"]);
    }

    /// WSEL-06 (PS10): with every web view gone the web monitor has no
    /// holder, and so shows no session and holds no control. A web view
    /// that connects later is a new holder that chose nothing.
    #[test]
    fn wsel_06_with_every_web_view_gone_no_holder_is_left() {
        let (shown, second) = taken_by_the_second();
        let Shown {
            mut played,
            mut views,
            exchange,
            line,
        } = shown;
        for line in [&line, &second] {
            line.lingers();
        }
        views.turn(&mut played, &exchange);
        let asked = played.asked();
        assert_eq!(asked[..2], ["lapse 1", "part 1"]);
        assert!(asked[2].starts_with("resize 2: "), "{asked:?}");
        assert_eq!(asked[3..], ["lapse 2"]);
        drop(second);
        drop(line);
        views.turn(&mut played, &exchange);
        assert_eq!(played.asked(), ["part 2"]);
        assert!(views.views.is_empty());

        let later = exchange.line(VIEWED);
        views.turn(&mut played, &exchange);
        let joined = played.asked();
        assert_eq!(joined[0], "join 3");
        assert_eq!(selection(&later)["view"], "none");
        assert_eq!(said(&later), [""; 0]);
    }
}
