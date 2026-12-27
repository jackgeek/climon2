//! Text cut to the display cells it has, counted as a terminal counts them:
//! what the monitor library and the terminal interfaces draw a line with.
use std::borrow::Cow;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// `text` as it fits `cells` display cells: whole when it fits, otherwise
/// statically truncated to end with `…` within them (owner decision on
/// #112, 2026-11-16: nothing marquees).
/// Text with no cell at all is empty.
pub fn truncate(text: &str, cells: usize) -> Cow<'_, str> {
    if text.width() <= cells {
        Cow::Borrowed(text)
    } else if cells == 0 {
        Cow::Borrowed("")
    } else {
        // The ellipsis takes one cell.
        Cow::Owned(format!("{}…", clip(text, cells - 1)))
    }
}

/// The leading part of `text` that fits `cells` display cells, never
/// splitting a wide character; zero-width characters stay with the
/// character before them.
pub fn clip(text: &str, cells: usize) -> &str {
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

    /// TRM-06 / SEL-01 (cell-safe truncation; owner decision on #112,
    /// 2026-11-16: nothing marquees): text that fits its cells is kept
    /// whole, at the limit too; one cell past it, it ends with `…` within
    /// them. Truncation never splits a wide character, so a wide character
    /// that would cross the limit leaves a blank cell's room, and combining
    /// marks stay with their base. No cell holds nothing at all.
    #[test]
    fn overflowing_text_is_truncated_display_cell_safe_with_an_ellipsis() {
        assert_eq!(truncate("abc", 3), "abc");
        assert_eq!(truncate("abcd", 3), "ab…");
        assert_eq!(truncate("日本語", 6), "日本語");
        assert_eq!(truncate("日本語", 5), "日本…");
        assert_eq!(truncate("日本語", 4), "日…");
        assert_eq!(truncate("e\u{301}xy", 2), "e\u{301}…");
        assert_eq!(truncate("e\u{301}x", 2), "e\u{301}x");
        assert_eq!(truncate("ab", 1), "…");
        assert_eq!(truncate("ab", 0), "");
        assert_eq!(truncate("", 0), "");
    }
}
