//! How a web view's connection ended, and what it carried while it lasted
//! (resolution #1132, items 2, 12 and 14): its close reason and its
//! counters, for its last record, and how many web views its paired
//! browser has left, for the terminal's line when the last one leaves.
//!
//! A web view ends once, when its connection is let go of. One that the
//! web monitor closed keeps the close code it was closed with, however its
//! connection ends after that. The counters hold numbers alone: how long,
//! how many bytes and messages, and how often. Nothing of a message is
//! kept for them.
use super::{Stage, View, Views};
use crate::{
    browsers::Paired,
    push::Subscribers,
    socket::{Heard, close},
};
use std::time::Duration;

/// Why a web view's connection is over.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Reason {
    /// The web monitor closed its socket with this close code.
    Closed(u16),
    /// Its page is on a newer connection.
    Replaced,
    /// It did not say `hello` in the time it had.
    NoHello,
    /// Nothing came from it for too long.
    Silent,
    /// Its browser ended the connection, or the connection was lost.
    Left,
}

impl Reason {
    /// The reason, as a record says it.
    pub(crate) fn word(self) -> &'static str {
        self.code().map_or_else(|| self.unclosed(), closed)
    }

    /// Why a connection that the web monitor did not close is over.
    fn unclosed(self) -> &'static str {
        match self {
            Self::Replaced => "page reconnected",
            Self::NoHello => "no hello",
            Self::Silent => "silent",
            _ => "left",
        }
    }

    /// The close code that the web monitor closed its socket with, if it
    /// did.
    pub(crate) fn code(self) -> Option<u16> {
        match self {
            Self::Closed(code) => Some(code),
            _ => None,
        }
    }
}

/// What the close code `code` of the web view protocol says, as a record
/// says it.
fn closed(code: u16) -> &'static str {
    let said = CLOSED.iter().find(|(of, _)| *of == code);
    said.map_or("closed", |(_, said)| *said)
}

/// What each close code that has words of its own says.
const CLOSED: [(u16, &str); 7] = [
    (close::RESTARTING, "restarting"),
    (close::STOPPED, "stopped"),
    (close::NOT_PAIRED, "not paired"),
    (close::WITHDRAWN, "address withdrawn"),
    (close::DISPLACED, "displaced"),
    (close::NO_ROOM, "no room"),
    (close::VIOLATION, "protocol violation"),
];

/// The messages that went one way, and the bytes they held.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Carried {
    pub(crate) bytes: usize,
    pub(crate) messages: usize,
}

impl Carried {
    /// One more message, of `bytes` bytes.
    pub(super) fn takes(&mut self, bytes: usize) {
        self.bytes += bytes;
        self.messages += 1;
    }

    /// What was `heard` from a browser, when it is a message.
    pub(super) fn hears(&mut self, heard: &Heard) {
        match heard {
            Heard::Said(text) => self.takes(text.len()),
            Heard::Bytes(bytes) => self.takes(bytes.len()),
            _ => {}
        }
    }
}

/// What a web view was sent of the sessions it showed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Drawn {
    /// How many `show` messages it was sent.
    pub(crate) restorations: usize,
    /// How often its acknowledged window had no room for what waited.
    pub(crate) stalls: usize,
    /// How often it was told that its session could not take its input.
    pub(crate) discarded: usize,
}

/// The counters of a web view that ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Counters {
    /// How long it was connected, on the web monitor's clock.
    pub(crate) connected: Duration,
    pub(crate) received: Carried,
    pub(crate) sent: Carried,
    pub(crate) drawn: Drawn,
    /// How many notifications its paired browser was sent meanwhile.
    pub(crate) notifications: u64,
}

/// A web view that ended.
#[derive(Debug)]
pub(crate) struct Ended {
    pub(crate) browser: Paired,
    /// How many web views that browser has left.
    pub(crate) views: usize,
    pub(crate) reason: Reason,
    pub(crate) counted: Counters,
}

impl View {
    /// What it was sent of its sessions: as it stands while it is open,
    /// and as it stood when it was closed after that.
    fn drawn(&self) -> Drawn {
        match &self.stage {
            Stage::Open(open) => open.drawn(),
            _ => self.drawn,
        }
    }

    /// It is told nothing more from now on, and has until `until` to go.
    /// What it was sent of its sessions is kept for its last record.
    pub(super) fn ends_by(&mut self, until: Duration) {
        self.drawn = self.drawn();
        self.stage = Stage::Closing(until);
    }

    /// Why its connection, which is over at `now`, is over.
    fn why(&self, now: Duration) -> Reason {
        match (self.closed, &self.stage) {
            (Some(code), _) => Reason::Closed(code),
            (None, Stage::Closing(_)) => Reason::Replaced,
            (None, stage) => unclosed(stage, now),
        }
    }

    /// It as it ended at `now`, with `views` web views of its paired
    /// browser left.
    fn ended(&self, views: usize, now: Duration, notifications: &Subscribers) -> Ended {
        Ended {
            browser: self.browser.paired.clone(),
            views,
            reason: self.why(now),
            counted: self.counted(now, notifications),
        }
    }

    /// Its counters at `now`, with what `notifications` says its paired
    /// browser was sent.
    fn counted(&self, now: Duration, notifications: &Subscribers) -> Counters {
        let sent = notifications.sent_to(&self.browser.paired.id());
        Counters {
            connected: now.saturating_sub(self.accepted),
            received: self.received,
            sent: self.sent,
            drawn: self.drawn(),
            notifications: sent.saturating_sub(self.notified),
        }
    }
}

/// Why the connection of a web view that the web monitor did not close,
/// and that has come as far as `stage`, is over at `now`.
fn unclosed(stage: &Stage, now: Duration) -> Reason {
    if stage.left() {
        Reason::Replaced
    } else if stage.late(now) {
        Reason::NoHello
    } else if stage.silent(now) {
        Reason::Silent
    } else {
        Reason::Left
    }
}

impl Views {
    /// The connection of `view`, which is no longer among the web views,
    /// is over at `now`.
    pub(super) fn ends(&mut self, view: &View, now: Duration, notifications: &Subscribers) {
        let its = |paired: &&Paired| paired.is(&view.browser.paired);
        let views = self.paired().filter(its).count();
        self.ended.push(view.ended(views, now, notifications));
    }

    /// The web monitor ends at `now`: every web view that is still
    /// connected ends with it, in the order they signed in. Their
    /// connections are left as they are, for a browser that has yet to
    /// read its close.
    pub(crate) fn left(&mut self, now: Duration, notifications: &Subscribers) {
        for (index, view) in self.views.iter().enumerate() {
            let its = |later: &&View| later.browser.paired.is(&view.browser.paired);
            let views = self.views[index + 1..].iter().filter(its).count();
            self.ended.push(view.ended(views, now, notifications));
        }
    }

    /// Each web view that ended since this was last asked, in that order.
    pub(crate) fn ended(&mut self) -> Vec<Ended> {
        std::mem::take(&mut self.ended)
    }
}

#[cfg(test)]
mod tests {
    // WLOG-01 of the web monitor acceptance documents, at Contract: why a
    // web view ended and what its counters hold, against browsers that the
    // test plays, on a clock that the test moves. Each expectation is
    // written from that row, from resolution #1132 (items 2 and 12) and
    // from the web view protocol's close codes.
    use super::*;
    use crate::{
        browsers,
        heartbeat::SILENCE,
        hello::tests::HELLO,
        key::tests::BASE_POINT,
        pairing::tests::browser as named,
        push::tests::SUBSCRIPTION,
        showing::{Viewing, tests::show},
        signin::tests::{HERE, paired_at},
        socket::tests::{browser, framed, roomy},
        views::{
            HELLO_WITHIN,
            seats::tests::{connects, hello, opens},
            showing::tests::{acks, draws},
            tests::{AT, FIRST, Frame, Hall, MILLI, SECOND, told},
        },
    };
    use climon2_test_term::give_up;
    use serde_json::json;
    use std::{io::Write, net::TcpStream};
    use tungstenite::WebSocket;

    /// Turns at `now`, every web view ready, until `left` web views are
    /// left, and gives those that ended.
    fn until(hall: &mut Hall, left: usize, now: Duration) -> Vec<Ended> {
        give_up::wait_for("the web view to be let go", || {
            let ready = vec![true; hall.views.len()];
            hall.turn(&ready, now);
            (hall.views.len() == left).then_some(())
        });
        hall.views.ended()
    }

    /// The reason and the views left of each of `ended`.
    fn why(ended: &[Ended]) -> Vec<(Reason, usize)> {
        let why = ended.iter().map(|ended| (ended.reason, ended.views));
        why.collect()
    }

    /// The one web view of `hall`, which said `hello`, and its number.
    fn opened(hall: &mut Hall) -> (WebSocket<TcpStream>, Viewing) {
        let browser = hall.opened();
        let view = hall.lines.asked().pop().unwrap().view;
        (browser, view)
    }

    /// D2, D12: a web view whose browser leaves ends once, as left, with
    /// how long it was connected and the messages and bytes each way: its
    /// `hello`, and the nine messages it was told at once.
    #[test]
    fn wlog_01_a_web_view_that_leaves_ends_with_what_it_carried() {
        let mut hall = Hall::new();
        let stream = hall.signs_in();
        hall.sent(&stream, vec![Frame::text(HELLO)], AT);
        let mut browser = browser(stream);
        let told: Vec<String> = FIRST
            .iter()
            .map(|_| browser.read().unwrap().into_text().unwrap().to_string())
            .collect();
        assert!(hall.views.ended().is_empty(), "it is still there");
        drop(browser);
        let ended = until(&mut hall, 0, AT + 9 * SECOND + MILLI);
        let [ended] = ended.as_slice() else {
            panic!("{ended:?}");
        };
        assert_eq!((ended.reason, ended.views), (Reason::Left, 0));
        assert_eq!(ended.browser, paired_at(HERE, "Phone"));
        let sent = Carried {
            bytes: told.iter().map(String::len).sum(),
            messages: 9,
        };
        let received = Carried {
            bytes: HELLO.len(),
            messages: 1,
        };
        let counted = Counters {
            connected: 9 * SECOND + MILLI,
            received,
            sent,
            drawn: Drawn::default(),
            notifications: 0,
        };
        assert_eq!(ended.counted, counted);
        assert!(hall.views.ended().is_empty(), "it ended once");
    }

    /// D2: a web view that the web monitor closed ends with its close
    /// code, once its connection is let go of and not before, and keeps
    /// what it carried until it was closed. What its browser sends after
    /// the close still counts as received.
    #[test]
    fn wlog_01_a_web_view_that_was_closed_ends_with_its_close_code() {
        let mut hall = Hall::new();
        let mut browser = hall.opened();
        let wrong = "{\"type\":\"no_such\"}";
        hall.sent(browser.get_ref(), vec![Frame::text(wrong)], AT);
        assert!(hall.views.ended().is_empty(), "it may still answer");
        let Frame::Close(Some(frame)) = browser.read().unwrap() else {
            panic!("no close");
        };
        assert_eq!(u16::from(frame.code), 4007);
        drop(browser);
        let ended = until(&mut hall, 0, AT + SECOND);
        assert_eq!(why(&ended), [(Reason::Closed(4007), 0)]);
        let counted = ended[0].counted;
        assert_eq!(counted.received.messages, 2);
        assert_eq!(counted.received.bytes, HELLO.len() + wrong.len());
        assert_eq!(counted.sent.messages, 9);
        assert_eq!(counted.connected, SECOND);
    }

    /// D2: a web view that never says `hello` ends as that when its ten
    /// seconds are over, and one that leaves before them left.
    #[test]
    fn wlog_01_a_web_view_that_says_no_hello_ends_as_that() {
        let mut hall = Hall::new();
        let _silent = hall.signs_in();
        hall.turn(&[false], AT + HELLO_WITHIN - MILLI);
        assert!(hall.views.ended().is_empty());
        hall.turn(&[false], AT + HELLO_WITHIN);
        let ended = hall.views.ended();
        assert_eq!(why(&ended), [(Reason::NoHello, 0)]);
        assert_eq!(ended[0].counted.received, Carried::default());
        assert_eq!(ended[0].counted.sent, Carried::default());
        assert_eq!(ended[0].counted.connected, HELLO_WITHIN);

        let early = hall.signs_in();
        drop(early);
        let ended = until(&mut hall, 0, AT + SECOND);
        assert_eq!(why(&ended), [(Reason::Left, 0)]);
    }

    /// D2: a web view from which nothing came for too long ends as
    /// silent.
    #[test]
    fn wlog_01_a_web_view_that_gives_nothing_for_too_long_ends_as_silent() {
        let mut hall = Hall::new();
        let _browser = hall.opened();
        hall.turn(&[false], AT + SILENCE - MILLI);
        assert!(hall.views.ended().is_empty());
        hall.turn(&[false], AT + SILENCE);
        assert_eq!(why(&hall.views.ended()), [(Reason::Silent, 0)]);
    }

    /// D2: a web view whose page is back on a newer connection ends as
    /// that, whether the page comes back to a session or to none, and
    /// the browser has the newer web view left.
    #[test]
    fn wlog_01_a_web_view_whose_page_reconnected_ends_as_that() {
        for session in [None, Some("a")] {
            let mut hall = Hall::new();
            let _first = opens(&mut hall, "user", 3, AT);
            let view = hall.lines.asked().pop().unwrap().view;
            let _back = connects(&mut hall, &hello("itself", 3, session), AT);
            // Back to a session, the first is kept until the library's
            // thread has let go of it.
            if session.is_some() {
                hall.turn(&[true, true], AT);
                assert!(hall.views.ended().is_empty(), "it is kept");
                hall.lines.forget(view);
            }
            let ended = until(&mut hall, 1, AT);
            assert_eq!(why(&ended), [(Reason::Replaced, 1)], "{session:?}");
        }
    }

    /// D14: each web view that ends says how many web views its paired
    /// browser has left, whatever another browser has.
    #[test]
    fn wlog_01_a_web_view_that_ends_says_how_many_its_browser_has_left() {
        let mut hall = Hall::new();
        let first = hall.signs_in();
        let second = hall.signs_in();
        let _other = hall.signs_in_as(Paired::at(named(BASE_POINT, "Desk"), 5), AT);
        drop(first);
        assert_eq!(why(&until(&mut hall, 2, AT)), [(Reason::Left, 1)]);
        drop(second);
        assert_eq!(why(&until(&mut hall, 1, AT)), [(Reason::Left, 0)]);
    }

    /// D2: when the web monitor stops, a web view that took the close and
    /// one that did not both end as stopped, in the order they signed in,
    /// and one that was closed before keeps its code. The last of a
    /// browser's web views is the one that leaves none.
    #[test]
    fn wlog_01_every_web_view_ends_when_the_web_monitor_stops() {
        let mut hall = Hall::new();
        let mut answers = hall.opened();
        let _stays = hall.signs_in();
        let mut wrong = hall.signs_in();
        wrong
            .write_all(&framed(vec![Frame::text("{\"type\":\"no_such\"}")]))
            .unwrap();
        give_up::wait_for("it to arrive", || hall.arrived(2).then_some(()));
        hall.turn(&[false, false, true], AT);
        let stopped = AT + 5 * SECOND;
        hall.views.stop(stopped);
        assert!(matches!(answers.read().unwrap(), Frame::Close(_)));
        let _ = answers.flush();
        give_up::wait_for("the answer to the close", || {
            hall.views
                .stopped(&[true, true, true], stopped, &hall.notifications);
            (hall.views.len() == 2).then_some(())
        });
        assert_eq!(why(&hall.views.ended()), [(Reason::Closed(4002), 2)]);
        hall.views.left(stopped, &hall.notifications);
        assert_eq!(hall.views.len(), 2, "their connections are left");
        let ended = hall.views.ended();
        let left = [(Reason::Closed(4002), 1), (Reason::Closed(4007), 0)];
        assert_eq!(why(&ended), left);
        assert_eq!(ended[0].counted.connected, 5 * SECOND);
    }

    /// D12: each `show` that a web view is sent counts as a restoration,
    /// and each time it is told that input was discarded counts once.
    #[test]
    fn wlog_01_restorations_and_discarded_input_are_counted() {
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        for number in 1..=3 {
            hall.lines.show(view, show(number, b"abc"));
            hall.turn(&[false], AT);
            assert_eq!(browser.read().unwrap().into_data().len(), 6);
            assert_eq!(browser.read().unwrap().into_data().len(), 3);
        }
        for _ in 0..2 {
            hall.lines.discards(view);
            hall.lines.discards(view);
            hall.turn(&[false], AT);
            assert_eq!(told(&mut browser), json!({ "type": "input_discarded" }));
        }
        drop(browser);
        let ended = until(&mut hall, 0, AT);
        let drawn = Drawn {
            restorations: 3,
            stalls: 0,
            discarded: 2,
        };
        assert_eq!(ended[0].counted.drawn, drawn);
        // What it was closed with is kept too: a violation ends an open one.
        let mut hall = Hall::new();
        let (mut browser, view) = opened(&mut hall);
        hall.lines.show(view, show(1, b"abc"));
        hall.turn(&[false], AT);
        hall.sent(browser.get_ref(), vec![Frame::text("{}")], AT);
        assert_eq!(browser.read().unwrap(), Frame::text("show 1"));
        drop(browser);
        let ended = until(&mut hall, 0, AT);
        assert_eq!(why(&ended), [(Reason::Closed(4007), 0)]);
        assert_eq!(ended[0].counted.drawn.restorations, 1);
    }

    /// The web view is sent the `show` `number`, whose restoration is one
    /// message longer than its window has room for, and has read all that
    /// its window lets through. Three more turns find it so.
    fn fills(
        hall: &mut Hall,
        mut browser: WebSocket<TcpStream>,
        view: Viewing,
        number: u32,
    ) -> WebSocket<TcpStream> {
        hall.lines.show(view, show(number, &vec![b'r'; 589_824]));
        hall.turn(&[false], AT);
        let shown = Frame::text(format!("show {number}"));
        assert_eq!(browser.read().unwrap(), shown);
        let browser = draws(hall, browser, 524_288);
        for _ in 0..3 {
            hall.turn(&[false], AT);
        }
        browser
    }

    /// D12: the acknowledged window stalls when something of the session
    /// waits that it has no room for, once until bytes are sent again,
    /// however many turns find it so. A web view with nothing waiting
    /// does not stall.
    #[test]
    fn wlog_01_a_window_that_has_no_room_for_what_waits_stalls_once() {
        let mut hall = Hall::new();
        let (browser, view) = opened(&mut hall);
        roomy(browser.get_ref());
        let stalls = |hall: &Hall| {
            let Stage::Open(open) = &hall.views.views[0].stage else {
                panic!("not open");
            };
            open.drawn().stalls
        };
        hall.turn(&[false], AT);
        assert_eq!(stalls(&hall), 0, "nothing waits");
        // 512 KiB fill the window, and one more message waits behind them.
        let browser = fills(&mut hall, browser, view, 1);
        assert_eq!(stalls(&hall), 1);
        // It acknowledges, the rest is sent, and it stalls no more.
        hall.sent(browser.get_ref(), vec![acks(1, 524_288)], AT);
        let browser = draws(&mut hall, browser, 65_536);
        hall.turn(&[false], AT);
        assert_eq!(stalls(&hall), 1);
        // A second time is a second stall.
        hall.sent(browser.get_ref(), vec![acks(1, 589_824)], AT);
        let browser = fills(&mut hall, browser, view, 2);
        assert_eq!(stalls(&hall), 2);
        drop(browser);
        let ended = until(&mut hall, 0, AT);
        assert_eq!(ended[0].counted.drawn.stalls, 2);
        assert_eq!(ended[0].counted.drawn.restorations, 2);
    }

    /// D12: the notifications that a web view's paired browser was sent
    /// while the web view was connected are counted, and none from before
    /// it signed in.
    #[test]
    fn wlog_01_notifications_sent_meanwhile_are_counted() {
        let mut hall = Hall::new();
        let phone = paired_at(HERE, "Phone");
        browsers::add(hall.home.path(), &phone.browser, AT).unwrap();
        // Each time notifications are turned on, one test notification is
        // sent, which the push service of these tests takes.
        let mut all = 0;
        let mut sent = |hall: &mut Hall, times: u64| {
            for _ in 0..times {
                let notifications = &mut hall.notifications;
                notifications.turn_off(&phone.browser).unwrap();
                let on = notifications.turn_on(&phone.browser, SUBSCRIPTION.into(), false);
                assert_eq!(on, Some(Ok(())));
                all += 1;
                give_up::wait_for("the notification to be sent", || {
                    (hall.notifications.sent_to(&phone.id()) == all).then_some(())
                });
            }
        };
        sent(&mut hall, 2);
        let first = hall.signs_in();
        sent(&mut hall, 3);
        let second = hall.signs_in();
        sent(&mut hall, 4);
        drop(first);
        let ended = until(&mut hall, 1, AT);
        assert_eq!(ended[0].counted.notifications, 7);
        drop(second);
        let ended = until(&mut hall, 0, AT);
        assert_eq!(ended[0].counted.notifications, 4);
    }

    /// Each close code of the web view protocol has its word in a record,
    /// and so has each other reason.
    #[test]
    fn each_reason_has_its_word_and_only_a_close_has_a_code() {
        let closed = [
            (4001, "restarting"),
            (4002, "stopped"),
            (4003, "not paired"),
            (4004, "address withdrawn"),
            (4005, "displaced"),
            (4006, "no room"),
            (4007, "protocol violation"),
            (4000, "closed"),
            (4008, "closed"),
        ];
        for (code, word) in closed {
            assert_eq!(Reason::Closed(code).word(), word);
            assert_eq!(Reason::Closed(code).code(), Some(code));
        }
        let others = [
            (Reason::Replaced, "page reconnected"),
            (Reason::NoHello, "no hello"),
            (Reason::Silent, "silent"),
            (Reason::Left, "left"),
        ];
        for (reason, word) in others {
            assert_eq!(reason.word(), word);
            assert_eq!(reason.code(), None);
        }
    }
}
