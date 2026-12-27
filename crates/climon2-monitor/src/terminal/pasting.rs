//! A paste its consumer hands over whole (#1376). It may be larger than the
//! session's client takes at once, so it goes in parts: each once the part
//! before it is answered, so that no more than one waits there. It is one
//! paste to its application, with one pair of markers.
//!
//! What is typed meanwhile is refused, not kept: it may not overtake the
//! paste. The rest of a paste never outlives the restoration it was made
//! on. A paste that is cut short is said to be, and its application is owed
//! the end marker of a bracketed one.
use super::{
    Authority, Failure, Paste, Request, Terminal,
    answers::{PASTE_TRUNCATED, not_sent},
};

/// The most bytes of one part.
const PART: usize = 64 << 10;

#[derive(Debug)]
pub(super) struct Pasting {
    /// What the paste was made on.
    authority: Authority,
    bracketed: bool,
    /// What did not go yet.
    rest: Vec<u8>,
}

impl Terminal {
    /// A whole paste of `bytes` for `authority`, whose application had
    /// bracketed paste on or not: its first part, or none while the paste
    /// before it still goes, which refuses all of it.
    pub(crate) fn pastes(
        &mut self,
        authority: Authority,
        bracketed: bool,
        bytes: Vec<u8>,
    ) -> Option<Request> {
        if self.refuses(bytes.len()) {
            return None;
        }
        self.pasting = Some(Pasting {
            authority,
            bracketed,
            rest: bytes,
        });
        self.next_part(true)
    }

    /// Whether `bytes` of input typed now are refused, which the error slot
    /// says: part of a paste still has to go.
    pub(crate) fn refuses(&mut self, bytes: usize) -> bool {
        self.withholds(|| not_sent(bytes, "a paste is under way"))
    }

    /// The same for Ctrl+Break, which has no bytes: it may not overtake the
    /// paste either (#2373).
    pub(crate) fn refuses_break(&mut self) -> bool {
        self.withholds(|| "Ctrl+Break not sent: a paste is under way".to_owned())
    }

    /// Whether part of a paste still has to go, and so what the user does
    /// now is lost, which the error slot says as `why` has it.
    fn withholds(&mut self, why: impl FnOnce() -> String) -> bool {
        let going = |pasting: &&Pasting| !pasting.rest.is_empty();
        let Some(pasting) = self.pasting.as_ref().filter(going) else {
            return false;
        };
        self.error = Some(Failure::lost(why(), pasting.authority));
        self.unsent = true;
        true
    }

    /// Whether part of a paste still has to go.
    pub(super) fn parts_left(&self) -> bool {
        let pasting = self.pasting.as_ref();
        pasting.is_some_and(|pasting| !pasting.rest.is_empty())
    }

    /// The next part of the paste under way, which `starts` it or not.
    fn next_part(&mut self, starts: bool) -> Option<Request> {
        let pasting = self.pasting.as_mut()?;
        let rest = pasting.rest.split_off(pasting.rest.len().min(PART));
        let part = Paste {
            bracketed: pasting.bracketed,
            starts,
            bytes: std::mem::replace(&mut pasting.rest, rest),
            ends: pasting.rest.is_empty(),
        };
        Some(Request::Paste(pasting.authority, part))
    }

    /// `request` was answered. When it was the last part that went of the
    /// paste under way, the next goes; one that was refused cuts the paste
    /// short.
    pub(super) fn part_answered(&mut self, request: &Request, accepted: bool) -> Option<Request> {
        let Request::Paste(..) = request else {
            return None;
        };
        if !accepted {
            self.cut_short();
        }
        self.paste_lapses();
        let done = |pasting: &mut Pasting| pasting.rest.is_empty();
        if self.pasting.take_if(done).is_some() {
            return None;
        }
        self.next_part(false)
    }

    /// The rest of a paste is not sent once the restoration it was made on
    /// is no longer the one that takes input.
    pub(crate) fn paste_lapses(&mut self) {
        let current = self.authority();
        let pasting = self.pasting.as_ref();
        let going = pasting.filter(|pasting| !pasting.rest.is_empty());
        if going.is_some_and(|pasting| Some(pasting.authority) != current) {
            self.cut_short();
        }
    }

    /// The paste under way, if there is one, reached its application in
    /// part at most.
    fn cut_short(&mut self) {
        if let Some(pasting) = self.pasting.take() {
            let why = PASTE_TRUNCATED.to_owned();
            self.error = Some(Failure::lost(why, pasting.authority));
            self.unsent = true;
            if pasting.bracketed {
                self.cut_paste(pasting.authority);
            }
        }
    }

    /// The session passes to another view of its consumer (#1368), which
    /// pasted nothing: the rest of a paste under way is not sent, and a
    /// bracketed one is owed its end marker. Nothing is said of it, since
    /// the view that pasted shows the session no more, and what the other
    /// view types is not refused.
    pub(crate) fn paste_handed(&mut self) {
        let going = |pasting: &mut Pasting| !pasting.rest.is_empty();
        let dropped = self.pasting.take_if(going);
        if let Some(pasting) = dropped.filter(|pasting| pasting.bracketed) {
            self.cut_paste(pasting.authority);
        }
    }

    /// Whether input was refused, or a paste cut short, since the last call.
    pub(crate) fn take_unsent(&mut self) -> bool {
        std::mem::take(&mut self.unsent)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{tests::*, *},
        *,
    };

    fn answers(
        terminal: &mut Terminal,
        request: Request,
        answer: Result<(), Declined>,
    ) -> Option<Request> {
        terminal.present(&mut Parser::new(), Presentation::Answered(request, answer))
    }

    fn part(restoration: u64, bracketed: bool, starts: bool, bytes: &[u8], ends: bool) -> Request {
        let paste = Paste {
            bracketed,
            starts,
            bytes: bytes.to_vec(),
            ends,
        };
        Request::Paste(authority(2, restoration), paste)
    }

    /// The answer's request: it names no bytes.
    fn gone() -> Request {
        part(3, true, false, b"", false)
    }

    /// A terminal whose restoration 3 of period 2 takes input.
    fn taking() -> Terminal {
        let mut terminal = restored(b"x");
        answers(&mut terminal, Request::Ready(authority(2, 3)), Ok(()));
        terminal.painted(true);
        assert!(terminal.input().is_some());
        terminal
    }

    /// A paste goes in parts of 64 KiB, each once the one before it is
    /// answered, with its markers at its two ends, and nothing is lost.
    #[test]
    fn a_whole_paste_goes_part_by_part() {
        let mut terminal = taking();
        let bytes: Vec<u8> = (0..(PART * 2 + 1)).map(|at| (at % 251) as u8).collect();
        let first = terminal.pastes(authority(2, 3), true, bytes.clone());
        assert_eq!(first, Some(part(3, true, true, &bytes[..65_536], false)));
        assert_eq!(answers(&mut terminal, Request::Acquire, Ok(())), None);
        let second = answers(&mut terminal, gone(), Ok(()));
        assert_eq!(
            second,
            Some(part(3, true, false, &bytes[65_536..131_072], false))
        );
        let last = answers(&mut terminal, gone(), Ok(()));
        assert_eq!(last, Some(part(3, true, false, &bytes[131_072..], true)));
        assert_eq!(answers(&mut terminal, gone(), Ok(())), None);
        assert_eq!(answers(&mut terminal, gone(), Ok(())), None);
        assert_eq!(terminal.error(), None);
        assert!(!terminal.take_unsent());
        // One that fits is one part, and an empty one its markers alone.
        for bytes in [&bytes[..65_536], b""] {
            let whole = terminal.pastes(authority(2, 3), false, bytes.to_vec());
            assert_eq!(whole, Some(part(3, false, true, bytes, true)));
        }
    }

    /// Input made while part of a paste still has to go is refused, said
    /// and not kept. Once its last part went, input follows it.
    #[test]
    fn input_while_a_paste_still_goes_is_refused_and_said() {
        let mut terminal = taking();
        let bytes = vec![b'p'; PART + 1];
        assert!(terminal.pastes(authority(2, 3), false, bytes).is_some());
        assert_eq!(terminal.typed(b"abc"), None);
        let said = "Input not sent (3 bytes; earlier input was accepted): a paste is under way";
        assert_eq!(terminal.error(), Some(said));
        assert!(terminal.take_unsent());
        assert!(!terminal.take_unsent());
        assert!(terminal.refuses_break());
        let said = "Ctrl+Break not sent: a paste is under way";
        assert_eq!(terminal.error(), Some(said));
        assert!(terminal.take_unsent());
        assert_eq!(
            terminal.pastes(authority(2, 3), true, b"more".to_vec()),
            None
        );
        assert!(terminal.take_unsent());
        let last = answers(&mut terminal, gone(), Ok(()));
        assert_eq!(last, Some(part(3, false, false, b"p", true)));
        let typed = Request::Input(authority(2, 3), b"d".to_vec());
        assert_eq!(terminal.typed(b"d"), Some(typed));
        assert!(!terminal.refuses_break());
        assert!(!terminal.take_unsent());
    }

    /// A part that was refused, the last one too, cuts the paste short: the
    /// rest never goes, that is said, and a bracketed one is ended.
    #[test]
    fn a_refused_part_cuts_the_paste_short() {
        for (size, bracketed) in [(PART + 1, true), (PART + 1, false), (1, true)] {
            let mut terminal = taking();
            let paste = terminal.pastes(authority(2, 3), bracketed, vec![b'p'; size]);
            assert!(paste.is_some());
            let refused = answers(&mut terminal, gone(), Err("no".into()));
            assert_eq!(refused, None, "{size}");
            assert_eq!(terminal.error(), Some("Paste truncated"));
            assert!(terminal.take_unsent());
            let end = bracketed.then(|| Request::Paste(authority(2, 3), Paste::end()));
            assert_eq!(terminal.paste_end(), end, "{size}");
            assert_eq!(answers(&mut terminal, gone(), Ok(())), None);
            assert!(!terminal.take_unsent());
        }
    }

    /// The rest of a paste goes to the restoration it was made on and to no
    /// later one. One that went whole is left alone.
    #[test]
    fn a_paste_never_outlives_its_restoration() {
        for (size, cut) in [(PART + 1, true), (PART, false)] {
            let mut terminal = taking();
            let paste = terminal.pastes(authority(2, 3), true, vec![b'p'; size]);
            assert!(paste.is_some());
            terminal.paste_lapses();
            assert!(!terminal.take_unsent());
            let begin = Presentation::Begin(authority(2, 4), geometry(12, 4));
            terminal.present(&mut Parser::new(), begin);
            terminal.paste_lapses();
            assert_eq!(terminal.take_unsent(), cut, "{size}");
            assert_eq!(answers(&mut terminal, gone(), Ok(())), None);
            terminal.present(&mut Parser::new(), Presentation::Complete);
            answers(&mut terminal, Request::Ready(authority(2, 4)), Ok(()));
            let end = cut.then(|| Request::Paste(authority(2, 4), Paste::end()));
            assert_eq!(terminal.paste_end(), end, "{size}");
        }
    }
}
