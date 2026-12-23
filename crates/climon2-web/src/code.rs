//! A pairing code (resolution #236, item 5; web view protocol, Pairing
//! with a code): 8 characters of an alphabet with no two that look alike,
//! drawn from the operating system's randomness. It is a secret while it
//! is outstanding: it is shown to the user who started the pairing and
//! appears in no record.
use std::{fmt, io};

/// The characters of a code: digits and capital letters, without `0`, `1`,
/// `I`, `L` and `O`.
const ALPHABET: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
/// The characters of a code.
const LENGTH: usize = 8;
/// A random byte below this is used: a whole number of alphabets fits
/// under it, so every character is as likely as any other.
const FAIR: u8 = 248;

/// A pairing code.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) struct Code([u8; LENGTH]);

impl Code {
    /// A new code, from the random bytes `fill` gives.
    pub(crate) fn draw(mut fill: impl FnMut(&mut [u8]) -> io::Result<()>) -> io::Result<Self> {
        let mut code = [u8::default(); LENGTH];
        let mut drawn = 0;
        while drawn < LENGTH {
            let mut bytes = [u8::default(); 2 * LENGTH];
            fill(&mut bytes)?;
            for byte in bytes.into_iter().filter(|byte| *byte < FAIR) {
                if drawn < LENGTH {
                    code[drawn] = ALPHABET[usize::from(byte) % ALPHABET.len()];
                    drawn += 1;
                }
            }
        }
        Ok(Self(code))
    }

    /// The code's 8 characters, as the command socket carries them to the
    /// command that shows them.
    pub(crate) fn text(&self) -> String {
        self.0.iter().copied().map(char::from).collect()
    }

    /// Whether `typed` is this code, as a person may type or paste it: in
    /// either case, with spaces, hyphens and line ends anywhere. The
    /// comparison takes the same time whichever character differs.
    pub(crate) fn is(&self, typed: &str) -> bool {
        let kept = typed
            .bytes()
            .filter(|byte| !byte.is_ascii_whitespace() && *byte != b'-');
        // One more than a code's length is enough to know it is too long.
        let entered: Vec<u8> = kept.take(LENGTH + 1).collect();
        let length = entered.len();
        let entered = entered.iter().map(u8::to_ascii_uppercase);
        let differing = self.0.iter().zip(entered);
        let different = differing.fold(0, |all, (ours, theirs)| all | (ours ^ theirs));
        length == LENGTH && different == 0
    }
}

/// A code is never written where it could be kept.
impl fmt::Debug for Code {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Code(…)")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The code whose characters are `text`.
    pub(crate) fn code(text: &str) -> Code {
        Code(text.as_bytes().try_into().expect("8 characters"))
    }

    /// Random bytes that are `bytes`, in order, then zeros.
    fn from(bytes: &[u8]) -> impl FnMut(&mut [u8]) -> io::Result<()> {
        let mut bytes = bytes.iter().copied();
        move |buffer| {
            buffer.fill_with(|| bytes.next().unwrap_or(0));
            Ok(())
        }
    }

    /// A code is 8 characters of the alphabet, one for each random byte
    /// that is used, and every character of the alphabet can be drawn.
    #[test]
    fn a_code_is_8_characters_of_the_unambiguous_alphabet() {
        assert_eq!(ALPHABET.len(), 31);
        for unclear in b"01ILO" {
            assert!(!ALPHABET.contains(unclear));
        }
        let drawn = Code::draw(from(&[0, 1, 30, 31, 32, 61, 62, 247])).unwrap();
        assert_eq!(drawn.text(), "23Z23Z2Z");
        let mut seen = std::collections::BTreeSet::new();
        for start in (0..248).step_by(8) {
            let bytes: Vec<u8> = (start..start + 8).collect();
            seen.extend(Code::draw(from(&bytes)).unwrap().text().into_bytes());
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), ALPHABET);
    }

    /// A random byte that would make some characters likelier than others
    /// is not used: the next one is, and more bytes are asked for when
    /// those given held too few.
    #[test]
    fn a_byte_that_would_favour_a_character_is_not_used() {
        let drawn = Code::draw(from(&[248, 0, 255, 1, 250, 2, 3, 4, 5, 6, 7, 8])).unwrap();
        assert_eq!(drawn.text(), "23456789");
        // Sixteen unusable bytes, then eight usable ones in a second ask.
        let mut asks = 0;
        let late = Code::draw(|buffer| {
            asks += 1;
            buffer.fill(if asks == 1 { 248 } else { 30 });
            Ok(())
        });
        assert_eq!(late.unwrap().text(), "ZZZZZZZZ");
        assert_eq!(asks, 2);
        let mut asks = 0;
        Code::draw(|buffer| {
            asks += 1;
            buffer.fill(247);
            Ok(())
        })
        .unwrap();
        assert_eq!(asks, 1);
    }

    /// Randomness that fails gives no code.
    #[test]
    fn randomness_that_fails_gives_no_code() {
        let failed = Code::draw(|_| Err(io::Error::other("no randomness")));
        assert_eq!(failed.unwrap_err().to_string(), "no randomness");
    }

    /// P6, story 30: the code is taken in either case, with a space or a
    /// hyphen between its groups, or pasted with what a paste brings.
    #[test]
    fn a_code_is_taken_as_a_person_types_it() {
        let code = code("7KQ2MZ4T");
        for typed in [
            "7KQ2MZ4T",
            "7KQ2 MZ4T",
            "7KQ2-MZ4T",
            "7kq2mz4t",
            "7kq2 mz4t",
            "7Kq2-mZ4t",
            " 7KQ2 MZ4T\r\n",
            "7-K-Q-2-M-Z-4-T",
            "\t7KQ2\u{20}\u{20}MZ4T",
        ] {
            assert!(code.is(typed), "{typed:?}");
        }
    }

    /// Anything else is not the code: a character that differs at any
    /// place, a shorter or longer text, the empty text, a separator that
    /// is neither a space nor a hyphen, and characters that only look
    /// alike.
    #[test]
    fn anything_else_is_not_the_code() {
        let code = code("7KQ2MZ4T");
        for place in 0..8 {
            let mut wrong = *b"7KQ2MZ4T";
            wrong[place] = b'3';
            let wrong = std::str::from_utf8(&wrong).unwrap();
            assert!(!code.is(wrong), "{wrong}");
        }
        for typed in [
            "",
            " ",
            "7KQ2MZ4",
            "7KQ2MZ4T7",
            "7KQ2MZ4TT",
            "7KQ2MZ4T7KQ2MZ4T",
            "7KQ2_MZ4T",
            "7KQ2.MZ4T",
            "7KQ2MZ4\u{0}",
            "7KQ2MZ4Ｔ",
            "７KQ2MZ4T",
            "\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}",
        ] {
            assert!(!code.is(typed), "{typed:?}");
        }
        // A code of other characters is not taken for this one.
        assert!(!super::tests::code("22222222").is("7KQ2MZ4T"));
    }

    /// A code does not show itself where a failure message or a record
    /// could keep it.
    #[test]
    fn a_code_does_not_show_itself() {
        assert_eq!(format!("{:?}", code("7KQ2MZ4T")), "Code(…)");
    }
}
