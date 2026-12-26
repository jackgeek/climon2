//! How many web views there may be, and which one gives way (#1383;
//! resolution #1134, items 8 to 11): [`MOST`] at once, whichever paired
//! browsers they are of.
//!
//! - A web view takes a [`Seat`] with its `hello`, which says who opened
//!   it, and has it until its socket is closed or its connection is over.
//!   One in the 15 seconds after its loss is not connected, so it has none:
//!   the lines kept for those have a bound of their own (`super::lingering`).
//! - With every seat taken, one that its user opened displaces another: one
//!   that is not visible before one that is, and of either kind the one
//!   whose user used it longest ago. That one is closed with 4005. Its line
//!   to the library's thread goes with it, so its session goes back at once,
//!   with no grace.
//! - One whose page connected by itself displaces nobody: it is closed with
//!   4005, and asks nothing of the library's thread.
//! - A page that connects by itself while its earlier web view still has a
//!   seat takes that one: they are one web view to its user. Coming back is
//!   no use, so it counts as used when it was before, also when the earlier
//!   connection is over already ([`Uses`]). A page that is not known, as
//!   after the web monitor was started again, was used longest ago.
//! - What a page sent on a connection that it gave up can arrive after its
//!   newer connection was let in, as when a network that was away gives
//!   back what it held. That connection takes nothing: it is over.
//! - A use is whatever a user does in a web view, not only what brings
//!   control: typing, a mouse report, every request, and `acted` for what
//!   sends nothing else. What a page sends by itself is none.
use super::{News, Open, Stage, View, Views, remembering};
use crate::{
    browsers::Paired,
    hello::{Hello, Message},
    records,
    showing::Page,
    socket::close,
};
use std::{collections::VecDeque, time::Duration};

/// The most web views at once. It is no setting.
pub(crate) const MOST: usize = 16;

/// The most pages of which it is remembered when they were used, once
/// their web views are gone.
const PAGES_MOST: usize = 64;

/// The place of a web view among the [`MOST`].
#[derive(Debug)]
pub(super) struct Seat {
    page: Page,
    /// Whether the page can be seen, as it reported last.
    visible: bool,
    /// When its user last did something in it. None when that is not known.
    used: Option<Duration>,
    /// Whether its user opened it, and no other web view gave way yet to
    /// the memory it needs (`super::memory`).
    displaces: bool,
}

/// Why a web view was closed that did nothing wrong.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Why {
    /// It gave way: as many were open as may be.
    Most,
    /// It gave way: there was no memory for another.
    Memory,
    /// It is the one that there was no memory for.
    NoRoom,
}

impl Seat {
    /// Whether another web view may give way to the memory this one needs.
    /// It is asked once.
    pub(super) fn displaces(&mut self) -> bool {
        std::mem::take(&mut self.displaces)
    }

    /// Its page sent `message` at `now`.
    pub(super) fn hears(&mut self, message: &Message, now: Duration) {
        match message {
            Message::Report(report) => self.visible = report.visible(),
            Message::Hello(_)
            | Message::Ping {}
            | Message::Pong {}
            | Message::Ack { .. }
            | Message::PartAck { .. }
            | Message::ToastShown { .. }
            | Message::ToastBlocked { .. }
            | Message::PolicyViolation { .. } => {}
            _ => self.used = Some(now),
        }
    }

    /// Its user typed, or used the mouse, at `now`.
    pub(super) fn typed(&mut self, now: Duration) {
        self.used = Some(now);
    }
}

/// When the pages whose web views are gone were last used, the one that
/// went first first.
#[derive(Debug, Default)]
pub(super) struct Uses(VecDeque<(Page, Option<Duration>)>);

impl Uses {
    fn remember(&mut self, page: Page, used: Option<Duration>) {
        self.0.retain(|(known, _)| *known != page);
        self.0.push_back((page, used));
        if self.0.len() > PAGES_MOST {
            self.0.pop_front();
        }
    }

    fn of(&self, page: &Page) -> Option<Duration> {
        let known = self.0.iter().find(|(known, _)| known == page);
        known.and_then(|(_, used)| *used)
    }
}

impl View {
    /// The `hello` that it said and that was not acted on yet.
    fn arrives(&mut self) -> Option<Box<Hello>> {
        match &mut self.stage {
            Stage::Greeting { hello, .. } => hello.take(),
            _ => None,
        }
    }

    fn seat(&self) -> Option<&Seat> {
        match &self.stage {
            Stage::Open(open) => open.seat.as_ref(),
            _ => None,
        }
    }

    /// Its page is back on another connection at `now`, and takes its seat,
    /// if it has one. A page that `returns` to a session has it from this
    /// web view, which the library's thread then lets go of: until then it
    /// is away, as after a loss, so that its room is its page's. With none
    /// there is nothing to wait for, and it is over.
    fn yields(&mut self, returns: bool, now: Duration) -> Option<Seat> {
        let Stage::Open(open) = &mut self.stage else {
            return None;
        };
        let seat = open.seat.take();
        if returns {
            open.shows.line().lingers();
        } else {
            self.ends_by(now);
        }
        seat
    }
}

impl Views {
    /// The first half of the turn of the web view at `index`, as
    /// [`View::reached`]. One that said `hello` is given its seat. What it
    /// sent after that is read once it has room in the monitor's memory.
    pub(super) fn reaches(&mut self, index: usize, ready: bool, news: &mut News<'_>) -> bool {
        self.finds_room(index, news.now.monotonic);
        let reached = self.views[index].reached(ready, news);
        let Some(hello) = self.views[index].arrives() else {
            return reached;
        };
        self.seats(index, &hello, news);
        self.views[index].reached(ready, news)
    }

    /// The web view at `index` said `hello`: it is let in if there is a
    /// seat for it, and closed otherwise. One that its page gave up is over.
    fn seats(&mut self, index: usize, hello: &Hello, news: &mut News<'_>) {
        let now = news.now.monotonic;
        if self.given_up(index, hello) {
            self.views[index].ends_by(now);
            return;
        }
        let Some(seat) = self.seat_for(index, hello, now) else {
            records::web_view_refused(&self.views[index].browser.paired);
            self.views[index].closes(close::DISPLACED, now);
            return;
        };
        let View { stage, browser, .. } = &mut self.views[index];
        let line = news.lines.opens(hello.report());
        line.is_of(super::linking::who(browser));
        remembering::opens(hello, &line, browser, news);
        *stage = Stage::Open(Box::new(Open::at(now, line, seat)));
    }

    /// Whether the page of the web view at `index`, which said `hello`, has
    /// a seat on a newer connection already. A page says `hello` only once
    /// it has its challenge, and makes another connection only after it
    /// gave this one up: so the newer one is the one challenged later.
    fn given_up(&self, index: usize, hello: &Hello) -> bool {
        let view = &self.views[index];
        let page = Page::of(&view.browser.paired.browser, hello.page());
        let mut newer = self.views.iter().filter(|of| of.challenge > view.challenge);
        newer.any(|of| of.seat().is_some_and(|seat| seat.page == page))
    }

    /// The seat of the web view at `index`, which said `hello` at `now`.
    /// None when there is none for it.
    fn seat_for(&mut self, index: usize, hello: &Hello, now: Duration) -> Option<Seat> {
        let page = Page::of(&self.views[index].browser.paired.browser, hello.page());
        let visible = hello.visible();
        if !hello.by_itself() {
            self.makes_room(now);
            let used = Some(now);
            return Some(Seat {
                page,
                visible,
                used,
                displaces: true,
            });
        }
        let earlier = self.earlier(&page, hello.returns_to().is_some(), now);
        let used = earlier.map_or_else(|| self.uses.of(&page), |seat| seat.used);
        (!self.is_full()).then_some(Seat {
            page,
            visible,
            used,
            displaces: false,
        })
    }

    /// The seat of the web view that `page` had before, which gives it up
    /// at `now`. The page `returns` to a session or to none.
    fn earlier(&mut self, page: &Page, returns: bool, now: Duration) -> Option<Seat> {
        let its = |view: &&mut View| view.seat().is_some_and(|seat| seat.page == *page);
        let earlier = self.views.iter_mut().find(its)?;
        earlier.yields(returns, now)
    }

    fn is_full(&self) -> bool {
        self.views.iter().filter_map(View::seat).count() >= MOST
    }

    /// Closes the web view that gives way at `now`, when every seat is
    /// taken.
    fn makes_room(&mut self, now: Duration) {
        if self.is_full() {
            self.gives_way(|_| true, Why::Most, now);
        }
    }

    /// Closes the one web view, of those with a seat of which `may` says
    /// so, that gives way at `now`, for the reason `why`. Of several that
    /// are alike the one that signed in first does. False when there is
    /// none.
    pub(super) fn gives_way(
        &mut self,
        may: impl Fn(&View) -> bool,
        why: Why,
        now: Duration,
    ) -> bool {
        let seated = self.views.iter_mut().filter(|view| view.seat().is_some());
        let among = seated.filter(|view| may(view));
        let first = among.min_by_key(|view| view.seat().map(|seat| (seat.visible, seat.used)));
        let Some(view) = first else {
            return false;
        };
        view.closes(close::DISPLACED, now);
        self.displaced.push((view.browser.paired.clone(), why));
        true
    }

    /// The connection of `view` is over: when its page was used is
    /// remembered, for when it is back.
    pub(super) fn leaves(&mut self, view: &View) {
        if let Some(Seat { page, used, .. }) = view.seat() {
            self.uses.remember(page.clone(), *used);
        }
    }

    /// The paired browser of each web view that was displaced, or found no
    /// room, since this was last asked, in that order, and why.
    pub(crate) fn displaced(&mut self) -> Vec<(Paired, Why)> {
        std::mem::take(&mut self.displaced)
    }
}

#[cfg(test)]
pub(super) mod tests {
    // WLIM-01 of the web monitor acceptance documents, in the crate: who
    // gives way to whom, against browsers that the test plays, on a clock
    // that the test moves. Each expectation is written from that row, from
    // resolution #1134 (items 8 to 11) and from the web view protocol's
    // Hello section and close codes.
    use super::*;
    use crate::{
        hello::tests::HELLO,
        showing::{Viewing, tests::show},
        signin::tests::{HERE, paired_at},
        socket::tests::{browser as socket, framed},
        views::tests::{AT, FIRST, Frame, Hall, MILLI, quiet, said, set},
    };
    use climon2_test_term::give_up;
    use serde_json::{Value, json};
    use std::{io::Write, net::TcpStream, time::Duration};
    use tungstenite::WebSocket;

    pub(in crate::views) type Browser = WebSocket<TcpStream>;

    /// The `hello` of the page `page`, which connects as `opened` says and
    /// showed `session` last.
    pub(in crate::views) fn hello(opened: &str, page: usize, session: Option<&str>) -> Value {
        let mut hello: Value = serde_json::from_str(HELLO).unwrap();
        hello["opened"] = json!(opened);
        hello["page"] = json!(format!("{page:032x}"));
        hello["session"] = json!(session);
        hello
    }

    /// The web view at `index`, whose browser's end is `browser`, sends
    /// `message`, and a turn at `now` reads it.
    pub(in crate::views) fn sends(
        hall: &mut Hall,
        index: usize,
        mut browser: &TcpStream,
        message: Frame,
        now: Duration,
    ) {
        browser.write_all(&framed(vec![message])).unwrap();
        give_up::wait_for("the message to arrive", || {
            hall.reached(index).then_some(())
        });
        let ready: Vec<bool> = (0..hall.views.len()).map(|at| at == index).collect();
        hall.turn(&ready, now);
    }

    /// A web view of "Phone" that says `hello` at `now`: its browser's end.
    pub(in crate::views) fn connects(hall: &mut Hall, hello: &Value, now: Duration) -> Browser {
        let index = hall.views.len();
        let stream = hall.signs_in_as(paired_at(HERE, "Phone"), now);
        sends(hall, index, &stream, Frame::text(hello.to_string()), now);
        socket(stream)
    }

    /// As [`connects`], once it has read all that a web view is told first.
    pub(in crate::views) fn opens(
        hall: &mut Hall,
        opened: &str,
        page: usize,
        now: Duration,
    ) -> Browser {
        let mut browser = connects(hall, &hello(opened, page, None), now);
        assert_eq!(FIRST.map(|_| said(&mut browser)), FIRST, "{page}");
        browser
    }

    /// Sixteen web views, opened by hand a millisecond after each other
    /// from [`AT`] on, as the pages 0 to 15.
    fn sixteen(hall: &mut Hall) -> Vec<Browser> {
        (0..16)
            .map(|page| opens(hall, "user", page, at(page)))
            .collect()
    }

    /// `millis` after [`AT`].
    pub(in crate::views) fn at(millis: usize) -> Duration {
        AT + MILLI * u32::try_from(millis).unwrap()
    }

    /// The report of a page that is `visible` or not.
    pub(in crate::views) fn report(visible: bool) -> Frame {
        let mut report = hello("user", 0, None)["report"].take();
        report["type"] = json!("report");
        report["visible"] = json!(visible);
        Frame::text(report.to_string())
    }

    /// The code `browser` was closed with, if it was, with no reason
    /// beside it. One that was not was told nothing it has not read.
    pub(in crate::views) fn code(browser: &mut Browser) -> Option<u16> {
        if quiet(browser.get_ref()) {
            return None;
        }
        match browser.read().unwrap() {
            Frame::Close(Some(frame)) => {
                assert_eq!(frame.reason.as_str(), "");
                Some(u16::from(frame.code))
            }
            other => panic!("{other:?}"),
        }
    }

    /// Which of `browsers` were closed since this was last asked, each with
    /// 4005.
    pub(in crate::views) fn closed(browsers: &mut [Browser]) -> Vec<usize> {
        let codes = browsers.iter_mut().map(|browser| match browser.can_read() {
            true => code(browser),
            false => None,
        });
        let codes: Vec<_> = codes.enumerate().collect();
        let closed = codes.into_iter().filter_map(|(at, code)| Some((at, code?)));
        closed
            .map(|(at, code)| {
                assert_eq!(code, 4005);
                at
            })
            .collect()
    }

    /// The numbers of the web views that are gone for the library's thread,
    /// and of those that are away, since this was last asked.
    fn parted(hall: &Hall) -> (Vec<Viewing>, Vec<Viewing>) {
        let asked = hall.lines.asked();
        let gone = asked.iter().filter(|asked| asked.gone);
        let away = asked.iter().filter(|asked| asked.away);
        (
            gone.map(|asked| asked.view).collect(),
            away.map(|asked| asked.view).collect(),
        )
    }

    /// WLIM-01 (M8-11): of 16 web views each that is opened by hand
    /// displaces one: first those that are not visible, the one used
    /// longest ago first, then the visible ones in that order. Whatever
    /// was used since goes later. A tap on a notification is a user's act
    /// too. Each is closed with 4005 and gone for the library's thread at
    /// once, with no grace, and is told of once.
    #[test]
    fn wlim_01_one_opened_by_hand_displaces_the_hidden_first_then_the_longest_unused() {
        let mut hall = Hall::new();
        let mut browsers = sixteen(&mut hall);
        assert_eq!(closed(&mut browsers), [0; 0]);
        let views: Vec<_> = hall.lines.asked().iter().map(|asked| asked.view).collect();
        assert_eq!(views.len(), 16);
        for hidden in [2, 5, 9] {
            sends(
                &mut hall,
                hidden,
                browsers[hidden].get_ref(),
                report(false),
                at(20),
            );
        }
        // 9 was seen again, and hidden again. No report is a use.
        for visible in [true, false] {
            sends(&mut hall, 9, browsers[9].get_ref(), report(visible), at(21));
        }
        for (used, millis) in [(2, 30), (0, 31)] {
            let acted = Frame::text("{\"type\":\"acted\"}");
            sends(&mut hall, used, browsers[used].get_ref(), acted, at(millis));
        }
        assert!(hall.views.displaced().is_empty());
        let mut newer = Vec::new();
        for (number, expected) in [5, 9, 2, 1, 3, 4, 6].into_iter().enumerate() {
            let opened = ["user", "notification"][number % 2];
            newer.push(opens(&mut hall, opened, 100 + number, at(40 + number)));
            assert_eq!(closed(&mut browsers), [expected]);
            assert_eq!(parted(&hall), (vec![views[expected]], vec![]), "{expected}");
            let told = hall.views.displaced();
            let told: Vec<_> = told
                .iter()
                .map(|(paired, why)| (paired.id(), *why))
                .collect();
            assert_eq!(told, [(paired_at(HERE, "Phone").id(), Why::Most)]);
            assert!(hall.views.displaced().is_empty());
        }
        assert_eq!(closed(&mut newer), [0; 0]);
    }

    /// WLIM-01 (M9): at the cap a page that connects by itself, which the
    /// web monitor does not know, is closed with 4005. It displaces nobody,
    /// asks nothing of the library's thread and is told nothing. Of 16 it
    /// may be the last.
    #[test]
    fn wlim_01_one_that_connects_by_itself_displaces_nobody_and_is_refused() {
        let mut hall = Hall::new();
        let mut browsers = sixteen(&mut hall);
        for (index, browser) in browsers.iter().enumerate() {
            sends(&mut hall, index, browser.get_ref(), report(false), at(20));
        }
        hall.lines.asked();
        let mut refused = connects(&mut hall, &hello("itself", 100, Some("0b7c")), at(21));
        assert_eq!(code(&mut refused), Some(4005));
        assert_eq!(closed(&mut browsers), [0; 0]);
        assert_eq!(hall.lines.asked().len(), 16);
        assert!(hall.views.displaced().is_empty());

        // What it sends before it read the close is discarded.
        let unknown = Frame::text("{\"type\":\"no_such\"}");
        sends(&mut hall, 16, refused.get_ref(), unknown, at(22));
        browsers.remove(0);
        give_up::wait_for("the web view to be let go", || {
            hall.turn(&vec![true; hall.views.len()], at(23));
            (!parted(&hall).1.is_empty()).then_some(())
        });
        let mut last = opens(&mut hall, "itself", 101, at(24));
        assert_eq!(code(&mut last), None);
        assert_eq!(closed(&mut browsers), [0; 0]);
    }

    /// WLIM-01: a web view in the 15 seconds after its loss is not
    /// connected, so it does not count: with 15 others another has room,
    /// and nobody's 15 seconds end for it. Neither does one count that has
    /// not said `hello`, nor one that was closed already.
    #[test]
    fn wlim_01_only_a_connected_web_view_counts() {
        let mut hall = Hall::new();
        let _greeting = hall.signs_in();
        let wrong = hall.signs_in();
        sends(&mut hall, 1, &wrong, Frame::text("{}"), AT);
        let mut browsers = Vec::new();
        for page in 0..16 {
            browsers.push(opens(&mut hall, "user", page, at(page)));
        }
        assert_eq!(closed(&mut browsers), [0; 0]);
        let lost = browsers.remove(0);
        let view = hall.lines.asked()[0].view;
        drop(lost);
        give_up::wait_for("the web view to be let go", || {
            hall.turn(&[false, false, true], at(20));
            (hall.views.len() == 17).then_some(())
        });
        assert_eq!(parted(&hall), (vec![], vec![view]));
        browsers.push(opens(&mut hall, "itself", 100, at(21)));
        assert_eq!(closed(&mut browsers), [0; 0]);
        assert_eq!(parted(&hall), (vec![], vec![view]), "its 15 seconds go on");
        // Its page finds no place, and that ends its 15 seconds no sooner.
        let mut back = connects(&mut hall, &hello("itself", 0, Some("0b7c")), at(22));
        assert_eq!(code(&mut back), Some(4005));
        assert_eq!(parted(&hall), (vec![], vec![view]));
    }

    /// WLIM-01, WLOSS-10: a page that connects by itself while its earlier
    /// connection still stands takes its own place, so it is let in at the
    /// cap. The earlier one is away until the library's thread is done with
    /// it, when the page names a session, and is over at once when it names
    /// none. It holds no place meanwhile, nor does it give one way.
    #[test]
    fn wlim_01_a_page_that_is_back_takes_its_own_place() {
        for session in [Some("0b7c"), None] {
            let mut hall = Hall::new();
            let mut browsers = sixteen(&mut hall);
            let views: Vec<_> = hall.lines.asked().iter().map(|asked| asked.view).collect();
            let back = connects(&mut hall, &hello("itself", 3, session), at(20));
            let mut its_browser = browsers.remove(3);
            assert_eq!(closed(&mut browsers), [0; 0], "{session:?}");
            if session.is_some() {
                assert_eq!(code(&mut its_browser), None);
            }
            let earlier = vec![views[3]];
            let expected = match session {
                Some(_) => (vec![], earlier),
                None => (earlier, vec![]),
            };
            assert_eq!(parted(&hall), expected, "{session:?}");
            drop(its_browser);
            hall.turn(&[false; 17], at(20));
            let left = if session.is_some() { 17 } else { 16 };
            assert_eq!(hall.views.len(), left, "{session:?}");
            // It has the use that its page had: 0 to 2 were used before it.
            let mut newer = Vec::new();
            for expected in [0, 1, 2] {
                newer.push(opens(&mut hall, "user", 100 + expected, at(30 + expected)));
                assert_eq!(closed(&mut browsers), [expected], "{session:?}");
            }
            let mut back = [back];
            newer.push(opens(&mut hall, "user", 104, at(34)));
            assert_eq!(closed(&mut browsers), [0; 0], "{session:?}");
            assert_eq!(ends(&mut back[0]), 4005, "{session:?}");
        }
    }

    /// WLIM-01, WLOSS-10: a page gives up a connection and makes another,
    /// and what it sent on the first arrives after the second was let in.
    /// The second stays, whoever opened either and whether or not the page
    /// comes back to a session. The first is over without a word: it takes
    /// no place, displaces nobody at the cap, and is nothing for the
    /// library's thread. Another page's older connection is let in.
    #[test]
    fn wlim_01_a_connection_that_its_page_gave_up_takes_nothing_from_the_newer_one() {
        let kinds = ["itself", "user", "notification"];
        for (first, second) in kinds.iter().flat_map(|a| kinds.iter().map(move |b| (a, b))) {
            for session in [Some("0b7c"), None] {
                let what = format!("{first} {second} {session:?}");
                let mut hall = Hall::new();
                let mut browsers = sixteen(&mut hall);
                browsers.truncate(14);
                give_up::wait_for("two web views to be let go", || {
                    hall.turn(&vec![true; hall.views.len()], at(16));
                    (hall.views.len() == 14).then_some(())
                });
                let answers = |hall: &mut Hall, challenge, opened, page| {
                    let index = hall.views.len();
                    let stream = hall.answers(challenge, paired_at(HERE, "Phone"), at(20));
                    let hello = hello(opened, page, session).to_string();
                    sends(hall, index, &stream, Frame::text(hello), at(20));
                    socket(stream)
                };
                let mut newer = answers(&mut hall, 9, second, 50);
                browsers.push(answers(&mut hall, 7, "itself", 51));
                assert_eq!(hall.views.len(), 16, "{what}");
                let before = parted(&hall);

                let mut older = answers(&mut hall, 8, first, 50);
                hall.turn(&[false; 17], at(20));
                assert_eq!(hall.views.len(), 16, "{what}");
                assert_eq!(parted(&hall), before, "{what}");
                assert!(older.read().is_err(), "{what}");
                sends(
                    &mut hall,
                    14,
                    newer.get_ref(),
                    set(3, "sidebar", json!("closed")),
                    at(21),
                );
                let told =
                    std::iter::repeat_with(|| said(&mut newer)).find(|kind| kind == "result");
                assert!(told.is_some(), "{what}");
            }
        }
    }

    /// The code that `browser` is closed with, after whatever it was told.
    pub(in crate::views) fn ends(browser: &mut Browser) -> u16 {
        loop {
            if let Frame::Close(Some(frame)) = browser.read().unwrap() {
                return u16::from(frame.code);
            }
        }
    }

    /// WLIM-01 (M10): a page that connected again by itself after its
    /// connection was lost was used when it was used before that, and not
    /// as it came back. One that the web monitor does not know goes before
    /// every other that is visible.
    #[test]
    fn wlim_01_coming_back_by_itself_is_no_use() {
        let mut hall = Hall::new();
        let mut browsers: Vec<Option<Browser>> = sixteen(&mut hall).into_iter().map(Some).collect();
        for lost in [4, 1] {
            drop(browsers[lost].take());
            give_up::wait_for("the web view to be let go", || {
                hall.turn(&vec![true; hall.views.len()], at(20));
                (hall.views.len() < 16).then_some(())
            });
            browsers[lost] = Some(opens(&mut hall, "itself", lost, at(20 + lost)));
        }
        let mut browsers: Vec<Browser> = browsers.into_iter().flatten().collect();
        // Page 2 goes for good, and one that nobody knows comes.
        browsers.remove(2);
        give_up::wait_for("the web view to be let go", || {
            hall.turn(&[true; 16], at(30));
            (hall.views.len() == 15).then_some(())
        });
        let mut unknown = opens(&mut hall, "itself", 99, at(31));
        let mut newer = vec![opens(&mut hall, "user", 100, at(40))];
        assert_eq!(code(&mut unknown), Some(4005));
        // 0, 1, then 3 and 4, which are at 2 and 3 now.
        for expected in 0..4 {
            newer.push(opens(&mut hall, "user", 101 + expected, at(41 + expected)));
            assert_eq!(closed(&mut browsers), [expected]);
        }
    }

    /// WLIM-01 (M10): whatever a user types, taps or asks for is a use, and
    /// what a page sends by itself is none.
    #[test]
    fn wlim_01_what_a_user_does_is_a_use_and_what_a_page_reports_is_none() {
        let text = |message: Value| Frame::text(message.to_string());
        let paste = json!({ "type": "paste", "id": 1, "session": "0b7c", "restoration": 1 });
        for (message, uses) in [
            (Frame::binary(vec![0, 0, 0, 1, 0, b'a']), true),
            (Frame::binary(vec![0, 0, 0, 1, 1, b'a']), true),
            (text(json!({ "type": "acted" })), true),
            (
                text(json!({ "type": "session_select", "id": 1, "session": "0b7c" })),
                true,
            ),
            (text(json!({ "type": "pairing_cancel", "id": 1 })), true),
            (text(paste), true),
            (report(true), false),
            (text(json!({ "type": "ping" })), false),
            (text(json!({ "type": "pong" })), false),
            (
                text(json!({ "type": "ack", "restoration": 1, "bytes": 1 })),
                false,
            ),
            (
                text(
                    json!({ "type": "policy_violation", "directive": "img-src", "blocked": "inline" }),
                ),
                false,
            ),
        ] {
            let mut hall = Hall::new();
            let mut first = opens(&mut hall, "user", 0, AT);
            let view = hall.lines.asked()[0].view;
            hall.lines.show(view, show(1, b"a"));
            hall.turn(&[false], AT);
            let mut others: Vec<Browser> = (1..16)
                .map(|page| opens(&mut hall, "user", page, at(page)))
                .collect();
            let name = format!("{message:?}");
            sends(&mut hall, 0, first.get_ref(), message, at(20));
            let _newer = opens(&mut hall, "user", 100, at(21));
            let displaced = if uses { vec![0] } else { vec![] };
            assert_eq!(closed(&mut others), displaced, "{name}");
            if !uses {
                assert_eq!(ends(&mut first), 4005, "{name}");
            }
        }
    }

    /// WLIM-01 (M10): a page takes the parts of a snapshot by itself, so
    /// that is no use. Asking for the snapshot was one.
    #[test]
    fn wlim_01_taking_a_part_is_no_use() {
        let mut seat = Seat {
            page: crate::showing::coming_tests::page("0"),
            visible: true,
            used: Some(at(1)),
            displaces: false,
        };
        seat.hears(&Message::PartAck { id: 1, number: 0 }, at(2));
        assert_eq!(seat.used, Some(at(1)));
        let session = "0b7c".to_owned();
        seat.hears(&Message::SnapshotTake { id: 2, session }, at(3));
        assert_eq!(seat.used, Some(at(3)));
    }

    /// Of the pages whose web views are gone the latest 64 are known.
    #[test]
    fn when_the_latest_64_pages_were_used_is_remembered() {
        let page = |id: usize| crate::showing::coming_tests::page(&id.to_string());
        let mut uses = Uses::default();
        for id in 0..65 {
            uses.remember(page(id), Some(at(id)));
        }
        assert_eq!(uses.of(&page(0)), None);
        assert_eq!(uses.of(&page(1)), Some(at(1)));
        assert_eq!(uses.of(&page(64)), Some(at(64)));
        // One that is known already takes no other's room.
        uses.remember(page(1), Some(at(70)));
        assert_eq!(uses.of(&page(1)), Some(at(70)));
        assert_eq!(uses.of(&page(2)), Some(at(2)));
        uses.remember(page(65), None);
        assert_eq!(uses.of(&page(2)), None);
        assert_eq!(uses.of(&page(1)), Some(at(70)));
    }
}
