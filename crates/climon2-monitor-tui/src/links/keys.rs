//! What a key means in the links dialog (#863): the keys with a meaning
//! of their own, the cursor keys, and typed or pasted text; nothing else
//! reaches it.
use super::*;

/// What a key means in the dialog.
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
    /// Typed or pasted text.
    Text(&'a [u8]),
}

/// The keys with a meaning of their own, as the host sends them: a bare
/// Escape, or with Escape as the prefix the prefix twice, cancels.
const KEYS: [(&[u8], Press<'static>); 8] = [
    (b"\x1b", Press::Cancel),
    (b"\r", Press::Enter),
    (b"\t", Press::Tab),
    (b"\x1b[Z", Press::BackTab),
    (b"\x7f", Press::Back),
    (b"\x08", Press::Back),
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

/// What `input` means in the dialog: keys and pasted text, nothing else.
pub(super) fn press(input: &Routed) -> Option<Press<'_>> {
    match input {
        Routed::Key(key) => pressed(key),
        Routed::Paste(pasted) => Some(Press::Text(&pasted.bytes)),
        _ => None,
    }
}

/// What `key` means in the dialog: any other key is text, but a keypad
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
    use super::super::tests::*;
    use super::*;

    /// Focus reports, unknown prefix keys, keypad keys and escape
    /// sequences do nothing in the dialog.
    #[test]
    fn the_dialog_takes_only_keys_pastes_and_clicks() {
        let mut dialog = opened();
        let listed = relays();
        for input in [
            Routed::Focus(true),
            Routed::Unknown(0x1d, Key::Bytes(b"q".to_vec()), None),
            Routed::Key(Key::Keypad(b'p')),
            key(b"\x1b[3~"),
        ] {
            assert_eq!(dialog.input(&input, &listed), None);
        }
        assert!(dialog.is_open());
        assert_eq!(dialog.form, None);
    }
}
