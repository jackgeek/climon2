//! Keys from a host speaking the kitty keyboard protocol with the
//! disambiguate flag the monitor pushed (#854; docs/tui/terminal-queries.md,
//! "The kitty flag"). Each becomes the legacy key the host would have sent
//! without the flag, which is what a session receives, with the key the
//! command registry resolves: there the protocol's distinctions count, so
//! Escape is not `Ctrl+[`, `Alt+x` is not Escape then `x`, and
//! `Ctrl+Shift+S` is not `Ctrl+S`.
use super::{CURSOR, ESC, Key, Routed, Token};
use crate::keys::{TAB, decode, same_byte};
use climon2_monitor::command::{Code, Key as Named};

/// Shift, Alt and Ctrl in the protocol's modifier bits, and the lock keys'
/// bits, which no legacy key carries.
const SHIFT: u16 = 1;
const ALT: u16 = 2;
const CTRL: u16 = 4;
const LOCKS: u16 = 64 | 128;

/// The protocol's Escape: never a key the registry names, so never
/// `Ctrl+[`.
const ESCAPE: u32 = 27;

/// Windows Terminal's Ctrl+Break, once the protocol is on: no other key has
/// this code, as Ctrl+C is `99` with Ctrl (docs/research/windows-terminal-keys.md).
const BREAK: u32 = 3;

/// Enter, Tab and Backspace by their codes, as a legacy host sends each
/// without and with the modifier that changes it: none for Enter, Shift
/// for Tab, Ctrl for Backspace.
const SPECIAL: [(u32, u16, [&[u8]; 2]); 3] = [
    (13, 0, [b"\r", b"\r"]),
    (9, SHIFT, [b"\t", b"\x1b[Z"]),
    (127, CTRL, [b"\x7f", b"\x08"]),
];

/// The protocol's private-use key codes: keypad keys, then keys no legacy
/// encoding has.
const PRIVATE: std::ops::RangeInclusive<u32> = 57344..=63743;

/// Each keypad key's code, from `KP_0`, as the legacy keypad key (`ESC O`
/// and this final byte) or, from `KP_LEFT`, the legacy cursor or editing
/// key (its `ESC [` body).
const KEYPAD: [u8; 18] = *b"pqrstuvwxynojmkMXl";
const KEYPAD_FIRST: u32 = 57399;
const KEYPAD_MOVES: [&[u8]; 11] = [
    b"D", b"C", b"A", b"B", b"5~", b"6~", b"H", b"F", b"2~", b"3~", b"E",
];

/// Shifted US-layout characters: the protocol reports a key's unshifted
/// character with Shift held.
const UNSHIFTED: &[u8] = b"`1234567890-=[]\\;',./";
const SHIFTED: &[u8] = b"~!@#$%^&*()_+{}|:\"<>?";

/// The control byte a legacy host sends for Ctrl and each character other
/// than a letter that has one.
const CONTROLS: [(&[u8], u8); 7] = [
    (b"@ 2", 0),
    (b"[3", 0x1b),
    (b"\\4", 0x1c),
    (b"]5", 0x1d),
    (b"^6~", 0x1e),
    (b"_7/", 0x1f),
    (b"8?", 0x7f),
];

/// How each form of key a kitty host sends is read, by its final bytes:
/// the first parameter and the modifier bits give the key, or an inner
/// none for a key with no legacy bytes.
type Form = fn(u8, Option<u32>, u16) -> Option<Option<Token>>;
const FORMS: [(&[u8], Form); 3] = [
    (b"u", |_, code, modifiers| Some(unicode(code?, modifiers))),
    (b"~", |_, number, modifiers| {
        Some(Some(tilde(number?, modifiers)))
    }),
    (b"ABCDEFHPQS", cursor_or_function),
];

/// The key `body`, after `ESC [`, is on a kitty host: none when it is no
/// form this module reads, and an inner none for a key with no legacy
/// bytes, which is dropped.
pub(super) fn key(body: &[u8]) -> Option<Option<Token>> {
    let (last, parameters) = body.split_last()?;
    let (first, modifiers) = numbers(parameters)?;
    let (_, form) = FORMS.iter().find(|(finals, _)| finals.contains(last))?;
    form(*last, first, modifiers)
}

/// The first parameter, if any, and the modifier bits of the second, if
/// any: none for anything else.
fn numbers(parameters: &[u8]) -> Option<(Option<u32>, u16)> {
    let text = std::str::from_utf8(parameters).ok()?;
    let mut numbers = text.split(';');
    let first = numbers.next().filter(|first| !first.is_empty());
    let first = first.map(str::parse).transpose().ok()?;
    let modifiers: u16 = numbers.next().map_or(Ok(1), str::parse).ok()?;
    let bits = modifiers.checked_sub(1)?;
    numbers.next().is_none().then_some((first, bits))
}

/// A cursor key, F1, F2, F4 or keypad Begin: its first parameter, if any,
/// is 1.
fn cursor_or_function(last: u8, first: Option<u32>, modifiers: u16) -> Option<Option<Token>> {
    let key = functional(&[last], modifiers);
    first
        .is_none_or(|first| first == 1)
        .then_some(Some(Token::Key(key)))
}

/// A `~` key: F3 is `13 ~` here and `ESC O R` in legacy keys; any other
/// keeps its number.
fn tilde(number: u32, modifiers: u16) -> Token {
    if number == 13 {
        return Token::Key(functional(b"R", modifiers));
    }
    let body = format!("{number}~");
    Token::Key(functional(body.as_bytes(), modifiers))
}

/// A cursor, editing or function key, its body without its modifier, as
/// a legacy host sends it: the lock bits dropped, unmodified as itself (a
/// cursor key, or `ESC O` for F1 to F4), modified with xterm's
/// parameter.
fn functional(body: &[u8], modifiers: u16) -> Key {
    let modifiers = modifiers & !LOCKS;
    if modifiers == 0 {
        return unmodified(body);
    }
    let (last, number) = body.split_last().expect("a final byte");
    let number = [number, b"1"][usize::from(number.is_empty())];
    let number = String::from_utf8_lossy(number);
    let last = char::from(*last);
    Key::Bytes(format!("\x1b[{number};{}{last}", modifiers + 1).into_bytes())
}

/// An unmodified cursor, editing or function key: a cursor key as such,
/// F1 to F4 as `ESC O` and its final byte, any other `ESC [`
/// and `body`.
fn unmodified(body: &[u8]) -> Key {
    match body {
        [last] if CURSOR.contains(last) => Key::Cursor(*last),
        [last] if b"PQRS".contains(last) => Key::Bytes(vec![ESC, b'O', *last]),
        _ => Key::Bytes([&[ESC, b'['], body].concat()),
    }
}

/// A `u` key: its code and modifiers as the legacy key, and the key the
/// registry names.
fn unicode(code: u32, modifiers: u16) -> Option<Token> {
    if code == BREAK {
        return Some(Token::Through(Routed::Break));
    }
    if PRIVATE.contains(&code) {
        return keypad(code, modifiers);
    }
    let base = plain(code, modifiers)?;
    let named = named(&base, code, modifiers);
    Some(Token::Enhanced(alted(base, modifiers & ALT != 0), named))
}

/// The key the registry names for the key whose legacy key without Alt
/// is `base`: that key's name, with Alt when it was held, and Shift when
/// it was held with Ctrl and a letter, which the legacy key loses. Escape
/// names none. Tab and `Ctrl+I`, one legacy byte, are told apart.
fn named(base: &Key, code: u32, modifiers: u16) -> Option<Named> {
    if code == u32::from(TAB) {
        let held = |bit| modifiers & bit != 0;
        return Some(Named::new(Code::Tab, held(CTRL), held(ALT), held(SHIFT)));
    }
    let named = decode(base).filter(|_| code != ESCAPE)?;
    let named = same_byte(named).unwrap_or(named);
    let letter = char::from_u32(code).is_some_and(|character| character.is_ascii_lowercase());
    let lost = letter & (modifiers & (CTRL | SHIFT) == CTRL | SHIFT);
    let alt = modifiers & ALT != 0;
    let (ctrl, alt, shift) = (named.ctrl(), named.alt() | alt, named.shift() | lost);
    Some(Named::new(named.code(), ctrl, alt, shift))
}

/// `key`, Escape or bytes, with Escape before it when Alt was held.
fn alted(key: Key, alt: bool) -> Key {
    match key {
        Key::Escape if alt => Key::Bytes(vec![ESC, ESC]),
        Key::Bytes(bytes) if alt => Key::Bytes([&[ESC], bytes.as_slice()].concat()),
        key => key,
    }
}

/// A keypad key: none for a private-use key that is no keypad key.
fn keypad(code: u32, modifiers: u16) -> Option<Token> {
    let index = usize::try_from(code.checked_sub(KEYPAD_FIRST)?).ok()?;
    let moved = || {
        Some(functional(
            KEYPAD_MOVES.get(index - KEYPAD.len())?,
            modifiers,
        ))
    };
    let key = KEYPAD.get(index).map(|last| Key::Keypad(*last));
    key.or_else(moved).map(Token::Key)
}

/// The legacy key without Alt for a key the protocol sent by its code:
/// Enter, Tab, Backspace, or a character with Shift and Ctrl applied as a
/// legacy host applies them; Escape alone is the Escape key.
fn plain(code: u32, modifiers: u16) -> Option<Key> {
    let bytes = match special(code, modifiers) {
        Some(bytes) => bytes.to_vec(),
        None => typed(char::from_u32(code)?, modifiers),
    };
    if bytes == [ESC] {
        return Some(Key::Escape);
    }
    Some(Key::Bytes(bytes))
}

/// Enter, Tab or Backspace, as a legacy host sends it with `modifiers`.
fn special(code: u32, modifiers: u16) -> Option<&'static [u8]> {
    let (_, changes, bytes) = SPECIAL.iter().find(|(key, ..)| *key == code)?;
    Some(bytes[usize::from(modifiers & changes != 0)])
}

/// The bytes a legacy host sends for `character` with the Shift and Ctrl
/// of `modifiers`.
fn typed(character: char, modifiers: u16) -> Vec<u8> {
    let character = [character, shifted(character)][usize::from(modifiers & SHIFT != 0)];
    let control = control(character).filter(|_| modifiers & CTRL != 0);
    control.map_or_else(|| character.to_string().into_bytes(), |byte| vec![byte])
}

/// `character` with Shift: a letter's upper case, or the US layout's
/// shifted character.
fn shifted(character: char) -> char {
    let shifted = UNSHIFTED
        .iter()
        .position(|unshifted| char::from(*unshifted) == character)
        .map(|at| char::from(SHIFTED[at]));
    shifted.unwrap_or(character.to_ascii_uppercase())
}

/// The control byte a legacy host sends for Ctrl and `character`, if it
/// has one: a letter's, or one [`CONTROLS`] lists.
fn control(character: char) -> Option<u8> {
    let byte = u8::try_from(character).ok()?;
    let listed = CONTROLS
        .iter()
        .find(|(characters, _)| characters.contains(&byte));
    let letter = byte.is_ascii_alphabetic().then_some(byte & 0x1f);
    letter.or(listed.map(|(_, control)| *control))
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::{Key, Routed, Router};
    use climon2_monitor::command::{ConsumerCommand, KeyMode};

    fn kitty(prefix: &str) -> Router {
        let mut router = router(prefix);
        router.enhance();
        router
    }

    /// What a session in `modes` receives for `input` from a kitty host,
    /// in Prefixed mode with the prefix `Ctrl+B`, so that no Ctrl key
    /// runs a command.
    fn received(input: &[u8], cursor: bool, keypad: bool) -> Vec<u8> {
        let mut router = moded("Ctrl+B", KeyMode::Prefixed);
        router.enhance();
        let routed = router.read(input);
        sent(&routed, &modes(cursor, keypad))
    }

    /// TRM-09 (pure input-router supplement): from a kitty host each key
    /// reaches a session as the legacy bytes the host would have sent
    /// without the flag: Escape, Alt keys, Ctrl and Ctrl+Shift letters,
    /// Ctrl with digits and punctuation, Enter, Tab and Backspace with
    /// modifiers, lock keys dropped, F1 to F4 and keys with no legacy
    /// bytes dropped.
    #[test]
    fn trm_09_kitty_keys_reach_a_session_as_legacy_bytes() {
        for (input, legacy) in [
            (&b"\x1b[27u"[..], &b"\x1b"[..]),
            (b"\x1b[27;3u", b"\x1b\x1b"),
            (b"\x1b[115;6u", b"\x13"),
            (b"\x1b[99;5u", b"\x03"),
            (b"\x1b[99;69u", b"\x03"),
            (b"\x1b[120;3u", b"\x1bx"),
            (b"\x1b[120;4u", b"\x1bX"),
            (b"\x1b[47;4u", b"\x1b?"),
            (b"\x1b[49;4u", b"\x1b!"),
            (b"\x1b[97;7u", b"\x1b\x01"),
            (b"\x1b[97;8u", b"\x1b\x01"),
            (b"\x1b[32;5u", b"\x00"),
            (b"\x1b[50;5u", b"\x00"),
            (b"\x1b[51;5u", b"\x1b"),
            (b"\x1b[53;5u", b"\x1d"),
            (b"\x1b[54;5u", b"\x1e"),
            (b"\x1b[55;5u", b"\x1f"),
            (b"\x1b[56;5u", b"\x7f"),
            (b"\x1b[47;5u", b"\x1f"),
            (b"\x1b[47;6u", b"\x7f"),
            (b"\x1b[91;5u", b"\x1b"),
            (b"\x1b[92;5u", b"\x1c"),
            (b"\x1b[96;5u", b"`"),
            (b"\x1b[97;9u", b"a"),
            (b"\x1b[233;3u", "\x1b\u{e9}".as_bytes()),
            (b"\x1b[13;3u", b"\x1b\r"),
            (b"\x1b[13;5u", b"\r"),
            (b"\x1b[9;2u", b"\x1b[Z"),
            (b"\x1b[9;5u", b"\t"),
            (b"\x1b[127;3u", b"\x1b\x7f"),
            (b"\x1b[127;5u", b"\x08"),
            (b"\x1b[P", b"\x1bOP"),
            (b"\x1b[Q", b"\x1bOQ"),
            (b"\x1b[13~", b"\x1bOR"),
            (b"\x1b[S", b"\x1bOS"),
            (b"\x1b[1;2P", b"\x1b[1;2P"),
            (b"\x1b[13;2~", b"\x1b[1;2R"),
            (b"\x1b[3~", b"\x1b[3~"),
            (b"\x1b[3;129~", b"\x1b[3~"),
            (b"\x1b[5;133~", b"\x1b[5;5~"),
            (b"\x1b[1;5C", b"\x1b[1;5C"),
            (b"\x1b[1;133C", b"\x1b[1;5C"),
            (b"\x1b[15~", b"\x1b[15~"),
            (b"\x1b[57428u", b""),
            (b"\x1b[57441;2u", b""),
            (b"\x1b[57376u", b""),
        ] {
            assert_eq!(received(input, false, false), legacy, "{input:?}");
        }
    }

    /// INP-07 (pure input-router supplement, #2295): Windows Terminal's
    /// Ctrl+Break, whatever the lock keys, is no byte for a session, and
    /// leaves a pending prefix pending; Ctrl+C is still its byte.
    #[test]
    fn inp_07_a_kitty_ctrl_break_is_no_byte() {
        for input in [&b"\x1b[3;5u"[..], b"\x1b[3;133u", b"\x1b[3;69u"] {
            assert_eq!(kitty("Ctrl+B").read(input), [Routed::Break], "{input:?}");
            assert_eq!(received(input, false, false), b"", "{input:?}");
        }
        let mut router = kitty("Ctrl+B");
        assert_eq!(router.read(b"\x1b[98;5u\x1b[3;5u"), [Routed::Break]);
        assert!(router.waiting());
        assert_eq!(received(b"\x1b[99;5u", false, false), b"\x03");
    }

    /// TRM-09 (pure input-router supplement): from a kitty host cursor
    /// keys, the lock keys' bits dropped, and keypad keys follow each
    /// session's cursor and keypad modes, as from a legacy host.
    #[test]
    fn trm_09_kitty_cursor_and_keypad_keys_follow_the_sessions_modes() {
        let input = b"\x1b[A\x1b[1;129B\x1b[57417u\x1b[57423u\x1b[57399u\x1b[57414u\x1b[57410u";
        assert_eq!(
            received(input, false, false),
            b"\x1b[A\x1b[B\x1b[D\x1b[H0\r/"
        );
        assert_eq!(
            received(input, true, true),
            b"\x1bOA\x1bOB\x1bOD\x1bOH\x1bOp\x1bOM\x1bOo"
        );
        let edits = b"\x1b[57421u\x1b[57426u\x1b[57425;5u\x1b[57427u\x1b[57419;3u";
        assert_eq!(
            received(edits, true, true),
            b"\x1b[5~\x1b[3~\x1b[2;5~\x1b[E\x1b[1;3A"
        );
    }

    /// INP-02 and KEY-01 (pure input-router supplement): commands resolve
    /// the key the kitty host told apart. `Ctrl+S` runs its command while
    /// `Ctrl+Shift+S` reaches the session as `Ctrl+S`; `Ctrl+5` is the
    /// prefix `Ctrl+]`; `Alt+Down` switches sessions; Alt and a letter is
    /// one key, never Escape then the letter.
    #[test]
    fn commands_resolve_the_keys_a_kitty_host_tells_apart() {
        let mut router = kitty("Ctrl+]");
        let drawer = consumer(ConsumerCommand::SessionsDrawer);
        assert_eq!(router.read(b"\x1b[115;5u"), std::slice::from_ref(&drawer));
        assert_eq!(router.read(b"\x1b[115;6u"), typed(b"\x13"));
        assert_eq!(router.read(b"\x1b[53;5ux"), [EXIT]);
        assert_eq!(router.read(b"\x1b[93;5ux"), [EXIT]);
        assert_eq!(router.read(b"\x1b[120;3u"), [bytes(b"\x1bx")]);
        assert_eq!(router.read(b"\x1b[53;5u\x1b[115;5u"), [sent_on(b"\x13")]);
    }

    /// KEY-07 (pure input-router supplement, #852): on a kitty host the
    /// palette's key, Ctrl+P, opens it as on a legacy one, after the
    /// prefix in Prefixed mode, and Send next key passes the next key, a command's key
    /// or the prefix included, to the session as its legacy bytes.
    #[test]
    fn key_07_the_palette_keys_and_send_next_key_work_on_a_kitty_host() {
        let mut router = kitty("Ctrl+]");
        let palette = consumer(ConsumerCommand::Palette);
        assert_eq!(router.read(b"\x1b[112;5u"), std::slice::from_ref(&palette));
        router.switch(KeyMode::Prefixed);
        assert_eq!(
            router.read(b"\x1b[93;5u\x1b[112;5u"),
            std::slice::from_ref(&palette)
        );
        router.switch(KeyMode::Direct);
        router.send_next();
        assert_eq!(
            router.read(b"\x1b[112;5u\x1b[112;5u"),
            [sent_on(b"\x10"), palette]
        );
        router.send_next();
        assert_eq!(router.read(b"\x1b[93;5u"), [sent_on(b"\x1d")]);
        router.send_next();
        assert_eq!(router.read(b"\x1b[27u"), [Routed::Sent(Key::Escape)]);
    }

    /// KEY-09 (pure input-router supplement, #853): on a kitty host the key
    /// bindings screen captures the key the host names, which legacy bytes
    /// cannot tell apart: Ctrl+Shift+S is not Ctrl+S, Alt+X is one key, and
    /// Escape, which cancels, is Escape.
    #[test]
    fn key_09_a_capture_on_a_kitty_host_gets_the_key_the_host_names() {
        let mut router = kitty("Ctrl+]");
        router.capture(true);
        let named = |name| Some(climon2_monitor::command::Key::parse(name).unwrap());
        assert_eq!(
            router.read(b"\x1b[115;6u\x1b[120;3u\x1b[27u"),
            [
                Routed::Captured(Key::Bytes(b"\x13".to_vec()), named("Ctrl+Shift+S")),
                Routed::Captured(Key::Bytes(b"\x1bx".to_vec()), named("Alt+X")),
                Routed::Captured(Key::Escape, None),
            ]
        );
    }

    /// KEY-01 and KEY-09 (pure input-router supplement, #1499): on a kitty
    /// host Tab and Shift+Tab after the prefix are the focus commands, while
    /// `Ctrl+I`, `Ctrl+Tab` and `Alt+Tab` are keys of their own, bound to
    /// nothing, and captured as themselves.
    #[test]
    fn key_01_a_kitty_host_tells_tab_from_ctrl_i() {
        use climon2_monitor::command::{Code, Key as Named};
        let mut router = kitty("Ctrl+]");
        let next = consumer(ConsumerCommand::FocusNext);
        let previous = consumer(ConsumerCommand::FocusPrevious);
        assert_eq!(router.read(b"\x1d\t\x1d\x1b[9u"), [next.clone(), next]);
        assert_eq!(
            router.read(b"\x1d\x1b[Z\x1d\x1b[9;2u"),
            [previous.clone(), previous]
        );
        let tab = |ctrl, alt| Named::new(Code::Tab, ctrl, alt, false);
        let ctrl_i = |shift| Named::new(Code::Char('i'), true, false, shift);
        let keys = b"\x1b[105;5u\x1b[105;6u\x1b[9;5u\x1b[9;3u";
        let named = [
            ctrl_i(false),
            ctrl_i(true),
            tab(true, false),
            tab(false, true),
        ];
        let sent = [&b"\t"[..], b"\t", b"\t", b"\x1b\t"];
        router.capture(true);
        let captured = router.read(keys);
        router.capture(false);
        for (at, (named, sent)) in named.into_iter().zip(sent).enumerate() {
            let sent = Key::Bytes(sent.to_vec());
            assert_eq!(captured[at], Routed::Captured(sent.clone(), Some(named)));
        }
        assert_eq!(
            router.read(b"\x1d\x1b[105;5u"),
            [Routed::Unknown(
                0x1d,
                Key::Bytes(b"\t".to_vec()),
                Some(ctrl_i(false))
            )]
        );
    }

    /// KEY-03 (pure input-router supplement): with `Ctrl+[` as the prefix
    /// on a kitty host, `Ctrl+[` is the prefix and Escape is Escape, which
    /// closes a modal; the prefix then Escape sends both; the legacy Alt
    /// encodings are no commands.
    #[test]
    fn key_03_on_a_kitty_host_escape_is_not_the_ctrl_bracket_prefix() {
        let mut router = kitty("Ctrl+[");
        assert_eq!(router.read(b"\x1b[91;5u"), []);
        assert_eq!(router.read(b"x"), [EXIT]);
        assert_eq!(router.read(b"\x1b[27u"), [ESCAPE]);
        assert_eq!(
            router.read(b"\x1b[91;5u\x1b[27u"),
            [Routed::Unknown(0x1b, Key::Escape, None)]
        );
        assert_eq!(router.read(b"\x1b[91;5u\x1b[91;5u"), [sent_on(b"\x1b")]);
        assert_eq!(router.read(b"\x1b[120;3u"), [bytes(b"\x1bx")]);
    }

    /// TRM-09 (pure input-router supplement): a kitty key split anywhere
    /// across reads reaches a session as the same legacy bytes: a lone
    /// Escape byte is never released, since a kitty host sends Escape as a
    /// sequence of its own.
    #[test]
    fn a_split_kitty_key_reaches_a_session_whole() {
        let input: &[u8] = b"\x1b[115;6u\x1b[27u\x1b[120;3u\x1b[57399u";
        let whole = received(input, false, false);
        assert_eq!(whole, b"\x13\x1b\x1bx0");
        for reads in splits(input) {
            let mut router = kitty("Ctrl+]");
            let mut routed = Vec::new();
            for read in reads.iter() {
                routed.extend(router.read(read));
                routed.extend(router.release());
            }
            assert_eq!(sent(&routed, &modes(false, false)), whole, "{reads:?}");
        }
    }

    /// TRM-09 (pure input-router supplement): before the flag is pushed,
    /// or on a host that never answered, these forms are the host's exact
    /// bytes.
    #[test]
    fn without_the_flag_kitty_forms_are_the_hosts_bytes() {
        for input in [&b"\x1b[115;6u"[..], b"\x1b[13~", b"\x1b[1;129A"] {
            let routed = router("Ctrl+]").read(input);
            assert_eq!(sent(&routed, &modes(false, false)), input, "{input:?}");
        }
    }
}
