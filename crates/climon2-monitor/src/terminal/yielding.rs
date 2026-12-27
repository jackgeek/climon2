//! Control follows showing (ADR 0019; #1310): what a session terminal
//! remembers of the Yield it owes for a session it stopped showing. Pure,
//! and kept in memory only. A monitor yields a session it stops showing,
//! and the terminal interface takes control of it afresh whenever it comes
//! to show it again (owner decisions, 2026-12-22). A consumer whose user did
//! not choose the session retakes it instead, by the control period held
//! when it was last shown (#1137, #1314), which is all that is remembered.
//! The session daemon counts the monitor as the controller until the Yield
//! took effect: it answers a controller's Acquire with neither a grant nor
//! a restoration, and declines a Retake while anyone controls the session.
//! So control that is wanted again is asked for only once the Yield is
//! answered. Nothing here applies to a connection that did not select
//! `yield-v1`: it keeps its control in the background, as before.
use super::{Acquiring, Declined, Opening, Request, Terminal};
use crate::monitor::HolderId;

/// Where the Yield of a session no longer shown stands.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Leaving {
    /// None is owed.
    #[default]
    No,
    /// Refused for want of room: it goes once an answer frees some.
    Waiting,
    /// Submitted, and not answered.
    Submitted,
    /// Refused for good: it goes again only before control is asked for,
    /// because the session daemon may still count this connection as the
    /// controller.
    Refused,
}

impl Leaving {
    /// After the Yield submitted was `declined`.
    fn refused(declined: &Declined) -> Self {
        if declined.full {
            Self::Waiting
        } else {
            Self::Refused
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Yielding {
    /// The connection selected `yield-v1`, until it ends.
    offered: bool,
    /// The connection was granted control and has not yielded since: the
    /// session daemon counts it as an attachment, controlling or not.
    attached: bool,
    leaving: Leaving,
    /// The control period held as the session stopped being shown, or as
    /// its connection was lost, until a request for control goes. The session daemon judges a Retake by its period alone, so
    /// it outlives the connection.
    returning: Option<u64>,
    /// The view that held the session last while there was a control
    /// period to remember. Views share the monitor's control periods, so
    /// the period alone does not say which of them held it.
    by: Option<HolderId>,
    /// The request for control that goes once the Yield is answered: the
    /// session is shown again.
    wanted: Option<Request>,
    /// The period remembered was held by the monitor that this one took
    /// the place of, until a view of this one's holds the session.
    predecessor: bool,
}

impl Yielding {
    /// The connection opened with `yield-v1` selected.
    pub(super) fn offered(&mut self) {
        self.offered = true;
    }

    /// The connection ended, and its attachment and any Yield with it.
    pub(super) fn ended(&mut self) {
        *self = Self {
            returning: self.returning,
            by: self.by,
            predecessor: self.predecessor,
            ..Self::default()
        };
    }

    /// Whether a period is remembered that the monitor before this one
    /// held.
    fn recalled(&self) -> bool {
        self.predecessor && self.returning.is_some()
    }

    /// A grant arrived: whether it is held. One that comes before a Yield's
    /// answer is not, because the records come in the session daemon's
    /// order and that Yield ends it.
    pub(super) fn granted(&mut self) -> bool {
        let held = matches!(self.leaving, Leaving::No | Leaving::Refused);
        if held {
            self.attached = true;
            self.leaving = Leaving::No;
        }
        held
    }

    /// Control is asked for with `request`: what goes now. That is the
    /// request itself where no Yield is owed; otherwise the request goes
    /// once the Yield is answered, and one refused for good goes again now.
    fn ask(&mut self, request: Request) -> Option<Request> {
        if self.leaving == Leaving::No {
            self.returning = None;
            return Some(request);
        }
        self.wanted = Some(request);
        let again = self.leaving == Leaving::Refused;
        again.then(|| {
            self.leaving = Leaving::Submitted;
            Request::Yield
        })
    }

    /// The request for control that waited for the Yield's answer, once
    /// that has come.
    fn due(&mut self) -> Option<Request> {
        let due = self.wanted.take_if(|_| self.leaving == Leaving::No)?;
        self.returning = None;
        Some(due)
    }

    /// The session is not shown: whether to submit a Yield now, which a
    /// connection owes once while it is an attachment of a session whose
    /// command has not ended (`over`).
    pub(super) fn leave(&mut self, over: bool) -> bool {
        let owed = self.owing() && !over;
        if owed {
            self.leaving = Leaving::Submitted;
        }
        owed
    }

    /// Whether the connection is an attachment that has no Yield under
    /// way, where the family is selected.
    fn owing(&self) -> bool {
        self.offered && self.attached && self.leaving == Leaving::No
    }

    /// The Yield submitted was answered: accepted, or `refused`. Accepted,
    /// the connection is no attachment any more. Refused for want of room,
    /// it waits. Refused otherwise it is given up, and with it the control
    /// wanted, if any was: whether it was. An answer that comes
    /// once the connection has ended says nothing of the next one.
    fn answered(&mut self, refused: Option<&Declined>) -> bool {
        if self.leaving != Leaving::Submitted {
            return false;
        }
        self.leaving = refused.map_or(Leaving::No, Leaving::refused);
        self.attached &= refused.is_some();
        self.leaving == Leaving::Refused && self.wanted.take().is_some()
    }

    /// Whether the Yield that waited for room goes now, while there is
    /// `room`.
    pub(super) fn again(&mut self, room: bool) -> bool {
        let goes = room && self.leaving == Leaving::Waiting;
        if goes {
            self.leaving = Leaving::Submitted;
        }
        goes
    }
}

impl Terminal {
    /// The session is shown and control of it is asked for with `request`:
    /// what goes now ([`Yielding::ask`]). The session shows as Acquiring
    /// from now on.
    pub(super) fn ask(&mut self, request: Request) -> Option<Request> {
        self.error = None;
        self.opening = Opening::Free;
        let goes = self.yielding.ask(request);
        self.acquiring = Acquiring::Awaited;
        goes
    }

    /// Whether control was asked for and neither came nor was refused: the
    /// request is submitted, or waits for a Yield's answer.
    pub(super) fn awaits(&self) -> bool {
        self.acquiring == Acquiring::Awaited || self.yielding.wanted.is_some()
    }

    /// A Yield was answered, `refused` or not; no other `request` matters
    /// here. A refusal is shown only where control was wanted again and is
    /// given up with it.
    pub(super) fn yield_answered(&mut self, request: &Request, refused: Option<&Declined>) {
        if *request == Request::Yield && self.yielding.answered(refused) {
            self.acquiring = Acquiring::No;
            self.error = refused.map(|declined| declined.why.clone().into());
        }
    }

    /// What goes after an answer: the Yield that waited for room, while
    /// there may be some, or the control wanted that waited for the Yield's
    /// answer, unless the session's command ended since.
    pub(super) fn leaves_or_returns(&mut self) -> Option<Request> {
        if self.yielding.again(!self.full) {
            return Some(Request::Yield);
        }
        let wanted = self.yielding.due();
        let wanted = wanted.filter(|_| self.finished.is_none())?;
        self.acquiring = Acquiring::Awaited;
        Some(wanted)
    }

    /// The session is not shown (ADR 0019): the Yield its connection owes,
    /// once, while it selected `yield-v1` and is an attachment. Control
    /// held is over from this moment, before the Yield is answered, since
    /// no revocation follows a Yield: nothing more is asked under it and
    /// no view of it is kept. Nothing is known from here on of who
    /// controls the session, so its take control screen no longer says it is
    /// viewed elsewhere (#400). Control wanted that still waits for a
    /// Yield's answer is wanted no more.
    pub(crate) fn leave(&mut self) -> Option<Request> {
        if self.yielding.wanted.take().is_some() {
            self.acquiring = Acquiring::No;
        }
        let over = self.finished.is_some();
        self.yielding.leave(over).then(|| {
            self.held = None;
            self.acquiring = Acquiring::No;
            self.taken = false;
            if let Some(model) = self.model.as_mut() {
                model.discard();
            }
            Request::Yield
        })
    }

    /// The view of `by` stops showing the session: [`Terminal::leave`], and
    /// the control period it was shown under is remembered for [`Terminal::back`].
    /// Control that was never held while it was shown, as a promotion
    /// gives, is not.
    pub(crate) fn hidden(&mut self, by: HolderId) -> Option<Request> {
        self.remember(by);
        self.leave()
    }

    /// The view of `by` showed the session until now: the control period
    /// held, if one is, is remembered for [`Terminal::back`], and the view
    /// for [`Terminal::last_held`].
    pub(crate) fn remember(&mut self, by: HolderId) {
        if let Some(held) = self.held {
            self.yielding.returning = Some(held.authority.period);
            self.yielding.by = Some(by);
            self.yielding.predecessor = false;
        }
    }

    /// Whether the view of `holder` was the last of this monitor's to hold
    /// the session, as far as control of it was remembered. Where the
    /// period remembered is one that the monitor before this one held
    /// ([`Terminal::recall`]), every view is: none of that monitor's views
    /// is there any more.
    pub(crate) fn last_held(&self, holder: HolderId) -> bool {
        self.yielding.by == Some(holder) || self.yielding.recalled()
    }

    /// The control period to retake by, if one is remembered: the session
    /// is shown no longer, or its connection was lost.
    pub(crate) fn remembered(&self) -> Option<u64> {
        self.yielding.returning
    }

    /// The monitor that this one took the place of last showed the session
    /// under `period` (resolution #915, item 9): it is remembered as one
    /// that no view of this monitor held.
    pub(crate) fn recall(&mut self, period: u64) {
        self.yielding.returning = Some(period);
        self.yielding.predecessor = true;
    }

    /// Whether a Yield is submitted and not answered, or waits for room.
    pub(crate) fn yields(&self) -> bool {
        match self.yielding.leaving {
            Leaving::Submitted | Leaving::Waiting => true,
            Leaving::No | Leaving::Refused => false,
        }
    }

    /// The session is shown again without its user choosing it: control is
    /// asked for with a Retake of the control period remembered
    /// ([`Terminal::ask`]), and what goes now is returned. Nothing is asked
    /// for while control is held or awaited, with nothing remembered, or on
    /// a connection without `yield-v1`.
    pub(crate) fn back(&mut self) -> Option<Request> {
        let without = self.control() == super::Control::NotControlling;
        let asks = without && self.yielding.offered;
        let period = self.yielding.returning.filter(|_| asks)?;
        self.ask(Request::Retake(period))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Authority, Control, Presentation};
    use super::*;
    use climon2_vt::{Geometry, Limits, Parser};

    const LIMITS: Limits = Limits {
        bytes: 64 << 20,
        history_rows: 1000,
        history_bytes: usize::MAX,
    };

    fn authority(period: u64) -> Authority {
        Authority {
            generation: 1,
            period,
            restoration: period + 1,
        }
    }

    fn geometry() -> Geometry {
        Geometry::for_host(10, 3).unwrap()
    }

    fn says(terminal: &mut Terminal, presentation: Presentation) -> Option<Request> {
        terminal.present(&mut Parser::new(), presentation)
    }

    fn grant(terminal: &mut Terminal, period: u64) {
        says(
            terminal,
            Presentation::Granted(authority(period), geometry()),
        );
    }

    /// Grants `period` and applies its restoration, Ready accepted and
    /// painted: input may go.
    fn control(terminal: &mut Terminal, period: u64) {
        let held = authority(period);
        grant(terminal, period);
        says(terminal, Presentation::Begin(held, geometry()));
        says(terminal, Presentation::Display(b"shown".to_vec()));
        assert_eq!(
            says(terminal, Presentation::Complete),
            Some(Request::Ready(held))
        );
        says(
            terminal,
            Presentation::Answered(Request::Ready(held), Ok(())),
        );
        terminal.painted(true);
        assert_eq!(terminal.input(), Some(held));
    }

    fn answered(terminal: &mut Terminal, request: Request, answer: Result<(), Declined>) {
        says(terminal, Presentation::Answered(request, answer));
    }

    /// A terminal whose connection selected `yield-v1`.
    fn yielding() -> Terminal {
        let mut terminal = Terminal::new(LIMITS);
        says(&mut terminal, Presentation::Yielding);
        terminal
    }

    /// A terminal that controlled the session under `period` while it was
    /// shown, then stopped showing it: its Yield is submitted.
    fn left(period: u64) -> Terminal {
        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, period);
        assert_eq!(terminal.leave(), Some(Request::Yield));
        terminal
    }

    /// #1314 (pure supplement): the period a session was last shown under
    /// is asked for once, also after its connection ended and another
    /// opened. None is while control is held or awaited, on a connection
    /// without the family, or once control was asked for afresh, and a
    /// failed Retake's error does not outlive the next.
    #[test]
    fn a_session_shown_again_is_retaken_once_by_the_period_it_was_shown_under() {
        let mut terminal = yielding();
        assert_eq!(terminal.back(), None, "never held");
        terminal.acquire();
        control(&mut terminal, 4);
        assert_eq!(terminal.back(), None, "nothing is remembered yet");
        assert_eq!(terminal.hidden(HolderId::SOLE), Some(Request::Yield));
        assert_eq!(
            terminal.hidden(HolderId::SOLE),
            None,
            "a Yield is under way"
        );
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.back(), Some(Request::Retake(4)));
        assert_eq!(terminal.control(), Control::Acquiring);
        assert_eq!(terminal.back(), None, "once");

        control(&mut terminal, 9);
        answered(&mut terminal, Request::Retake(4), Ok(()));
        terminal.remember(HolderId::SOLE);
        assert_eq!(terminal.back(), None, "it is held");
        says(&mut terminal, Presentation::Ended);
        assert_eq!(terminal.back(), None, "the family is not selected");
        says(&mut terminal, Presentation::Yielding);
        terminal.error = Some("refused".to_owned().into());
        assert_eq!(terminal.back(), Some(Request::Retake(9)));
        assert_eq!(terminal.error(), None);

        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, 4);
        terminal.hidden(HolderId::SOLE);
        answered(&mut terminal, Request::Yield, Ok(()));
        terminal.acquire();
        let failed = Declined::rejected("no".to_owned());
        answered(&mut terminal, Request::Acquire, Err(failed));
        assert_eq!(terminal.back(), None, "asked for afresh since");
    }

    /// Resolution #915, item 9 (pure supplement): a period that the monitor
    /// before this one held is remembered for every view, also once the
    /// session's connection ended and another opened, until it was asked
    /// for. A period that a view of this monitor held since is that
    /// view's alone.
    #[test]
    fn a_recalled_period_is_every_views_until_it_is_asked_for() {
        let other = HolderId::SOLE;
        let mut terminal = yielding();
        assert!(!terminal.last_held(other), "nothing is recalled");
        assert_eq!(terminal.remembered(), None);
        terminal.recall(4);
        assert_eq!(terminal.remembered(), Some(4));
        assert!(terminal.last_held(other));
        assert!(!terminal.yields());
        says(&mut terminal, Presentation::Ended);
        says(&mut terminal, Presentation::Yielding);
        assert!(terminal.last_held(other), "it outlives the connection");
        assert_eq!(terminal.back(), Some(Request::Retake(4)));
        assert!(!terminal.last_held(other), "once");
        assert_eq!(terminal.remembered(), None);

        // Held by a view of this monitor since, it is recalled no more.
        control(&mut terminal, 9);
        assert_eq!(terminal.hidden(other), Some(Request::Yield));
        assert!(terminal.yields(), "the Yield is not answered");
        assert_eq!(terminal.remembered(), Some(9));
        terminal.yielding.by = None;
        assert!(!terminal.last_held(other), "no view is named");
    }

    /// A terminal that controlled the session under period 4 while it was
    /// shown, then stopped showing it: its Yield is submitted.
    fn hid() -> Terminal {
        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, 4);
        assert_eq!(terminal.hidden(HolderId::SOLE), Some(Request::Yield));
        terminal
    }

    /// #1314 (pure supplement): a session shown again before its Yield took
    /// effect is retaken only once that is answered, as it is acquired,
    /// because the session daemon declines a Retake while anyone controls
    /// the session, this monitor included.
    #[test]
    fn a_retake_goes_only_once_the_yield_is_answered() {
        for (before, after) in [(false, false), (true, false), (false, true)] {
            let case = format!("no room before {before}, after {after}");
            let mut terminal = hid();
            if before {
                assert_eq!(yields(&mut terminal, full()), None, "{case}");
            }
            assert_eq!(terminal.back(), None, "{case}");
            assert_eq!(terminal.control(), Control::Acquiring, "{case}");
            if after {
                assert_eq!(yields(&mut terminal, full()), None, "{case}");
            }
            if before || after {
                assert_eq!(frees(&mut terminal), Some(Request::Yield), "{case}");
            }
            let retake = Some(Request::Retake(4));
            assert_eq!(yields(&mut terminal, Ok(())), retake, "{case}");
            assert_eq!(terminal.control(), Control::Acquiring, "{case}");
            assert_eq!(frees(&mut terminal), None, "once: {case}");
            control(&mut terminal, 5);
            answered(&mut terminal, Request::Retake(4), Ok(()));
            assert_eq!(terminal.control(), Control::Controlling, "{case}");
        }
    }

    /// #1314 (pure supplement): a return that never went leaves its period
    /// to retake by, whether the session was left again, its connection
    /// ended or its Yield was refused for good, which shows why and has a
    /// new Yield go first. A choice that went leaves none.
    #[test]
    fn a_return_that_never_went_can_be_asked_for_again() {
        let retake = Some(Request::Retake(4));
        let mut terminal = hid();
        terminal.back();
        assert_eq!(
            terminal.hidden(HolderId::SOLE),
            None,
            "a Yield is under way"
        );
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(yields(&mut terminal, Ok(())), None);
        assert_eq!(terminal.back(), retake);

        let mut terminal = hid();
        terminal.back();
        says(&mut terminal, Presentation::Ended);
        assert_eq!(terminal.control(), Control::NotControlling);
        says(&mut terminal, Presentation::Yielding);
        assert_eq!(frees(&mut terminal), None);
        assert_eq!(terminal.back(), retake);

        let mut terminal = hid();
        terminal.back();
        assert_eq!(yields(&mut terminal, Err("refused".into())), None);
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.error(), Some("refused"));
        assert_eq!(terminal.back(), Some(Request::Yield));
        assert_eq!(yields(&mut terminal, Ok(())), retake);

        let mut terminal = hid();
        terminal.acquire();
        assert_eq!(terminal.back(), None, "control is awaited");
        assert_eq!(yields(&mut terminal, Ok(())), Some(Request::Acquire));
        answered(&mut terminal, Request::Acquire, Err("refused".into()));
        assert_eq!(terminal.back(), None, "it went");
    }

    /// CTL-02 (pure supplement): a session no longer shown is yielded once,
    /// and from that moment the monitor holds nothing of it: no control, no
    /// view, no input and no further request, before the Yield is answered.
    #[test]
    fn a_session_no_longer_shown_is_yielded_and_nothing_of_it_is_held() {
        let mut terminal = left(4);
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.input(), None);
        assert_eq!(terminal.authority(), None);
        assert!(terminal.view().is_none());
        assert_eq!(terminal.focus(true), None);
        assert_eq!(terminal.leave(), None, "one Yield is owed");
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.leave(), None, "it is no attachment any more");
        assert_eq!(terminal.error(), None);
    }

    /// CTL-02 (pure supplement), a switch away and back before the Yield is
    /// answered: the Take control goes once it is. A grant that
    /// comes before the Yield's answer is one the Yield ends, so it is not
    /// held; the grant after it is the Take control's.
    #[test]
    fn a_grant_before_the_yields_answer_is_not_held() {
        let mut terminal = left(4);
        assert_eq!(terminal.acquire(), None);
        grant(&mut terminal, 5);
        assert_eq!(terminal.control(), Control::Acquiring, "not held");
        assert_eq!(terminal.authority(), None);
        assert_eq!(yields(&mut terminal, Ok(())), Some(Request::Acquire));
        control(&mut terminal, 6);
        assert_eq!(terminal.authority(), Some(authority(6)));
        assert_eq!(terminal.control(), Control::Controlling);
    }

    /// What goes as the Yield submitted is answered.
    fn yields(terminal: &mut Terminal, answer: Result<(), Declined>) -> Option<Request> {
        says(terminal, Presentation::Answered(Request::Yield, answer))
    }

    /// What goes as another request is answered, which frees room.
    fn frees(terminal: &mut Terminal) -> Option<Request> {
        let other = Request::Acknowledge(authority(4));
        says(terminal, Presentation::Answered(other, Ok(())))
    }

    fn full() -> Result<(), Declined> {
        Err(Declined::full("no room".to_owned()))
    }

    /// CTL-02 (pure supplement): a session shown again before its Yield
    /// took effect is acquired only once that Yield is answered. The
    /// session daemon still counts this monitor as the controller until
    /// then, and answers a controller's Acquire with no grant and no
    /// restoration, though the monitor dropped its own. That holds for a
    /// Yield under way, for one that waits for room already, and for one
    /// refused for want of it afterwards. The session shows as Acquiring
    /// throughout, and the control granted is yielded when it is left.
    #[test]
    fn control_wanted_again_is_asked_for_only_once_the_yield_is_answered() {
        for (before, after) in [(false, false), (true, false), (false, true), (true, true)] {
            let case = format!("no room before {before}, after {after}");
            let mut terminal = left(4);
            if before {
                assert_eq!(yields(&mut terminal, full()), None, "{case}");
            }
            assert_eq!(terminal.acquire(), None, "{case}");
            assert_eq!(terminal.control(), Control::Acquiring, "{case}");
            if before {
                assert_eq!(frees(&mut terminal), Some(Request::Yield), "{case}");
            }
            if after {
                assert_eq!(yields(&mut terminal, full()), None, "{case}");
                assert_eq!(frees(&mut terminal), Some(Request::Yield), "{case}");
            }
            assert_eq!(frees(&mut terminal), None, "one Yield is under way: {case}");
            assert_eq!(terminal.control(), Control::Acquiring, "{case}");
            assert_eq!(yields(&mut terminal, Ok(())), Some(Request::Acquire));
            assert_eq!(terminal.control(), Control::Acquiring, "{case}");
            assert_eq!(frees(&mut terminal), None, "it goes once: {case}");
            control(&mut terminal, 5);
            answered(&mut terminal, Request::Acquire, Ok(()));
            assert_eq!(terminal.control(), Control::Controlling, "{case}");
            assert_eq!(terminal.leave(), Some(Request::Yield), "{case}");
        }
    }

    /// The control wanted is over once the session is left again, its
    /// command ends or its connection does: the Yield's answer is followed
    /// by nothing.
    #[test]
    fn control_wanted_again_is_over_once_the_session_is_left_or_ends() {
        let mut terminal = left(4);
        terminal.acquire();
        assert_eq!(terminal.leave(), None, "its Yield is under way");
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(yields(&mut terminal, Ok(())), None);

        let mut terminal = left(4);
        terminal.acquire();
        says(&mut terminal, Presentation::Final);
        assert_eq!(terminal.control(), Control::Ended);
        assert_eq!(yields(&mut terminal, Ok(())), None);

        let mut terminal = left(4);
        terminal.acquire();
        says(&mut terminal, Presentation::Ended);
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(yields(&mut terminal, Err("closed".into())), None);
        assert_eq!(terminal.error(), None, "the loss says why");
        says(&mut terminal, Presentation::Yielding);
        assert_eq!(terminal.acquire(), Some(Request::Acquire), "afresh");
    }

    /// Neither the answer to an Acquire from before the session was left
    /// nor a revocation ends the control wanted since: the session shows as
    /// Acquiring until its own Acquire is answered.
    #[test]
    fn control_wanted_again_outlasts_what_came_before_it() {
        let mut terminal = yielding();
        assert_eq!(terminal.acquire(), Some(Request::Acquire));
        grant(&mut terminal, 4);
        assert_eq!(terminal.leave(), Some(Request::Yield));
        terminal.acquire();
        answered(&mut terminal, Request::Acquire, Ok(()));
        assert_eq!(terminal.control(), Control::Acquiring);
        let revoked = Presentation::Revoked(super::super::Revocation::Takeover);
        says(&mut terminal, revoked);
        assert_eq!(terminal.control(), Control::Acquiring);
        assert_eq!(yields(&mut terminal, Ok(())), Some(Request::Acquire));
        assert_eq!(terminal.control(), Control::Acquiring);
        answered(&mut terminal, Request::Acquire, Err("refused".into()));
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.error(), Some("refused"));
    }

    /// A Yield refused for good never took effect, so the session daemon
    /// may still count this monitor as the controller, and an Acquire would
    /// bring nothing. Control wanted meanwhile is given up and the refusal
    /// shown. Control asked for later, whether or not it was wanted then,
    /// goes behind a new Yield, and so starts from what the daemon says.
    #[test]
    fn after_a_yield_refused_for_good_another_goes_before_control_is_asked_for() {
        for wanted in [true, false] {
            let mut terminal = left(4);
            if wanted {
                terminal.acquire();
            }
            assert_eq!(yields(&mut terminal, Err("refused".into())), None);
            assert_eq!(terminal.control(), Control::NotControlling);
            assert_eq!(terminal.error(), wanted.then_some("refused"));
            assert_eq!(terminal.leave(), None, "none goes by itself");
            assert_eq!(frees(&mut terminal), None);

            assert_eq!(terminal.acquire(), Some(Request::Yield));
            assert_eq!(terminal.control(), Control::Acquiring);
            assert_eq!(terminal.error(), None);
            assert_eq!(yields(&mut terminal, Ok(())), Some(Request::Acquire));
            control(&mut terminal, 5);
            assert_eq!(terminal.control(), Control::Controlling);
        }
    }

    /// Several answers in one turn: a Ready that waited for room is the
    /// control's that the Yield ends, so it never goes after it, and takes
    /// the place of neither the Yield nor the Acquire, whose restoration's
    /// Ready goes in its turn.
    #[test]
    fn a_waiting_ready_a_yield_and_the_control_wanted_do_not_displace_each_other() {
        let mut terminal = yielding();
        terminal.acquire();
        let restores = |terminal: &mut Terminal, period| {
            grant(terminal, period);
            says(terminal, Presentation::Begin(authority(period), geometry()));
            says(terminal, Presentation::Display(b"shown".to_vec()));
            says(terminal, Presentation::Complete)
        };
        let ready = |period| Request::Ready(authority(period));
        assert_eq!(restores(&mut terminal, 4), Some(ready(4)));
        answered(&mut terminal, ready(4), full());
        assert_eq!(terminal.leave(), Some(Request::Yield));
        assert_eq!(yields(&mut terminal, full()), None);
        terminal.acquire();
        assert_eq!(frees(&mut terminal), Some(Request::Yield));
        assert_eq!(frees(&mut terminal), None);
        assert_eq!(yields(&mut terminal, Ok(())), Some(Request::Acquire));
        assert_eq!(frees(&mut terminal), None);
        assert_eq!(restores(&mut terminal, 5), Some(ready(5)));
        answered(&mut terminal, ready(5), full());
        assert_eq!(frees(&mut terminal), Some(ready(5)));
        assert_eq!(frees(&mut terminal), None);
    }

    /// CTL-05 with CTL-02 (pure supplement; #1919 beside ADR 0019): keys
    /// kept for a resize's restoration never outlive the control period
    /// they were typed in. A session yielded meanwhile and taken afresh
    /// receives none of them, and nothing is kept for it while it is not
    /// shown.
    #[test]
    fn keys_kept_for_a_resize_never_reach_a_session_taken_afresh() {
        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, 4);
        let resized = Authority {
            restoration: 9,
            ..authority(4)
        };
        says(&mut terminal, Presentation::Begin(resized, geometry()));
        assert!(terminal.typing());
        assert_eq!(terminal.typed(b"kept"), None, "they wait for the resize");
        assert_eq!(terminal.leave(), Some(Request::Yield));
        assert!(!terminal.typing());
        assert_eq!(terminal.typed(b"late"), None);
        assert_eq!(terminal.kept_input(), None);
        answered(&mut terminal, Request::Yield, Ok(()));
        terminal.acquire();
        control(&mut terminal, 5);
        assert_eq!(
            terminal.typed(b"new"),
            Some(Request::Input(authority(5), b"new".to_vec())),
            "only what was typed in the new period"
        );
        assert_eq!(terminal.kept_input(), None);
    }

    /// CTL-04 (pure supplement): control granted for a session the monitor
    /// is not showing is yielded at once.
    #[test]
    fn control_granted_while_not_shown_is_yielded() {
        let mut terminal = yielding();
        assert_eq!(terminal.leave(), None, "never an attachment");
        grant(&mut terminal, 4);
        assert_eq!(terminal.leave(), Some(Request::Yield));
        assert_eq!(terminal.control(), Control::NotControlling);
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.leave(), None, "it is no attachment any more");
    }

    /// CTL-02 (pure supplement): a monitor whose control another client
    /// took is still an attachment, so it yields the session it stops
    /// showing.
    #[test]
    fn a_revoked_session_no_longer_shown_is_yielded() {
        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, 4);
        says(
            &mut terminal,
            Presentation::Revoked(super::super::Revocation::Takeover),
        );
        assert!(terminal.taken_over());
        assert_eq!(terminal.leave(), Some(Request::Yield));
        assert!(!terminal.taken_over(), "who controls it now is not known");
        assert_eq!(terminal.control(), Control::NotControlling);
    }

    /// CTL-10 (pure supplement): a connection that did not select
    /// `yield-v1` yields nothing: control stays in the background.
    #[test]
    fn without_the_family_control_is_kept_and_nothing_is_yielded() {
        let mut terminal = Terminal::new(LIMITS);
        terminal.acquire();
        control(&mut terminal, 4);
        assert_eq!(terminal.leave(), None);
        assert_eq!(terminal.control(), Control::Controlling);
        assert_eq!(terminal.authority(), Some(authority(4)));
    }

    /// A Yield refused for want of room goes again once an answer frees
    /// some, and only once; until then no grant is held.
    #[test]
    fn a_yield_refused_for_want_of_room_goes_once_an_answer_frees_some() {
        let full = || Declined::full("no room".to_owned());
        let mut terminal = left(4);
        answered(&mut terminal, Request::Yield, Err(full()));
        assert_eq!(terminal.leave(), None);
        grant(&mut terminal, 5);
        assert_eq!(terminal.authority(), None);
        let other = Request::Acknowledge(authority(4));
        assert_eq!(
            says(
                &mut terminal,
                Presentation::Answered(other.clone(), Err(full()))
            ),
            None,
            "still no room"
        );
        assert_eq!(
            says(&mut terminal, Presentation::Answered(other.clone(), Ok(()))),
            Some(Request::Yield)
        );
        assert_eq!(
            says(&mut terminal, Presentation::Answered(other, Ok(()))),
            None
        );
        answered(&mut terminal, Request::Yield, Ok(()));
        grant(&mut terminal, 6);
        assert_eq!(terminal.authority(), Some(authority(6)), "held again");
    }

    /// A Yield refused for any other reason is given up: nothing is held,
    /// none is submitted again by itself and no error is shown. Control
    /// handed back to the monitor afterwards is held, and yielded when the
    /// session is left.
    #[test]
    fn a_yield_refused_otherwise_is_given_up() {
        let mut terminal = left(4);
        answered(&mut terminal, Request::Yield, Err("refused".into()));
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.leave(), None);
        grant(&mut terminal, 6);
        assert_eq!(terminal.authority(), Some(authority(6)), "held again");
        assert_eq!(terminal.acquire(), Some(Request::Acquire));
        assert_eq!(terminal.leave(), Some(Request::Yield));
    }

    /// The link or daemon ending in between: the connection's end ends its
    /// attachment and its Yield, so the next connection owes none and holds
    /// its grants, and a late answer changes nothing.
    #[test]
    fn the_end_of_the_connection_ends_its_yield() {
        let mut terminal = left(4);
        says(&mut terminal, Presentation::Ended);
        assert_eq!(terminal.leave(), None);
        says(&mut terminal, Presentation::Yielding);
        assert_eq!(terminal.leave(), None, "no attachment yet");
        grant(&mut terminal, 7);
        assert_eq!(terminal.authority(), Some(authority(7)));
        answered(&mut terminal, Request::Yield, Err("closed".into()));
        assert_eq!(terminal.leave(), Some(Request::Yield), "still attached");
    }

    /// A connection without the family, after one with it, yields nothing.
    #[test]
    fn the_family_is_selected_per_connection() {
        let mut terminal = left(4);
        says(&mut terminal, Presentation::Ended);
        grant(&mut terminal, 7);
        assert_eq!(terminal.leave(), None);
        assert_eq!(terminal.authority(), Some(authority(7)));
    }

    /// A session that ended is not yielded: its frozen view stays.
    #[test]
    fn a_session_whose_command_ended_is_not_yielded() {
        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, 4);
        says(&mut terminal, Presentation::Final);
        assert_eq!(terminal.leave(), None);
        assert!(terminal.view().is_some());
    }

    /// A session that ends while yielded shows its end and no view: the
    /// monitor received none of its output since the yield.
    #[test]
    fn a_session_that_ends_while_yielded_has_no_view() {
        let mut terminal = left(4);
        answered(&mut terminal, Request::Yield, Ok(()));
        says(&mut terminal, Presentation::Final);
        assert_eq!(terminal.control(), Control::Ended);
        assert!(terminal.view().is_none());
    }

    /// A staged restoration is abandoned by the yield: the model keeps
    /// nothing half applied.
    #[test]
    fn a_yield_abandons_a_staged_restoration() {
        let mut terminal = yielding();
        grant(&mut terminal, 4);
        says(&mut terminal, Presentation::Begin(authority(4), geometry()));
        says(&mut terminal, Presentation::Display(b"half".to_vec()));
        let staged = terminal.footprint();
        assert_eq!(terminal.leave(), Some(Request::Yield));
        assert!(terminal.footprint() < staged, "the staged model is gone");
        assert_eq!(says(&mut terminal, Presentation::Complete), None);
        assert!(terminal.retained().is_none());
    }

    /// A consumer's copy of the model (#1317) is left as it is by the
    /// yield, as by a revocation: the model it copies does not change. It
    /// hears nothing more, though output still comes before the Yield is
    /// answered, and the session shows no content to copy again.
    #[test]
    fn a_yield_leaves_a_consumers_copy_unchanged_and_offers_it_nothing_more() {
        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, 4);
        terminal.restoration(usize::MAX).unwrap();
        assert_eq!(terminal.take_live(), None);
        assert_eq!(terminal.leave(), Some(Request::Yield));
        says(&mut terminal, Presentation::Display(b"late".to_vec()));
        assert_eq!(terminal.take_live(), None);
        assert!(terminal.view().is_none());
    }
}
