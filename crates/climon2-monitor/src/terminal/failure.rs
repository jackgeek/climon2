//! What a session's error slot says, and for how long (owner decision on
//! #2244). A failure is shown until the next applied restoration, but one
//! that says input was lost through every restoration of the control period
//! it was lost in: a user who resizes the window would otherwise never
//! learn of the lost key. A newer failure replaces either, and asking for
//! control again ends it.
use super::{Authority, Declined, Request, Terminal};

#[derive(Debug)]
pub(super) struct Failure {
    why: String,
    /// The control period input was lost in, if that is what it says.
    lost: Option<Authority>,
}

impl Failure {
    /// `why` says that input was lost in the control period of `held`.
    pub(super) fn lost(why: String, held: Authority) -> Self {
        Self {
            why,
            lost: Some(held),
        }
    }

    /// Whether it says that input was lost in the control period of `held`.
    pub(super) fn lost_in(&self, held: Option<Authority>) -> bool {
        let period = self.lost.zip(held);
        period.is_some_and(|(lost, held)| lost.same_period(held))
    }
}

/// Anything but lost input.
impl From<String> for Failure {
    fn from(why: String) -> Self {
        Self { why, lost: None }
    }
}

/// The authority `request` was sent under, if it carries the user's input.
pub(super) fn input(request: &Request) -> Option<Authority> {
    match *request {
        Request::Input(authority, _)
        | Request::Pointer(authority, _)
        | Request::Paste(authority, _) => Some(authority),
        _ => None,
    }
}

impl Terminal {
    /// What the error slot says: that input was lost only while the control
    /// period it was lost in is held.
    pub(crate) fn error(&self) -> Option<&str> {
        let held = self.authority();
        let shown = self.error.as_ref();
        shown
            .filter(|failure| failure.lost.is_none() || failure.lost_in(held))
            .map(|failure| failure.why.as_str())
    }

    /// Whether `request` is input of the control period held that was never
    /// sent, for want of room. It is lost whichever restoration it was
    /// typed under.
    pub(super) fn loses(&self, request: &Request, declined: &Declined) -> bool {
        let sent = input(request).filter(|_| declined.unsent);
        let period = sent.zip(self.authority());
        period.is_some_and(|(sent, held)| sent.same_period(held))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::*, *};

    fn says(terminal: &mut Terminal, presentation: Presentation) {
        terminal.present(&mut Parser::new(), presentation);
    }

    fn refused(terminal: &mut Terminal, request: Request, declined: Declined) {
        says(terminal, Presentation::Answered(request, Err(declined)));
    }

    fn full() -> Declined {
        Declined::full("full".to_owned())
    }

    /// The three requests that carry input, sent under `held`.
    fn inputs(held: Authority) -> [Request; 3] {
        [
            Request::Input(held, b"k".to_vec()),
            Request::Pointer(held, b"m".to_vec()),
            Request::Paste(held, Paste::end()),
        ]
    }

    fn restored_again(terminal: &mut Terminal, restoration: u64) {
        let begin = Presentation::Begin(authority(2, restoration), geometry(10, 3));
        says(terminal, begin);
        says(terminal, Presentation::Complete);
    }

    /// COM-03 and INP-03 (pure supplement, #2244): any input refused for
    /// want of room is said to be lost, under the restoration held or an
    /// earlier one of its control period, also when no answer is to come
    /// that frees room. The next restoration leaves that said.
    #[test]
    fn input_without_room_is_lost_under_any_restoration_of_its_period() {
        for sent in [2, 3] {
            for request in inputs(authority(2, sent)) {
                for declined in [full(), full().lasting()] {
                    let mut terminal = restored(b"x");
                    refused(&mut terminal, request.clone(), declined);
                    let said = terminal.error().map(str::to_owned);
                    assert!(said.is_some(), "{request:?}");
                    restored_again(&mut terminal, 4);
                    assert_eq!(terminal.error(), said.as_deref(), "{request:?}");
                }
            }
        }
    }

    /// COM-03 (pure supplement, #2244): under an earlier restoration, only
    /// input there was no room for is said to be lost: not what failed some
    /// other way, not another request, and not input of another control
    /// period or with none held.
    #[test]
    fn nothing_else_refused_under_an_earlier_restoration_is_said_to_be_lost() {
        let mut terminal = restored(b"x");
        for request in inputs(authority(2, 2)) {
            refused(&mut terminal, request.clone(), "gone".into());
            refused(
                &mut terminal,
                request,
                Declined::rejected("stale".to_owned()),
            );
        }
        refused(&mut terminal, Request::Focus(authority(2, 2), true), full());
        assert_eq!(terminal.error(), None);
        refused(
            &mut terminal,
            Request::Acknowledge(authority(2, 3)),
            "shown".into(),
        );
        for request in inputs(authority(1, 2)) {
            refused(&mut terminal, request, full());
        }
        assert_eq!(terminal.error(), Some("shown"), "nor does it replace one");
        terminal.acquire();
        says(&mut terminal, Presentation::Revoked(Revocation::Takeover));
        for request in inputs(authority(2, 3)) {
            refused(&mut terminal, request, full());
        }
        assert_eq!(terminal.error(), None);
    }

    /// COM-03 (pure supplement, #2244): the newest failure is the one
    /// shown, for as long as its own kind is: one that says nothing of lost
    /// input ends with the next restoration, and what it replaced does not
    /// come back.
    #[test]
    fn a_newer_failure_of_another_kind_ends_with_the_next_restoration() {
        let mut terminal = restored(b"x");
        let held = authority(2, 3);
        let [key, ..] = inputs(held);
        refused(&mut terminal, key, full());
        refused(&mut terminal, Request::Acknowledge(held), "other".into());
        assert_eq!(terminal.error(), Some("other"));
        restored_again(&mut terminal, 4);
        assert_eq!(terminal.error(), None);
    }

    /// COM-03 (pure supplement, #2244): a grant that begins another control
    /// period, asked for or not, ends what was said of the one before.
    #[test]
    fn another_control_period_says_nothing_of_input_lost_before_it() {
        let mut terminal = restored(b"x");
        let [key, ..] = inputs(authority(2, 3));
        refused(&mut terminal, key, full());
        assert!(terminal.error().is_some());
        let next = authority(3, 4);
        says(&mut terminal, Presentation::Granted(next, geometry(10, 3)));
        assert_eq!(terminal.error(), None);
    }
}
