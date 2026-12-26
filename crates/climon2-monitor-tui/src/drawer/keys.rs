//! The small sessions drawer's keys while it has the focus (#857): the
//! highlight moves without wrapping or switching, Enter switches to it,
//! Escape gives the focus back, `/` asks for the large drawer, Delete for
//! the confirmation, `Tab` and `Shift+Tab` for the stop on either side, and
//! `+` and `-` change the width. Pure.
use super::*;

impl SessionsDrawer {
    /// A key while the drawer has the focus, in `place`.
    pub(crate) fn key(&mut self, key: &Key, rows: &[View], place: Place, cols: u16) -> Asked {
        let action = match key {
            Key::Cursor(final_byte) => found(&CURSORS, final_byte),
            Key::Bytes(bytes) => found(&BYTES, &bytes.as_slice()),
            Key::Escape => Some(Self::escaped as Action),
            _ => None,
        };
        action.map_or(Asked::Nothing, |action| {
            action(self, Pressed { rows, place, cols })
        })
    }

    /// Escape gives the focus back to the session.
    fn escaped(&mut self, _: Pressed) -> Asked {
        self.focused = false;
        Asked::Returned
    }

    /// Up, Down, Page Up and Page Down move the highlight `pages` pages,
    /// or `by` rows, without wrapping.
    fn moved(&mut self, pressed: Pressed, by: isize, pages: isize) -> Asked {
        let page = isize::try_from(pressed.place.page()).unwrap_or(isize::MAX);
        let moved = Move::By(by.saturating_add(pages.saturating_mul(page)));
        self.navigate(moved, pressed.rows, pressed.place);
        Asked::Nothing
    }

    /// Home and End move the highlight to the first or the last row.
    fn jumped(&mut self, pressed: Pressed, last: bool) -> Asked {
        let index = if last {
            pressed.rows.len().saturating_sub(1)
        } else {
            0
        };
        self.navigate(Move::To(index), pressed.rows, pressed.place);
        Asked::Nothing
    }

    /// Enter switches to the highlighted row and gives the focus back;
    /// with none highlighted it does nothing.
    fn enter(&mut self, rows: &[View]) -> Asked {
        let Some(id) = self.highlighted(rows) else {
            return Asked::Nothing;
        };
        self.focused = false;
        Asked::Switch(id)
    }

    /// Widens the drawer `by` cells on a host `cols` wide, as far as a
    /// [`chosen`] width goes; there nothing changes, nor while it shows
    /// collapsed.
    fn widen(&mut self, Pressed { place, cols, .. }: Pressed, by: i32) -> Asked {
        if place.shape() == Shape::Blocks {
            return Asked::Nothing;
        }
        let cells = self.small.cells(cols);
        let wanted = u16::try_from(i32::from(cells) + by).unwrap_or_default();
        self.resized(chosen(wanted, cols), cells)
    }

    /// Moves the highlight without wrapping and keeps it in view; with
    /// nothing highlighted, highlights the first row.
    fn navigate(&mut self, moved: Move, rows: &[View], place: Place) {
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let index = self.index(rows);
        let target = match (index, moved) {
            (None, _) => 0,
            (Some(index), Move::By(by)) => index.saturating_add_signed(by).min(last),
            (Some(_), Move::To(to)) => to,
        };
        self.highlight = Some(rows[target].id.clone());
        self.scroll_to(target, rows.len(), place);
    }
}

/// A move of the highlight.
#[derive(Clone, Copy)]
enum Move {
    By(isize),
    To(usize),
}

/// What a key acts on: the rows listed, where the drawer is and the
/// host's columns.
#[derive(Clone, Copy)]
struct Pressed<'a> {
    rows: &'a [View],
    place: Place,
    cols: u16,
}

/// What a key does to the focused drawer.
type Action = fn(&mut SessionsDrawer, Pressed) -> Asked;

/// The arrows and Home and End as cursor keys, by their final byte.
const CURSORS: [(u8, Action); 4] = [
    (b'A', |drawer, pressed| drawer.moved(pressed, -1, 0)),
    (b'B', |drawer, pressed| drawer.moved(pressed, 1, 0)),
    (b'H', |drawer, pressed| drawer.jumped(pressed, false)),
    (b'F', |drawer, pressed| drawer.jumped(pressed, true)),
];

/// Every other key the drawer acts on, by its bytes; any other does
/// nothing.
const BYTES: [(&[u8], Action); 11] = [
    (b"\x1b[5~", |drawer, pressed| drawer.moved(pressed, 0, -1)),
    (b"\x1b[6~", |drawer, pressed| drawer.moved(pressed, 0, 1)),
    (b"\x1b[1~", |drawer, pressed| drawer.jumped(pressed, false)),
    (b"\x1b[4~", |drawer, pressed| drawer.jumped(pressed, true)),
    (b"\r", |drawer, pressed| drawer.enter(pressed.rows)),
    (b"\t", |_, _| Asked::Walk(true)),
    (b"\x1b[Z", |_, _| Asked::Walk(false)),
    (b"/", |_, _| Asked::Large),
    (b"\x1b[3~", |_, _| Asked::Delete),
    (b"+", |drawer, pressed| drawer.widen(pressed, 1)),
    (b"-", |drawer, pressed| drawer.widen(pressed, -1)),
];

/// The action `table` gives `key`, if any.
fn found<K: PartialEq>(table: &[(K, Action)], key: &K) -> Option<Action> {
    table
        .iter()
        .find(|(listed, _)| listed == key)
        .map(|&(_, action)| action)
}

/// Whether `input` is for the drawer while it has the focus: keys only;
/// pastes and everything else reach nothing.
pub(crate) fn keyed(input: &Routed) -> Option<&Key> {
    match input {
        Routed::Key(key) => Some(key),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{PLACE, bytes, highlighted, id, key, letters};
    use super::*;

    /// DRW-03 (pure supplement): the arrows, PageUp, PageDown, Home and
    /// End move the highlight without wrapping and never switch; typed
    /// characters, Backspace, Left and Right do nothing; `/` asks for the
    /// large drawer, Delete for the confirmation, and Tab and Shift+Tab for
    /// the next stop and the one before, keeping the focus until there is
    /// one; Enter with nothing highlighted does nothing.
    #[test]
    fn keys_move_the_highlight_without_wrapping_or_switching() {
        let rows = letters(5);
        let mut drawer = SessionsDrawer::new(false, Width::Percent(20));
        drawer.arrive(&rows, Some(&id(0)));
        let moves = [
            (Key::Cursor(b'A'), 0),
            (Key::Cursor(b'B'), 1),
            (bytes(b"\x1b[6~"), 3),
            (bytes(b"\x1b[6~"), 4),
            (Key::Cursor(b'B'), 4),
            (bytes(b"\x1b[5~"), 2),
            (Key::Cursor(b'H'), 0),
            (Key::Cursor(b'F'), 4),
            (bytes(b"\x1b[1~"), 0),
            (bytes(b"\x1b[4~"), 4),
        ];
        for (pressed, at) in moves {
            assert_eq!(key(&mut drawer, pressed.clone(), &rows), Asked::Nothing);
            assert_eq!(highlighted(&drawer), Some(id(at)), "{pressed:?}");
        }
        for ignored in [
            bytes(b"a"),
            bytes(b"\x7f"),
            Key::Cursor(b'C'),
            Key::Cursor(b'D'),
            Key::Keypad(b'p'),
        ] {
            assert_eq!(key(&mut drawer, ignored, &rows), Asked::Nothing);
            assert_eq!(highlighted(&drawer), Some(id(4)));
        }
        assert!(drawer.is_focused());
        assert_eq!(key(&mut drawer, bytes(b"/"), &rows), Asked::Large);
        assert_eq!(key(&mut drawer, bytes(b"\x1b[3~"), &rows), Asked::Delete);
        assert_eq!(key(&mut drawer, bytes(b"\t"), &rows), Asked::Walk(true));
        assert_eq!(
            key(&mut drawer, bytes(b"\x1b[Z"), &rows),
            Asked::Walk(false)
        );
        assert!(drawer.is_focused());
        drawer.update(&rows[..4]);
        assert_eq!(highlighted(&drawer), None, "its row went");
        assert_eq!(key(&mut drawer, bytes(b"\r"), &rows[..4]), Asked::Nothing);
        assert_eq!(
            key(&mut drawer, Key::Cursor(b'B'), &rows[..4]),
            Asked::Nothing
        );
        assert_eq!(highlighted(&drawer), Some(id(0)), "moving starts again");
        let mut empty = SessionsDrawer::new(false, Width::Percent(20));
        empty.arrive(&[], None);
        assert_eq!(key(&mut empty, Key::Cursor(b'B'), &[]), Asked::Nothing);
        assert_eq!(highlighted(&empty), None);
    }

    /// DRW-09 (pure supplement; drawers.md, "Widths"): a width is cells or
    /// a percentage of the host rounded down, at least 8 and at most the
    /// host less 10, none when the host leaves no room; `+` and `-` change
    /// it a cell at a time, `+` only while the session keeps 60 columns, and
    /// only a change asks for it to be saved.
    #[test]
    fn the_width_stays_within_its_limits() {
        assert_eq!(clamped(Width::Percent(20), 120), 24);
        assert_eq!(clamped(Width::Percent(20), 59), 11);
        assert_eq!(clamped(Width::Percent(1), 120), 8);
        assert_eq!(clamped(Width::Percent(100), 120), 110);
        assert_eq!(clamped(Width::Cells(30), 120), 30);
        assert_eq!(clamped(Width::Cells(7), 120), 8);
        assert_eq!(clamped(Width::Cells(65535), 40), 30);
        assert_eq!(clamped(Width::Cells(8), 18), 8);
        assert_eq!(clamped(Width::Cells(8), 17), 0);
        let rows = letters(1);
        let mut drawer = SessionsDrawer::new(false, Width::Cells(9));
        assert_eq!(drawer.cells(120), 0, "hidden");
        drawer.arrive(&rows, None);
        assert_eq!(drawer.cells(120), 9);
        assert_eq!(key(&mut drawer, bytes(b"-"), &rows), Asked::Width(8));
        assert_eq!(key(&mut drawer, bytes(b"-"), &rows), Asked::Nothing);
        assert_eq!(key(&mut drawer, bytes(b"+"), &rows), Asked::Width(9));
        assert_eq!(drawer.cells(120), 9);
        assert_eq!(drawer.key(&bytes(b"+"), &rows, PLACE, 19), Asked::Nothing);
        assert_eq!(drawer.key(&bytes(b"+"), &rows, PLACE, 17), Asked::Nothing);
        let mut wide = SessionsDrawer::new(true, Width::Cells(59));
        wide.arrive(&rows, None);
        assert_eq!(wide.key(&bytes(b"+"), &rows, PLACE, 120), Asked::Width(60));
        assert_eq!(wide.key(&bytes(b"+"), &rows, PLACE, 120), Asked::Nothing);
        assert_eq!(wide.cells(120), 60);
        assert_eq!(wide.key(&bytes(b"-"), &rows, PLACE, 120), Asked::Width(59));
    }
}
