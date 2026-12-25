//! What the web views may hold counts against the monitor's memory (#1384;
//! resolution #1134, items 3 to 5): at the start of each turn the library's
//! thread reserves for every web view that is connected all that it may
//! ever hold, in the monitor library's own account of
//! `monitor.limits.memory.total_bytes`. There history yields before a web
//! view is told that there is no room; who gives way after that is decided
//! where the web views' connections are (`views::memory`).
//!
//! It is one number for all of them, made anew from who is there, so a web
//! view that goes gives its room back whatever way it went.
use super::viewers::{Sessions, Viewers};
use crate::{
    showing::{ASKS_MOST, Exchange, LIVE_MOST, Room},
    socket::{BUFFER_BYTES, MESSAGE_MOST},
    views::PASTE_MOST,
};
use climon2_core::config::web::{WEB_VIEW_BESIDE_SHOW, WEB_VIEW_STATES};

/// The limits that hold a web view's buffers are what the shared check of
/// the settings counts for them: a limit that changes here changes there.
const _: () = assert!(
    WEB_VIEW_BESIDE_SHOW as usize
        == LIVE_MOST
            + 2 * (MESSAGE_MOST + BUFFER_BYTES)
            + PASTE_MOST
            + (ASKS_MOST + WEB_VIEW_STATES as usize) * MESSAGE_MOST
);

impl<H: Copy + Eq> Viewers<H> {
    /// Reserves what the web views on `exchange` may hold, and finds room
    /// for those that want it, or says what they lack.
    pub(super) fn reserves<S: Sessions<Holder = H>>(&self, sessions: &mut S, exchange: &Exchange) {
        let each = self.budget + WEB_VIEW_BESIDE_SHOW as usize;
        let (mut held, waiting) = exchange.rooms();
        // As many as before or fewer: that is always granted.
        let _ = sessions.reserve(held * each);
        for view in waiting {
            let room = match sessions.reserve((held + 1) * each) {
                Ok(()) => Room::Held,
                Err(short) if short <= each => Room::Short,
                Err(_) => Room::Refused,
            };
            held += usize::from(room == Room::Held);
            exchange.finds(view, room);
        }
    }
}

#[cfg(test)]
mod tests {
    // WLIM-02 of the web monitor acceptance documents, at Contract, against
    // a monitor library that the test plays. Each expectation is written
    // from that row and from resolution #1134 (items 3 to 5).
    use super::super::viewers::tests::{BUDGET, SESSION, Shown};
    use super::*;
    use crate::showing::{Ask, Request, tests::VIEWED};

    /// What one web view reserves: its `show`, 1 MiB that waits behind it,
    /// a message each way with 4 KiB of its socket's, a paste of 1 MiB, 16
    /// messages that wait and the 8 states it was told last.
    const EACH: usize = BUDGET + 2 * 1_048_576 + 2 * (65_536 + 4096) + 24 * 65_536;

    /// WLIM-02: each web view that is there reserves all that it may hold,
    /// from its first turn until its connection is over or lost.
    #[test]
    fn wlim_02_each_connected_web_view_reserves_all_it_may_hold() {
        let mut shown = Shown::new();
        assert_eq!(shown.played.reserved, EACH);
        let second = shown.exchange.opens(VIEWED);
        let third = shown.exchange.opens(VIEWED);
        shown.turn();
        assert_eq!(shown.played.reserved, 3 * EACH);
        assert_eq!([second.room(), third.room()], [Room::Held; 2]);
        second.lingers();
        shown.turn();
        assert_eq!(shown.played.reserved, 2 * EACH);
        drop((second, third));
        shown.turn();
        assert_eq!(shown.played.reserved, EACH);
    }

    /// WLIM-02: one that finds no room is told whether one web view fewer
    /// would make some. It joins nothing and what it asked waits, and the
    /// others keep what they have. With room it is served as any other.
    #[test]
    fn wlim_02_one_with_no_room_is_told_what_it_lacks() {
        let mut shown = Shown::new();
        shown.played.asked();
        let second = shown.exchange.opens(VIEWED);
        second.ask(Ask::Request(Request::Select(SESSION.to_owned())));
        for (most, room) in [
            (2 * EACH - 1, Room::Short),
            (EACH, Room::Short),
            (EACH - 1, Room::Refused),
            (0, Room::Refused),
        ] {
            shown.played.most = Some(most);
            second.wants_room();
            shown.turn();
            assert_eq!(second.room(), room, "{most}");
            assert_eq!(shown.played.reserved, EACH, "{most}");
            assert_eq!(shown.played.asked(), [""; 0], "{most}");
        }
        shown.played.most = Some(2 * EACH);
        shown.turn();
        assert_eq!(second.room(), Room::Refused, "it wants none again yet");
        second.wants_room();
        shown.turn();
        assert_eq!(shown.played.reserved, 2 * EACH);
        let asked = shown.played.asked();
        assert_eq!(asked[0], "join 2");
        assert!(asked.contains(&format!("select 2 {SESSION}")), "{asked:?}");
    }

    /// Of several that want the last room the one that said `hello` first
    /// has it, and that is counted for the next.
    #[test]
    fn the_last_room_is_the_first_ones() {
        let mut shown = Shown::new();
        let [second, third] = [(); 2].map(|()| shown.exchange.opens(VIEWED));
        shown.played.most = Some(2 * EACH);
        shown.turn();
        assert_eq!([second.room(), third.room()], [Room::Held, Room::Short]);
        assert_eq!(shown.played.reserved, 2 * EACH);
    }
}
