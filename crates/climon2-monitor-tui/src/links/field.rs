//! A one-line text field in a links dialog form: typed and pasted text is
//! kept without control characters, Backspace takes the last character
//! off, and a field can be shown masked, one `•` for each character, as
//! the PIN is (spec #488, Blanket checks: the PIN never reaches the
//! terminal's output). Left, Right, Home and End move its cursor, where
//! text goes in.
use unicode_width::UnicodeWidthStr;

/// One text field, and its cursor's place among its characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Field {
    text: String,
    masked: bool,
    /// The characters before the cursor.
    at: usize,
}

/// The mark each character of a masked field shows as.
const MASK: char = '•';

impl Field {
    /// A field holding `text`.
    pub(crate) fn holding(text: &str) -> Self {
        let mut field = Self::default();
        field.typed(text.as_bytes());
        field
    }

    /// An empty field that shows only a mark for each character.
    pub(crate) fn masked() -> Self {
        Self {
            masked: true,
            ..Self::default()
        }
    }

    /// Inserts what was typed or pasted at the cursor, as UTF-8, without
    /// its control characters.
    pub(crate) fn typed(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        let kept: String = text
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        let at = self.byte(self.at);
        self.text.insert_str(at, &kept);
        self.at += kept.chars().count();
    }

    /// Backspace: takes off the character before the cursor.
    pub(crate) fn back(&mut self) {
        if self.at > 0 {
            self.at -= 1;
            self.text.remove(self.byte(self.at));
        }
    }

    pub(crate) fn left(&mut self) {
        self.at = self.at.saturating_sub(1);
    }

    pub(crate) fn right(&mut self) {
        self.at = (self.at + 1).min(self.text.chars().count());
    }

    pub(crate) fn home(&mut self) {
        self.at = 0;
    }

    pub(crate) fn end(&mut self) {
        self.at = self.text.chars().count();
    }

    /// The cells shown before the cursor.
    pub(crate) fn cursor(&self) -> usize {
        let before: String = self.shown().chars().take(self.at).collect();
        before.width()
    }

    /// Where the `chars`th character starts in the text.
    fn byte(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map_or(self.text.len(), |(at, _)| at)
    }

    /// What the field holds.
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// What the field shows.
    pub(crate) fn shown(&self) -> String {
        if self.masked {
            return self.text.chars().map(|_| MASK).collect();
        }
        self.text.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_keeps_typed_text_without_control_characters() {
        let mut field = Field::holding("build\x1b[31mbox");
        assert_eq!(field.text(), "build[31mbox");
        field.typed("-2\t\u{7}é".as_bytes());
        assert_eq!(field.text(), "build[31mbox-2é");
        field.back();
        field.back();
        assert_eq!(field.text(), "build[31mbox-");
        assert_eq!(field.shown(), "build[31mbox-");
        let mut empty = Field::default();
        empty.back();
        assert_eq!(empty.text(), "");
    }

    /// LNK-04 (pure supplement): Left, Right, Home and End move the
    /// cursor, typing inserts at it and Backspace takes the character
    /// before it; the cursor's column counts the cells shown before it, a
    /// masked field's marks included.
    #[test]
    fn lnk_04_the_cursor_moves_and_text_goes_in_at_it() {
        let mut field = Field::holding("bx");
        assert_eq!(field.shown(), "bx");
        assert_eq!(field.cursor(), 2);
        field.left();
        field.typed(b"o");
        assert_eq!((field.text(), field.cursor()), ("box", 2));
        field.home();
        field.left();
        field.typed("é".as_bytes());
        assert_eq!((field.text(), field.cursor()), ("ébox", 1));
        field.right();
        field.back();
        assert_eq!((field.text(), field.cursor()), ("éox", 1));
        field.end();
        field.right();
        assert_eq!(field.cursor(), 3);
        let mut wide = Field::holding("界x");
        wide.left();
        assert_eq!(wide.cursor(), 2, "a wide character takes two cells");
        let mut pin = Field::masked();
        pin.typed(b"1234");
        pin.left();
        assert_eq!((pin.shown(), pin.cursor()), ("••••".to_owned(), 3));
    }

    #[test]
    fn a_masked_field_shows_one_mark_for_each_character() {
        let mut pin = Field::masked();
        pin.typed(b"1234-5678");
        assert_eq!(pin.text(), "1234-5678");
        assert_eq!(pin.shown(), "•••••••••");
        assert_eq!(Field::masked().shown(), "");
    }

    #[test]
    fn text_that_is_not_utf8_is_kept_as_its_replacement() {
        let mut field = Field::default();
        field.typed(b"a\xffb");
        assert_eq!(field.text(), "a\u{fffd}b");
    }
}
