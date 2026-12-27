//! What a web view asks, in the order it asked, until the library's thread
//! takes it. Keys that wait together go to the session as one: a session
//! has only so many requests unanswered at once, and refuses what is typed
//! past them.
use super::{Ask, Typed};
use crate::socket::MESSAGE_MOST;
use std::collections::VecDeque;

/// `ask` waits behind `asks`. What was typed joins the ask before it when
/// that is of the same kind, made on the same `show`, and the two fit one
/// message. Nothing waits longer for it, and nothing changes places.
pub(super) fn push(asks: &mut VecDeque<Ask>, ask: Ask) {
    let rest = match (asks.back_mut(), ask) {
        (Some(Ask::Typed(before)), Ask::Typed(typed)) => joined(before, typed),
        (_, ask) => Some(ask),
    };
    asks.extend(rest);
}

/// Adds `typed` to `before`. Gives it back when it may not join.
fn joined(before: &mut Typed, typed: Typed) -> Option<Ask> {
    let alike = (before.restoration, before.kind) == (typed.restoration, typed.kind);
    if alike && before.bytes.len() + typed.bytes.len() <= MESSAGE_MOST {
        before.bytes.extend(typed.bytes);
        return None;
    }
    Some(Ask::Typed(typed))
}

#[cfg(test)]
mod tests {
    // WTERM-06 of the web monitor acceptance documents, in the crate. Each
    // expectation is written from the web view protocol's Terminal bytes.
    use super::super::{Drew, Kind};
    use super::*;

    fn typed(restoration: u32, kind: Kind, bytes: &[u8]) -> Ask {
        Ask::Typed(Typed {
            restoration,
            kind,
            bytes: bytes.to_vec(),
        })
    }

    fn waiting(asks: &[Ask]) -> Vec<Ask> {
        let mut waiting = VecDeque::new();
        for ask in asks {
            push(&mut waiting, ask.clone());
        }
        waiting.into()
    }

    /// Input of one kind on one `show` waits as one, in order. Anything
    /// between two of them keeps its place, and them apart.
    #[test]
    fn wterm_06_input_that_waits_together_is_one() {
        let (keys, mouse) = (Kind::Keys, Kind::Pointer);
        let drew = || Ask::Drew(Drew::Whole(2));
        let asks = [
            typed(1, keys, b"a"),
            typed(1, keys, b"b"),
            typed(1, keys, b"c"),
            typed(2, keys, b"d"),
            typed(2, mouse, b"e"),
            typed(2, mouse, b"f"),
            typed(2, keys, b"g"),
            drew(),
            typed(2, keys, b"h"),
            Ask::Break(2),
            typed(2, keys, b"i"),
        ];
        let expected = [
            typed(1, keys, b"abc"),
            typed(2, keys, b"d"),
            typed(2, mouse, b"ef"),
            typed(2, keys, b"g"),
            drew(),
            typed(2, keys, b"h"),
            Ask::Break(2),
            typed(2, keys, b"i"),
        ];
        assert_eq!(waiting(&asks), expected);
    }

    /// What waits as one is never more than a message holds, so what a web
    /// view can make wait stays bounded.
    #[test]
    fn wterm_06_input_joined_is_one_message_at_most() {
        let most = [b'a'; 65_536];
        let full = typed(1, Kind::Keys, &most);
        let (first, last) = most.split_at(65_535);
        let parts = [typed(1, Kind::Keys, first), typed(1, Kind::Keys, last)];
        assert_eq!(waiting(&parts), std::slice::from_ref(&full));
        let more = typed(1, Kind::Keys, b"b");
        assert_eq!(waiting(&[full.clone(), more.clone()]), [full, more]);
    }
}
