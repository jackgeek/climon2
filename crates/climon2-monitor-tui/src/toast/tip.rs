//! The lines of a tip in a toast (#2082; toasts.md, "Tips"): a tip is never
//! cut, so it takes up to three lines, and waits where they do not hold it.
//! Pure.

use super::{PADDING, widest_toast};
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

/// A tip takes at most this many lines.
const WRAPPED_LINES: usize = 3;

/// [`size`], for a tip saying `text`: none where it cannot show whole.
pub(super) fn wrapped_size(text: &str, viewport: Rect) -> Option<(u16, u16)> {
    let room = widest_toast(viewport).checked_sub(PADDING)?;
    let lines = wrapped(text, usize::from(room))?;
    let widest = lines.iter().map(|line| line.width()).max()?;
    Some((widest as u16 + PADDING, lines.len() as u16 + 2))
}

/// `text` in at most [`WRAPPED_LINES`] lines of at most `room` cells,
/// broken at its spaces, each as full as it can be: none where a word or
/// the whole needs more.
pub(super) fn wrapped(text: &str, room: usize) -> Option<Vec<String>> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(line) if line.width() + 1 + word.width() <= room => {
                *line = format!("{line} {word}");
            }
            _ => lines.push(word.to_owned()),
        }
    }
    let fits = lines.len() <= WRAPPED_LINES && lines.iter().all(|line| line.width() <= room);
    fits.then_some(lines)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{room, showing, toast};
    use super::super::{Lines, place, render};
    use super::*;
    use crate::theme::Colours;
    use climon2_core::config::tui::{Horizontal, Vertical};
    use climon2_monitor::toast::{Kind, Timings};
    use ratatui::{buffer::Buffer, style::Color};

    /// The rows of the toast of a tip saying `text` as it holds, on a viewport
    /// `cols` wide, top-left without a margin; none without room.
    fn drawn(text: &str, cols: u16) -> Option<Vec<String>> {
        let lines = Lines {
            first: text.to_owned(),
            wraps: true,
            ..Lines::default()
        };
        let viewport = Rect::new(0, 0, cols, 9);
        let mut room = room(viewport, (Vertical::Top, Horizontal::Left));
        (room.settings.margin_rows, room.settings.margin_columns) = (0, 0);
        let rect = place(&lines, room)?;
        let shown = toast(Kind::Hint, "x");
        let showing = showing(&shown, 400, None, Timings::default());
        let mut buffer = Buffer::empty(viewport);
        let look = (Color::Magenta, &Colours::new(None));
        render((&showing, &lines), rect, look, &mut buffer);
        let row = |y| (0..rect.width).map(|x| buffer[(x, y)].symbol()).collect();
        Some((0..rect.height).map(row).collect())
    }

    /// TST-09 (pure supplement, #2082): a tip breaks at its spaces onto at
    /// most three lines, each as full as 40% of the viewport allows, in a
    /// toast as wide as the widest; it is never cut: with a word or a
    /// fourth line too many it waits.
    #[test]
    fn tst_09_a_tip_wraps_at_its_spaces_or_waits() {
        let rows = |rows: &[&str]| Some(rows.iter().map(|row| (*row).to_owned()).collect());
        assert_eq!(
            drawn("aa bb", 25),
            rows(&["╭───────╮", "│ aa bb │", "╰───────╯"])
        );
        // 40% of 22 is 8: 4 cells of text.
        let two = rows(&["╭────╮", "│ aa │", "│ bb │", "╰────╯"]);
        assert_eq!(drawn("aa bb", 22), two);
        let three = rows(&["╭──────╮", "│ aa b │", "│ ccc  │", "│ dddd │", "╰──────╯"]);
        assert_eq!(drawn("aa b ccc dddd", 20), three);
        assert_eq!(drawn("aa b ccc dddd e", 20), None, "a fourth line");
        assert_eq!(drawn("aa bbbbb", 20), None, "a word too wide");
        assert_eq!(drawn("aa", 9), None, "no room for text");
        assert_eq!(
            drawn("日本 語", 20),
            rows(&["╭──────╮", "│ 日 本  │", "│ 語    │", "╰──────╯"])
        );
    }
}
