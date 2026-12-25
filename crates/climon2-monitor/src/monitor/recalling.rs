//! What a monitor remembers of control for the monitor that takes its
//! place (ADR 0019; resolution #915, item 9; #238, item 13). A web monitor
//! that restarts in place for an upgrade yields every session and passes on
//! the control period each was last shown under. The monitor that takes its
//! place is told them, and retakes a session by its period when a view
//! comes back to it by itself: the session daemon grants that only if
//! nobody controlled the session since.
//!
//! Only periods cross: nothing a session showed, and nothing of who showed
//! it. They are kept in memory only, as every period a monitor remembers is
//! ([`crate::terminal`], `yielding`).
use super::*;

impl Monitor {
    /// The control period each session was last shown under, of the
    /// sessions that are shown no longer: what a monitor that takes this
    /// one's place retakes by.
    pub fn remembered(&self) -> Vec<(SessionAt, u64)> {
        let remembered = |(id, terminal): (&SessionAt, &Terminal)| {
            terminal.remembered().map(|period| (id.clone(), period))
        };
        self.terminals.iter().filter_map(remembered).collect()
    }

    /// The monitor that this one took the place of last showed `id` under
    /// `period`. A view that comes back to `id` by itself retakes it by
    /// that period, once, whichever view it is: the views of that monitor
    /// are gone with it. The monitor is told so before it shows `id`.
    pub fn recall(&mut self, id: &SessionAt, period: u64) {
        self.terminal(id).recall(period);
    }

    /// Whether a Yield is still to be answered, or to go: until then the
    /// session daemon counts this monitor as the controller of that
    /// session, and a monitor that left would be succeeded as one. A
    /// consumer that gives up every session before it stops steps on until
    /// there is none, for as long as it chooses.
    pub fn yielding(&self) -> bool {
        self.terminals.values().any(Terminal::yields)
    }
}

#[cfg(test)]
mod tests {
    //! Contract tests through the monitor's actions, as a consumer with
    //! several views asks them. Each expectation is written from ADR 0019
    //! and resolutions #915 (items 7 and 9) and #238 (items 12 and 13).
    use super::*;
    use crate::monitor::{
        choosing::tests::{discovered, opens_for, starting},
        showing::tests::{Two, two},
    };
    use climon2_embed::instance::Declined;

    /// The requests for control that were asked.
    fn asked(two: &mut Two) -> Vec<(SessionAt, Request)> {
        let control = |request: &Request| {
            matches!(
                request,
                Request::Acquire | Request::Yield | Request::Retake(_)
            )
        };
        let asked = two.asked().into_iter();
        asked.filter(|(_, request)| control(request)).collect()
    }

    /// Y9: a monitor whose views all part yields every session it shows,
    /// and remembers the period each was shown under. Until each Yield is
    /// answered one is still to be answered. A session that it never
    /// controlled while it showed it is not remembered.
    #[test]
    fn a_monitor_whose_views_part_remembers_each_period_it_showed_a_session_under() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let gamma = discovered(&mut two.monitor, 3);
        assert_eq!(two.monitor.remembered(), [], "both are shown");
        assert!(!two.monitor.yielding());
        for holder in two.monitor.holders() {
            two.monitor.part(holder);
        }
        let yields = [alpha.clone(), beta.clone()].map(|at| (at, Request::Yield));
        assert_eq!(asked(&mut two), yields);
        assert!(two.monitor.yielding());
        two.accepted(&alpha, Request::Yield);
        assert!(two.monitor.yielding(), "one is not answered");
        two.accepted(&beta, Request::Yield);
        assert!(!two.monitor.yielding());
        let remembered = [(alpha, 4), (beta, 9)];
        assert_eq!(two.monitor.remembered(), remembered);
        assert!(!two.monitor.remembered().iter().any(|(at, _)| *at == gamma));
    }

    /// A Yield that found no room is still to go, and one that was
    /// refused for good is not waited for.
    #[test]
    fn a_yield_that_waits_for_room_is_still_to_go() {
        for (full, waits) in [(true, true), (false, false)] {
            let mut two = two(Returning::Retake);
            let [alpha, _] = two.showing();
            two.monitor.part(two.holders[0]);
            let declined = Declined {
                full,
                ..Declined::rejected("no".to_owned())
            };
            let answer = Presentation::Answered(Request::Yield, Err(declined));
            two.hears(&alpha, answer);
            assert_eq!(two.monitor.yielding(), waits, "full: {full}");
        }
    }

    /// PS13, Y7: the monitor that takes another's place is told the period
    /// that one showed a session under. The first view that comes back to
    /// the session by itself retakes it by that period, and holds it. No
    /// other view is given it, and once it was declined nobody asks again.
    #[test]
    fn a_recalled_period_is_retaken_by_the_first_view_that_comes_back() {
        let mut two = two(Returning::Retake);
        let alpha = discovered(&mut two.monitor, 1);
        two.monitor.recall(&alpha, 4);
        assert_eq!(two.monitor.remembered(), [(alpha.clone(), 4)]);
        assert_eq!(asked(&mut two), [], "nothing is asked until it is shown");

        assert_eq!(two.returns(1, &alpha), []);
        assert_eq!(asked(&mut two), [(alpha.clone(), Request::Retake(4))]);
        assert_eq!(two.selected(1), Some(&alpha));
        assert_eq!(two.monitor.control(&alpha), Control::Acquiring);
        two.returns(0, &alpha);
        assert_eq!(asked(&mut two), [], "another view takes nothing");

        let declined = Err(Declined::rejected("controlled since".to_owned()));
        two.hears(&alpha, Presentation::Answered(Request::Retake(4), declined));
        assert_eq!(two.monitor.control(&alpha), Control::NotControlling);
        two.monitor.part(two.holders[1]);
        two.returns(0, &alpha);
        assert_eq!(asked(&mut two), [], "once");
        assert_eq!(two.monitor.remembered(), []);
    }

    /// A session whose client has not opened yet when a view comes back to
    /// it is retaken by the period recalled as its client opens.
    #[test]
    fn a_recalled_session_that_is_not_connected_yet_is_retaken_as_its_client_opens() {
        let mut two = two(Returning::Retake);
        let alpha = starting(&mut two.monitor, 1);
        two.monitor.recall(&alpha, 7);
        two.returns(0, &alpha);
        assert_eq!(asked(&mut two), []);
        assert_eq!(two.selected(0), Some(&alpha));
        opens_for(&mut two.monitor, &alpha, &two.views);
        assert_eq!(asked(&mut two), [(alpha, Request::Retake(7))]);
    }

    /// A choice of the user's takes a recalled session afresh, as it takes
    /// any, and leaves no period to retake by.
    #[test]
    fn a_choice_takes_a_recalled_session_afresh() {
        let mut two = two(Returning::Retake);
        let alpha = discovered(&mut two.monitor, 1);
        two.monitor.recall(&alpha, 4);
        two.chooses(0, &alpha);
        assert_eq!(asked(&mut two), [(alpha.clone(), Request::Acquire)]);
        assert_eq!(two.monitor.remembered(), []);
    }
}
