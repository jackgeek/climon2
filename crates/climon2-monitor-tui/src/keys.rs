//! The host's keys as the command registry names them (#851): the
//! terminal interface decodes its device, the bytes a host sends, into the
//! library's device-neutral [`Key`]. A key the registry cannot name, such
//! as an F-key or a keypad key, decodes to none and is no command's.
use crate::router;
use climon2_monitor::command::{Code, Command, ConsumerCommand, Key};

/// Whether this interface carries `command` out yet: a consumer command
/// whose element a later ticket of spec #845 builds is listed nowhere and
/// does nothing until then. Every library command is offered.
pub(crate) fn offered(command: Command) -> bool {
    let Command::Consumer(command) = command else {
        return true;
    };
    match command {
        ConsumerCommand::Exit
        | ConsumerCommand::Palette
        | ConsumerCommand::SendKey
        | ConsumerCommand::DirectMode
        | ConsumerCommand::PrefixedMode
        | ConsumerCommand::SessionsList
        | ConsumerCommand::SessionsDrawer
        | ConsumerCommand::CollapseDrawer
        | ConsumerCommand::Delete
        | ConsumerCommand::KeyBindings
        | ConsumerCommand::Links
        | ConsumerCommand::SendPrefix
        | ConsumerCommand::Chrome
        | ConsumerCommand::HideDrawers
        | ConsumerCommand::FocusNext
        | ConsumerCommand::FocusPrevious
        | ConsumerCommand::Bell
        | ConsumerCommand::Pair
        | ConsumerCommand::Edit
        | ConsumerCommand::Disconnect
        | ConsumerCommand::Reconnect
        | ConsumerCommand::Answer
        | ConsumerCommand::Forget
        | ConsumerCommand::Annotations
        | ConsumerCommand::Rename
        | ConsumerCommand::Colour
        | ConsumerCommand::Note
        | ConsumerCommand::RevertField
        | ConsumerCommand::CopySelection
        | ConsumerCommand::Snapshot => true,
    }
}

const ESC: u8 = 0x1b;
/// The byte of Tab, and of `Ctrl+I`.
pub(crate) const TAB: u8 = 0x09;
/// Shift+Tab, as a legacy host sends it.
const SHIFT_TAB: &[u8] = b"\x1b[Z";

/// The key `key` is, if the registry can name it. A bare Escape is
/// `Ctrl+[`, the byte it sends.
pub(crate) fn decode(key: &router::Key) -> Option<Key> {
    match key {
        router::Key::Escape => Some(ctrl('[')),
        router::Key::Cursor(last) => named(*last).map(|code| Key::new(code, false, false, false)),
        router::Key::Keypad(_) => None,
        router::Key::Bytes(bytes) => sent(bytes),
    }
}

/// The key a host sent as `bytes`: one byte, or an `ESC [` sequence.
fn sent(bytes: &[u8]) -> Option<Key> {
    match bytes {
        [TAB] | SHIFT_TAB => Some(tab(bytes == SHIFT_TAB)),
        [byte] => single(*byte),
        [ESC, b'[', body @ ..] => sequence(body),
        _ => None,
    }
}

fn tab(shift: bool) -> Key {
    Key::new(Code::Tab, false, false, shift)
}

/// The control key that sends the byte `key` does: `Ctrl+I` for Tab, which
/// is one byte on a host that does not tell them apart; none for any other.
pub(crate) fn same_byte(key: Key) -> Option<Key> {
    (key == tab(false)).then(|| ctrl('i'))
}

fn ctrl(character: char) -> Key {
    Key::new(Code::Char(character), true, false, false)
}

/// One byte: a control key, a printable character, or an upper-case
/// letter's `Shift` and the letter.
fn single(byte: u8) -> Option<Key> {
    let character = char::from(byte);
    match byte {
        0x00 => Some(Key::new(Code::Space, true, false, false)),
        0x01..=0x1f => Some(ctrl(control(byte))),
        0x21..=0x7e => Some(Key::new(
            Code::Char(character),
            false,
            false,
            character.is_ascii_uppercase(),
        )),
        _ => None,
    }
}

/// The character a control byte is `Ctrl` with: a letter for 0x01 to
/// 0x1a, whose case [`Key::new`] settles, otherwise `[`, `\`, `]`, `^`
/// or `_`.
fn control(byte: u8) -> char {
    char::from(byte + 0x40)
}

/// The cursor keys by their final byte.
const NAMED: [(u8, Code); 6] = [
    (b'A', Code::Up),
    (b'B', Code::Down),
    (b'C', Code::Right),
    (b'D', Code::Left),
    (b'H', Code::Home),
    (b'F', Code::End),
];

/// A cursor key's final byte's key.
fn named(last: u8) -> Option<Code> {
    lookup(&NAMED, last)
}

/// The value `table` pairs with `wanted`.
fn lookup<K: PartialEq + Copy, V: Copy>(table: &[(K, V)], wanted: K) -> Option<V> {
    table
        .iter()
        .find(|(key, _)| *key == wanted)
        .map(|(_, value)| *value)
}

/// An `ESC [` key: a cursor key with its xterm modifier parameter
/// (`1;3B` is Alt+Down), or a `~` key (`3~` Delete, `5~` PageUp, `6~`
/// PageDown) with one.
fn sequence(body: &[u8]) -> Option<Key> {
    let (last, parameters) = body.split_last()?;
    let (first, modifiers) = parameters_of(parameters)?;
    let code = if *last == b'~' {
        tilde(first)
    } else {
        cursor(first, *last)
    };
    modified(code?, modifiers)
}

/// A sequence's first parameter and its modifier parameter, 1 when absent;
/// none when there are more.
fn parameters_of(parameters: &[u8]) -> Option<(&str, u8)> {
    let mut numbers = std::str::from_utf8(parameters).ok()?.split(';');
    let first = numbers.next().unwrap_or_default();
    let modifiers = numbers
        .next()
        .map_or(Some(1), |number| number.parse().ok())?;
    numbers.next().is_none().then_some((first, modifiers))
}

/// A cursor key, whose first parameter is empty or 1.
fn cursor(first: &str, last: u8) -> Option<Code> {
    matches!(first, "" | "1").then(|| named(last)).flatten()
}

/// The `~` keys by their first parameter.
const TILDE: [(&str, Code); 3] = [
    ("3", Code::Delete),
    ("5", Code::PageUp),
    ("6", Code::PageDown),
];

/// The key a `~` sequence's first parameter names.
fn tilde(first: &str) -> Option<Code> {
    lookup(&TILDE, first)
}

/// `code` with the modifiers xterm's parameter `modifiers` gives: one plus
/// 1 for Shift, 2 for Alt and 4 for Ctrl.
fn modified(code: Code, modifiers: u8) -> Option<Key> {
    let bits = modifiers.checked_sub(1).filter(|bits| *bits < 8)?;
    Some(Key::new(code, bits & 4 != 0, bits & 2 != 0, bits & 1 != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(bytes: &[u8]) -> router::Key {
        router::Key::Bytes(bytes.to_vec())
    }

    fn shown(key: &router::Key) -> Option<String> {
        decode(key).map(|key| key.to_string())
    }

    /// KEY-01 (pure supplement): the legacy bytes of the keys the registry
    /// binds decode to its keys: Ctrl letters and punctuation, printable
    /// characters, upper-case letters as Shift, and the cursor, Delete and
    /// page keys with xterm's modifier parameter.
    #[test]
    fn host_keys_decode_to_the_registrys_keys() {
        for (key, expected) in [
            (bytes(b"\x13"), "Ctrl+S"),
            (bytes(b"\x07"), "Ctrl+G"),
            (bytes(b"\x10"), "Ctrl+P"),
            (bytes(b"\x19"), "Ctrl+Y"),
            (bytes(b"\x1d"), "Ctrl+5"),
            (bytes(b"\x1e"), "Ctrl+6"),
            (bytes(b"\x1f"), "Ctrl+7"),
            (bytes(b"\x1c"), "Ctrl+\\"),
            (bytes(b"\x00"), "Ctrl+Space"),
            (bytes(b"g"), "G"),
            (bytes(b"G"), "Shift+G"),
            (bytes(b"?"), "?"),
            (bytes(b"1"), "1"),
            (router::Key::Escape, "Ctrl+["),
            (router::Key::Cursor(b'A'), "Up"),
            (router::Key::Cursor(b'B'), "Down"),
            (router::Key::Cursor(b'C'), "Right"),
            (router::Key::Cursor(b'D'), "Left"),
            (router::Key::Cursor(b'H'), "Home"),
            (router::Key::Cursor(b'F'), "End"),
            (bytes(b"\x1b[1;3B"), "Alt+Down"),
            (bytes(b"\x1b[1;3A"), "Alt+Up"),
            (bytes(b"\x1b[1;5C"), "Ctrl+Right"),
            (bytes(b"\x1b[1;2D"), "Shift+Left"),
            (bytes(b"\x1b[1;8H"), "Ctrl+Alt+Shift+Home"),
            (bytes(b"\x1b[3~"), "Delete"),
            (bytes(b"\t"), "Tab"),
            (bytes(b"\x1b[Z"), "Shift+Tab"),
            (bytes(b"\x1b[5~"), "PageUp"),
            (bytes(b"\x1b[6;5~"), "Ctrl+PageDown"),
        ] {
            assert_eq!(shown(&key).as_deref(), Some(expected), "{key:?}");
        }
        let alt_down = Key::parse("Alt+Down").unwrap();
        assert_eq!(decode(&bytes(b"\x1b[1;3B")), Some(alt_down));
    }

    /// KEY-01 (pure supplement): the control byte of every letter is Ctrl
    /// and that letter, Ctrl+A to Ctrl+Z, but Ctrl+I's, which is Tab's.
    #[test]
    fn every_control_byte_of_a_letter_is_ctrl_and_the_letter() {
        for (byte, letter) in (0x01..=0x1a).zip('a'..='z') {
            let key = match letter {
                'i' => tab(false),
                _ => ctrl(letter),
            };
            assert_eq!(decode(&bytes(&[byte])), Some(key), "{letter}");
        }
    }

    /// Keys the registry cannot name decode to none.
    #[test]
    fn keys_the_registry_cannot_name_decode_to_none() {
        for key in [
            bytes(b" "),
            bytes(b"\x7f"),
            bytes(b"\xc3"),
            bytes(b"\x1bOP"),
            bytes(b"\x1b[15~"),
            bytes(b"\x1b[2~"),
            bytes(b"\x1b[1;9A"),
            bytes(b"\x1b[1;0A"),
            bytes(b"\x1b[1;xA"),
            bytes(b"\x1b[2;3A"),
            bytes(b"\x1b[1;3;5A"),
            bytes(b"\x1b["),
            bytes(b"\x1bx"),
            router::Key::Keypad(b'p'),
            router::Key::Cursor(b'Z'),
        ] {
            assert_eq!(shown(&key), None, "{key:?}");
        }
    }
}
