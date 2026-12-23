//! Control follows showing (ADR 0019; #1310): what a session terminal
//! remembers of the Yield it owes for a session it stopped showing. Pure,
//! and kept in memory only. A monitor yields a session it stops showing,
//! and the terminal interface takes control of it afresh whenever it comes
//! to show it again (owner decisions, 2026-12-22). A consumer whose user did
//! not choose the session retakes it instead, by the control period held
//! when it was last shown (#1137, #1314), which is all that is remembered.
//! Nothing here applies to a connection that did not select
//! `yield-v1`: it keeps its control in the background, as before.
use super::{Acquiring, Declined, Request, Terminal};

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
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Yielding {
    /// The connection selected `yield-v1`, until it ends.
    offered: bool,
    /// The connection was granted control and has not yielded since: the
    /// session daemon counts it as an attachment, controlling or not.
    attached: bool,
    leaving: Leaving,
    /// The control period held as the session stopped being shown, or as
    /// its connection was lost, until it is used or control is asked for
    /// afresh. The session daemon judges a Retake by its period alone, so
    /// it outlives the connection.
    returning: Option<u64>,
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
            ..Self::default()
        };
    }

    /// Control is asked for afresh: there is nothing to take back.
    pub(super) fn asked(&mut self) {
        self.returning = None;
    }

    /// A grant arrived: whether it is held. One that comes before a Yield's
    /// answer is not, because the records come in the session daemon's
    /// order and that Yield ends it.
    pub(super) fn granted(&mut self) -> bool {
        let held = self.leaving == Leaving::No;
        self.attached |= held;
        held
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

    /// A request was answered, `refused` or not: a Yield is
    /// [answered](Self::answered), and no other request matters here.
    pub(super) fn settle(&mut self, request: &Request, refused: Option<&Declined>) {
        if *request == Request::Yield {
            self.answered(refused);
        }
    }

    /// The Yield submitted was answered: accepted, or `refused`. Accepted,
    /// the connection is no attachment any more. Refused for want of room,
    /// it waits. Refused otherwise it is given up. An answer that comes
    /// once the connection has ended says nothing of the next one.
    fn answered(&mut self, refused: Option<&Declined>) {
        if self.leaving == Leaving::No {
            return;
        }
        if refused.is_some_and(|declined| declined.full) {
            self.leaving = Leaving::Waiting;
            return;
        }
        self.leaving = Leaving::No;
        self.attached = false;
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
    /// The session is not shown (ADR 0019): the Yield its connection owes,
    /// once, while it selected `yield-v1` and is an attachment. Control
    /// held is over from this moment, before the Yield is answered, since
    /// no revocation follows a Yield: nothing more is asked under it and
    /// no view of it is kept. Nothing is known from here on of who
    /// controls the session, so its placeholder no longer says it is
    /// viewed elsewhere (#400).
    pub(crate) fn leave(&mut self) -> Option<Request> {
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

    /// The session stops being shown: [`Terminal::leave`], and the control
    /// period it was shown under is remembered for [`Terminal::back`].
    /// Control that was never held while it was shown, as a promotion
    /// gives, is not.
    pub(crate) fn hidden(&mut self) -> Option<Request> {
        self.remember();
        self.leave()
    }

    /// The session was shown until now: the control period held, if one
    /// is, is remembered for [`Terminal::back`].
    pub(crate) fn remember(&mut self) {
        let period = self.held.map(|held| held.authority.period);
        self.yielding.returning = period.or(self.yielding.returning);
    }

    /// The session is shown again without its user choosing it: the Retake
    /// of the control period remembered, once, awaited as an Acquire is.
    /// None while control is held or awaited, with nothing remembered, or
    /// on a connection without `yield-v1`.
    pub(crate) fn back(&mut self) -> Option<Request> {
        let without = self.control() == super::Control::NotControlling;
        let period = self
            .yielding
            .returning
            .take_if(|_| without && self.yielding.offered)?;
        self.acquiring = Acquiring::Awaited;
        self.error = None;
        Some(Request::Retake(period))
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
        assert_eq!(terminal.hidden(), Some(Request::Yield));
        assert_eq!(terminal.hidden(), None, "a Yield is under way");
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.back(), Some(Request::Retake(4)));
        assert_eq!(terminal.control(), Control::Acquiring);
        assert_eq!(terminal.back(), None, "once");

        control(&mut terminal, 9);
        answered(&mut terminal, Request::Retake(4), Ok(()));
        terminal.remember();
        assert_eq!(terminal.back(), None, "it is held");
        says(&mut terminal, Presentation::Ended);
        assert_eq!(terminal.back(), None, "the family is not selected");
        says(&mut terminal, Presentation::Yielding);
        terminal.error = Some("refused".to_owned());
        assert_eq!(terminal.back(), Some(Request::Retake(9)));
        assert_eq!(terminal.error, None);

        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, 4);
        terminal.hidden();
        answered(&mut terminal, Request::Yield, Ok(()));
        terminal.acquire();
        let failed = Declined {
            why: "no".to_owned(),
            full: false,
        };
        answered(&mut terminal, Request::Acquire, Err(failed));
        assert_eq!(terminal.back(), None, "asked for afresh since");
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
    /// answered: the Take control goes behind the Yield. A grant that
    /// comes before the Yield's answer is one the Yield ends, so it is not
    /// held; the grant after it is the Take control's.
    #[test]
    fn a_grant_before_the_yields_answer_is_not_held() {
        let mut terminal = left(4);
        assert_eq!(terminal.acquire(), Request::Acquire);
        grant(&mut terminal, 5);
        assert_eq!(terminal.control(), Control::Acquiring, "not held");
        assert_eq!(terminal.authority(), None);
        answered(&mut terminal, Request::Yield, Ok(()));
        control(&mut terminal, 6);
        assert_eq!(terminal.authority(), Some(authority(6)));
        assert_eq!(terminal.control(), Control::Controlling);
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
    /// none is submitted again and no error is shown.
    #[test]
    fn a_yield_refused_otherwise_is_given_up() {
        let mut terminal = left(4);
        answered(&mut terminal, Request::Yield, Err("refused".into()));
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.leave(), None);
        grant(&mut terminal, 6);
        assert_eq!(terminal.authority(), Some(authority(6)), "held again");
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
