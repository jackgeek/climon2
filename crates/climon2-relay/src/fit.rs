//! A row wider than its room ends in `…` (#1049; amendment on #408,
//! RT15): the status bar, the detail row, each pane's and box's title and
//! lines, and the key bar. Display cells are counted as the terminal
//! counts them, so a wide character is kept or left out whole.
use std::borrow::Cow;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// `text` within `cells` display cells: whole when it fits; otherwise its
/// leading part and `…` (U+2026, one cell), the `…` in the last cell, or
/// in the one before it when a wide character would straddle the edge and
/// is left out whole. Text with no cell at all is empty.
pub(crate) fn fitted(text: &str, cells: u16) -> Cow<'_, str> {
    let cells = usize::from(cells);
    if text.width() <= cells {
        return Cow::Borrowed(text);
    }
    let Some(room) = cells.checked_sub(1) else {
        return Cow::Borrowed("");
    };
    Cow::Owned(format!("{}…", clip(text, room)))
}

/// The leading part of `text` that fits `cells` display cells, never
/// splitting a wide character.
pub(crate) fn clip(text: &str, cells: usize) -> &str {
    let mut used = 0;
    for (index, character) in text.char_indices() {
        used += character.width().unwrap_or_default();
        if used > cells {
            return &text[..index];
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_that_fits_is_whole() {
        assert_eq!(fitted("laptop", 6), "laptop");
        assert_eq!(fitted("laptop", 7), "laptop");
        assert_eq!(fitted("", 0), "");
    }

    #[test]
    fn text_too_wide_ends_in_an_ellipsis_in_its_last_cell() {
        assert_eq!(fitted("laptop", 5), "lapt…");
        assert_eq!(fitted("laptop", 1), "…");
        assert_eq!(fitted("laptop", 0), "");
    }

    #[test]
    fn a_wide_character_is_never_split() {
        assert_eq!(fitted("ab漢字", 5), "ab漢…");
        assert_eq!(fitted("ab漢字", 4), "ab…", "漢 would straddle the edge");
        assert_eq!(fitted("ab漢字", 6), "ab漢字");
        assert_eq!(fitted("漢字", 2), "…");
    }

    #[test]
    fn clip_keeps_what_fits() {
        assert_eq!(clip("abc", 3), "abc");
        assert_eq!(clip("abc", 2), "ab");
        assert_eq!(clip("a漢", 2), "a");
    }
}
