//! A web view that finds the monitor's memory short (#1384; resolution
//! #1134, item 5). History yielded already where the memory is accounted
//! (`library::reserving`). What is left is a web view that gives way, in the
//! order in which one does for a seat ([`super::seats`]), or the new one
//! goes.
//!
//! - One that its user opened displaces one web view, when that is enough
//!   to make room for it: that one is closed with 4005, and the new one
//!   waits for its room again. No other gives way for it after that.
//! - One whose page connected by itself displaces nobody.
//! - One for which there is no room is closed with 4006. It was told
//!   nothing and has asked nothing of a session.
//!
//! The terminal says each of the two, and names the setting to raise. The
//! page does not: whoever is at a browser may not be at the computer.
use super::{
    Stage, View, Views,
    seats::{Seat, Why},
};
use crate::{showing::Room, socket::close};
use std::time::Duration;

impl View {
    /// What its line has, once it said `hello`.
    fn room(&self) -> Option<Room> {
        match &self.stage {
            Stage::Open(open) => Some(open.shows.line().room()),
            _ => None,
        }
    }

    /// Whether another web view may give way for this one. It may once.
    fn displaces(&mut self) -> bool {
        let seat = match &mut self.stage {
            Stage::Open(open) => open.seat.as_mut(),
            _ => None,
        };
        seat.is_some_and(Seat::displaces)
    }

    fn wants_room(&self) {
        if let Stage::Open(open) = &self.stage {
            open.shows.line().wants_room();
        }
    }
}

impl Views {
    /// What the web view at `index` lacks of the monitor's memory at `now`
    /// is made room for, or it is closed.
    pub(super) fn finds_room(&mut self, index: usize, now: Duration) {
        match self.views[index].room() {
            Some(Room::Short) => self.is_short(index, now),
            Some(Room::Refused) => self.has_no_room(index, now),
            _ => {}
        }
    }

    /// One web view fewer would make room for the one at `index`.
    fn is_short(&mut self, index: usize, now: Duration) {
        let holds = |view: &View| view.room() == Some(Room::Held);
        if self.views[index].displaces() && self.gives_way(holds, Why::Memory, now) {
            // Only now, so that the library's thread finds the other gone.
            self.views[index].wants_room();
        } else {
            self.has_no_room(index, now);
        }
    }

    fn has_no_room(&mut self, index: usize, now: Duration) {
        let view = &mut self.views[index];
        view.closes(close::NO_ROOM, now);
        let paired = view.browser.paired.clone();
        self.displaced.push((paired, Why::NoRoom));
    }
}

#[cfg(test)]
mod tests {
    // WLIM-02 of the web monitor acceptance documents, in the crate: who
    // gives way when the monitor's memory is short, against browsers that
    // the test plays and a memory that it says the state of. Each
    // expectation is written from that row, from resolution #1134 (items 3
    // to 5 and 10) and from the web view protocol's close codes.
    use super::super::seats::tests::{
        Browser, at, closed, code, connects, ends, hello, opens, report, sends,
    };
    use super::*;
    use crate::{
        showing::{Ask, coming_tests::viewing},
        signin::tests::{HERE, paired_at},
        socket::tests::framed,
        views::tests::{FIRST, Frame, Hall, quiet, said},
    };
    use climon2_test_term::give_up;
    use serde_json::json;
    use std::io::Write;

    /// Memory for three web views.
    fn three(held: usize) -> Room {
        if held < 3 { Room::Held } else { Room::Short }
    }

    /// Three web views that were opened by hand, of which the last is not
    /// visible, and memory for no other.
    fn full() -> (Hall, Vec<Browser>) {
        let mut hall = Hall::new();
        hall.room = three;
        let browsers: Vec<_> = (0..3)
            .map(|page| opens(&mut hall, "user", page, at(page)))
            .collect();
        sends(&mut hall, 2, browsers[2].get_ref(), report(false), at(5));
        (hall, browsers)
    }

    /// Why web views were closed since this was last asked, each of "Phone".
    fn told(hall: &mut Hall) -> Vec<Why> {
        let told = hall.views.displaced().into_iter();
        let phone = paired_at(HERE, "Phone").id();
        told.map(|(paired, why)| {
            assert_eq!(paired.id(), phone);
            why
        })
        .collect()
    }

    /// WLIM-02: for one that its user opened a web view gives way, in the
    /// order in which one does for a seat: the hidden one, then the one
    /// used longest ago. It is closed with 4005 and told of, and the new
    /// one is served as any other.
    #[test]
    fn wlim_02_one_opened_by_hand_displaces_in_the_order_of_the_seats() {
        let (mut hall, mut browsers) = full();
        let mut newer = Vec::new();
        for (number, expected) in [2, 0, 1].into_iter().enumerate() {
            let now = at(10 + number);
            newer.push(connects(&mut hall, &hello("user", 10 + number, None), now));
            hall.turn(&[], now);
            assert_eq!(closed(&mut browsers), [expected]);
            assert_eq!(told(&mut hall), [Why::Memory]);
            let new = newer.last_mut().unwrap();
            assert_eq!(FIRST.map(|_| said(new)), FIRST);
        }
        assert_eq!(closed(&mut newer), [0; 0]);
        assert_eq!(hall.lines.rooms(), (3, vec![]));
    }

    /// WLIM-02: one gives way for each new web view, and no more. When the
    /// memory went to something else meanwhile, the new one is closed with
    /// 4006.
    #[test]
    fn wlim_02_one_web_view_gives_way_for_another_and_no_more() {
        let (mut hall, mut browsers) = full();
        hall.room = |_| Room::Short;
        let mut new = connects(&mut hall, &hello("user", 10, None), at(10));
        hall.turn(&[], at(10));
        assert_eq!(code(&mut new), Some(4006));
        assert_eq!(closed(&mut browsers), [2]);
        assert_eq!(told(&mut hall), [Why::Memory, Why::NoRoom]);
    }

    /// WLIM-02: one whose page connected by itself displaces nobody, and
    /// neither does one that no single web view could make room for. It is
    /// closed with 4006, is told nothing before that and asks nothing.
    #[test]
    fn wlim_02_one_with_no_room_is_closed_with_4006_and_nobody_gives_way() {
        let refused: fn(usize) -> Room = |_| Room::Refused;
        for (opened, room) in [("itself", three as fn(usize) -> Room), ("user", refused)] {
            let (mut hall, mut browsers) = full();
            hall.lines.asked();
            hall.room = room;
            let mut new = connects(&mut hall, &hello(opened, 10, None), at(10));
            assert_eq!(code(&mut new), Some(4006), "{opened}");
            assert_eq!(closed(&mut browsers), [0; 0], "{opened}");
            assert_eq!(told(&mut hall), [Why::NoRoom], "{opened}");
            assert_eq!(hall.lines.asked().len(), 3, "{opened}");
        }
    }

    /// WLIM-02: only a web view that has room makes some by going. One that
    /// waits for its own is left alone, and so with no other the new one
    /// goes.
    #[test]
    fn wlim_02_one_that_waits_for_room_does_not_give_way() {
        let mut hall = Hall::new();
        hall.room = |_| Room::Wanted;
        let waits = connects(&mut hall, &hello("user", 0, None), at(0));
        let mut new = connects(&mut hall, &hello("user", 1, None), at(1));
        hall.lines.finds(viewing(1), Room::Short);
        hall.turn(&[], at(2));
        assert_eq!(code(&mut new), Some(4006));
        assert!(quiet(waits.get_ref()));
        assert_eq!(told(&mut hall), [Why::NoRoom]);
    }

    /// WLIM-02: until it has room a web view is told nothing and nothing
    /// more is read from it. Then what it sent meanwhile is done.
    #[test]
    fn wlim_02_a_web_view_is_served_once_it_has_room() {
        let mut hall = Hall::new();
        hall.room = |_| Room::Wanted;
        let mut new = connects(&mut hall, &hello("user", 0, None), at(0));
        let select = json!({ "type": "session_select", "id": 1, "session": "0b7c" });
        let mut stream = new.get_ref();
        stream
            .write_all(&framed(vec![Frame::text(select.to_string())]))
            .unwrap();
        give_up::wait_for("the request to arrive", || hall.reached(0).then_some(()));
        for _ in 0..3 {
            hall.turn(&[true], at(1));
            assert!(quiet(new.get_ref()));
            assert_eq!(hall.lines.asked(), []);
        }
        hall.room = |_| Room::Held;
        hall.turn(&[true], at(2));
        hall.turn(&[true], at(2));
        assert_eq!(FIRST.map(|_| said(&mut new)), FIRST);
        let asked = hall.lines.asked();
        let selects = |ask: &Ask| matches!(ask, Ask::Request(_));
        assert!(asked[0].asks.iter().any(selects), "{asked:?}");
    }

    /// One whose connection is lost before it had room has no 15 seconds:
    /// nothing was done for it, and nothing is kept.
    #[test]
    fn one_lost_before_it_had_room_is_not_kept() {
        let mut hall = Hall::new();
        hall.room = |_| Room::Wanted;
        let new = connects(&mut hall, &hello("user", 0, None), at(0));
        drop(new);
        give_up::wait_for("the web view to be let go", || {
            hall.turn(&[true], at(0) + crate::heartbeat::SILENCE);
            (hall.views.len() == 0).then_some(())
        });
        assert_eq!(hall.lines.rooms(), (0, vec![]));
    }

    /// WLIM-02, WLOSS-10: the room of a page that connects by itself while
    /// its earlier connection still stands is its own, so it is let in where
    /// there is room for no other.
    #[test]
    fn wlim_02_a_page_that_is_back_takes_its_own_room() {
        let (mut hall, mut browsers) = full();
        let back = hello("itself", 1, Some("0b7c"));
        let mut back = connects(&mut hall, &back, at(10));
        assert_eq!(hall.lines.rooms(), (3, vec![]));
        hall.lines.came(viewing(3));
        hall.turn(&[], at(10));
        assert_eq!(FIRST.map(|_| said(&mut back)), FIRST);
        assert_eq!(closed(&mut browsers), [0; 0]);
        assert_eq!(told(&mut hall), []);
        hall.views.gives_way(|_| true, Why::Most, at(11));
        assert_eq!(closed(&mut browsers), [2]);
        hall.views.gives_way(|_| true, Why::Most, at(11));
        hall.views.gives_way(|_| true, Why::Most, at(11));
        assert_eq!(ends(&mut back), 4005);
    }
}
