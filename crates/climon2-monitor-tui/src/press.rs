//! What a key means in a dialog that ends in buttons (#863, #1486): the
//! links dialog, its forms and the confirmations. The keys with a meaning
//! of their own, the cursor keys, and typed or pasted text; nothing else
//! reaches one.
use crate::router::{Key, Routed};

/// What a key means in a dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press<'a> {
    Cancel,
    Enter,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Back,
    /// The space bar: a space in a field, and a press of a focused button.
    /// A pasted space is text, which presses nothing.
    Space,
    /// Typed or pasted text.
    Text(&'a [u8]),
}

/// The keys with a meaning of their own, as the host sends them: a bare
/// Escape, or with Escape as the prefix the prefix twice, cancels.
const KEYS: [(&[u8], Press<'static>); 9] = [
    (b"\x1b", Press::Cancel),
    (b"\r", Press::Enter),
    (b"\t", Press::Tab),
    (b"\x1b[Z", Press::BackTab),
    (b"\x7f", Press::Back),
    (b"\x08", Press::Back),
    (b" ", Press::Space),
    (b"\x1b[5~", Press::PageUp),
    (b"\x1b[6~", Press::PageDown),
];

/// The cursor keys, by their final byte.
const CURSOR_KEYS: [(u8, Press<'static>); 6] = [
    (b'A', Press::Up),
    (b'B', Press::Down),
    (b'C', Press::Right),
    (b'D', Press::Left),
    (b'H', Press::Home),
    (b'F', Press::End),
];

/// What `input` means in a dialog: keys and pasted text, nothing else.
pub(crate) fn press(input: &Routed) -> Option<Press<'_>> {
    match input {
        Routed::Key(key) => pressed(key),
        Routed::Paste(pasted) => Some(Press::Text(&pasted.bytes)),
        _ => None,
    }
}

/// What `key` means in a dialog: any other key is text, but a keypad
/// key or an escape sequence.
fn pressed(key: &Key) -> Option<Press<'_>> {
    match key {
        Key::Escape => Some(Press::Cancel),
        Key::Cursor(last) => found(&CURSOR_KEYS, last),
        Key::Bytes(bytes) => found(&KEYS, &bytes.as_slice()).or_else(|| text(bytes)),
        Key::Keypad(_) => None,
    }
}

/// Typed text: anything but an escape sequence.
fn text(bytes: &[u8]) -> Option<Press<'_>> {
    (bytes.first() != Some(&0x1b)).then_some(Press::Text(bytes))
}

fn found<T: PartialEq>(keys: &[(T, Press<'static>)], key: &T) -> Option<Press<'static>> {
    keys.iter()
        .find(|(each, _)| each == key)
        .map(|(_, press)| *press)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::{Begin, Pasted};

    /// LNK-05 and DRW-08 (pure supplement, #1486): the space bar is a press
    /// of its own, but a pasted space or Enter is text, so that no paste
    /// presses a button; focus reports, keypad keys and escape sequences
    /// without a meaning are nothing.
    #[test]
    fn lnk_05_a_paste_is_text_and_never_a_press() {
        let key = |bytes: &[u8]| Routed::Key(Key::Bytes(bytes.to_vec()));
        for (bytes, wanted) in [
            (&b" "[..], Press::Space),
            (b"\r", Press::Enter),
            (b"\x1b[Z", Press::BackTab),
            (b"p", Press::Text(b"p")),
        ] {
            assert_eq!(press(&key(bytes)), Some(wanted));
        }
        for bytes in [&b" "[..], b"\r"] {
            let pasted = Routed::Paste(Pasted {
                begin: Begin::Started,
                bytes: bytes.to_vec(),
                ends: true,
            });
            assert_eq!(press(&pasted), Some(Press::Text(bytes)));
        }
        assert_eq!(press(&Routed::Key(Key::Escape)), Some(Press::Cancel));
        assert_eq!(press(&Routed::Key(Key::Cursor(b'D'))), Some(Press::Left));
        let nothing = [
            Routed::Focus(true),
            Routed::Key(Key::Keypad(b'p')),
            key(b"\x1b[3~"),
        ];
        assert_eq!(nothing.each_ref().map(press), [None; 3]);
    }
}
