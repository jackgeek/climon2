//! The lines of a toast that says typed keys may not have arrived (#2114;
//! toasts.md, "Keys that may not have arrived"): the session's name is cut
//! before the words around it, so that what to do about it is still said.
//! Pure.

use super::tip::{broken, whole};
use climon2_monitor::{toast::unconfirmed, truncate};
use unicode_width::UnicodeWidthStr;

/// Such a toast takes at most this many lines.
const LINES: usize = 4;

/// What the toast about the session called `name` says in at most
/// [`LINES`] lines of `room` cells, the first `taken` cells short: with as
/// much of the name as fits. None where not even one cell of it does.
pub(super) fn said(name: &str, taken: usize, room: usize) -> Option<Vec<String>> {
    let most = name.width().min(room);
    (1..=most).rev().find_map(|cells| {
        let words = unconfirmed(&truncate(name, cells));
        whole(broken(&words, taken, room), LINES, room)
    })
}

#[cfg(test)]
mod tests {
    use super::super::tests::{room, showing, toast};
    use super::super::{Lines, Wraps, place, render};
    use crate::theme::Colours;
    use climon2_core::config::tui::{Horizontal, Vertical};
    use climon2_monitor::toast::{Kind, Timings};
    use ratatui::{buffer::Buffer, layout::Rect, style::Color};

    /// The rows of the toast about the session called `name` on `machine`
    /// as it holds, on a viewport of `cols` columns and `rows` rows,
    /// top-left without a margin; none without room.
    fn drawn(name: &str, machine: Option<&str>, (cols, rows): (u16, u16)) -> Option<Vec<String>> {
        let lines = Lines {
            machine: machine.map(str::to_owned),
            first: name.to_owned(),
            wraps: Wraps::Doubt,
            ..Lines::default()
        };
        let viewport = Rect::new(0, 0, cols, rows);
        let mut room = room(viewport, (Vertical::Top, Horizontal::Left));
        (room.settings.margin_rows, room.settings.margin_columns) = (0, 0);
        let rect = place(&lines, room)?;
        let shown = toast(Kind::Unconfirmed, name);
        let showing = showing(&shown, 400, None, Timings::default());
        let mut buffer = Buffer::empty(viewport);
        let look = (Color::Red, &Colours::new(None));
        render((&showing, &lines), rect, look, &mut buffer);
        for x in 0..rect.width {
            assert_ne!(buffer[(x, 0)].symbol(), " ", "a border all round");
        }
        let row = |y| {
            let row: String = (2..rect.width - 2)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            row.trim_end().to_owned()
        };
        Some((1..rect.height - 1).map(row).collect())
    }

    /// TST-11 (pure supplement, #2114): the toast names the session and
    /// says what to do, whole on one line where that fits, otherwise on at
    /// most four broken at spaces; a remote session's machine is a chip
    /// before it; and it is the name that is cut, never the words.
    #[test]
    fn tst_11_the_name_is_cut_and_never_what_to_do() {
        let rows = |rows: &[&str]| Some(rows.iter().map(|row| (*row).to_owned()).collect());
        let whole = "Some keys may not have reached build. Check before typing them again.";
        // 40% of 183 is 73: 69 cells of text, which is all of it.
        assert_eq!(whole.len(), 69);
        assert_eq!(drawn("build", None, (183, 9)), rows(&[whole]));
        assert_eq!(
            drawn("build", None, (182, 9)),
            rows(&[
                "Some keys may not have reached build. Check before typing them",
                "again."
            ])
        );
        // An 80-column host with the small drawer: 24 cells of text.
        assert_eq!(
            drawn("build", None, (72, 9)),
            rows(&[
                "Some keys may not have",
                "reached build. Check",
                "before typing them",
                "again."
            ])
        );
        assert_eq!(
            drawn("npm run watch-everything", None, (72, 9)),
            rows(&[
                "Some keys may not have",
                "reached npm run",
                "watch-eve…. Check before",
                "typing them again."
            ])
        );
        assert_eq!(
            drawn("build", Some("pi"), (72, 9)),
            rows(&[
                " pi  Some keys may not",
                "have reached build.",
                "Check before typing them",
                "again."
            ])
        );
        // 30 cells of text, which the line with the chip alone fills.
        assert_eq!(
            drawn("build", Some("a-machine-of-23-letters"), (85, 9)),
            rows(&[
                " a-machine-of-…  Some keys may",
                "not have reached build. Check",
                "before typing them again."
            ])
        );
        // Up to 22 cells of text the words need more than four lines after the
        // chip, also where they would fit without any of the name.
        for cols in 10..68 {
            let shown = drawn("b", Some("a-machine-of-23-letters"), (cols, 9));
            assert_eq!(shown, None, "{cols} columns");
        }
        assert_eq!(drawn("build", None, (72, 5)), None, "it needs six rows");
        assert_eq!(drawn("build", None, (30, 9)), None, "nor in 8 cells");
        assert_eq!(drawn("build", None, (9, 9)), None, "no room for text");
    }
}
