//! The relay's keys: one letter per action, as its key bar lists them, and
//! the keys that work its boxes: Escape, Enter and the arrows.
use crate::authority::State;

/// What a key asks of the relay.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Key {
    /// Mint a link invitation (P6, X6).
    Pair,
    /// Cut the link and hold, while a hub monitor is linked (U8, RT11).
    Cut,
    /// Accept links again, while on hold (U9, RT11).
    Accept,
    /// Open the forget box (RT12).
    Forget,
    /// Stop the relay.
    Stop,
    /// Close a box, or cancel the invitation the pair box shows (RT10).
    Escape,
    Enter,
    Up,
    Down,
    Left,
    Right,
}

/// What the key bar lists in `state`, in its order: the cut item only
/// while a hub monitor is linked, and accept links in its place on hold.
pub(crate) fn bar(state: &State) -> &'static str {
    match state {
        State::Listening | State::Lost(_) | State::Incompatible(_) => " p Pair  f Forget  s Stop",
        State::Linked(..) => " p Pair  c Cut the link  f Forget  s Stop",
        State::OnHold(_) => " p Pair  a Accept links  f Forget  s Stop",
    }
}

const ESCAPE: u8 = 0x1b;
/// Each key typed as one byte.
const TYPED: [(u8, Key); 6] = [
    (b'p', Key::Pair),
    (b's', Key::Stop),
    (b'c', Key::Cut),
    (b'a', Key::Accept),
    (b'f', Key::Forget),
    (b'\r', Key::Enter),
];
/// Each arrow by the last byte of its escape sequence.
const ARROWS: [(u8, Key); 4] = [
    (b'A', Key::Up),
    (b'B', Key::Down),
    (b'C', Key::Right),
    (b'D', Key::Left),
];

/// Every key in `input`, one read from the terminal, in order. An escape
/// ends where its sequence does: `ESC [` and its parameters run to their
/// final byte, `ESC O` takes the one byte after it, and `ESC` and any other
/// printable byte is Alt and that key. Only the plain arrows among them are
/// keys; the rest, whatever letters they carry, do nothing. An Escape the
/// read ends with, or that a control byte follows, is the Escape key, and a
/// control byte inside a sequence breaks it and is read afresh, as the
/// monitor's input router reads them.
pub(crate) fn actions(input: &[u8]) -> Vec<Key> {
    let mut keys = Vec::new();
    let mut rest = input;
    while let Some((&byte, after)) = rest.split_first() {
        let (key, next) = if byte == ESCAPE {
            escaped(after)
        } else {
            (key(&TYPED, byte), after)
        };
        keys.extend(key);
        rest = next;
    }
    keys
}

/// The key an Escape begins, given the bytes `after` it, and the bytes
/// after that key.
fn escaped(after: &[u8]) -> (Option<Key>, &[u8]) {
    match after {
        [introducer @ (b'[' | b'O'), body @ ..] => sequence(*introducer, body),
        [byte, rest @ ..] if printable(*byte) => (None, rest),
        _ => (Some(Key::Escape), after),
    }
}

/// The arrow the sequence `introducer` begins in `body` is, if it is one,
/// and the bytes after the sequence: those from a control byte that breaks
/// it, or none if the read ends first.
fn sequence(introducer: u8, body: &[u8]) -> (Option<Key>, &[u8]) {
    let length = body
        .iter()
        .position(|byte| ends(introducer, *byte))
        .unwrap_or(body.len());
    let (parameters, rest) = body.split_at(length);
    match rest {
        [last, rest @ ..] if printable(*last) => (arrow(parameters, *last), rest),
        _ => (None, rest),
    }
}

/// Whether `byte` ends the sequence `introducer` begins: a control byte
/// breaks any, `ESC O` takes one byte, and `ESC [` runs to its final byte.
fn ends(introducer: u8, byte: u8) -> bool {
    !printable(byte) || introducer == b'O' || (0x40..=0x7e).contains(&byte)
}

/// The arrow a sequence with no parameters and the final byte `last` is.
fn arrow(parameters: &[u8], last: u8) -> Option<Key> {
    match parameters {
        [] => key(&ARROWS, last),
        _ => None,
    }
}

/// A byte a sequence may hold: printable ASCII.
fn printable(byte: u8) -> bool {
    (0x20..=0x7e).contains(&byte)
}

fn key(keys: &[(u8, Key)], byte: u8) -> Option<Key> {
    keys.iter()
        .find(|(typed, _)| *typed == byte)
        .map(|(_, key)| *key)
}

#[cfg(test)]
mod tests {
    use super::*;

    use Key::*;

    #[test]
    fn the_stop_key_stops_and_the_pair_key_pairs() {
        assert_eq!(actions(b"s"), [Stop]);
        assert_eq!(actions(b"xs"), [Stop]);
        assert_eq!(actions(b"sx"), [Stop]);
        assert_eq!(actions(b"p"), [Pair]);
        assert_eq!(actions(b"xp"), [Pair]);
    }

    #[test]
    fn the_cut_accept_and_forget_keys_are_their_letters() {
        assert_eq!(actions(b"c"), [Cut]);
        assert_eq!(actions(b"a"), [Accept]);
        assert_eq!(actions(b"f"), [Forget]);
        assert_eq!(actions(b"\x1bc"), []);
    }

    /// RT10, RT12-13: the boxes are worked with Escape, Enter and the
    /// arrows, as a terminal sends them in normal and application mode.
    #[test]
    fn escape_enter_and_the_arrows_work_the_boxes() {
        assert_eq!(actions(b"\x1b"), [Escape]);
        assert_eq!(actions(b"\r"), [Enter]);
        assert_eq!(actions(b"x\r"), [Enter]);
        for (input, key) in [
            (&b"\x1b[A"[..], Up),
            (b"\x1b[B", Down),
            (b"\x1b[C", Right),
            (b"\x1b[D", Left),
            (b"\x1bOA", Up),
            (b"\x1bOB", Down),
            (b"x\x1b[D", Left),
        ] {
            assert_eq!(actions(input), [key], "{input:?}");
        }
    }

    /// RT3, RT11: the bar lists forget always, the cut item only while a
    /// hub monitor is linked, and accept links in its place on hold.
    #[test]
    fn the_bar_lists_cut_only_while_linked_and_accept_only_on_hold() {
        use crate::authority::{Cut, Linked, Lost, Sessions};
        let linked = Linked {
            name: "laptop".into(),
            fingerprint: String::new(),
            address: ([127, 0, 0, 1], 9).into(),
            since: 0,
            release: String::new(),
        };
        let lost = Lost {
            name: "laptop".into(),
            fingerprint: String::new(),
            since: 0,
        };
        let cut = Cut {
            name: "laptop".into(),
            at: 0,
        };
        assert_eq!(bar(&State::Listening), " p Pair  f Forget  s Stop");
        assert_eq!(bar(&State::Lost(lost)), " p Pair  f Forget  s Stop");
        assert_eq!(
            bar(&State::Linked(linked.into(), Sessions::default())),
            " p Pair  c Cut the link  f Forget  s Stop"
        );
        assert_eq!(
            bar(&State::OnHold(Some(cut))),
            " p Pair  a Accept links  f Forget  s Stop"
        );
    }

    /// #1825: every key in a read acts, in order, however many arrive
    /// together.
    #[test]
    fn every_key_in_a_read_acts_in_order() {
        assert_eq!(actions(b"ps"), [Pair, Stop]);
        assert_eq!(actions(b"sp"), [Stop, Pair]);
        assert_eq!(actions(b"f\r"), [Forget, Enter]);
        assert_eq!(actions(b"\rs"), [Enter, Stop]);
        assert_eq!(actions(b"cafx\rp"), [Cut, Accept, Forget, Enter, Pair]);
        assert_eq!(
            actions(b"\x1b[A\x1b[B\x1bOC\x1b[D"),
            [Up, Down, Right, Left]
        );
    }

    #[test]
    fn other_keys_do_nothing() {
        for input in [
            &b""[..],
            b"x",
            b"S",
            b"P",
            b"F",
            b"\x03",
            b"\n",
            b"\t",
            b"q",
            b"t",
            b"r",
            b"C",
            b"A",
            b"\xc3\xa9",
        ] {
            assert_eq!(actions(input), [], "{input:?}");
        }
    }

    /// X10: an escape sequence, or Alt and a key, does nothing whatever
    /// letters it carries.
    #[test]
    fn an_escape_sequence_carrying_the_letter_does_nothing() {
        for input in [
            &b"\x1bs"[..],
            b"\x1b[s",
            b"x\x03q\x1bs",
            b"x\x1b[1;5s",
            b"\x1b[1;5A",
            b"\x1b[",
            b"\x1bO",
            b"\x1bp",
            b"\x1bxA",
            b"\x1b[E",
            b"\x1b[ s",
            b"\x1b[?25s",
            b"\x1bO1",
            b"\x1b~",
        ] {
            assert_eq!(actions(input), [], "{input:?}");
        }
    }

    /// #1825: an escape ends with its sequence, and the keys after it in
    /// the same read act.
    #[test]
    fn the_keys_after_an_escape_sequence_act() {
        assert_eq!(actions(b"\x1bsp"), [Pair]);
        assert_eq!(actions(b"\x1b[Bs"), [Down, Stop]);
        assert_eq!(actions(b"\x1b[1;5Ap"), [Pair]);
        assert_eq!(actions(b"\x1bOAs"), [Up, Stop]);
        assert_eq!(actions(b"\x1bO1s"), [Stop]);
        assert_eq!(actions(b"\x1b s"), [Stop]);
        assert_eq!(actions(b"\x1b~p"), [Pair]);
        assert_eq!(actions(b"\x1b[As\x1bcp"), [Up, Stop, Pair]);
    }

    /// #1825: an Escape a control byte follows is the Escape key, and the
    /// byte after it is read afresh, as a control byte that breaks a
    /// sequence is.
    #[test]
    fn an_escape_before_a_control_byte_is_the_escape_key() {
        assert_eq!(actions(b"\x1b\x1b"), [Escape, Escape]);
        assert_eq!(actions(b"\x1b\r"), [Escape, Enter]);
        assert_eq!(actions(b"\x1b\x1b[A"), [Escape, Up]);
        assert_eq!(actions(b"\x1b[1\rp"), [Enter, Pair]);
        assert_eq!(actions(b"\x1b[1;\x1b[B"), [Down]);
        assert_eq!(actions(b"\x1bO\x1b"), [Escape]);
        assert_eq!(actions(b"\x1b[1\xc3s"), [Stop]);
    }

    #[test]
    fn a_key_before_an_escape_sequence_acts() {
        assert_eq!(actions(b"s\x1b[A"), [Stop, Up]);
        assert_eq!(actions(b"xs\x1bs"), [Stop]);
        assert_eq!(actions(b"p\x1b[A"), [Pair, Up]);
    }
}
