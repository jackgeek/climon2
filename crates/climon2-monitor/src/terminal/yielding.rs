//! Control follows showing (ADR 0019; #1310): what a session terminal
//! remembers of the session it stopped showing. Pure, and kept in memory
//! only. A monitor yields a session it stops showing, and on showing it
//! again retakes it by the control period it held, which the session daemon
//! grants only if nobody controlled the session since. Nothing here
//! applies to a connection that did not select `yield-v1`: it keeps its
//! control in the background, as before.
use super::{Acquiring, Declined, Request, Terminal};

/// What showing the session again does.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Return {
    /// The monitor never yielded it: it is taken as an explicit choice
    /// takes it.
    #[default]
    Fresh,
    /// The monitor yielded it while it showed it under this control
    /// period: it is retaken by that period.
    Period(u64),
    /// The monitor yielded it and has nothing to retake: it was granted
    /// control it had not asked for, another client had taken it, or its
    /// Retake was already used. It stays uncontrolled until its user takes
    /// control.
    Nothing,
}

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
    returning: Return,
    /// How many requests for control the monitor's user made that are not
    /// answered: a grant that comes meanwhile is one they asked for.
    asked: u32,
}

impl Yielding {
    /// The connection opened with `yield-v1` selected.
    pub(super) fn offered(&mut self) {
        self.offered = true;
    }

    /// The connection ended, and its attachment and any Yield with it. What
    /// to retake is kept: the session daemon judges a Retake by its period
    /// alone, on any connection.
    pub(super) fn ended(&mut self) {
        *self = Self {
            returning: self.returning,
            ..Self::default()
        };
    }

    /// The monitor asked for control, as its user chose.
    pub(super) fn asked(&mut self) {
        self.asked = self.asked.saturating_add(1);
    }

    /// A request was answered, `refused` or not: a request for control is
    /// no longer awaited, and a Yield is [answered](Self::answered).
    pub(super) fn settle(&mut self, request: &Request, refused: Option<&Declined>) {
        match request {
            Request::Acquire | Request::Retake(_) => self.asked = self.asked.saturating_sub(1),
            Request::Yield => self.answered(refused),
            _ => {}
        }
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
    /// command has not ended (`over`). Control `held` under a period is
    /// retaken later only if the session was `shown` until now, or the
    /// grant answers a request the monitor's user made and came after they
    /// had looked away. Control nobody asked for, as a promotion gives, is
    /// never retaken.
    pub(super) fn leave(&mut self, shown: bool, held: Option<u64>, over: bool) -> bool {
        let owed = self.owing() && !over;
        if owed {
            let wanted = shown || self.asked > 0;
            self.leaving = Leaving::Submitted;
            self.returning = held
                .filter(|_| wanted)
                .map_or(Return::Nothing, Return::Period);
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
    /// it waits. Refused otherwise it is given up, and nothing is retaken
    /// for it. An answer that comes once the connection has ended says
    /// nothing of the next one.
    fn answered(&mut self, refused: Option<&Declined>) {
        if self.leaving == Leaving::No {
            return;
        }
        if refused.is_some_and(|declined| declined.full) {
            self.leaving = Leaving::Waiting;
            return;
        }
        if refused.is_some() {
            self.returning = Return::Nothing;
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

    /// The session is shown again: what that does. A period is retaken
    /// once.
    pub(super) fn back(&mut self) -> Return {
        let returning = self.returning;
        if matches!(returning, Return::Period(_)) {
            self.returning = Return::Nothing;
        }
        returning
    }
}

impl Terminal {
    /// The session is shown again (ADR 0019): the request that brings its
    /// control back, awaited as an Acquire is. A session the monitor
    /// yielded is retaken by the period it held, which the session daemon
    /// declines if anyone controlled it since; one it has nothing to retake
    /// of asks for nothing, and stays uncontrolled until its user takes
    /// control. One it never yielded is acquired.
    pub(crate) fn back(&mut self) -> Option<Request> {
        match self.yielding.back() {
            Return::Fresh => Some(self.acquire()),
            Return::Period(period) => {
                self.acquire();
                Some(Request::Retake(period))
            }
            Return::Nothing => None,
        }
    }

    /// The session is not shown (ADR 0019): the Yield its connection owes,
    /// once, while it selected `yield-v1` and is an attachment. Control
    /// held is over from this moment, before the Yield is answered, since
    /// no revocation follows a Yield: nothing more is asked under it and
    /// no view of it is kept. It is retaken later only if it was held
    /// while the session was `shown` until now. Nothing is known from here
    /// on of who controls the session, so its placeholder no longer says
    /// it is viewed elsewhere (#400).
    pub(crate) fn leave(&mut self, shown: bool) -> Option<Request> {
        let period = self.held.map(|held| held.authority.period);
        let over = self.finished.is_some();
        self.yielding.leave(shown, period, over).then(|| {
            self.held = None;
            self.acquiring = Acquiring::No;
            self.taken = false;
            if let Some(model) = self.model.as_mut() {
                model.discard();
            }
            Request::Yield
        })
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
        assert_eq!(terminal.leave(true), Some(Request::Yield));
        terminal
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
        assert_eq!(terminal.leave(true), None, "one Yield is owed");
        assert_eq!(terminal.leave(false), None);
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.leave(true), None, "it is no attachment any more");
        assert_eq!(terminal.error(), None);
    }

    /// CTL-02 (pure supplement): shown again, the session is retaken by the
    /// period held when it was yielded, once. The Retake is awaited as an
    /// Acquire is; its grant is held, and the next yield names the new
    /// period.
    #[test]
    fn a_yielded_session_shown_again_is_retaken_by_the_period_it_held() {
        let mut terminal = left(4);
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.back(), Some(Request::Retake(4)));
        assert_eq!(terminal.control(), Control::Acquiring);
        control(&mut terminal, 5);
        answered(&mut terminal, Request::Retake(4), Ok(()));
        assert_eq!(terminal.control(), Control::Controlling);
        assert_eq!(terminal.leave(true), Some(Request::Yield));
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.back(), Some(Request::Retake(5)));
        assert_eq!(terminal.back(), None, "a period is retaken once");
    }

    /// CTL-09 (pure supplement): a Retake that is declined, or fails, leaves
    /// the session uncontrolled with no error shown, and nothing more is
    /// retaken: showing it again asks for nothing until its user takes
    /// control.
    #[test]
    fn a_declined_retake_leaves_the_session_uncontrolled() {
        let mut terminal = left(4);
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.back(), Some(Request::Retake(4)));
        answered(&mut terminal, Request::Retake(4), Err("declined".into()));
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.leave(true), None, "a decline attaches nothing");
        assert_eq!(terminal.back(), None);
        assert_eq!(terminal.acquire(), Request::Acquire);
        control(&mut terminal, 9);
        assert_eq!(terminal.control(), Control::Controlling);
    }

    /// CTL-02 (pure supplement), a switch away and back before the Yield is
    /// answered: the Retake goes behind the Yield. A grant that comes
    /// before the Yield's answer is one the Yield ends, so it is not held;
    /// the grant after it is the Retake's.
    #[test]
    fn a_grant_before_the_yields_answer_is_not_held() {
        let mut terminal = left(4);
        assert_eq!(terminal.back(), Some(Request::Retake(4)));
        grant(&mut terminal, 5);
        assert_eq!(terminal.control(), Control::Acquiring, "not held");
        assert_eq!(terminal.authority(), None);
        answered(&mut terminal, Request::Yield, Ok(()));
        control(&mut terminal, 6);
        assert_eq!(terminal.authority(), Some(authority(6)));
        assert_eq!(terminal.control(), Control::Controlling);
    }

    /// CTL-04 (pure supplement): control granted for a session the monitor
    /// is not showing is yielded at once, and that yield gives nothing to
    /// retake.
    #[test]
    fn control_granted_while_not_shown_is_yielded_with_nothing_to_retake() {
        let mut terminal = yielding();
        assert_eq!(terminal.leave(false), None, "never an attachment");
        grant(&mut terminal, 4);
        assert_eq!(terminal.leave(false), Some(Request::Yield));
        assert_eq!(terminal.control(), Control::NotControlling);
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.back(), None);
    }

    /// CTL-02 (pure supplement): a monitor whose control another client
    /// took is still an attachment, so it yields the session it stops
    /// showing, and has nothing to retake.
    #[test]
    fn a_revoked_session_no_longer_shown_is_yielded_with_nothing_to_retake() {
        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, 4);
        says(
            &mut terminal,
            Presentation::Revoked(super::super::Revocation::Takeover),
        );
        assert!(terminal.taken_over());
        assert_eq!(terminal.leave(true), Some(Request::Yield));
        assert!(!terminal.taken_over(), "who controls it now is not known");
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.back(), None);
    }

    /// A session the monitor never yielded is taken as an explicit choice
    /// takes it, and an Acquire still awaited when it is no longer shown
    /// owes no Yield: its grant does, when it comes. That grant is one the
    /// user asked for, so its period is retaken, as is the period of a
    /// Retake granted after the user looked away again.
    #[test]
    fn a_grant_asked_for_that_comes_after_looking_away_is_retaken() {
        let mut terminal = yielding();
        assert_eq!(terminal.back(), Some(Request::Acquire));
        assert_eq!(terminal.leave(true), None);
        assert_eq!(terminal.back(), Some(Request::Acquire));
        grant(&mut terminal, 4);
        assert_eq!(terminal.leave(false), Some(Request::Yield));
        answered(&mut terminal, Request::Acquire, Ok(()));
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.back(), Some(Request::Retake(4)));
        answered(&mut terminal, Request::Acquire, Ok(()));
        grant(&mut terminal, 5);
        assert_eq!(terminal.leave(false), Some(Request::Yield));
        answered(&mut terminal, Request::Retake(4), Ok(()));
        answered(&mut terminal, Request::Yield, Ok(()));
        assert_eq!(terminal.back(), Some(Request::Retake(5)));
    }

    /// Once every request for control is answered, a grant that comes
    /// while the session is not shown is one nobody asked for: nothing of
    /// it is retaken.
    #[test]
    fn a_grant_after_every_request_was_answered_is_not_retaken() {
        let mut terminal = yielding();
        terminal.acquire();
        answered(&mut terminal, Request::Acquire, Err("refused".into()));
        answered(&mut terminal, Request::Acquire, Err("late".into()));
        grant(&mut terminal, 4);
        assert_eq!(terminal.leave(false), Some(Request::Yield));
        assert_eq!(terminal.back(), None);
    }

    /// CTL-10 (pure supplement): a connection that did not select
    /// `yield-v1` yields nothing: control stays in the background, and
    /// showing the session again acquires it, as before.
    #[test]
    fn without_the_family_control_is_kept_and_nothing_is_yielded() {
        let mut terminal = Terminal::new(LIMITS);
        terminal.acquire();
        control(&mut terminal, 4);
        assert_eq!(terminal.leave(true), None);
        assert_eq!(terminal.leave(false), None);
        assert_eq!(terminal.control(), Control::Controlling);
        assert_eq!(terminal.authority(), Some(authority(4)));
        assert_eq!(terminal.back(), Some(Request::Acquire));
    }

    /// A Yield refused for want of room goes again once an answer frees
    /// some, and only once; until then no grant is held.
    #[test]
    fn a_yield_refused_for_want_of_room_goes_once_an_answer_frees_some() {
        let full = || Declined::full("no room".to_owned());
        let mut terminal = left(4);
        answered(&mut terminal, Request::Yield, Err(full()));
        assert_eq!(terminal.leave(true), None);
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
        assert_eq!(terminal.back(), Some(Request::Retake(4)));
    }

    /// A Yield refused for any other reason is given up: nothing is held,
    /// none is submitted again, no error is shown and nothing is retaken.
    #[test]
    fn a_yield_refused_otherwise_is_given_up_with_nothing_to_retake() {
        let mut terminal = left(4);
        answered(&mut terminal, Request::Yield, Err("refused".into()));
        assert_eq!(terminal.control(), Control::NotControlling);
        assert_eq!(terminal.error(), None);
        assert_eq!(terminal.leave(false), None);
        assert_eq!(terminal.back(), None);
    }

    /// The link or daemon ending in between: the connection's end ends its
    /// attachment and its Yield, so the next connection owes none and holds
    /// its grants, and a late answer changes nothing. The period is still
    /// retaken, by the next connection.
    #[test]
    fn the_end_of_the_connection_ends_its_yield_and_keeps_the_period() {
        let mut terminal = left(4);
        says(&mut terminal, Presentation::Ended);
        assert_eq!(terminal.leave(true), None);
        says(&mut terminal, Presentation::Yielding);
        assert_eq!(terminal.leave(true), None, "no attachment yet");
        grant(&mut terminal, 7);
        assert_eq!(terminal.authority(), Some(authority(7)));
        answered(&mut terminal, Request::Yield, Err("closed".into()));
        assert_eq!(
            terminal.leave(false),
            Some(Request::Yield),
            "still attached"
        );

        let mut terminal = left(4);
        says(&mut terminal, Presentation::Ended);
        answered(&mut terminal, Request::Yield, Err("closed".into()));
        assert_eq!(terminal.back(), Some(Request::Retake(4)));
        says(&mut terminal, Presentation::Ended);
        assert_eq!(terminal.control(), Control::NotControlling);
    }

    /// A connection without the family, after one with it, yields nothing.
    #[test]
    fn the_family_is_selected_per_connection() {
        let mut terminal = left(4);
        says(&mut terminal, Presentation::Ended);
        grant(&mut terminal, 7);
        assert_eq!(terminal.leave(true), None);
        assert_eq!(terminal.authority(), Some(authority(7)));
    }

    /// A session that ended is not yielded: its frozen view stays.
    #[test]
    fn a_session_whose_command_ended_is_not_yielded() {
        let mut terminal = yielding();
        terminal.acquire();
        control(&mut terminal, 4);
        says(&mut terminal, Presentation::Final);
        assert_eq!(terminal.leave(true), None);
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
        assert_eq!(terminal.leave(true), Some(Request::Yield));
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
        assert_eq!(terminal.leave(true), Some(Request::Yield));
        says(&mut terminal, Presentation::Display(b"late".to_vec()));
        assert_eq!(terminal.take_live(), None);
        assert!(terminal.view().is_none());
    }
}
