//! A text that comes in parts, since it may not fit one message (web view
//! protocol, Parts). Nothing of it is given before its last part, so that a
//! run whose connection is lost leaves nothing. What a run holds is
//! bounded: no more text than its limit, however long it goes on.
//!
//! A run says which of its parts were taken, so that no more than
//! [`UNACKNOWLEDGED_MOST`] are on their way. Only a paste comes so
//! (`views::pasting`). A snapshot and a clipboard copy go the other way
//! (`views::copying`, `views::pulling`), each counted by a [`Going`] and
//! held to the same number of parts.
use crate::hello::Part;

/// The most parts of a run that were not acknowledged.
pub(crate) const UNACKNOWLEDGED_MOST: usize = 8;

/// The parts of one run that came so far.
#[derive(Debug)]
pub(crate) struct Run {
    /// The most bytes of the whole text.
    most: usize,
    text: String,
    /// The number of the next part.
    next: u32,
    /// The numbers of the parts that came and were not acknowledged.
    owed: Vec<u32>,
}

/// What a part made of its run.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Taken {
    /// More is to come.
    More,
    /// It was the last: this is the whole text.
    Whole(String),
}

impl Run {
    /// A run of `most` bytes of text at most, of which no part came yet.
    pub(crate) fn new(most: usize) -> Self {
        Self {
            most,
            text: String::new(),
            next: 0,
            owed: Vec::new(),
        }
    }

    /// Takes `part`. None when the protocol does not allow it: it is not
    /// the next one, more came than may be unacknowledged, the text is
    /// longer than it may be, or it holds nothing and is not the last.
    pub(crate) fn takes(&mut self, part: &Part) -> Option<Taken> {
        let next = part.number == self.next;
        let awaited = self.owed.len() < UNACKNOWLEDGED_MOST;
        let fits = part.text.len() <= self.most - self.text.len();
        let says = part.last || !part.text.is_empty();
        if ![next, awaited, fits, says].into_iter().all(|holds| holds) {
            return None;
        }
        self.text.push_str(&part.text);
        self.next += 1;
        self.owed.push(part.number);
        Some(match part.last {
            true => Taken::Whole(std::mem::take(&mut self.text)),
            false => Taken::More,
        })
    }

    /// The number of the last part that came, when it was not acknowledged:
    /// it is from now on, with every part before it.
    pub(crate) fn acknowledges(&mut self) -> Option<u32> {
        std::mem::take(&mut self.owed).pop()
    }
}

/// The parts of one run that goes to a web view: how many that are not
/// the last were sent, and how many of them the web view has taken. The
/// last part is not counted: what completes the run follows it.
#[derive(Debug, Default)]
pub(crate) struct Going {
    sent: u32,
    taken: u32,
}

impl Going {
    /// The web view took the part `number`, and every one before it. False
    /// for a violation: a part that was not sent, that was acknowledged
    /// before, or the last.
    pub(crate) fn takes(&mut self, number: u32) -> bool {
        let owed = (self.taken..self.sent).contains(&number);
        if owed {
            self.taken = number + 1;
        }
        owed
    }

    /// Whether another part may go before the web view takes one.
    pub(crate) fn has_room(&self) -> bool {
        ((self.sent - self.taken) as usize) < UNACKNOWLEDGED_MOST
    }

    /// The number of the part that goes next.
    pub(crate) fn next(&self) -> u32 {
        self.sent
    }

    /// The next part went, and was not the last.
    pub(crate) fn went(&mut self) {
        self.sent += 1;
    }
}

#[cfg(test)]
mod tests {
    // WMSG-05 of the web monitor acceptance documents, in the crate. Each
    // expectation is written from the web view protocol's Parts.
    use super::*;

    fn part(number: u32, text: &str, last: bool) -> Part {
        Part {
            id: 1,
            number,
            text: text.to_owned(),
            last,
        }
    }

    /// The text is given whole with the last part, which may be empty, and
    /// nothing of it before.
    #[test]
    fn wmsg_05_a_run_is_given_whole_with_its_last_part() {
        let mut run = Run::new(100);
        assert_eq!(run.takes(&part(0, "a\r", false)), Some(Taken::More));
        assert_eq!(run.takes(&part(1, "\n日", false)), Some(Taken::More));
        let whole = Taken::Whole("a\r\n日".to_owned());
        assert_eq!(run.takes(&part(2, "", true)), Some(whole));
        let mut one = Run::new(100);
        let whole = Taken::Whole(String::new());
        assert_eq!(one.takes(&part(0, "", true)), Some(whole));
    }

    /// Its limit is a number of bytes of the whole text, in one part or
    /// several.
    #[test]
    fn wmsg_05_a_run_holds_no_more_than_its_limit() {
        for before in ["", "日"] {
            for (text, last, taken) in [
                ("日本", true, true),
                ("日本!", true, false),
                ("日本!", false, false),
            ] {
                let mut run = Run::new(before.len() + 6);
                let mut number = 0;
                if !before.is_empty() {
                    assert_eq!(run.takes(&part(0, before, false)), Some(Taken::More));
                    number = 1;
                }
                let came = run.takes(&part(number, text, last)).is_some();
                assert_eq!(came, taken, "{before:?} {text:?}");
            }
        }
    }

    /// The parts come in order and each once, and one that is not the last
    /// brings something.
    #[test]
    fn wmsg_05_a_part_out_of_its_order_or_with_nothing_is_not_taken() {
        let mut run = Run::new(100);
        assert_eq!(run.takes(&part(1, "a", false)), None);
        assert_eq!(run.takes(&part(0, "", false)), None);
        assert_eq!(run.takes(&part(0, "a", false)), Some(Taken::More));
        assert_eq!(run.takes(&part(0, "a", false)), None);
        assert_eq!(run.takes(&part(2, "a", false)), None);
        assert!(run.takes(&part(1, "a", true)).is_some());
    }

    /// Eight parts may be unacknowledged and no ninth. An acknowledgement
    /// is of every part before it too, and is made once.
    #[test]
    fn wmsg_05_no_more_than_eight_parts_are_unacknowledged() {
        let mut run = Run::new(100);
        assert_eq!(run.acknowledges(), None);
        for number in 0..8 {
            assert!(run.takes(&part(number, "a", false)).is_some(), "{number}");
        }
        assert_eq!(run.takes(&part(8, "a", false)), None);
        assert_eq!(run.acknowledges(), Some(7));
        assert_eq!(run.acknowledges(), None);
        for number in 8..16 {
            assert!(run.takes(&part(number, "a", false)).is_some(), "{number}");
        }
        assert_eq!(run.takes(&part(16, "a", true)), None);
        assert_eq!(run.acknowledges(), Some(15));
    }

    /// A run that goes: eight parts may be on their way and no ninth, an
    /// acknowledgement is of every part before it too, and one of a part
    /// that was not sent, or was acknowledged before, is not taken.
    #[test]
    fn wmsg_05_a_run_that_goes_has_eight_parts_on_their_way_at_most() {
        let mut going = Going::default();
        assert!(!going.takes(0), "nothing was sent");
        for number in 0..8 {
            assert!(going.has_room(), "{number}");
            assert_eq!(going.next(), number);
            going.went();
        }
        assert!(!going.has_room());
        assert!(!going.takes(8), "it was not sent");
        assert!(going.takes(0));
        assert!(going.has_room());
        assert!(!going.takes(0), "it was acknowledged before");
        going.went();
        assert!(!going.has_room());
        assert!(going.takes(7), "and every part before it");
        assert!(!going.takes(6));
        assert!(going.takes(8));
        assert!(!going.takes(9));
        assert_eq!(going.next(), 9);
    }
}
