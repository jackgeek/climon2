//! Each small drawer row's lines, which a named session's name makes four
//! (#861), and how many rows fit the list. Pure.
use super::{LINES, Place};
use climon2_monitor::View;

/// The lines `row` takes.
pub(super) fn lines(row: &View) -> u16 {
    LINES + u16::from(row.annotations.name.is_some())
}

/// How many of `rows` from `first` on fit `height` lines, at least one.
pub(super) fn fitting(rows: &[View], first: usize, height: u16) -> usize {
    let mut left = height;
    let fit = rows.iter().skip(first).take_while(|row| {
        let fits = lines(row) <= left;
        left = left.saturating_sub(lines(row));
        fits
    });
    fit.count().max(1)
}

/// How many of `rows` up to `last` fit `height` lines, counting back from
/// it, at least one.
pub(super) fn fitting_back(rows: &[View], last: usize, height: u16) -> usize {
    let mut left = height;
    let fit = rows.iter().take(last + 1).rev().take_while(|row| {
        let fits = lines(row) <= left;
        left = left.saturating_sub(lines(row));
        fits
    });
    fit.count().max(1)
}

impl Place {
    /// How many of `rows` the list shows from `first` on, at least one.
    pub(super) fn visible(self, rows: &[View], first: usize) -> usize {
        fitting(rows, first, self.list().height)
    }

    /// The first of `rows` in view with the list scrolled to its end.
    pub(super) fn last_top(self, rows: &[View]) -> usize {
        let Some(last) = rows.len().checked_sub(1) else {
            return 0;
        };
        rows.len() - fitting_back(rows, last, self.list().height)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{PLACE, click, drawn, id, letters, lines};
    use super::super::{Asked, SessionsDrawer};
    use super::*;
    use crate::{
        drawer::{Look, Width},
        palette::{Reply, Slot},
        theme::Colours,
    };
    use ratatui::{buffer::Buffer, layout::Rect, style::Color};

    /// CHR-09 and CHR-10 (pure supplement, #1210): a black session's name
    /// and the drawer's title are bright black, to be read, and its border
    /// and marker are black; a bright black session has bright black for
    /// all four. On a host whose bright black is unreadable the text of
    /// both takes the default foreground, and the lines do not change.
    #[test]
    fn chr_10_a_black_sessions_text_is_bright_black_and_its_lines_black() {
        use climon2_monitor::annotations::{Color as Colour, Name};
        let mut rows = letters(1);
        rows[0].annotations.name = Name::new("api".to_owned());
        let drawer = SessionsDrawer::new(true, Width::Cells(20));
        let unreadable = [(Slot::Index(8), [0x30; 3]), (Slot::Background, [0; 3])];
        for (replies, text) in [
            (&unreadable[..0], Color::DarkGray),
            (&unreadable, Color::Reset),
        ] {
            let mut colours = Colours::new(None);
            for (slot, rgb) in replies.iter().copied() {
                colours.reply(Reply { slot, rgb });
            }
            for (colour, line) in [
                (Colour::Black, Color::Black),
                (Colour::BrightBlack, Color::DarkGray),
            ] {
                rows[0].annotations.color = Some(colour);
                let look = Look {
                    rows: &rows,
                    theme: colours.theme(),
                    tint: None,
                    selected: Some(&rows[0].id),
                    strip: None,
                };
                let mut buffer = Buffer::empty(PLACE.area);
                drawer.render(&look, PLACE, &mut buffer);
                let cell = |x, y| (buffer[(x, y)].symbol(), buffer[(x, y)].fg);
                assert_eq!(cell(2, 3), ("a", text), "the name");
                assert_eq!(cell(3, 1), ("s", text), "the drawer's title");
                assert_eq!(cell(1, 2), ("▌", line), "the marker");
                assert_eq!(cell(0, 1), ("╭", line), "the border's corner");
                assert_eq!(cell(1, 1), ("─", line), "the border before the title");
                assert_eq!(cell(12, 1), ("─", line), "the border after the title");
            }
        }
    }

    /// DRW-02 (pure supplement, #861): a named session's row adds its name
    /// in its colour, cut with `…`, between its status and its title, so it
    /// takes four lines; the selected session's marker and the drawer's
    /// border take its colour; clicks, scrolling and keeping the highlight
    /// in view count each row's own lines.
    #[test]
    fn drw_02_a_named_row_adds_its_name_in_its_colour() {
        use climon2_monitor::annotations::{Color as Colour, Name};
        let mut rows = letters(3);
        rows[0].annotations.name = Name::new("a long name here".to_owned());
        rows[0].annotations.color = Some(Colour::Cyan);
        let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
        let buffer = drawn(&drawer, &rows, PLACE, (None, Some(&rows[0].id)));
        assert_eq!(
            lines(&buffer),
            [
                "╭─ sessions ───────╮",
                "│▌ Running         │",
                "│▌a long name here │",
                "│▌a                │",
                "│▌─────────────────│",
                "│  Running         │",
                "│ b                │",
                "╰──────────────────╯",
            ]
        );
        assert_eq!(buffer[(2, 3)].fg, Color::Cyan, "the name");
        assert_eq!(buffer[(1, 2)].fg, Color::Cyan, "the marker");
        assert_eq!(buffer[(0, 1)].fg, Color::Cyan, "the border");
        let narrow = Place {
            area: Rect::new(0, 1, 10, 8),
            edge: crate::drawer::Edge::Border,
        };
        let buffer = drawn(&drawer, &rows, narrow, (None, None));
        assert_eq!(lines(&buffer)[2], "│ a long…│");
        // Row a's four lines are host rows 2 to 5, row b's from 6.
        for line in 2..6 {
            assert_eq!(
                drawer.mouse(click(3, line), &rows, PLACE, 120),
                Asked::Switch(id(0))
            );
        }
        assert_eq!(
            drawer.mouse(click(3, 6), &rows, PLACE, 120),
            Asked::Switch(id(1))
        );
        drawer.highlight = Some(id(2));
        drawer.reveal(&rows, PLACE);
        assert_eq!(drawer.top, 1, "b and c fit; a does not with them");
        assert_eq!(drawer.first(&rows, PLACE), 1);
        drawer.top = 0;
        assert_eq!(PLACE.last_top(&rows), 1);
        assert_eq!(PLACE.visible(&rows, 0), 1);
        assert_eq!(PLACE.visible(&rows, 1), 2);
    }

    /// A list too short for any row still shows one, so scrolling to the
    /// end rests on the last row; a list of no rows rests at its start.
    #[test]
    fn a_list_shorter_than_a_row_shows_one_row() {
        let rows = letters(3);
        let short = Place {
            area: Rect::new(0, 1, 20, 3),
            edge: crate::drawer::Edge::Border,
        };
        assert_eq!(short.list().height, 1);
        assert_eq!(short.visible(&rows, 0), 1);
        assert_eq!(short.last_top(&rows), 2);
        assert_eq!(PLACE.last_top(&[]), 0);
    }
}
