//! The lines of a tip in a toast (#2082; toasts.md, "Tips"): a tip is never
//! cut, so it takes up to three lines, and waits where they do not hold it.
//! Pure.

use climon2_monitor::truncate;
use unicode_width::UnicodeWidthStr;

/// A tip takes at most this many lines.
const WRAPPED_LINES: usize = 3;

/// `text` in at most [`WRAPPED_LINES`] lines of at most `room` cells,
/// broken at its spaces, each as full as it can be: none where a word or
/// the whole needs more.
pub(super) fn wrapped(text: &str, room: usize) -> Option<Vec<String>> {
    whole(broken(text, 0, room), WRAPPED_LINES, room)
}

/// [`wrapped`], or where that does not fit, `text` on one line of `room`
/// cells, cut: what a toast says that waits for no better room (#2407).
pub(super) fn fitted(text: &str, room: usize) -> Vec<String> {
    wrapped(text, room).unwrap_or_else(|| vec![truncate(text, room).into_owned()])
}

/// `lines`, if they are at most `most`, each of at most `room` cells.
pub(super) fn whole(lines: Vec<String>, most: usize, room: usize) -> Option<Vec<String>> {
    let fits = lines.len() <= most && lines.iter().all(|line| line.width() <= room);
    fits.then_some(lines)
}

/// `text` broken at its spaces into lines of `room` cells, the first
/// `taken` cells short, each as full as it can be. A word wider than a line
/// has one of its own, and the first word is always on the first line.
pub(super) fn broken(text: &str, taken: usize, room: usize) -> Vec<String> {
    let mut words = text.split(' ');
    let mut lines = vec![words.next().unwrap_or_default().to_owned()];
    for word in words {
        let taken = [0, taken][usize::from(lines.len() == 1)];
        let line = lines.last_mut().expect("there is always a line");
        if taken + line.width() + 1 + word.width() <= room {
            *line = format!("{line} {word}");
        } else {
            lines.push(word.to_owned());
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::super::tests::{room, showing, toast};
    use super::super::{Lines, Wraps, place, render};
    use crate::theme::Colours;
    use climon2_core::config::tui::{Horizontal, Vertical};
    use climon2_monitor::toast::{Kind, Timings};
    use ratatui::{buffer::Buffer, layout::Rect, style::Color};

    /// The rows of the toast of a tip saying `text` as it holds, on a viewport
    /// `cols` wide, top-left without a margin; none without room.
    fn drawn(text: &str, cols: u16) -> Option<Vec<String>> {
        drawn_as(Wraps::Whole, text, cols)
    }

    /// [`drawn`], for a toast that breaks as `wraps` says.
    fn drawn_as(wraps: Wraps, text: &str, cols: u16) -> Option<Vec<String>> {
        let lines = Lines {
            first: text.to_owned(),
            wraps,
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

    /// #2407 (pure supplement): what a toast says of a transport plugin
    /// breaks at its spaces as a tip does, so that an 80-column host with
    /// the small drawer says what the plugin needs; a name too long for
    /// that is cut on one line, and keeps nothing waiting.
    #[test]
    fn a_transport_toast_breaks_at_its_spaces_and_is_cut_only_without_room() {
        let rows = |rows: &[&str]| Some(rows.iter().map(|row| (*row).to_owned()).collect());
        let drawn = |text: &str, cols| drawn_as(Wraps::Fitting, text, cols);
        let asks = "transport tailscale: sign-in needed";
        assert_eq!(
            drawn(asks, 100),
            rows(&[
                "╭─────────────────────────────────────╮",
                "│ transport tailscale: sign-in needed │",
                "╰─────────────────────────────────────╯"
            ])
        );
        assert_eq!(
            drawn(asks, 60),
            rows(&[
                "╭──────────────────────╮",
                "│ transport tailscale: │",
                "│ sign-in needed       │",
                "╰──────────────────────╯"
            ])
        );
        assert_eq!(
            drawn(asks, 30),
            rows(&["╭──────────╮", "│ transpo… │", "╰──────────╯"])
        );
        assert_eq!(drawn(asks, 9), None, "no room for text");
    }
}
