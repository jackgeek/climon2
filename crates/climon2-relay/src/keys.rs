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

/// The first key in `input`, one read from the terminal: a read of Escape
/// alone is Escape, then the first key typed before any escape sequence
/// starts, then an arrow if the sequence is one. What else follows an
/// escape in the same read belongs to its sequence, whatever letters it
/// carries.
pub(crate) fn action(input: &[u8]) -> Option<Key> {
    if input == [ESCAPE] {
        return Some(Key::Escape);
    }
    let typed = input
        .iter()
        .position(|byte| *byte == ESCAPE)
        .unwrap_or(input.len());
    let (before, sequence) = input.split_at(typed);
    before
        .iter()
        .find_map(|byte| key(&TYPED, *byte))
        .or_else(|| arrow(sequence))
}

/// The arrow `sequence` is, if it is one: `ESC [` or `ESC O`, then its
/// letter.
fn arrow(sequence: &[u8]) -> Option<Key> {
    let [ESCAPE, b'[' | b'O', last, ..] = sequence else {
        return None;
    };
    key(&ARROWS, *last)
}

fn key(keys: &[(u8, Key)], byte: u8) -> Option<Key> {
    keys.iter()
        .find(|(typed, _)| *typed == byte)
        .map(|(_, key)| *key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stop_key_stops_and_the_pair_key_pairs() {
        assert_eq!(action(b"s"), Some(Key::Stop));
        assert_eq!(action(b"xs"), Some(Key::Stop));
        assert_eq!(action(b"sx"), Some(Key::Stop));
        assert_eq!(action(b"p"), Some(Key::Pair));
        assert_eq!(action(b"xp"), Some(Key::Pair));
    }

    #[test]
    fn the_cut_accept_and_forget_keys_are_their_letters() {
        assert_eq!(action(b"c"), Some(Key::Cut));
        assert_eq!(action(b"a"), Some(Key::Accept));
        assert_eq!(action(b"f"), Some(Key::Forget));
        assert_eq!(action(b"\x1bc"), None);
    }

    /// RT10, RT12-13: the boxes are worked with Escape, Enter and the
    /// arrows, as a terminal sends them in normal and application mode.
    #[test]
    fn escape_enter_and_the_arrows_work_the_boxes() {
        assert_eq!(action(b"\x1b"), Some(Key::Escape));
        assert_eq!(action(b"\r"), Some(Key::Enter));
        assert_eq!(action(b"x\r"), Some(Key::Enter));
        for (input, key) in [
            (&b"\x1b[A"[..], Key::Up),
            (b"\x1b[B", Key::Down),
            (b"\x1b[C", Key::Right),
            (b"\x1b[D", Key::Left),
            (b"\x1bOA", Key::Up),
            (b"\x1bOB", Key::Down),
            (b"x\x1b[D", Key::Left),
            (b"\x1b[Bs", Key::Down),
        ] {
            assert_eq!(action(input), Some(key), "{input:?}");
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

    #[test]
    fn the_first_key_in_a_read_wins() {
        assert_eq!(action(b"ps"), Some(Key::Pair));
        assert_eq!(action(b"sp"), Some(Key::Stop));
        assert_eq!(action(b"f\r"), Some(Key::Forget));
        assert_eq!(action(b"\rs"), Some(Key::Enter));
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
        ] {
            assert_eq!(action(input), None, "{input:?}");
        }
    }

    #[test]
    fn an_escape_sequence_carrying_the_letter_does_nothing() {
        for input in [
            &b"\x1bs"[..],
            b"\x1b[s",
            b"\x1b\x1b",
            b"x\x03q\x1bs",
            b"x\x1b[1;5s",
            b"\x1b[1;5A",
            b"\x1b[",
            b"\x1bO",
            b"\x1bp",
            b"\x1bxA",
            b"\x1b[E",
        ] {
            assert_eq!(action(input), None, "{input:?}");
        }
    }

    #[test]
    fn a_key_before_an_escape_sequence_acts() {
        assert_eq!(action(b"s\x1b[A"), Some(Key::Stop));
        assert_eq!(action(b"xs\x1bs"), Some(Key::Stop));
        assert_eq!(action(b"p\x1b[A"), Some(Key::Pair));
    }
}
