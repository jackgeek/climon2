//! A session's clipboard copy as it goes to the one web view that asked
//! for it (ADR 0023; web view protocol, `clipboard_pull` and Parts): the
//! whole copy, which the monitor library fetched ([`crate::library`]),
//! once it is known to be text a browser can take, cut into messages. No
//! part is made before it is sent, so that nothing waits here twice.
//!
//! A copy is what a program in a session put on the clipboard, and may be
//! a secret. Nothing here shows it: what is printed of a [`Text`] is its
//! size.
use crate::socket::MESSAGE_MOST;
use std::{fmt, sync::Arc};

/// The room in a message beside its text.
const BESIDE_TEXT: usize = 128;

/// The most bytes that the text of one part is written in.
const WRITTEN_MOST: usize = MESSAGE_MOST - BESIDE_TEXT;

/// The whole text of a copy.
#[derive(Eq, PartialEq)]
pub(crate) struct Text(String);

/// Who holds a copy: the place of the web view that asked for it, and the
/// loop while it makes a part of it.
pub(crate) type Copy = Arc<Text>;

/// Its size and nothing of what it holds.
impl fmt::Debug for Text {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Text({} bytes)", self.0.len())
    }
}

impl Text {
    /// The copy `bytes`, when it is text: valid UTF-8, which is what a
    /// message holds and a browser's clipboard takes. It is never changed
    /// to make it so.
    pub(crate) fn of(bytes: Box<[u8]>) -> Option<Self> {
        String::from_utf8(bytes.into_vec()).ok().map(Self)
    }
}

/// The most bytes that a message writes `character` in. A control is
/// counted as the longest way to write one, whichever it is.
fn written(character: char) -> usize {
    match character {
        '\0'..'\u{20}' => 6,
        '"' | '\\' => 2,
        other => other.len_utf8(),
    }
}

/// Where the piece of `text` that begins at `from` ends: after as many
/// whole characters as one message has room for.
fn cut(text: &str, from: usize) -> usize {
    let mut room = WRITTEN_MOST;
    for (at, character) in text[from..].char_indices() {
        let Some(left) = room.checked_sub(written(character)) else {
            return from + at;
        };
        room = left;
    }
    text.len()
}

/// The `part` message with the number `number` for the request `id`: as
/// much of `copy` from the byte `place` as fits one message, which `place`
/// is after from now on. Gives whether it is the last too.
pub(crate) fn part(copy: &Text, place: &mut usize, id: u64, number: u32) -> (String, bool) {
    let end = cut(&copy.0, *place);
    let text = serde_json::Value::from(&copy.0[*place..end]);
    *place = end;
    let last = end == copy.0.len();
    let part =
        format!(r#"{{"type":"part","id":{id},"number":{number},"text":{text},"last":{last}}}"#);
    (part, last)
}

#[cfg(test)]
pub(crate) mod tests {
    // WMSG-05 and WCLIP-05 of the web monitor acceptance documents, in the
    // crate. Each expectation is written from the web view protocol's
    // Parts and its pages of `part` and `clipboard_pull`.
    use super::*;
    use serde_json::{Value, json};

    /// The copy `text`.
    pub(crate) fn copy(text: &str) -> Copy {
        Arc::new(Text::of(text.as_bytes().into()).expect("text"))
    }

    /// Every part of the copy `text` for the request 7, as it is read, and
    /// the bytes of each.
    fn parts(text: &str) -> Vec<(Value, usize)> {
        let copy = copy(text);
        let mut place = 0;
        let mut parts = Vec::new();
        for number in 0..100 {
            let (message, last) = part(&copy, &mut place, 7, number);
            let read: Value = serde_json::from_str(&message).unwrap();
            assert_eq!(read["last"], last);
            parts.push((read, message.len()));
            if last {
                return parts;
            }
        }
        panic!("there is no last part");
    }

    /// The texts of `parts`, in order.
    fn texts(parts: &[(Value, usize)]) -> Vec<&str> {
        let texts = parts.iter().map(|(part, _)| part["text"].as_str().unwrap());
        texts.collect()
    }

    /// WCLIP-05: a copy is taken when it is valid UTF-8, whatever it holds,
    /// and is exactly its bytes. One that is not is not taken, and nothing
    /// is made of it.
    #[test]
    fn wclip_05_a_copy_is_text_exactly_as_it_is_or_none() {
        let odd = "\0 a\r\n\u{1b}[31m \"q\" \\ \u{7f}\u{85}\u{feff}日e\u{301}\u{1f600}";
        let text = Text::of(odd.as_bytes().into()).expect("valid UTF-8");
        assert_eq!(text.0, odd);
        for bytes in [&b"\xff"[..], b"ab\xc3", b"\xed\xa0\x80", b"a\x80b"] {
            assert_eq!(Text::of(bytes.into()), None, "{bytes:?}");
        }
    }

    /// Nothing that is printed of a copy shows what it holds.
    #[test]
    fn wclip_05_a_copy_is_printed_as_its_size_alone() {
        let secret = copy("hunter2 日");
        assert_eq!(format!("{secret:?}"), "Text(11 bytes)");
        assert_eq!(
            format!("{:#?}", Some(&secret)),
            "Some(\n    Text(11 bytes),\n)"
        );
    }

    /// A copy that fits is one part, read as exactly its text.
    #[test]
    fn wmsg_05_a_copy_that_fits_is_one_part() {
        let text = "one \"two\" \\\r\n\t\u{1}日e\u{301}";
        let part = json!({ "type": "part", "id": 7, "number": 0, "text": text, "last": true });
        let parts = parts(text);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].0, part);
    }

    /// What needs more than one message goes in parts that are numbered
    /// from 0, none over 65,536 bytes whatever a message makes of its
    /// text, and none but the last empty. Together they are the copy.
    #[test]
    fn wmsg_05_no_part_of_a_copy_is_over_the_message_limit() {
        let mixed = "a\u{1}\"\\\n日\u{1f600}".repeat(20_000);
        for text in ["x".repeat(200_000), "\u{1}".repeat(40_000), mixed] {
            let parts = parts(&text);
            assert!(parts.len() > 2, "{}", parts.len());
            for (number, (part, bytes)) in parts.iter().enumerate() {
                assert_eq!(part["number"], number);
                assert_eq!(part["id"], 7);
                assert!(*bytes <= 65_536, "{bytes}");
                assert!(!part["text"].as_str().unwrap().is_empty());
            }
            assert_eq!(texts(&parts).concat(), text);
        }
    }

    /// Text takes all the room a message has for it, and one byte more
    /// goes in the next part. What a message writes in more bytes than it
    /// has counts as what is written.
    #[test]
    fn wmsg_05_a_part_of_a_copy_is_filled_to_the_last_byte() {
        let room = 65_536 - 128;
        for (unit, written) in [("x", 1), ("\"", 2), ("\\", 2), ("\u{1f}", 6), ("\0", 6)] {
            let fits = room / written;
            for (more, counts) in [(0, vec![fits]), (1, vec![fits, 1])] {
                let parts = parts(&unit.repeat(fits + more));
                let sent: Vec<_> = texts(&parts).iter().map(|text| text.len()).collect();
                assert_eq!(sent, counts, "{unit:?}");
            }
        }
        // The first character that is written as itself, after the
        // controls.
        let parts = parts(&" ".repeat(room + 1));
        assert_eq!(texts(&parts)[0].len(), room);
    }

    /// The numbers at their largest leave the text its room.
    #[test]
    fn wmsg_05_a_part_of_a_copy_with_the_largest_numbers_fits() {
        let (message, _) = part(&copy(""), &mut 0, u64::MAX, u32::MAX);
        assert!(message.len() + "false".len() - "true".len() <= BESIDE_TEXT);
        let full = copy(&"x".repeat(WRITTEN_MOST + 1));
        let (message, last) = part(&full, &mut 0, u64::MAX, u32::MAX);
        assert!(!last);
        assert!(message.len() <= 65_536, "{}", message.len());
    }

    /// A part ends between whole characters: one that does not fit the
    /// room that is left goes whole in the next part.
    #[test]
    fn wmsg_05_a_copy_is_cut_between_whole_characters() {
        let room = 65_536 - 128;
        for character in ["é", "日", "\u{1f600}"] {
            for before in 1..=character.len() {
                // `before` bytes of room are left for the character.
                let lead = "x".repeat(room - before);
                let text = format!("{lead}{character}y");
                let parts = parts(&text);
                let whole = before == character.len();
                let first = if whole {
                    format!("{lead}{character}")
                } else {
                    lead
                };
                assert_eq!(texts(&parts)[0], first, "{character} {before}");
                assert_eq!(texts(&parts).concat(), text);
            }
        }
    }

    /// The parts of a copy go from where the one before ended, each with
    /// its own number, and only the last says that it is.
    #[test]
    fn wmsg_05_each_part_of_a_copy_goes_on_where_the_last_ended() {
        let room = 65_536 - 128;
        let copy = copy(&"x".repeat(2 * room + 5));
        let mut place = 0;
        let (first, last) = part(&copy, &mut place, 3, 0);
        assert_eq!((place, last), (room, false));
        assert!(first.starts_with(r#"{"type":"part","id":3,"number":0,"text":"x"#));
        assert!(first.ends_with(r#"x","last":false}"#));
        let (_, last) = part(&copy, &mut place, 3, 1);
        assert_eq!((place, last), (2 * room, false));
        let (third, last) = part(&copy, &mut place, 3, 2);
        assert_eq!((place, last), (2 * room + 5, true));
        assert_eq!(
            third,
            r#"{"type":"part","id":3,"number":2,"text":"xxxxx","last":true}"#
        );
    }
}
