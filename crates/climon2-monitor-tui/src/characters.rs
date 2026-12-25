//! What is typed into a dialog, a character at a time. The router hands on
//! each byte a legacy host sends as a key of its own, as the session must
//! get it; here the bytes of one character are put together, once, for
//! every element that takes text (#2068). A paste and a kitty host's key
//! come whole.
use crate::router::{Key, Routed};
use std::{borrow::Cow, str};

/// The bytes typed so far of a character that is not whole.
#[derive(Default)]
pub(crate) struct Characters(Vec<u8>);

impl Characters {
    /// What an open element gets for `input`: a whole character once its
    /// last byte is typed, and nothing for the bytes before it or for one
    /// that belongs to no character; anything else as it is.
    pub(crate) fn whole<'a>(&mut self, input: &'a Routed) -> Option<Cow<'a, Routed>> {
        let Routed::Key(key) = input else {
            return Some(Cow::Borrowed(input));
        };
        let Some(byte) = part(key) else {
            self.0.clear();
            return Some(Cow::Borrowed(input));
        };
        let character = self.pushed(byte)?;
        Some(Cow::Owned(Routed::Key(Key::Bytes(character))))
    }

    /// What goes on for `input`, whatever takes it: `input` itself unless
    /// a character is begun, and otherwise as [`Characters::whole`] says.
    pub(crate) fn resumed(&mut self, input: Routed) -> Option<Routed> {
        if self.0.is_empty() {
            return Some(input);
        }
        self.whole(&input).map(Cow::into_owned)
    }

    /// The character `byte` completes, if any. A byte that cannot follow
    /// those before it discards them, and may itself begin a character.
    fn pushed(&mut self, byte: u8) -> Option<Vec<u8>> {
        self.0.push(byte);
        if broken(&self.0) {
            self.0 = vec![byte];
        }
        if broken(&self.0) {
            self.0.clear();
        }
        str::from_utf8(&self.0)
            .ok()
            .filter(|text| !text.is_empty())?;
        Some(std::mem::take(&mut self.0))
    }
}

/// The byte `key` is, if it is one of a character of several.
fn part(key: &Key) -> Option<u8> {
    match key {
        Key::Bytes(bytes) => match bytes[..] {
            [byte] if !byte.is_ascii() => Some(byte),
            _ => None,
        },
        _ => None,
    }
}

/// Whether no byte after `bytes` can make them a character.
fn broken(bytes: &[u8]) -> bool {
    str::from_utf8(bytes).is_err_and(|error| error.error_len().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(bytes: &[u8]) -> Routed {
        Routed::Key(Key::Bytes(bytes.to_vec()))
    }

    /// What an element gets for each byte of `typed`, typed on its own.
    fn whole(typed: &[u8]) -> Vec<Routed> {
        let mut characters = Characters::default();
        let bytes = typed.iter().map(|byte| key(&[*byte]));
        bytes
            .filter_map(|input| characters.whole(&input).map(Cow::into_owned))
            .collect()
    }

    /// KEY-07 (pure supplement, #2068): characters of one to four bytes,
    /// typed a byte at a time, each come once and whole.
    #[test]
    fn key_07_typed_bytes_are_put_together_into_characters() {
        let characters = ["b", "é", "\u{200b}", "界", "🦀", "z"];
        let wanted = characters.map(|character| key(character.as_bytes()));
        assert_eq!(whole(characters.concat().as_bytes()), wanted);
    }

    /// KEY-07 (pure supplement, #2068): bytes of no character are dropped,
    /// and neither a key nor a character typed after them is lost.
    #[test]
    fn key_07_bytes_of_no_character_hold_nothing_back() {
        let cases: [(&[u8], &[&[u8]]); 6] = [
            (b"\xc3a", &[b"a"]),
            (b"\xf0\x9f\r", &[b"\r"]),
            (b"\xff\xa9x", &[b"x"]),
            (b"\xe7\x95\xc3\xa9", &["é".as_bytes()]),
            (b"\xc3\xffy\xc3\xa9", &[b"y", "é".as_bytes()]),
            (b"\xed\xa0\x80\x7f", &[b"\x7f"]),
        ];
        for (typed, wanted) in cases {
            let wanted: Vec<_> = wanted.iter().map(|bytes| key(bytes)).collect();
            assert_eq!(whole(typed), wanted, "{typed:x?}");
        }
        // A key of any kind ends a character begun before it.
        let mut characters = Characters::default();
        assert_eq!(characters.whole(&key(b"\xc3")), None);
        for other in [Routed::Key(Key::Escape), key("界".as_bytes())] {
            assert_eq!(characters.whole(&other).as_deref(), Some(&other));
        }
        assert_eq!(characters.whole(&key(b"\xa9")), None);
        // What is no key leaves it as it is.
        assert_eq!(characters.whole(&key(b"\xc3")), None);
        let focus = Routed::Focus(true);
        assert_eq!(characters.whole(&focus).as_deref(), Some(&focus));
        let ends = characters.whole(&key(b"\xa9")).map(Cow::into_owned);
        assert_eq!(ends, Some(key("é".as_bytes())));
    }

    /// ANN-04 (pure supplement, #1495): what takes the keys next gets a
    /// character begun before it whole, or the key that ended it; with none
    /// begun every key goes on as it came, a lone byte too.
    #[test]
    fn ann_04_a_character_begun_goes_on_whole() {
        let mut characters = Characters::default();
        assert_eq!(characters.resumed(key(b"\xc3")), Some(key(b"\xc3")));
        assert_eq!(characters.whole(&key(b"\xe7")), None);
        assert_eq!(characters.resumed(key(b"\x95")), None);
        assert_eq!(characters.resumed(key(b"\x8c")), Some(key("界".as_bytes())));
        assert_eq!(characters.resumed(key(b"\x8c")), Some(key(b"\x8c")));
        assert_eq!(characters.whole(&key(b"\xe7")), None);
        assert_eq!(characters.resumed(key(b"a")), Some(key(b"a")));
        assert_eq!(characters.resumed(key(b"\x95")), Some(key(b"\x95")));
    }
}
