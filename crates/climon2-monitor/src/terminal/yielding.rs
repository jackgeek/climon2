//! Control follows showing (ADR 0019; #1310): what a session terminal
//! remembers of the Yield it owes for a session it stopped showing. Pure,
//! and kept in memory only. A monitor yields a session it stops showing,
//! and takes control of it afresh whenever it comes to show it again
//! (owner decisions, 2026-12-22), so nothing of the control it yielded is
//! remembered. Nothing here applies to a connection that did not select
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
}

impl Yielding {
    /// The connection opened with `yield-v1` selected.
    pub(super) fn offered(&mut self) {
        self.offered = true;
    }

    /// The connection ended, and its attachment and any Yield with it.
    pub(super) fn ended(&mut self) {
        *self = Self::default();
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
