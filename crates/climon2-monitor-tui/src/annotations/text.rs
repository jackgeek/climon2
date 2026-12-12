//! The text of a name or note field being edited, and its cursor
//! (annotations.md, "Keys"): text goes in at the cursor, Backspace and
//! Delete take a character either side of it, and the cursor moves by
//! character, by line, or to a line's start or end. Pure.
use unicode_width::UnicodeWidthStr;

/// A field's text and the byte its cursor is before.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Text {
    text: String,
    at: usize,
}

impl Text {
    /// `text`, its cursor at its end.
    pub(crate) fn holding(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            at: text.len(),
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    /// Inserts `text` at the cursor, which moves past it.
    pub(crate) fn insert(&mut self, text: &str) {
        self.text.insert_str(self.at, text);
        self.at += text.len();
    }

    /// Backspace: takes off the character before the cursor.
    pub(crate) fn back(&mut self) {
        if let Some(character) = self.text[..self.at].chars().next_back() {
            self.at -= character.len_utf8();
            self.text.remove(self.at);
        }
    }

    /// Delete: takes off the character after the cursor.
    pub(crate) fn delete(&mut self) {
        if self.at < self.text.len() {
            self.text.remove(self.at);
        }
    }

    pub(crate) fn left(&mut self) {
        let before = self.text[..self.at].chars().next_back();
        self.at -= before.map_or(0, char::len_utf8);
    }

    pub(crate) fn right(&mut self) {
        let after = self.text[self.at..].chars().next();
        self.at += after.map_or(0, char::len_utf8);
    }

    /// Home: to the start of the cursor's line.
    pub(crate) fn home(&mut self) {
        self.at = self.start();
    }

    /// End: to the end of the cursor's line.
    pub(crate) fn end(&mut self) {
        let rest = &self.text[self.at..];
        self.at += rest.find('\n').unwrap_or(rest.len());
    }

    /// Up `lines` lines, or down for a negative count, keeping the
    /// cursor's character column where the line is long enough; past the
    /// first or last line, to that line.
    pub(crate) fn lines(&mut self, lines: isize) {
        let (line, column) = self.position();
        let target = line.saturating_add_signed(-lines).min(self.count() - 1);
        let start = self.line_start(target);
        let line_text = self.text[start..].split('\n').next().unwrap_or_default();
        let offset: usize = line_text.chars().take(column).map(char::len_utf8).sum();
        self.at = start + offset;
    }

    /// How many lines the text has: one more than its line feeds.
    pub(crate) fn count(&self) -> usize {
        self.text.matches('\n').count() + 1
    }

    /// The cursor's line, from 0, and its column in characters.
    pub(crate) fn position(&self) -> (usize, usize) {
        let before = &self.text[..self.at];
        let line = before.matches('\n').count();
        (line, self.text[self.start()..self.at].chars().count())
    }

    /// The cells shown before the cursor on its line.
    pub(crate) fn column(&self) -> usize {
        self.text[self.start()..self.at].width()
    }

    /// Where the cursor's line starts.
    fn start(&self) -> usize {
        self.text[..self.at].rfind('\n').map_or(0, |at| at + 1)
    }

    /// Where line `line`, from 0, starts.
    fn line_start(&self, line: usize) -> usize {
        let feeds = self.text.match_indices('\n').map(|(at, _)| at + 1);
        std::iter::once(0).chain(feeds).nth(line).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ANN-04 (pure supplement): text goes in at the cursor; Backspace and
    /// Delete take the character before and after it, and nothing at
    /// either end; Left and Right move by character, multi-byte ones whole.
    #[test]
    fn ann_04_typing_backspace_delete_and_moving_by_character() {
        let mut text = Text::holding("aé");
        assert_eq!((text.as_str(), text.column()), ("aé", 2));
        text.right();
        text.delete();
        assert_eq!(text.as_str(), "aé");
        text.left();
        text.insert("b");
        assert_eq!((text.as_str(), text.column()), ("abé", 2));
        text.delete();
        assert_eq!(text.as_str(), "ab");
        text.back();
        text.back();
        text.back();
        text.left();
        assert_eq!((text.as_str(), text.column()), ("", 0));
        text.insert("界x");
        text.left();
        assert_eq!(text.column(), 2, "a wide character takes two cells");
    }

    /// ANN-04 (pure supplement): Home and End go to the cursor's line's
    /// start and end; Up and Down move a line keeping the column where the
    /// line is long enough, and stop at the first and last lines.
    #[test]
    fn ann_04_home_end_up_and_down_move_by_line() {
        let mut text = Text::holding("first\nab\nthird");
        assert_eq!((text.count(), text.position()), (3, (2, 5)));
        text.home();
        assert_eq!(text.position(), (2, 0));
        text.end();
        text.lines(1);
        assert_eq!(text.position(), (1, 2), "the shorter line's end");
        text.lines(1);
        assert_eq!(text.position(), (0, 2));
        text.lines(5);
        assert_eq!(text.position(), (0, 2), "the first line");
        text.end();
        text.lines(-1);
        assert_eq!(text.position(), (1, 2));
        text.lines(-9);
        assert_eq!(text.position(), (2, 2), "the last line");
        text.home();
        text.back();
        assert_eq!((text.as_str(), text.position()), ("first\nabthird", (1, 2)));
        assert_eq!(Text::default().count(), 1);
    }
}
