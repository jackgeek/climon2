//! What was kept of a session that is not connected, or that ended, in the
//! web views that have it selected (#1372; #1137; #1315): any number of
//! them read it at once, each in its own browser and at its own place in
//! it, and none controls it.
//!
//! The monitor library decides who reads and who shows the take control
//! screen (`climon2_monitor`, `monitor/reading.rs`), and that only the
//! holder that had the session has it back by itself once it is connected
//! again. This module is what a web view draws meanwhile:
//!
//! - A web view that follows the session as it ends, or as its connection
//!   is lost, keeps the picture it has: that is the history, and the user
//!   stays where they read in it. Any other is sent a `show`.
//! - History is drawn at the size it has, whatever the size of the web
//!   view. A web view that changes its size keeps its picture.
//! - It is a picture and no terminal: no input of any kind is taken on it.
//!   What the program had set for its terminal's mouse and cursor is
//!   turned off behind it ([`REST`]), so that a user can mark text there.
//! - Once the session is connected again the picture is let go of in every
//!   web view, as whenever a session passes from one to another.
use super::{
    library::{Canvas, Control, GONE, Recovery, Session, SessionState},
    viewers::{Course, Period, Screen, Standing, Viewer},
};
use crate::{
    board::undirected,
    showing::{Exchange, Viewing},
};

/// What follows the picture of a history: every mouse report off, and the
/// cursor keys that a wheel may type on the alternate screen, and no
/// cursor.
const REST: &[u8] = b"\x1b[?9;1000;1002;1003;1007l\x1b[?25l";

/// What the banner over a history ends with, but over that of a session
/// that exists no longer.
const HISTORY: &str = "read-only history";

/// The banner over what was kept of `session`, in the words of the web
/// monitor acceptance page: its exact status, what is done to reach it
/// again and that this is history. None for a session that shows no
/// history.
pub(super) fn banner(session: &Session<'_>) -> Option<String> {
    match session.canvas {
        Canvas::Retained(_, recovery) => Some(says(session.state, session.status, recovery)),
        Canvas::View(_) | Canvas::Nothing if session.control == Control::Ended.label() => {
            Some(says(session.state, session.status, None))
        }
        _ => None,
    }
}

/// The banner of a session in `state`, whose status reads `status`.
fn says(state: SessionState, status: &str, recovery: Option<&Recovery>) -> String {
    let stands = stands(state, status, recovery);
    match recovery {
        Some(Recovery::Gone) => stands,
        _ => format!("{stands} · {HISTORY}"),
    }
}

/// How a session in `state` stands that is not connected, whose status
/// reads `status`, and what is done to reach it again.
pub(super) fn stands(state: SessionState, status: &str, recovery: Option<&Recovery>) -> String {
    let status = named(state, status, recovery);
    match recovery {
        Some(Recovery::Gone) => GONE.to_owned(),
        Some(Recovery::Retrying(_)) => format!("{status} · Reconnecting..."),
        Some(Recovery::Rejected(why)) => rejected(status, why),
        None => status.to_owned(),
    }
}

/// That a session whose status reads `status` is not reconnected, and
/// `why`: another party's words inside a line of the web monitor's own.
fn rejected(status: &str, why: &str) -> String {
    format!("{status} · Not reconnecting: {}", undirected(why))
}

/// The status that is named. While a retry is under way the state is
/// that of a session that starts, and it goes on being said that it is
/// disconnected.
fn named<'a>(state: SessionState, status: &'a str, recovery: Option<&Recovery>) -> &'a str {
    match (state, recovery) {
        (SessionState::Starting, Some(Recovery::Retrying(_))) => "Disconnected",
        _ => status,
    }
}

/// What the picture of a web view is of, for as long as it counts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Of {
    /// Its session, in this control period of this web monitor's.
    Live(Period),
    /// What was kept of its session.
    History,
}

impl Of {
    /// Whether a restoration of `size` is shown in a web view that
    /// `reported` its own: a live session has that size, and history is
    /// shown at the size it has.
    pub(super) fn fits(self, size: (u16, u16), reported: Option<(u16, u16)>) -> bool {
        match self {
            Self::Live(_) => reported == Some(size),
            Self::History => true,
        }
    }
}

impl Standing {
    /// What can be drawn of its session now.
    pub(super) fn draws(&self) -> Option<Of> {
        match self.view {
            "history" => Some(Of::History),
            _ => self.period.map(Of::Live),
        }
    }

    /// Whether what was made `of` its session still counts: that is what
    /// can be drawn of it now, or it is live and is being restored.
    pub(super) fn keeps(&self, of: Of) -> bool {
        let restored = self.restoring && of != Of::History;
        restored || self.draws() == Some(of)
    }
}

impl Screen {
    /// Whether it is the history of `session`.
    pub(super) fn reads(&self, session: &str) -> bool {
        self.of == Of::History && self.session == session
    }
}

impl<H> Viewer<H> {
    /// The screen that input may be for: no history.
    pub(super) fn driven(&self) -> Option<&Screen> {
        let screen = self.screen.as_ref();
        screen.filter(|screen| screen.of != Of::History)
    }

    /// A screen of the session that `stands` so is its history from now
    /// on, when that is what can be drawn of it.
    pub(super) fn freezes(&mut self, standing: &Standing) {
        let ended = standing.draws() == Some(Of::History);
        let screen = self.screen.iter_mut().filter(|_| ended);
        screen.for_each(|screen| screen.of = Of::History);
    }

    /// Its screen is history that nothing took the place of, and it was
    /// sent all of it: the user reads on there.
    pub(super) fn reads_on(&self) -> bool {
        let screen = self.screen.as_ref();
        screen.is_some_and(|screen| screen.of == Of::History && screen.course == Course::Followed)
    }

    /// Sends [`REST`] on `exchange` after the history that it has as the
    /// web view `view`, once. When that has no room any more, the web view
    /// is behind.
    pub(super) fn rests(&mut self, view: Viewing, exchange: &Exchange) {
        let reads = self.reads_on();
        let screen = self
            .screen
            .as_mut()
            .filter(|screen| reads && !screen.rested);
        let Some(screen) = screen else {
            return;
        };
        screen.rested = true;
        if exchange.live(view, REST) {
            self.fell_behind();
        }
    }
}

#[cfg(test)]
mod tests {
    // Contract tests of retained history in the web views: WSEL-08 of the
    // web monitor acceptance documents, in the crate, against a monitor
    // library that the test plays. Each expectation is written from that
    // row, from #1137 and from the web view protocol's pages for `show`,
    // `selection` and Terminal bytes.
    use super::super::viewers::{
        Heard, Restored, Standing, Unrestored,
        tests::{BUDGET, OTHER, SESSION, SIZE, Shown, controlled, keys, pointer, restored, show},
    };
    use crate::{
        asked::{Code, Refusal},
        showing::{Ask, Drew, LIVE_MOST, Line, Pasted, Presence, Request, Said, tests::VIEWED},
    };
    use serde_json::{Value, json};

    const BANNER: &str = "Succeeded · read-only history";
    /// The cursor is hidden and the mouse reports nothing.
    const REST: &str = "\x1b[?9;1000;1002;1003;1007l\x1b[?25l";
    /// A size that no web view here has.
    const WIDE: (u16, u16) = (132, 43);

    /// `session` ended, or is not connected, and what was kept of it can
    /// be read.
    fn kept(session: &str) -> Standing {
        Standing {
            session: Some(session.to_owned()),
            view: "history",
            control: Some("history"),
            message: Some(BANNER.to_owned()),
            period: None,
            restoring: false,
        }
    }

    /// It is connected, and another web view or client has it.
    fn elsewhere(session: &str) -> Standing {
        Standing {
            view: "placeholder",
            control: Some("not_controlling"),
            message: None,
            ..kept(session)
        }
    }

    fn told(line: &Line) -> Value {
        serde_json::from_str(&line.selection()).unwrap()
    }

    fn selection(older_omitted: bool) -> Value {
        json!({
            "type": "selection", "session": SESSION, "view": "history",
            "control": "history", "message": BANNER, "older_omitted": older_omitted,
        })
    }

    /// Everything that waits for `line` of its session, its bytes as one
    /// text after each `show`.
    fn said(line: &Line) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();
        let mut bytes = false;
        while let Some(said) = line.next(usize::MAX) {
            match said {
                Said::Show { message, .. } => {
                    all.push(message);
                    bytes = false;
                }
                Said::Bytes(more) => {
                    let more = String::from_utf8(more).unwrap();
                    if bytes {
                        all.last_mut().unwrap().push_str(&more);
                    } else {
                        all.push(more);
                    }
                    bytes = true;
                }
            }
        }
        all
    }

    fn select(session: &str) -> Ask {
        Ask::Request(Request::Select(session.to_owned()))
    }

    fn live(bytes: &str) -> Heard {
        Heard::Bytes(SESSION.to_owned(), bytes.into())
    }

    fn restoration() -> Vec<String> {
        vec![format!("restoration 1 {BUDGET}")]
    }

    /// The session of the web view of `shown` ended.
    fn ends(shown: &mut Shown) {
        shown.played.stands.insert(1, kept(SESSION));
    }

    /// WSEL-08: the banner has the words of the acceptance page's table
    /// for each state, with the status label as the session's row has it.
    /// A retry under way does not change it. A session that is live, or
    /// that shows the take control screen or no content, has no banner.
    #[test]
    fn wsel_08_the_banner_says_the_status_and_what_happens_next() {
        use super::super::library::{
            Canvas, Control, Recovery, Session, SessionAt, SessionState, TakeControlScreen,
            annotations::Annotations,
        };
        let model = climon2_test_term::model::blank();
        let id = SessionAt::local(climon2_core::SessionId::from_bytes([1; 16]));
        let annotations = Annotations::default();
        let banner = |state, status: &str, control: Control, canvas: Canvas<'_>| {
            super::banner(&Session {
                id: &id,
                label: "Alpha",
                status,
                state,
                control: control.label(),
                error: None,
                canvas,
                annotations: &annotations,
            })
        };
        let (ended, not) = (Control::Ended, Control::NotControlling);
        for (state, status) in [
            (SessionState::Succeeded, "Succeeded"),
            (SessionState::FailedExit, "Failed (exit 2)"),
            (SessionState::FailedSignal, "Failed (signal 9)"),
        ] {
            let says = Some(format!("{status} · read-only history"));
            let kept = Canvas::Retained(model.view(), None);
            for canvas in [Canvas::View(model.view()), Canvas::Nothing] {
                assert_eq!(banner(state, status, ended, canvas), says);
            }
            assert_eq!(banner(state, status, not, kept), says);
        }

        let retrying = Recovery::Retrying("Connection refused".to_owned());
        let rejected = Recovery::Rejected("Incompatible release".to_owned());
        let lost = SessionState::Disconnected;
        for (state, status, recovery, says) in [
            (
                lost,
                "Disconnected",
                &retrying,
                "Disconnected · Reconnecting... · read-only history",
            ),
            (
                SessionState::Starting,
                "Starting",
                &retrying,
                "Disconnected · Reconnecting... · read-only history",
            ),
            (
                SessionState::LinkLost,
                "Link lost",
                &retrying,
                "Link lost · Reconnecting... · read-only history",
            ),
            (
                SessionState::Dialling,
                "Dialling",
                &retrying,
                "Dialling · Reconnecting... · read-only history",
            ),
            (
                SessionState::Unavailable,
                "Unavailable",
                &rejected,
                "Unavailable · Not reconnecting: Incompatible release · read-only history",
            ),
            (
                SessionState::Starting,
                "Starting",
                &rejected,
                "Starting · Not reconnecting: Incompatible release · read-only history",
            ),
            (
                lost,
                "Disconnected",
                &Recovery::Gone,
                "Session no longer exists",
            ),
        ] {
            let kept = Canvas::Retained(model.view(), Some(recovery));
            assert_eq!(banner(state, status, not, kept).as_deref(), Some(says));
        }

        let running = SessionState::Running;
        let live = Control::Controlling;
        for canvas in [Canvas::View(model.view()), Canvas::Nothing] {
            assert_eq!(banner(running, "Running", live, canvas), None);
        }
        let elsewhere = Canvas::TakeControlScreen(TakeControlScreen::TakenOver);
        assert_eq!(banner(running, "Running", not, elsewhere), None);
        let nothing = Canvas::NoContent("Disconnected", Some(&retrying));
        assert_eq!(banner(lost, "Disconnected", not, nothing), None);
    }

    /// WSEL-08: several web views that read one session are each sent a
    /// `show` of it at the size the history has, whatever their own size,
    /// and are told the banner. What was left out of it is said of each.
    /// Nothing more is asked of the library, whatever size they report.
    /// WTERM-03: why a session is not reconnected is another party's
    /// words inside a line of the web monitor's own, so it is written
    /// there without the characters that change the direction of writing.
    #[test]
    fn wterm_03_a_reason_inside_the_line_cannot_change_its_direction() {
        use super::super::library::{Recovery, SessionState};
        let lost = SessionState::Disconnected;
        for (recovery, says) in [
            (
                Recovery::Rejected("build\u{202e}box: <b>\u{2067}gone\u{200f}".to_owned()),
                "Disconnected · Not reconnecting: buildbox: <b>gone",
            ),
            (
                Recovery::Retrying("re\u{202e}fused".to_owned()),
                "Disconnected · Reconnecting...",
            ),
        ] {
            assert_eq!(super::stands(lost, "Disconnected", Some(&recovery)), says);
        }
    }

    #[test]
    fn wsel_08_each_web_view_is_shown_history_at_the_size_it_has() {
        let mut shown = Shown::new();
        let second = shown.exchange.line(VIEWED);
        for holder in [1, 2] {
            shown.played.stands.insert(holder, kept(SESSION));
            let restored = Restored {
                size: WIDE,
                bytes: b"kept".to_vec(),
                older_omitted: holder == 2,
            };
            shown.played.restores.insert(holder, Ok(restored));
        }
        shown.line.ask(select(SESSION));
        second.ask(select(SESSION));
        shown.turn();
        let expected = [show(1, SESSION, WIDE), format!("kept{REST}")];
        assert_eq!(said(&shown.line), expected);
        assert_eq!(said(&second), expected);
        assert_eq!(told(&shown.line), selection(false));
        assert_eq!(told(&second), selection(true));
        shown.played.asked();
        assert_eq!(shown.resizes((40, 12)).len(), 1, "the library hears of it");
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(said(&shown.line), [""; 0]);
        // It is seen once it is drawn, as any picture is.
        assert_eq!(shown.presence(), Presence::Undrawn);
        shown.asks([Ask::Drew(Drew::Whole(1))]);
        assert_eq!(shown.presence(), Presence::Viewed);
    }

    /// WSEL-08: the web view that shows a session as it ends keeps its
    /// picture, whatever size it reports then: no `show` takes the user
    /// from where they read. What the session wrote last comes first, and
    /// what turns its mouse and cursor off after that, once.
    #[test]
    fn wsel_08_a_picture_that_followed_its_session_to_the_end_stays() {
        let mut shown = Shown::painted();
        shown.played.heard.push(live("last"));
        ends(&mut shown);
        shown.turn();
        assert_eq!(said(&shown.line), [format!("last{REST}")]);
        assert_eq!(told(&shown.line), selection(false));
        assert_eq!(shown.resizes(WIDE).len(), 1, "the library hears of it");
        shown.turn();
        assert_eq!(said(&shown.line), [""; 0]);
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(shown.presence(), Presence::Viewed);
    }

    /// WSEL-08: on history no key, mouse report or paste is taken, whether
    /// the picture was the live session's before or not, and drawn whole or
    /// not. A paste is refused, since it is a request.
    #[test]
    fn wsel_08_nothing_typed_on_history_reaches_a_session() {
        for painted in [true, false] {
            let mut shown = if painted {
                Shown::painted()
            } else {
                Shown::selected()
            };
            ends(&mut shown);
            shown.turn();
            let pasted = || {
                Ask::Request(Request::Paste(Pasted {
                    session: SESSION.to_owned(),
                    restoration: 1,
                    bytes: b"pasted".to_vec(),
                }))
            };
            for _ in 0..2 {
                let asked = shown.asks([keys(1, "a"), pointer(1, "M"), pasted()]);
                assert_eq!(asked, [""; 0], "painted: {painted}");
                let refused = Refusal {
                    code: Code::Unavailable,
                    text: None,
                };
                assert_eq!(shown.line.answer(), Some(Err(refused)));
                shown.line.ask(Ask::Drew(Drew::Whole(1)));
            }
        }
    }

    /// WSEL-08 with a full queue: a web view that is behind as its session
    /// ends is sent nothing until it draws again, and then one `show` of
    /// the history.
    #[test]
    fn wsel_08_a_web_view_that_is_behind_is_shown_the_history_once_it_draws_again() {
        let mut shown = Shown::painted();
        shown.falls_behind();
        ends(&mut shown);
        shown.played.restores.insert(1, restored(SIZE, b"kept"));
        shown.turn();
        assert_eq!(said(&shown.line), [""; 0]);
        assert_eq!(told(&shown.line), selection(false));
        assert_eq!(shown.played.asked(), [""; 0]);
        shown.line.resumes();
        shown.turn();
        assert_eq!(shown.played.asked(), restoration());
        let expected = [show(2, SESSION, SIZE), format!("kept{REST}")];
        assert_eq!(said(&shown.line), expected);
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
    }

    /// WSEL-08: one whose queue is so full at the end that what turns the
    /// mouse and cursor off has no room falls behind by it, and is shown
    /// the history once it draws again.
    #[test]
    fn wsel_08_a_queue_with_no_room_at_the_end_is_made_anew() {
        let mut shown = Shown::painted();
        shown.played.heard.push(live(&"x".repeat(LIVE_MOST)));
        ends(&mut shown);
        shown.played.restores.insert(1, restored(SIZE, b"kept"));
        shown.turn();
        assert_eq!(said(&shown.line), [""; 0]);
        shown.line.resumes();
        shown.turn();
        let expected = [show(2, SESSION, SIZE), format!("kept{REST}")];
        assert_eq!(said(&shown.line), expected);
    }

    /// WSEL-08 with WLIM-06: a session whose screen is too large for a
    /// `show` is so as history too. Its control text is still that of
    /// history, and it is asked for once: nothing in it changes any more.
    #[test]
    fn wsel_08_a_history_whose_screen_is_too_large_says_so() {
        let mut shown = Shown::new();
        shown.played.stands.insert(1, controlled(SESSION, (1, 1)));
        let large = Err(Unrestored::TooLarge);
        shown.played.restores.insert(1, large);
        assert_eq!(shown.asks([select(SESSION)]).len(), 2);
        ends(&mut shown);
        shown.turn();
        assert_eq!(shown.played.asked(), restoration(), "it may fit now");
        for _ in 0..200 {
            shown.turn();
        }
        assert_eq!(shown.played.asked(), [""; 0]);
        let told = told(&shown.line);
        assert_eq!(told["view"], "too_large");
        assert_eq!(told["control"], "history");
        assert_eq!(
            told["message"],
            "This session's screen is too large to show here"
        );
        assert_eq!(said(&shown.line), [""; 0]);
    }

    /// WSEL-08: a choice of the session that a web view reads already
    /// leaves the user where they read. A choice of another shows that one.
    #[test]
    fn wsel_08_a_history_that_is_chosen_again_is_read_on() {
        let mut shown = Shown::painted();
        ends(&mut shown);
        shown.turn();
        said(&shown.line);
        assert_eq!(shown.asks([select(SESSION)]), ["select 1 0b7c"]);
        assert_eq!(shown.line.answer(), Some(Ok(())));
        assert_eq!(said(&shown.line), [""; 0]);
        let pass = vec![(1, kept(OTHER))];
        shown.played.passes.push_back(pass);
        shown.played.restores.insert(1, restored(WIDE, b"other"));
        let asked = shown.asks([select(OTHER)]);
        assert_eq!(asked, ["select 1 0b7d", &restoration()[0]]);
        let expected = [show(2, OTHER, WIDE), format!("other{REST}")];
        assert_eq!(said(&shown.line), expected);
    }

    /// Only history is read on: a live session that is chosen again begins
    /// anew, and what is typed on the picture before is dropped, also while
    /// there is no new one yet.
    #[test]
    fn a_live_session_that_is_chosen_again_begins_anew() {
        let mut shown = Shown::painted();
        shown.played.restores.remove(&1);
        assert_eq!(shown.asks([select(SESSION)])[0], "select 1 0b7c");
        assert_eq!(shown.asks([keys(1, "a")]), [""; 0]);
        assert_eq!(shown.presence(), Presence::Undrawn);
    }

    /// WSEL-08: once the session is connected again nothing of its history
    /// is sent any more. The web view that has it back is sent a `show` of
    /// the live session once this web monitor controls it. One that only
    /// read it shows the take control screen, and what it read gives it no
    /// claim: nothing is taken for it.
    #[test]
    fn wsel_08_a_reconnect_takes_the_history_from_every_web_view() {
        let mut shown = Shown::painted();
        let second = shown.exchange.line(VIEWED);
        shown.played.stands.insert(2, kept(SESSION));
        shown.played.restores.insert(2, restored(SIZE, b"kept"));
        ends(&mut shown);
        second.ask(select(SESSION));
        shown.turn();
        shown.played.asked();
        // Nothing of it was sent yet to either.
        let mut acquiring = controlled(SESSION, (1, 2));
        (acquiring.control, acquiring.period) = (Some("acquiring"), None);
        shown.played.stands.insert(1, acquiring);
        shown.played.stands.insert(2, elsewhere(SESSION));
        shown.turn();
        assert_eq!(said(&shown.line), [""; 0]);
        assert_eq!(said(&second), [""; 0]);
        assert_eq!(told(&shown.line)["control"], "acquiring");
        assert_eq!(told(&second)["view"], "placeholder");
        assert_eq!(shown.played.asked(), [""; 0]);

        shown.stands(SESSION, (1, 2), SIZE, "back");
        shown.turn();
        assert_eq!(shown.played.asked(), restoration());
        assert_eq!(said(&shown.line), [show(2, SESSION, SIZE), "back".into()]);
        assert_eq!(said(&second), [""; 0]);
        // It is a terminal again.
        shown.asks([Ask::Drew(Drew::Whole(2))]);
        assert_eq!(shown.asks([keys(2, "k")]).len(), 1);
    }

    /// A session that is listed no longer is selected in no web view, and
    /// its history goes with it.
    #[test]
    fn a_history_goes_with_the_row_of_its_session() {
        let mut shown = Shown::painted();
        ends(&mut shown);
        shown.played.stands.remove(&1);
        shown.turn();
        assert_eq!(shown.line.selection(), crate::showing::NO_SELECTION);
        assert_eq!(said(&shown.line), [""; 0]);
        assert_eq!(shown.presence(), Presence::Undrawn);
        // Before that it was sent what ends the picture.
        let mut shown = Shown::painted();
        ends(&mut shown);
        shown.turn();
        shown.played.stands.remove(&1);
        shown.turn();
        assert_eq!(shown.line.selection(), crate::showing::NO_SELECTION);
        assert_eq!(said(&shown.line), [""; 0], "nothing that waited is sent");
    }

    /// WSEL-08 with WSEL-04: a web view that is away as its session ends is
    /// sent nothing and asks nothing of the library, and its holder is kept
    /// as for a live session.
    #[test]
    fn wsel_08_a_web_view_that_is_away_is_shown_nothing() {
        let mut shown = Shown::painted();
        shown.line.lingers();
        shown.turn();
        shown.played.asked();
        ends(&mut shown);
        shown.turn();
        shown.turn();
        assert_eq!(shown.played.asked(), [""; 0]);
        assert_eq!(said(&shown.line), [""; 0]);
        assert_eq!(shown.views.views.len(), 1);
    }

    /// The last screen of a session may take the place of the one that a
    /// web view followed (#1913): then it is shown anew.
    #[test]
    fn a_picture_that_the_end_replaced_is_made_anew() {
        let mut shown = Shown::painted();
        ends(&mut shown);
        shown.played.restores.insert(1, restored(WIDE, b"replaced"));
        assert_eq!(shown.superseded(SESSION), restoration());
        let expected = [show(2, SESSION, WIDE), format!("replaced{REST}")];
        assert_eq!(said(&shown.line), expected);
    }

    /// History is shown to no web view that reported no size, as no
    /// session is, and to it once it has one.
    #[test]
    fn a_web_view_without_a_size_is_shown_no_history() {
        let mut shown = Shown::new();
        ends(&mut shown);
        shown.played.restores.insert(1, restored(WIDE, b"kept"));
        let hidden = crate::showing::Report {
            size: None,
            ..VIEWED
        };
        shown.asks([Ask::Report(hidden), select(SESSION)]);
        assert_eq!(said(&shown.line), [""; 0]);
        shown.resizes(SIZE);
        assert_eq!(said(&shown.line)[0], show(1, SESSION, WIDE));
    }
}
