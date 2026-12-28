//! How a one-line field in a dialog looks (chrome.md, "Placeholders";
//! annotations.md, "Layout"): brackets, bold while the field has the focus
//! and bright black otherwise, round what it holds, or while it holds
//! nothing round its placeholder: what the field is for, in italic after
//! the cursor's cell. A list that shows nothing says why here too. Pure.
use crate::{dialog::cells, paint::HostCursor, theme::Theme};
use climon2_monitor::truncate;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};

/// A field's bracket and the space inside it.
pub(crate) const BRACKET: u16 = 2;

/// A field's brackets: bold while it is `focused`, otherwise bright black.
pub(crate) fn bracket(theme: Theme, focused: bool) -> Style {
    [theme.text(Color::DarkGray), Style::new().bold()][usize::from(focused)]
}

/// Draws the brackets of a field in `area`, on each of its rows, and
/// returns the cells inside them.
pub(crate) fn bracketed(area: Rect, style: Style, buffer: &mut Buffer) -> Rect {
    for y in area.rows().map(|row| row.y) {
        let close = area.right().saturating_sub(BRACKET).max(area.x);
        buffer.set_stringn(area.x, y, "[ ", usize::from(area.width), style);
        buffer.set_string(close, y, " ]", style);
    }
    Rect {
        x: area.x + BRACKET,
        width: area.width.saturating_sub(2 * BRACKET),
        ..area
    }
}

/// The cells a field in `area` has for text, none without room for its
/// brackets and one more.
pub(crate) fn room(area: Rect) -> usize {
    let row = usize::from(area.width) * usize::from(area.height.min(1));
    row.saturating_sub(2 * usize::from(BRACKET))
}

/// Draws a field in `area`, its brackets in `style`: `shown`, no wider than
/// its [`room`], or for one that holds nothing its `placeholder`. Returns the cursor,
/// `before` cells in, unless there is no room for the field.
pub(crate) fn draw(
    (shown, before): (&str, usize),
    placeholder: Option<&str>,
    (area, style): (Rect, Style),
    buffer: &mut Buffer,
) -> Option<HostCursor> {
    let room = room(area);
    if room == 0 {
        return None;
    }
    let inside = bracketed(area, style, buffer);
    buffer.set_stringn(inside.x, inside.y, shown, room, Style::new());
    if let Some(placeholder) = placeholder {
        let after = Rect {
            x: inside.x + 1,
            width: inside.width - 1,
            ..inside
        };
        said(placeholder, after, buffer);
    }
    Some(HostCursor {
        column: inside.x + cells(before),
        row: inside.y,
        style: 0,
    })
}

/// `text` in italic, in the default foreground, on the first row of `area`,
/// if it has one: what an empty field is for, or that a search found
/// nothing.
pub(crate) fn said(text: &str, area: Rect, buffer: &mut Buffer) {
    for row in area.rows().take(1) {
        let cells = usize::from(row.width);
        let shown = truncate(text, cells);
        buffer.set_stringn(row.x, row.y, shown, cells, Style::new().italic());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Modifier;
    use std::ffi::OsStr;

    /// The field drawn in `area` of a line 12 cells wide: the line, its
    /// italic cells, and the cursor's cell.
    fn drawn(
        shown: (&str, usize),
        placeholder: Option<&str>,
        area: Rect,
    ) -> (String, Vec<u16>, Option<u16>) {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 12, 2));
        let place = (area, Style::new().bold());
        let cursor = draw(shown, placeholder, place, &mut buffer);
        let line = (0..12).map(|x| buffer[(x, 1)].symbol()).collect();
        let italic = (0..12).filter(|x| buffer[(*x, 1)].modifier == Modifier::ITALIC);
        for x in 0..12 {
            assert_eq!(buffer[(x, 0)].symbol(), " ");
            assert_eq!(buffer[(x, 1)].fg, Color::Reset);
        }
        let italic = italic.collect();
        (line, italic, cursor.map(|cursor| cursor.column))
    }

    /// CHR-11 (pure supplement, #1489; chrome.md, "Placeholders"): an empty
    /// field shows its placeholder in italic, in the default foreground,
    /// after the cursor's cell, cut to its brackets; one that holds text
    /// shows that, plain; one with no room is not drawn.
    #[test]
    fn chr_11_a_placeholder_follows_the_cursors_cell() {
        let row = |x, width| Rect::new(x, 1, width, 1);
        let empty = drawn(("", 0), Some("PIN"), row(1, 11));
        assert_eq!(empty, (" [  PIN    ]".into(), vec![4, 5, 6], Some(3)));
        let cut = drawn(("", 0), Some("8 digits"), row(0, 9));
        assert_eq!(cut, ("[  8 d… ]   ".into(), vec![3, 4, 5, 6], Some(2)));
        let typed = drawn(("abc", 2), None, row(0, 12));
        assert_eq!(typed, ("[ abc      ]".into(), vec![], Some(4)));
        let one = drawn(("", 0), Some("PIN"), row(0, 5));
        assert_eq!(one, ("[   ]       ".into(), vec![], Some(2)));
        for none in [row(0, 4), Rect::new(0, 1, 12, 0)] {
            let none = drawn(("", 0), Some("PIN"), none);
            assert_eq!(none, (" ".repeat(12), vec![], None));
        }
    }

    /// ANN-02 and LNK-04 (pure supplement, #1489): a field's brackets are
    /// bold while it has the focus and bright black otherwise, without a
    /// colour in monochrome.
    #[test]
    fn a_fields_brackets_show_its_focus() {
        let colours = Theme::new(None);
        assert_eq!(bracket(colours, true), Style::new().bold());
        let resting = Style::new().fg(Color::DarkGray);
        assert_eq!(bracket(colours, false), resting);
        let plain = Theme::new(Some(OsStr::new("1")));
        assert_eq!(bracket(plain, false), Style::new());
    }
}
