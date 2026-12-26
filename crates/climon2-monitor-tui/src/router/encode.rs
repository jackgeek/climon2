//! Keys re-encoded for an application's cursor and keypad modes.
use super::{ESC, KEYPAD, Key, Routed};
use climon2_monitor::view::Modes;

impl Key {
    /// Appends the key as an application in `modes` expects it.
    pub(crate) fn encode(&self, modes: &Modes, out: &mut Vec<u8>) {
        match self {
            Self::Escape => out.push(ESC),
            Self::Cursor(last) => cursor(*last, modes.application_cursor_keys, out),
            Self::Keypad(last) => keypad(*last, modes.application_keypad, out),
            Self::Bytes(bytes) => out.extend_from_slice(bytes),
        }
    }
}

/// A cursor key as an application expects it: `ESC O` in application cursor
/// mode, otherwise `ESC [`.
fn cursor(last: u8, application: bool, out: &mut Vec<u8>) {
    let introducer = if application { b'O' } else { b'[' };
    out.extend_from_slice(&[ESC, introducer, last]);
}

/// An application keypad key as an application expects it: unchanged in
/// application keypad mode, otherwise what the key sends in numeric mode.
fn keypad(last: u8, application: bool, out: &mut Vec<u8>) {
    let numeric = KEYPAD
        .iter()
        .find(|(key, _)| *key == last)
        .map(|(_, numeric)| *numeric);
    match numeric.filter(|_| !application) {
        Some(numeric) => out.push(numeric),
        None => out.extend_from_slice(&[ESC, b'O', last]),
    }
}

impl Routed {
    /// Appends what an application in `modes` receives for this, if
    /// anything: every key, and the prefix with a key that runs no
    /// command.
    pub(crate) fn encode(&self, modes: &Modes, out: &mut Vec<u8>) {
        match self {
            Self::Command(_)
            | Self::Shared(..)
            | Self::Break
            | Self::Paste(_)
            | Self::Mouse(_)
            | Self::Focus(_)
            | Self::Colour(_)
            | Self::Answer(_)
            | Self::Captured(..) => {}
            Self::Key(key) | Self::Sent(key) => key.encode(modes, out),
            Self::Unknown(prefix, key, _) => {
                out.push(*prefix);
                key.encode(modes, out);
            }
            Self::Rest(key) => {
                let mut whole = Vec::new();
                key.encode(modes, &mut whole);
                let rest = whole.strip_prefix(&[ESC]).unwrap_or(&whole);
                out.extend_from_slice(rest);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;

    /// INP-02 (pure input-router supplement): what an application receives is
    /// the same for every split of the reads, even with a lone Escape at the
    /// end of a read released to it at once, in either cursor mode. (Its
    /// keypad is in application mode: a keypad key split after its released
    /// Escape cannot become a numeric key.)
    #[test]
    fn an_application_receives_the_same_bytes_for_every_split() {
        let input: &[u8] = b"a\x1b[A\x1bOB\x1bOp\x1b[1;5C\x1bx\x1b\x1b[3~\x1d\x1bq\x1b\x1dd\xff";
        for modes in [modes(false, true), modes(true, true)] {
            let whole = sent(&router("Ctrl+]").read(input), &modes);
            for reads in splits(input) {
                let mut router = router("Ctrl+]");
                let mut routed = Vec::new();
                for read in reads.iter() {
                    routed.extend(router.read(read));
                    routed.extend(router.release());
                }
                assert_eq!(sent(&routed, &modes), whole, "{reads:?}");
            }
        }
    }

    /// INP-02 (pure input-router supplement): cursor keys follow the
    /// application's cursor mode, whichever form the host sent; modified
    /// cursor keys, function keys and everything else pass unchanged.
    #[test]
    fn cursor_keys_follow_the_application_cursor_mode() {
        let input = b"\x1b[A\x1bOB\x1b[C\x1bOD\x1b[H\x1bOF\x1b[1;2A\x1bOP\x1b[5~";
        let routed = router("Ctrl+]").read(input);
        assert_eq!(
            sent(&routed, &modes(false, false)),
            b"\x1b[A\x1b[B\x1b[C\x1b[D\x1b[H\x1b[F\x1b[1;2A\x1bOP\x1b[5~"
        );
        assert_eq!(
            sent(&routed, &modes(true, false)),
            b"\x1bOA\x1bOB\x1bOC\x1bOD\x1bOH\x1bOF\x1b[1;2A\x1bOP\x1b[5~"
        );
    }

    /// INP-02 (pure input-router supplement): application keypad keys follow
    /// the application's keypad mode: as sent in application mode, and as
    /// the digit, operator or Enter in numeric mode.
    #[test]
    fn keypad_keys_follow_the_application_keypad_mode() {
        let input = b"\x1bOp\x1bOq\x1bOr\x1bOs\x1bOt\x1bOu\x1bOv\x1bOw\x1bOx\x1bOy\
            \x1bOj\x1bOk\x1bOl\x1bOm\x1bOn\x1bOo\x1bOM\x1bOX";
        let routed = router("Ctrl+]").read(input);
        assert_eq!(sent(&routed, &modes(false, true)), input);
        assert_eq!(sent(&routed, &modes(false, false)), b"0123456789*+,-./\r=");
    }

    /// COM-04 and EXT-03 (pure input-router supplement): typed bytes reach an
    /// application exactly, NUL, Ctrl+C, invalid UTF-8 and all, with an
    /// unknown suffix as both its bytes and a doubled prefix as one.
    #[test]
    fn typed_bytes_reach_the_application_exactly() {
        let input = b"\x00\xff\x41\x03\xc3\x28\x1b\x1bx\x1dz\x1d\x1d\t\x7f\r";
        let routed = router("Ctrl+]").read(input);
        assert_eq!(
            sent(&routed, &modes(true, true)),
            b"\x00\xff\x41\x03\xc3\x28\x1b\x1bx\x1dz\x1d\t\x7f\r"
        );
        let actions = router("Ctrl+]").read(b"\x07\x06\x02\x1dx");
        assert_eq!(sent(&actions, &modes(false, false)), b"");
    }
}
