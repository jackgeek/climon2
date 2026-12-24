//! The keys and clicks of the approval dialog, read from the bytes that a
//! terminal in raw mode sends ([`super::approval`]). Pure: it reads no
//! terminal.

/// Something the user did, as the terminal reports it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Key {
    /// A character that was typed.
    Typed(char),
    Backspace,
    Enter,
    /// Tab, with or without Shift: the other button.
    Tab,
    Left,
    Right,
    Escape,
    /// Ctrl+C.
    Interrupt,
    /// The left mouse button went down at this column and row, counted
    /// from 1.
    Pressed(u16, u16),
    /// It came up there.
    Released(u16, u16),
    /// The terminal's mark before pasted text, and the one after it.
    PasteBegins,
    PasteEnds,
    /// Anything else: it does nothing.
    Other,
}

const ESCAPE: u8 = 0x1b;

/// The keys that `bytes` hold: what one read of a terminal in raw mode
/// gave. An escape that nothing follows is the Escape key, and one that
/// begins nothing known is taken as the Escape key too, so what cannot be
/// read cancels.
pub(super) fn keys(mut bytes: &[u8]) -> Vec<Key> {
    let mut keys = Vec::new();
    while let Some((key, rest)) = key(bytes) {
        keys.push(key);
        bytes = rest;
    }
    keys
}

/// The first key of `bytes`, and what follows it.
fn key(bytes: &[u8]) -> Option<(Key, &[u8])> {
    let (first, rest) = bytes.split_first()?;
    let single = SINGLE.iter().find(|(byte, _)| byte == first);
    Some(match single {
        Some((_, key)) => (*key, rest),
        None => longer(*first, bytes, rest),
    })
}

/// The key that `bytes` begin with `first`, which is no key of one byte:
/// an escape and what follows it, a control character, which is no key
/// here, or a character.
fn longer<'a>(first: u8, bytes: &'a [u8], rest: &'a [u8]) -> (Key, &'a [u8]) {
    if first == ESCAPE {
        escaped(rest)
    } else if first.is_ascii_control() {
        (Key::Other, rest)
    } else {
        typed(bytes, rest)
    }
}

/// The keys that are one byte each.
const SINGLE: [(u8, Key); 6] = [
    (b'\r', Key::Enter),
    (b'\n', Key::Enter),
    (b'\t', Key::Tab),
    (0x7f, Key::Backspace),
    (0x08, Key::Backspace),
    (0x03, Key::Interrupt),
];

/// The key that an escape followed by `rest` begins.
fn escaped(rest: &[u8]) -> (Key, &[u8]) {
    match rest.split_first() {
        Some((b'[', sequence)) => control(sequence),
        Some((b'O', [letter, rest @ ..])) => (arrow(*letter), rest),
        _ => (Key::Escape, rest),
    }
}

/// The key of a cursor sequence's last byte.
fn arrow(letter: u8) -> Key {
    match letter {
        b'C' => Key::Right,
        b'D' => Key::Left,
        b'Z' => Key::Tab,
        _ => Key::Other,
    }
}

/// The key of the control sequence whose parameters and last byte begin
/// `sequence`. One that has no last byte is no key.
fn control(sequence: &[u8]) -> (Key, &[u8]) {
    let last = sequence
        .iter()
        .position(|byte| (0x40..=0x7e).contains(byte));
    let Some(last) = last else {
        return (Key::Other, &[]);
    };
    let (parameters, rest) = (&sequence[..last], &sequence[last + 1..]);
    let key = match parameters.strip_prefix(b"<") {
        Some(report) => clicked(report, sequence[last]),
        None => plain(parameters, sequence[last]),
    };
    (key, rest)
}

/// The key of a mouse report with the parameters `report` and the last
/// byte `letter`: the button went down or came up.
fn clicked(report: &[u8], letter: u8) -> Key {
    match letter {
        b'M' => mouse(report, Key::Pressed),
        b'm' => mouse(report, Key::Released),
        _ => Key::Other,
    }
}

/// The key of a sequence that is no mouse report, with `parameters` and
/// the last byte `letter`: one of the two marks around pasted text, a
/// cursor key, which has no parameters, or no key here.
fn plain(parameters: &[u8], letter: u8) -> Key {
    match (parameters, letter) {
        (b"200", b'~') => Key::PasteBegins,
        (b"201", b'~') => Key::PasteEnds,
        (b"", letter) => arrow(letter),
        _ => Key::Other,
    }
}

/// The most bytes of an escape sequence that has not ended and is kept
/// for the next read.
const HELD_MOST: usize = 16;

/// Where the escape sequence begins that ends `bytes` unfinished: a lone
/// escape, or one with parameters and no last byte yet. The length of
/// `bytes` when they end with none, or with one too long to be a key.
pub(super) fn unfinished(bytes: &[u8]) -> usize {
    let whole = bytes.len();
    let Some(escape) = bytes.iter().rposition(|byte| *byte == ESCAPE) else {
        return whole;
    };
    if ended(&bytes[escape + 1..]) || whole - escape > HELD_MOST {
        whole
    } else {
        escape
    }
}

/// Whether the escape sequence that `after` follows an escape to make has
/// its last byte.
fn ended(after: &[u8]) -> bool {
    match after {
        [] => false,
        [b'[', sequence @ ..] => sequence.iter().any(|byte| (0x40..=0x7e).contains(byte)),
        _ => true,
    }
}

/// The key of a mouse report with the parameters `report`: the left
/// button alone, with no key held, at a column and a row.
fn mouse(report: &[u8], key: fn(u16, u16) -> Key) -> Key {
    let text = std::str::from_utf8(report).unwrap_or_default();
    let mut numbers = text.split(';').map(str::parse::<u16>);
    match (
        numbers.next(),
        numbers.next(),
        numbers.next(),
        numbers.next(),
    ) {
        (Some(Ok(0)), Some(Ok(column)), Some(Ok(row)), None) => key(column, row),
        _ => Key::Other,
    }
}

/// The character that begins `bytes`, which is no control character. What
/// is no whole character is skipped a byte at a time: `rest` follows the
/// first one.
fn typed<'a>(bytes: &'a [u8], rest: &'a [u8]) -> (Key, &'a [u8]) {
    // No character has more than four bytes.
    let first = &bytes[..bytes.len().min(4)];
    let whole = first.utf8_chunks().next().map_or("", |chunk| chunk.valid());
    match whole.chars().next() {
        Some(character) => (Key::Typed(character), &bytes[character.len_utf8()..]),
        None => (Key::Other, rest),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where an escape sequence begins that ends the bytes unfinished: at
    /// most 16 bytes of one are kept for the next read.
    #[test]
    fn an_unfinished_escape_sequence_is_found_at_the_end() {
        assert_eq!(unfinished(b"ab"), 2);
        assert_eq!(unfinished(b"ab\x1b"), 2);
        assert_eq!(unfinished(b"\x1b[Dab\x1b[20"), 5);
        assert_eq!(unfinished(b"\x1b[D"), 3);
        assert_eq!(unfinished(b"\x1bx"), 2);
        assert_eq!(unfinished(b"a\x1b[;;;;;;;;;;;;;;"), 1, "16 bytes are kept");
        assert_eq!(unfinished(b"a\x1b[;;;;;;;;;;;;;;;"), 18, "17 are not");
    }

    /// Each key is read from the bytes a terminal sends for it, and what
    /// is no key this dialog knows does nothing or cancels.
    #[test]
    fn keys_are_read_from_the_bytes_a_terminal_sends() {
        use Key::{Backspace, Enter, Escape, Interrupt, Left, Other, Right, Tab, Typed};
        assert_eq!(keys(b""), []);
        assert_eq!(
            keys("a\u{e9}\u{20ac}\u{1f600} ".as_bytes()),
            [
                Typed('a'),
                Typed('\u{e9}'),
                Typed('\u{20ac}'),
                Typed('\u{1f600}'),
                Typed(' ')
            ]
        );
        assert_eq!(
            keys(b"\r\n\t\x7f\x08\x03"),
            [Enter, Enter, Tab, Backspace, Backspace, Interrupt]
        );
        assert_eq!(keys(b"\x1b"), [Escape]);
        assert_eq!(keys(b"\x1b\x1b"), [Escape, Escape]);
        assert_eq!(keys(b"\x1bx"), [Escape, Typed('x')]);
        assert_eq!(keys(b"\x1bO"), [Escape, Typed('O')]);
        assert_eq!(
            keys(b"\x1b[C\x1b[D\x1b[Z\x1bOC\x1bOD"),
            [Right, Left, Tab, Right, Left]
        );
        assert_eq!(
            keys(b"\x1b[A\x1b[B\x1bOA\x1b[H"),
            [Other, Other, Other, Other]
        );
        assert_eq!(keys(b"\x1b[1;5C\x1b[3~a"), [Other, Other, Typed('a')]);
        assert_eq!(
            keys(b"\x1b[200~\x1b[201~\x1b[20~\x1b[2000~"),
            [Key::PasteBegins, Key::PasteEnds, Other, Other]
        );
        assert_eq!(keys(b"\x1b[<0;5"), [Other], "a sequence cut short");
        assert_eq!(keys(b"\x1b["), [Other]);
        assert_eq!(keys(b"\x00\x01\x1f"), [Other, Other, Other]);
        assert_eq!(keys(b"\xffa\xc3"), [Other, Typed('a'), Other]);
        assert_eq!(
            keys(b"\x1b[<0;3;11M\x1b[<0;65535;1m"),
            [Key::Pressed(3, 11), Key::Released(65535, 1)]
        );
        for other in [
            &b"\x1b[<0;3M"[..],
            b"\x1b[<0;3;x M",
            b"\x1b[<0;3;65536M",
            b"\x1b[<;3;11M",
            b"\x1b[<32;3;11M",
            b"\x1b[<0;3;11;M",
            b"\x1b[0;3;11M",
            b"\x1b[<0;3;\xff1M",
        ] {
            assert_eq!(keys(other)[0], Other, "{other:?}");
        }
    }
}
