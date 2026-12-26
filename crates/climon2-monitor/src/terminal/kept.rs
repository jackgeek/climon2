//! Keys typed around a resize (#1919). A resize restores the session again
//! within its control period: until that restoration takes input, the daemon
//! accepts none. Keys typed meanwhile, and keys the daemon refused because
//! they were on their way as it began, are kept and go once, in the order
//! typed, as soon as it is ready. They never outlive their control period.
use super::{Authority, Control, Declined, Failure, Request, Terminal, answers::not_sent};

/// The most bytes kept: a restoration takes a moment, so only a paste a
/// host sends as typing comes near it.
const KEPT: usize = 64 << 10;

#[derive(Debug)]
pub(super) struct Kept {
    /// The control period the keys were typed in.
    period: Authority,
    /// Keys the daemon refused, sent before any key in `typed` was typed.
    refused: Vec<u8>,
    typed: Vec<u8>,
}

impl Kept {
    fn len(&self) -> usize {
        self.refused.len() + self.typed.len()
    }
}

impl Terminal {
    /// Whether keys typed now are for this session: its control period took
    /// input, and at most a resize restores it again.
    pub(crate) fn typing(&self) -> bool {
        let held = self.held.filter(|_| self.finished.is_none());
        held.is_some_and(|held| held.reached)
    }

    /// The connection is ending: whether keys were kept for the control
    /// period held, which now never go (#2114).
    pub(crate) fn forsakes_keys(&mut self) -> bool {
        let kept = self.kept.take().zip(self.held);
        kept.is_some_and(|(kept, held)| kept.period.same_period(held.authority))
    }

    /// Keys the user typed for this session while [`Terminal::typing`]: the
    /// Input to submit now, or none while they wait for a restoration.
    /// Keys typed while a paste still goes are refused.
    pub(crate) fn typed(&mut self, bytes: &[u8]) -> Option<Request> {
        if self.refuses(bytes.len()) {
            return None;
        }
        self.keep(bytes, |kept| &mut kept.typed);
        self.kept_input()
    }

    /// The Input that sends what was kept, once, as soon as the restoration
    /// is ready. The daemon answers in order, so every key it refused under
    /// an earlier restoration is back before it accepts this one's Ready.
    pub(crate) fn kept_input(&mut self) -> Option<Request> {
        let held = self.held?;
        if self.control() != Control::Controlling {
            return None;
        }
        let kept = self.kept.take()?;
        let current = kept.period.same_period(held.authority);
        let bytes = [kept.refused, kept.typed].concat();
        current.then_some(Request::Input(held.authority, bytes))
    }

    /// Keys `request` sent under a restoration a resize has since replaced
    /// are kept when the daemon refused them without effect. Any other
    /// answer leaves them: they may have arrived.
    pub(super) fn superseded(&mut self, request: &Request, answer: &Result<(), Declined>) {
        let refused = answer.as_ref().is_err_and(|declined| declined.rejected);
        let Request::Input(sent, bytes) = request else {
            return;
        };
        let held = self.held.map(|held| held.authority);
        let replaced = held.is_some_and(|held| held != *sent && held.same_period(*sent));
        if refused && replaced && self.typing() {
            self.keep(bytes, |kept| &mut kept.refused);
        }
    }

    /// Whether something the user typed or pasted for this session is still
    /// to be submitted: keys kept for a restoration, or the rest of a
    /// paste.
    pub(crate) fn sending(&self) -> bool {
        self.kept.is_some() || self.parts_left()
    }

    /// The view that typed for this session shows it no longer, and
    /// another does (#1368): keys that still wait for a restoration are
    /// forgotten, and reach no session.
    pub(crate) fn forget_kept(&mut self) {
        self.kept = None;
    }

    /// Adds `bytes` to one end of what is kept for the control period held.
    /// Bytes past the bound are not kept, and the error slot says so.
    fn keep(&mut self, bytes: &[u8], end: fn(&mut Kept) -> &mut Vec<u8>) {
        let Some(held) = self.held.filter(|_| self.typing()) else {
            return;
        };
        let period = held.authority;
        let kept = self
            .kept
            .take()
            .filter(|kept| kept.period.same_period(period));
        let mut kept = kept.unwrap_or(Kept {
            period,
            refused: Vec::new(),
            typed: Vec::new(),
        });
        if kept.len() + bytes.len() <= KEPT {
            end(&mut kept).extend_from_slice(bytes);
        } else {
            let why = not_sent(bytes.len(), "the session is being restored");
            self.error = Some(Failure::lost(why, period));
            self.unsent = true;
        }
        self.kept = Some(kept).filter(|kept| kept.len() > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{tests::*, *},
        *,
    };

    fn input(restoration: u64, bytes: &[u8]) -> Request {
        Request::Input(authority(2, restoration), bytes.to_vec())
    }

    fn answer(terminal: &mut Terminal, request: Request, answer: Result<(), Declined>) {
        terminal.present(&mut Parser::new(), Presentation::Answered(request, answer));
    }

    fn stale() -> Result<(), Declined> {
        Err(Declined::rejected("stale_restoration".to_owned()))
    }

    /// A resize begins restoration `restoration` of period 2.
    fn restoring(terminal: &mut Terminal, restoration: u64) {
        let begin = Presentation::Begin(authority(2, restoration), geometry(12, 4));
        terminal.present(&mut Parser::new(), begin);
    }

    /// Restoration `restoration` is applied and its Ready accepted.
    fn ready(terminal: &mut Terminal, restoration: u64) {
        terminal.present(&mut Parser::new(), Presentation::Complete);
        answer(terminal, Request::Ready(authority(2, restoration)), Ok(()));
    }

    /// A terminal whose restoration 3 of period 2 takes input.
    fn typing() -> Terminal {
        let mut terminal = restored(b"x");
        ready(&mut terminal, 3);
        assert!(!terminal.typing(), "never painted");
        terminal.painted(true);
        assert!(terminal.typing());
        terminal
    }

    /// CTL-05 (pure supplement, #1919): keys on their way as a resize's
    /// restoration began, and keys typed until it is ready, go under it in
    /// the order typed, once, painted or not.
    #[test]
    fn keys_typed_around_a_resize_go_in_order_once_it_is_ready() {
        let mut terminal = typing();
        assert_eq!(terminal.typed(b"a"), Some(input(3, b"a")));
        assert_eq!(terminal.typed(b"b"), Some(input(3, b"b")));
        restoring(&mut terminal, 4);
        assert_eq!(terminal.typed(b"c"), None);
        answer(&mut terminal, input(3, b"a"), stale());
        answer(&mut terminal, input(3, b"b"), stale());
        assert_eq!(terminal.typed(b"d"), None);
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.kept_input(), None);
        ready(&mut terminal, 4);
        assert_eq!(terminal.kept_input(), Some(input(4, b"abcd")));
        assert_eq!(terminal.kept_input(), None);
        assert_eq!(terminal.typed(b"e"), Some(input(4, b"e")));
        // Another resize overtakes both.
        restoring(&mut terminal, 5);
        assert_eq!(terminal.typed(b"f"), None);
        answer(&mut terminal, input(4, b"abcd"), Ok(()));
        answer(&mut terminal, input(4, b"e"), stale());
        ready(&mut terminal, 5);
        assert_eq!(terminal.typed(b"g"), Some(input(5, b"efg")));
    }

    /// WLIFE-02 (pure supplement, #1414): something is still to be sent
    /// from the moment keys are kept until they went, and until the last
    /// part of a paste went.
    #[test]
    fn something_is_still_to_be_sent_until_kept_keys_and_a_paste_went() {
        let mut terminal = typing();
        assert!(!terminal.sending());
        assert!(terminal.typed(b"a").is_some());
        assert!(!terminal.sending(), "it went at once");
        restoring(&mut terminal, 4);
        assert_eq!(terminal.typed(b"b"), None);
        assert!(terminal.sending());
        ready(&mut terminal, 4);
        assert!(terminal.sending());
        assert_eq!(terminal.kept_input(), Some(input(4, b"b")));
        assert!(!terminal.sending());

        let whole = vec![b'p'; (64 << 10) + 1];
        let first = terminal.pastes(authority(2, 4), false, whole).unwrap();
        assert!(terminal.sending());
        let part = Presentation::Answered(first, Ok(()));
        assert!(terminal.present(&mut Parser::new(), part).is_some());
        assert!(!terminal.sending(), "its last part went");
    }

    /// Input that may have arrived, that was refused under the current
    /// restoration, or that is no key is never sent again.
    #[test]
    fn only_keys_refused_without_effect_are_sent_again() {
        let mut terminal = typing();
        let pointer = Request::Pointer(authority(2, 3), b"m".to_vec());
        answer(&mut terminal, input(3, b"now"), stale());
        restoring(&mut terminal, 4);
        answer(&mut terminal, input(3, b"lost"), Err("lost".into()));
        answer(&mut terminal, input(3, b"sent"), Ok(()));
        answer(&mut terminal, pointer, stale());
        let earlier = Request::Input(authority(1, 2), b"earlier".to_vec());
        answer(&mut terminal, earlier, stale());
        ready(&mut terminal, 4);
        assert_eq!(terminal.kept_input(), None);
    }

    /// Keys are kept only for a period that took input, and never outlive
    /// it: a revocation, a new period or the command's end discards them.
    #[test]
    fn kept_keys_end_with_their_control_period() {
        let mut first = restored(b"x");
        assert_eq!(first.typed(b"early"), None);
        ready(&mut first, 3);
        assert_eq!(first.kept_input(), None);

        for ending in [
            Presentation::Revoked(Revocation::Takeover),
            Presentation::Ended,
            Presentation::Final,
        ] {
            let mut terminal = typing();
            restoring(&mut terminal, 4);
            assert_eq!(terminal.typed(b"k"), None);
            terminal.present(&mut Parser::new(), ending);
            assert!(!terminal.typing());
            assert_eq!(terminal.typed(b"l"), None);
            answer(&mut terminal, input(3, b"r"), stale());
            assert_eq!(terminal.kept_input(), None);
            let next = authority(3, 5);
            for step in [
                Presentation::Granted(next, geometry(10, 3)),
                Presentation::Begin(next, geometry(10, 3)),
                Presentation::Complete,
                Presentation::Answered(Request::Ready(next), Ok(())),
            ] {
                terminal.present(&mut Parser::new(), step);
            }
            assert_eq!(terminal.kept_input(), None);
        }
    }

    /// What is kept is bounded: keys past the bound are not kept, which the
    /// error slot says, and those before them still go.
    #[test]
    fn keys_past_the_bound_are_not_kept_and_the_error_says_so() {
        let mut terminal = typing();
        restoring(&mut terminal, 4);
        let most = vec![b'a'; KEPT - 1];
        assert_eq!(terminal.typed(&most), None);
        answer(&mut terminal, input(3, b"r"), stale());
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.typed(b"zz"), None);
        assert_eq!(
            terminal.error(),
            Some(
                "Input not sent (2 bytes; earlier input was accepted): the session is being restored"
            )
        );
        assert!(terminal.take_unsent());
        ready(&mut terminal, 4);
        let kept = [b"r", &most[..]].concat();
        assert_eq!(terminal.kept_input(), Some(input(4, &kept)));

        // Nothing kept is nothing to send.
        restoring(&mut terminal, 5);
        assert_eq!(terminal.typed(&[b'a'; KEPT + 1]), None);
        ready(&mut terminal, 5);
        assert_eq!(terminal.kept_input(), None);
    }
}
