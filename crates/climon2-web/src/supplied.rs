//! Text that a browser supplied, such as a paired browser's name, on its
//! way to a record or a terminal line (spec #1300, Records; D9). It is
//! hostile text until it has passed through here.
use std::fmt;

/// The most bytes of a text that are kept.
pub(crate) const MOST: usize = 64;

/// A browser's text, cleaned and cut: without control characters, and at
/// most [`MOST`] bytes, cut between two characters.
///
/// It is shown in quotes, with a quote, a backslash and every character
/// that would not be seen written as an escape. So it can neither end its
/// own field or line, nor change how the text around it reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Supplied(String);

impl Supplied {
    /// `text`, of any length: no more of it is read than is kept, and what
    /// is removed on the way.
    pub(crate) fn new(text: &str) -> Self {
        let mut kept = String::new();
        for character in text.chars().filter(|character| !character.is_control()) {
            if kept.len() + character.len_utf8() > MOST {
                break;
            }
            kept.push(character);
        }
        Self(kept)
    }

    /// The name of a paired browser that `text` gives: cleaned and cut,
    /// without the spaces around it. None when nothing is left to name
    /// the browser by.
    pub(crate) fn name(text: &str) -> Option<Self> {
        let name = Self::new(text.trim());
        let name = Self(name.0.trim_end().to_owned());
        (!name.0.is_empty()).then_some(name)
    }

    /// The cleaned text itself, for where it is data and no line: a field
    /// of JSON, which is escaped as JSON is.
    pub(crate) fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Supplied {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:?}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        Supplied::new(text).to_string()
    }

    /// D9: ordinary text in any script stays as it is.
    #[test]
    fn ordinary_text_is_kept() {
        for text in ["Jo's phone", "Büro-Laptop", "電話 2", "телефон", "🦊", ""] {
            assert_eq!(shown(text), format!("\"{text}\""));
        }
    }

    /// D9: every control character is removed, the C1 ones and DEL too, so
    /// no line break, tab or terminal sequence is left.
    #[test]
    fn control_characters_are_removed() {
        let controls: String = ('\0'..='\u{1f}').chain('\u{7f}'..='\u{9f}').collect();
        assert_eq!(controls.chars().count(), 65);
        assert_eq!(shown(&controls), "\"\"");
        assert_eq!(shown(&format!("a{controls}b")), "\"ab\"");
        assert_eq!(
            shown("\u{1b}[31mred\u{1b}[0m\r\nnext"),
            "\"[31mred[0mnext\""
        );
    }

    /// A text cannot end its own field, and what would not be seen is
    /// written out: a mark that reorders text, one of no width, a line
    /// separator and a space that is not the plain one.
    #[test]
    fn a_text_stays_inside_its_quotes_and_hides_nothing() {
        assert_eq!(
            shown("a\" browser=\"b\\"),
            r#""a\" browser=\"b\\""#,
            "one field"
        );
        for (hidden, written) in [
            ('\u{202e}', r"\u{202e}"),
            ('\u{2066}', r"\u{2066}"),
            ('\u{200b}', r"\u{200b}"),
            ('\u{feff}', r"\u{feff}"),
            ('\u{2028}', r"\u{2028}"),
            ('\u{a0}', r"\u{a0}"),
            ('\u{e0041}', r"\u{e0041}"),
        ] {
            assert_eq!(shown(&format!("a{hidden}b")), format!("\"a{written}b\""));
        }
    }

    /// P8: a browser's name is its text cleaned and cut, without the spaces
    /// around it, those a cut leaves included. Text with nothing to show
    /// names no browser.
    #[test]
    fn a_name_is_cleaned_cut_and_trimmed_and_never_empty() {
        let name = |text: &str| Supplied::name(text).map(|name| name.text().to_owned());
        assert_eq!(name("Safari, iPhone").as_deref(), Some("Safari, iPhone"));
        assert_eq!(name("  My phone\t\n").as_deref(), Some("My phone"));
        assert_eq!(
            name("\u{1b}[2JMy\u{7} phone").as_deref(),
            Some("[2JMy phone")
        );
        let cut = format!("{} b", "a".repeat(63));
        assert_eq!(name(&cut), Some("a".repeat(63)));
        for nothing in ["", " ", "\t\r\n", "\u{1b}\u{7}", " \u{0} "] {
            assert_eq!(name(nothing), None, "{nothing:?}");
        }
    }

    /// D9: a text is cut to 64 bytes, never inside a character, and removed
    /// characters take no room.
    #[test]
    fn a_long_text_is_cut_between_two_characters() {
        let kept = |text: &str| Supplied::new(text).0;
        let exact = "a".repeat(64);
        assert_eq!(kept(&exact), exact);
        assert_eq!(kept(&format!("{exact}b")), exact);
        assert_eq!(kept(&format!("\n{exact}\nb")), exact);
        // Three bytes each: 21 take 63, and nothing after the first that
        // does not fit is kept.
        assert_eq!(kept(&"電".repeat(30)), "電".repeat(21));
        assert_eq!(kept(&format!("{}電a", "a".repeat(62))), "a".repeat(62));
        assert_eq!(kept(&"b".repeat(1 << 20)).len(), 64);
    }
}
