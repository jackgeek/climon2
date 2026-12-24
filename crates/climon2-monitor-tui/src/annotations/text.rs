//! The text of a name or note field being edited, and its cursor
//! (annotations.md, "Keys"): text goes in at the cursor, Backspace and
//! Delete take a character either side of it, and the cursor moves by
//! character, by row as the text wraps, or to a row's start or end. Pure.
use super::wrap;
use std::ops::Range;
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

    /// The characters before the cursor.
    pub(super) fn before(&self) -> usize {
        self.text[..self.at].chars().count()
    }

    /// Moves the cursor after the first `characters`, or to the end.
    pub(super) fn go(&mut self, characters: usize) {
        let before = self.text.chars().take(characters);
        self.at = before.map(char::len_utf8).sum();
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

    /// Home: to the start of the cursor's row in a field `width` cells wide.
    pub(crate) fn home(&mut self, width: usize) {
        let rows = wrap::rows(&self.text, width);
        self.at = rows[self.row(&rows)].start;
    }

    /// End: to the end of the cursor's row.
    pub(crate) fn end(&mut self, width: usize) {
        let rows = wrap::rows(&self.text, width);
        self.at = self.row_end(&rows, self.row(&rows));
    }

    /// Up `count` rows, or down for a negative count, keeping the cursor's
    /// character column where the row is long enough; past the first or
    /// last row, to that row.
    pub(crate) fn rows(&mut self, count: isize, width: usize) {
        let rows = wrap::rows(&self.text, width);
        let row = self.row(&rows);
        let column = self.text[rows[row].start..self.at].chars().count();
        let target = row.saturating_add_signed(-count).min(rows.len() - 1);
        let start = rows[target].start;
        let shown = &self.text[start..self.row_end(&rows, target)];
        let offset: usize = shown.chars().take(column).map(char::len_utf8).sum();
        self.at = start + offset;
    }

    /// Where the cursor shows among the `rows` the text wraps to: its row,
    /// and the cells before it there.
    pub(crate) fn place(&self, rows: &[Range<usize>]) -> (usize, usize) {
        let row = self.row(rows);
        (row, wrap::cells(&self.text[rows[row].start..self.at]))
    }

    /// The cells shown before the cursor in a field that never wraps.
    pub(crate) fn column(&self) -> usize {
        self.text[..self.at].width()
    }

    /// The cursor's row among `rows`: at a break, the row after it.
    fn row(&self, rows: &[Range<usize>]) -> usize {
        rows.partition_point(|row| row.start <= self.at)
            .saturating_sub(1)
    }

    /// The last place for the cursor on row `row`: its end, but before the
    /// last character of a row its line goes on from, since past that the
    /// cursor is on the next row.
    fn row_end(&self, rows: &[Range<usize>], row: usize) -> usize {
        let end = rows[row].end;
        let goes_on = rows.get(row + 1).is_some_and(|next| next.start == end);
        let last = self.text[..end].chars().next_back().filter(|_| goes_on);
        end - last.map_or(0, char::len_utf8)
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

    /// The cursor's row and its cells there, in a field `width` wide.
    fn placed(text: &Text, width: usize) -> (usize, usize) {
        text.place(&wrap::rows(text.as_str(), width))
    }

    /// ANN-04 (pure supplement): Home and End go to the cursor's row's
    /// start and end; Up and Down move a row keeping the column where the
    /// row is long enough, and stop at the first and last rows.
    #[test]
    fn ann_04_home_end_up_and_down_move_by_row() {
        let mut text = Text::holding("first\nab\nthird");
        assert_eq!(placed(&text, 9), (2, 5));
        text.home(9);
        assert_eq!(placed(&text, 9), (2, 0));
        text.end(9);
        text.rows(1, 9);
        assert_eq!(placed(&text, 9), (1, 2), "the shorter line's end");
        text.rows(1, 9);
        assert_eq!(placed(&text, 9), (0, 2));
        text.rows(5, 9);
        assert_eq!(placed(&text, 9), (0, 2), "the first line");
        text.end(9);
        text.rows(-1, 9);
        assert_eq!(placed(&text, 9), (1, 2));
        text.rows(-9, 9);
        assert_eq!(placed(&text, 9), (2, 2), "the last line");
        text.home(9);
        text.back();
        assert_eq!(text.as_str(), "first\nabthird");
        assert_eq!(placed(&text, 9), (1, 2));
        assert_eq!(placed(&Text::default(), 9), (0, 0));
    }

    /// ANN-04 (pure supplement, #1493): in a line that wraps, Up, Down,
    /// Home and End go by the rows it shows; End on a row the line goes on
    /// from stays on that row, before its last character.
    #[test]
    fn ann_04_a_wrapped_line_is_moved_in_by_its_rows() {
        let mut text = Text::holding("one two\u{e9} xy");
        assert_eq!(placed(&text, 5), (2, 2), "one / two\u{e9} / xy");
        text.rows(1, 5);
        assert_eq!(placed(&text, 5), (1, 2));
        text.end(5);
        assert_eq!(placed(&text, 5), (1, 4), "before the space");
        text.rows(1, 5);
        assert_eq!(placed(&text, 5), (0, 3), "never past the shorter row");
        text.home(5);
        text.rows(-1, 5);
        assert_eq!(placed(&text, 5), (1, 0));
        text.home(5);
        assert_eq!(placed(&text, 5), (1, 0));
        let mut split = Text::holding("abc\u{e9}def");
        split.rows(9, 4);
        split.home(4);
        split.end(4);
        assert_eq!(placed(&split, 4), (0, 3), "before the whole \u{e9}");
    }
}
