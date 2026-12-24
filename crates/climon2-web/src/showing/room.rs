//! Room for a web view in the monitor's memory (#1384; resolution #1134,
//! items 3 to 5), on its way between the loop and the library's thread.
//! What a web view may ever hold is reserved whole before anything is kept
//! for it. The loop makes its line, and that wants room. The library's
//! thread, which has the account of the memory, finds it room or says what
//! is missing ([`Room`]). Until it has room the library's thread does
//! nothing that the web view asked, and the loop reads nothing more from
//! it.
//!
//! A web view holds its room until its connection is over. One that is
//! away holds none: from its loss on nothing waits for it (`away`).
use super::{Exchange, Line, Slot, Viewing};

/// Whether a web view has room in the monitor's memory.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Room {
    /// The library's thread was not asked yet, or is asked again.
    Wanted,
    /// All that it may hold is reserved.
    Held,
    /// There is none, and there would be with one web view fewer.
    Short,
    /// There is none, whichever one web view went.
    Refused,
}

impl Slot {
    /// Whether what it may hold is reserved: it has room, and its
    /// connection is not over.
    fn holds_room(&self) -> bool {
        self.room == Room::Held && !self.gone && !self.away
    }
}

impl Line {
    pub(crate) fn room(&self) -> Room {
        let room = self.exchange.with(self.view, |slot| slot.room);
        room.unwrap_or(Room::Held)
    }

    /// Whether more is read from the web view now: it has room, and fewer of
    /// its asks wait than may.
    pub(crate) fn takes_more(&self) -> bool {
        self.room() == Room::Held && !self.full()
    }

    /// Another web view gave way: the library's thread looks again.
    pub(crate) fn wants_room(&self) {
        self.exchange
            .with(self.view, |slot| slot.room = Room::Wanted);
    }
}

/// The library's side.
impl Exchange {
    /// How many web views hold room, and those that want some, in the order
    /// they said `hello`.
    pub(crate) fn rooms(&self) -> (usize, Vec<Viewing>) {
        let slots = self.slots();
        let held = slots.slots.values().filter(|slot| slot.holds_room());
        let wanting = |slot: &Slot| slot.room == Room::Wanted && !slot.gone;
        let waiting = slots.slots.iter().filter(|(_, slot)| wanting(slot));
        (held.count(), waiting.map(|(view, _)| *view).collect())
    }

    /// `view`, which wanted room, has this.
    pub(crate) fn finds(&self, view: Viewing, room: Room) {
        self.with(view, |slot| slot.room = room);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // Each expectation is written from resolution #1134 (items 3 to 5): a
    // web view's whole reservation is taken before it is served.
    use super::super::{Ask, tests::VIEWED};
    use super::*;

    impl Exchange {
        /// The line of a web view that has room already.
        pub(crate) fn line(&self, report: super::super::Report) -> Line {
            let line = self.opens(report);
            self.finds(line.view, Room::Held);
            line
        }

        /// Finds the web views that want room what `room` says of how many
        /// have it, in place of the library's thread. Whether one wanted
        /// some.
        pub(crate) fn grants(&self, room: impl Fn(usize) -> Room) -> bool {
            let (mut held, waiting) = self.rooms();
            for view in &waiting {
                let found = room(held);
                held += usize::from(found == Room::Held);
                self.finds(*view, found);
            }
            !waiting.is_empty()
        }
    }

    /// WLIM-02: what a web view asks reaches the library's thread once it
    /// has room, all of it, and not before, whatever it lacks.
    #[test]
    fn wlim_02_a_web_view_without_room_asks_nothing() {
        let exchange = Exchange::default();
        let line = exchange.opens(VIEWED);
        line.ask(Ask::Opens("0b7c".to_owned()));
        for lacks in [Room::Wanted, Room::Short, Room::Refused] {
            exchange.finds(line.view, lacks);
            assert_eq!(line.room(), lacks);
            assert_eq!(exchange.asked(), [], "{lacks:?}");
        }
        exchange.finds(line.view, Room::Held);
        let asked = exchange.asked();
        assert_eq!(asked.len(), 1);
        let asks = [Ask::Report(VIEWED), Ask::Opens("0b7c".to_owned())];
        assert_eq!(asked[0].asks, asks);
    }

    /// One that goes with no room was nothing to the library's thread, and
    /// is not named to it. No room is kept or looked for on its behalf.
    #[test]
    fn a_web_view_that_goes_without_room_is_never_named() {
        let exchange = Exchange::default();
        let line = exchange.opens(VIEWED);
        assert_eq!(exchange.rooms(), (0, vec![line.view]));
        drop(line);
        assert_eq!(exchange.rooms(), (0, vec![]));
        assert_eq!(exchange.asked(), []);
        assert!(exchange.slots().slots.is_empty());
    }

    /// WLIM-02: a web view holds its room until its connection is over or
    /// lost. One that lacks room is looked at again once it wants it again.
    #[test]
    fn wlim_02_room_is_held_while_the_connection_lasts() {
        let exchange = Exchange::default();
        let [first, second, third] = [(); 3].map(|()| exchange.line(VIEWED));
        let new = exchange.opens(VIEWED);
        assert_eq!(exchange.rooms(), (3, vec![new.view]));
        exchange.finds(new.view, Room::Short);
        assert_eq!(exchange.rooms(), (3, vec![]));
        first.lingers();
        assert_eq!(exchange.rooms(), (2, vec![]));
        drop(second);
        assert_eq!(exchange.rooms(), (1, vec![]));
        new.wants_room();
        assert_eq!(exchange.rooms(), (1, vec![new.view]));
        assert_eq!(third.room(), Room::Held);
    }
}
