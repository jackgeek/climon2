//! The relay's keys: one letter per action, as its key bar lists them.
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
}

/// What the key bar lists in `state`, in its order: the cut item only
/// while a hub monitor is linked, and accept links in its place on hold,
/// then forget and stop (RT3).
pub(crate) fn bar(state: &State) -> &'static str {
    match state {
        State::Listening | State::Lost(_) | State::Incompatible(_) => " p Pair  f Forget  s Stop",
        State::Linked(..) => " p Pair  c Cut the link  f Forget  s Stop",
        State::OnHold => " p Pair  a Accept links  f Forget  s Stop",
    }
}
const ESCAPE: u8 = 0x1b;
/// Each action's letter.
const KEYS: [(u8, Key); 5] = [
    (b'p', Key::Pair),
    (b's', Key::Stop),
    (b'c', Key::Cut),
    (b'a', Key::Accept),
    (b'f', Key::Forget),
];

/// The first action key in `input`, one read from the terminal, typed
/// before any escape sequence starts. What follows an escape in the same
/// read belongs to its sequence, whatever letters it carries.
pub(crate) fn action(input: &[u8]) -> Option<Key> {
    input
        .iter()
        .take_while(|byte| **byte != ESCAPE)
        .find_map(|byte| KEYS.iter().find(|(letter, _)| letter == byte))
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
    fn the_cut_key_cuts_and_the_accept_key_accepts() {
        assert_eq!(action(b"c"), Some(Key::Cut));
        assert_eq!(action(b"a"), Some(Key::Accept));
        assert_eq!(action(b"\x1bc"), None);
        assert_eq!(action(b"f"), Some(Key::Forget));
        assert_eq!(action(b"\x1bf"), None);
    }

    /// RT11: the cut item is listed only while a hub monitor is linked, and
    /// reads "Accept links" on hold.
    #[test]
    fn the_bar_lists_cut_only_while_linked_and_accept_only_on_hold() {
        let linked = crate::authority::Linked {
            name: "laptop".into(),
            fingerprint: String::new(),
            address: ([127, 0, 0, 1], 9).into(),
            since: 0,
        };
        assert_eq!(bar(&State::Listening), " p Pair  f Forget  s Stop");
        assert_eq!(
            bar(&State::Lost("laptop".into())),
            " p Pair  f Forget  s Stop"
        );
        assert_eq!(
            bar(&State::Linked(linked, Vec::new())),
            " p Pair  c Cut the link  f Forget  s Stop"
        );
        assert_eq!(
            bar(&State::OnHold),
            " p Pair  a Accept links  f Forget  s Stop"
        );
    }

    #[test]
    fn the_first_action_key_in_a_read_wins() {
        assert_eq!(action(b"ps"), Some(Key::Pair));
        assert_eq!(action(b"sp"), Some(Key::Stop));
    }

    #[test]
    fn other_keys_do_nothing() {
        for input in [
            &b""[..],
            b"x",
            b"S",
            b"P",
            b"\x03",
            b"\r",
            b"q",
            b"t",
            b"r",
            b"C",
            b"A",
            b"F",
        ] {
            assert_eq!(action(input), None, "{input:?}");
        }
    }

    #[test]
    fn an_escape_sequence_carrying_the_letter_does_nothing() {
        for input in [
            &b"\x1bs"[..],
            b"\x1b[s",
            b"\x1b",
            b"x\x03q\r\x1bs",
            b"x\x1b[1;5s",
            b"\x1bp",
        ] {
            assert_eq!(action(input), None, "{input:?}");
        }
    }

    #[test]
    fn an_action_key_before_an_escape_sequence_acts() {
        assert_eq!(action(b"s\x1b[A"), Some(Key::Stop));
        assert_eq!(action(b"xs\x1bs"), Some(Key::Stop));
        assert_eq!(action(b"p\x1b[A"), Some(Key::Pair));
    }
}
