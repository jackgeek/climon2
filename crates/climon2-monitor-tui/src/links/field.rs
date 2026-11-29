//! A one-line text field in a links dialog form: typed and pasted text is
//! kept without control characters, Backspace takes the last character
//! off, and a field can be shown masked, one `•` for each character, as
//! the PIN is (spec #488, Blanket checks: the PIN never reaches the
//! terminal's output).

/// One text field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Field {
    text: String,
    masked: bool,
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

    /// Adds what was typed or pasted, as UTF-8, without its control
    /// characters.
    pub(crate) fn typed(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        self.text
            .extend(text.chars().filter(|character| !character.is_control()));
    }

    /// Backspace: takes the last character off.
    pub(crate) fn back(&mut self) {
        self.text.pop();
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
