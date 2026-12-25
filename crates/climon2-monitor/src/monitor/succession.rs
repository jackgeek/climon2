//! Who shows a session once its holder stops (#1369; #239, items 6 and 7;
//! #1137), and what a view gets that comes back to a session by itself.
//!
//! A consumer has one user. A view that the user left a session in may
//! have it back when the view that took it is done with it: the session
//! goes back to the view that held it most recently and still has it
//! selected ([`Monitor::pass_on`]). The monitor stays the one client of
//! the session, so nothing is asked of its session daemon for that but
//! the size of the view it goes back to: no control period begins, and a
//! session that another client controls is taken from nobody. Only when
//! no such view is left is the session shown no longer, and yielded (ADR
//! 0019).
//!
//! A view that comes back to a session by itself, with no choice of its
//! user's, takes it from no view either ([`Monitor::come_back`]): where
//! another view holds the session it shows the take control screen, and has no
//! claim to the session later, since it never held it. Where another view
//! held it since and let go of it, it shows the take control screen too: the views
//! share the monitor's control periods, so the session daemon alone cannot
//! tell that ([`Terminal::last_held`]). A view that was gone too long, so
//! that its holder parted, comes back as the same holder
//! ([`Monitor::rejoin`]).
//!
//! A view may be gone for a while and come back, as a web view whose
//! connection was lost is. Its consumer says so ([`Monitor::lapse`]), and
//! what the view had under way for its session ends there.
use super::*;

impl Monitor {
    /// The view of `from`, which held `id`, holds it no longer. While it is connected
    /// it goes back to the view that lost it most recently and still has
    /// it selected ([`Holders::heir`]), which holds it from now on as it
    /// stands: nothing is asked for it but that view's size, with the
    /// consumer's next report of sizes. With no such view nobody shows it:
    /// no view is said to have had it taken any more, and it is yielded
    /// ([`Monitor::hide`]).
    pub(super) fn pass_on(&mut self, from: HolderId, id: &SessionAt) {
        let heir = self.holders.heir(id).filter(|_| self.live(id));
        match heir {
            Some(heir) => self.hold(heir, id),
            None => {
                self.holders.left(id);
                self.hide(from, id);
            }
        }
    }

    /// `holder` comes to `id`, a session that another view holds or held
    /// since, without its user choosing it: by itself, or because its
    /// selection falls to it. It takes nothing from that view (#239, item
    /// 6; #1137).
    /// It lets go of the session it
    /// showed before, has `id` selected and shows the take control screen, until
    /// its user chooses the session or takes control. One that shows that
    /// already is not changed.
    pub(super) fn defer(&mut self, holder: HolderId, id: &SessionAt) {
        if !self.reads(holder, id) {
            self.let_go(holder);
            self.read(holder, id);
        }
    }

    /// The view of `holder` is gone, and may come back: its holder keeps
    /// its session, and what the view had under way for it ends as when
    /// another view takes the session (#1368). A paste under way is cut,
    /// in parts of its own or whole, and keys that waited for a
    /// restoration are forgotten: none of it is sent later, whether the
    /// view comes back or its holder parts. While the view is gone its
    /// consumer answers for the holder that nothing is painted, focused
    /// or placed, so the session takes no input and no size. No toast is
    /// for the view until it is there again ([`Monitor::rejoin`]), and then
    /// none that was raised before.
    pub fn lapse(&mut self, holder: HolderId) {
        self.toasts.part(holder);
        self.interrupt(holder);
    }

    /// What `holder` had under way for its session ends: a paste is cut,
    /// and keys that waited for a restoration are forgotten.
    pub(super) fn interrupt(&mut self, holder: HolderId) {
        self.cut(holder, None);
        let held = self.holds(holder).cloned();
        if let Some(terminal) = held.and_then(|id| self.terminals.get_mut(&id)) {
            terminal.forget_kept();
            terminal.paste_handed();
        }
    }
}

#[cfg(test)]
mod tests {
    //! Contract tests through the monitor's actions, as a consumer with
    //! several views asks them. Each expectation is written from #239
    //! (items 6 and 7), #1137, ADR 0019 and WSEL-04 and WSEL-05 of the web
    //! monitor acceptance documents.
    use super::*;
    use crate::{
        Canvas, Presence,
        monitor::{
            choosing::tests::{AT, discovered, granted, opens},
            showing::tests::{LARGE, SMALL, Two, Views, authority, now, two},
        },
        terminal::Revocation,
    };
    use climon2_core::protocol::TerminalSize;

    const MIDDLE: TerminalSize = TerminalSize { cols: 60, rows: 20 };

    /// What a view shows in its session's place: `content` for anything of
    /// the session, or what its take control screen says.
    fn shows(two: &Two, holder: HolderId) -> String {
        let rows = two.monitor.rows();
        let session = two.monitor.session_for(holder, &rows);
        let session = session.expect("a session is selected");
        match session.canvas {
            Canvas::TakeControlScreen(says) => format!("{says:?}, {}", session.control),
            _ => format!("content, {}", session.control),
        }
    }

    /// The requests that are no Focus and no Viewing, which follow the
    /// frame and not who holds a session.
    fn asked(two: &mut Two) -> Vec<(SessionAt, Request)> {
        let presented =
            |request: &Request| matches!(request, Request::Focus(..) | Request::Viewing(..));
        let asked = two.asked().into_iter();
        asked.filter(|(_, request)| !presented(request)).collect()
    }

    fn typed(bytes: &[u8]) -> Action {
        Action::Drive(Drive::Input(bytes.to_vec()))
    }

    /// A third view, of a size between the two.
    fn third(two: &mut Two) -> HolderId {
        let third = two.monitor.join(Returning::Retake);
        let holders = [two.holders[0], two.holders[1], third];
        two.views = Views::viewed(&holders, &[SMALL, LARGE, MIDDLE]);
        third
    }

    fn chooses(two: &mut Two, holder: HolderId, at: &SessionAt) {
        let choice = Action::Choose(Choice::Select(at.clone()));
        let events = two.monitor.act_for(holder, choice, now(), &two.views);
        assert_eq!(events, [Event::Selected]);
    }

    fn resizes(two: &mut Two) {
        let holder = two.holders[0];
        let resize = Action::Drive(Drive::Resize);
        two.monitor.act_for(holder, resize, now(), &two.views);
    }

    /// #239, item 6; #1137: a view comes back by itself to a session that
    /// another view holds. It takes nothing: it has the session selected
    /// and shows the take control screen, the session it showed before is yielded,
    /// and the view that holds the session is not changed. Nothing is
    /// asked of the session, and the consumer is told of no refusal.
    /// Coming back again changes nothing.
    #[test]
    fn a_view_that_comes_back_to_a_session_another_view_holds_shows_the_take_control_screen() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let [holder, back] = two.holders;
        for _ in 0..2 {
            assert_eq!(two.returns(1, &alpha), []);
            assert_eq!(two.selected(1), Some(&alpha));
            assert_eq!(shows(&two, back), "NotControlled, Not controlling");
            assert_eq!(shows(&two, holder), "content, Controlling");
            assert_eq!(two.monitor.authority_for(back), None);
            assert_eq!(two.monitor.authority_for(holder), Some(authority(4)));
        }
        assert_eq!(asked(&mut two), [(beta, Request::Yield)]);
        two.act(1, typed(b"late"));
        two.act(1, Action::Drive(Drive::Resize));
        two.frame();
        assert_eq!(asked(&mut two), [], "what it sends reaches no session");
        let taking = two.monitor.taking_for(holder, &two.views);
        let target = (alpha.clone(), authority(4));
        assert_eq!(taking.map(|taking| taking.target), Some(target));
    }

    /// A view that came back to a session without ever holding it has no
    /// claim to it: when its holder lets go, the session is yielded. Coming
    /// back by itself the view asks for nothing then either, though nobody
    /// holds the session: another view held it last (#1388; #239, item 6;
    /// WSEL-08). Its user takes control of it afresh.
    #[test]
    fn a_view_that_never_held_a_session_is_not_given_it() {
        for by_itself in [true, false] {
            let mut two = two(Returning::Retake);
            let [alpha, _] = two.showing();
            let gamma = discovered(&mut two.monitor, 3);
            let [holder, back] = two.holders;
            two.returns(1, &alpha);
            two.asked();
            chooses(&mut two, holder, &gamma);
            let yielded = (alpha.clone(), Request::Yield);
            assert_eq!(asked(&mut two), [yielded, (gamma, Request::Acquire)]);
            assert_eq!(shows(&two, back), "NotControlled, Not controlling");
            two.accepted(&alpha, Request::Yield);
            if by_itself {
                assert_eq!(two.returns(1, &alpha), []);
                assert_eq!(asked(&mut two), []);
                assert_eq!(shows(&two, back), "NotControlled, Not controlling");
            } else {
                chooses(&mut two, back, &alpha);
                assert_eq!(asked(&mut two), [(alpha, Request::Acquire)]);
            }
        }
    }

    /// WLOSS-10, WSEL-05 (#1388; #239, item 6): a view was gone too long,
    /// so its holder parted and its session was yielded. It is there again
    /// as the same holder, with nothing selected, and comes back to the
    /// session: that is retaken by the control period this view last held
    /// it in, since no view held it after that.
    #[test]
    fn a_view_that_is_there_again_takes_back_what_it_held_last() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let [gone, _] = two.holders;
        two.monitor.part(gone);
        two.accepted(&alpha, Request::Yield);
        assert_eq!(asked(&mut two), [(alpha.clone(), Request::Yield)]);
        two.monitor.rejoin(gone, Returning::Retake);
        assert_eq!(two.monitor.holders(), two.holders);
        assert_eq!(two.selected(0), None);
        assert_eq!(two.returns(0, &alpha), []);
        assert_eq!(asked(&mut two), [(alpha.clone(), Request::Retake(4))]);
        assert_eq!(two.selected(0), Some(&alpha));
        assert_eq!(two.selected(1), Some(&beta), "the other view stays");

        // One that never went is not changed by it.
        two.monitor.rejoin(gone, Returning::Retake);
        assert_eq!(two.selected(0), Some(&alpha));
    }

    /// The same when another view held the session meanwhile and let go of
    /// it, whether that view took it over within the control period or
    /// after it was yielded: the view that comes back shows the
    /// placeholder, and nothing is asked for. The view that held it last
    /// takes it back.
    #[test]
    fn a_view_that_is_there_again_takes_nothing_another_view_held_since() {
        for handed in [true, false] {
            let mut two = two(Returning::Retake);
            let [alpha, beta] = two.showing();
            let [gone, other] = two.holders;
            if handed {
                chooses(&mut two, other, &alpha);
                two.monitor.part(gone);
            } else {
                two.monitor.part(gone);
                two.accepted(&alpha, Request::Yield);
                chooses(&mut two, other, &alpha);
                two.controls(&alpha, 5, "taken");
            }
            chooses(&mut two, other, &beta);
            two.accepted(&alpha, Request::Yield);
            asked(&mut two);
            two.monitor.rejoin(gone, Returning::Retake);
            two.returns(0, &alpha);
            assert_eq!(asked(&mut two), [], "{handed}");
            assert_eq!(shows(&two, gone), "NotControlled, Not controlling");

            // It is in the way of nobody: the view that held the session
            // last takes it back.
            two.returns(1, &alpha);
            let period = if handed { 4 } else { 5 };
            let retake = (alpha, Request::Retake(period));
            assert!(asked(&mut two).contains(&retake), "{handed}");
        }
    }

    /// The same while the view that took it shows it still: the view that
    /// comes back has the session selected behind the take control screen, is
    /// refused nothing, and the other keeps it.
    #[test]
    fn a_view_that_is_there_again_leaves_a_session_to_the_view_that_shows_it() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        let [gone, other] = two.holders;
        two.monitor.part(gone);
        two.accepted(&alpha, Request::Yield);
        chooses(&mut two, other, &alpha);
        two.controls(&alpha, 5, "taken");
        asked(&mut two);
        two.monitor.rejoin(gone, Returning::Retake);
        assert_eq!(two.returns(0, &alpha), []);
        assert_eq!(asked(&mut two), []);
        assert_eq!(two.selected(0), Some(&alpha));
        assert_eq!(shows(&two, gone), "NotControlled, Not controlling");
        assert_eq!(two.monitor.holders.showing(&alpha), Some(other));
    }

    /// WSEL-08 (#1388): the session's connection was lost while the view
    /// held it, and then the view was gone too long. It comes back before
    /// the session does: it reads its history, and has it back as the
    /// session's next client opens. A view that did not hold it last does
    /// not, and neither does one that comes back while another view has it.
    #[test]
    fn a_view_that_is_there_again_before_its_session_has_it_back_with_it() {
        for (last, held) in [(true, false), (false, false), (true, true)] {
            let mut two = two(Returning::Retake);
            let [alpha, _] = two.showing();
            let [gone, other] = two.holders;
            two.monitor
                .report(&alpha, ClientEvent::Ended, AT, &two.views);
            two.monitor.part(gone);
            let back = if last { 0 } else { 1 };
            if last {
                two.monitor.rejoin(gone, Returning::Retake);
            }
            if held {
                chooses(&mut two, other, &alpha);
            }
            let of_alpha = |two: &mut Two| {
                let asked = asked(two).into_iter().filter(|(id, _)| *id == alpha);
                asked.map(|(_, request)| request).collect::<Vec<_>>()
            };
            two.returns(back, &alpha);
            assert_eq!(of_alpha(&mut two), [], "it is not connected");
            opens(&mut two.monitor, &alpha);
            let takes = last && !held;
            let expected = takes.then_some(Request::Retake(4));
            assert_eq!(
                of_alpha(&mut two),
                Vec::from_iter(expected),
                "{last} {held}"
            );
        }
    }

    /// #239, item 7; WSEL-04: a view's user chose the session that another
    /// view held, and then switches away from it. The session goes back
    /// to the view that lost it, in the control period this monitor has:
    /// it is not yielded, no control is asked for, and its size becomes
    /// that view's. That view shows it and drives it, at once.
    #[test]
    fn a_session_its_taker_switches_away_from_goes_back_to_the_view_that_lost_it() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let [first, taker] = two.holders;
        let held = authority(4);
        two.chooses(1, &alpha);
        two.accepted(&beta, Request::Yield);
        two.frame();
        two.asked();
        assert_eq!(shows(&two, first), "TakenOver, Not controlling");

        chooses(&mut two, taker, &beta);
        assert_eq!(
            asked(&mut two),
            [
                (beta, Request::Acquire),
                (alpha.clone(), Request::Resize(held, SMALL)),
            ]
        );
        assert_eq!(shows(&two, first), "content, Controlling");
        assert_eq!(
            two.monitor.authority_for(first),
            Some(held),
            "no new period"
        );
        two.frame();
        two.asked();
        two.act(0, typed(b"mine"));
        let input = Request::Input(held, b"mine".to_vec());
        assert_eq!(asked(&mut two), [(alpha, input)]);
    }

    /// The same when the view that took the session goes to a session
    /// that is not connected, and when it parts: then the size of the view
    /// the session goes back to is asked for with its consumer's next
    /// report of sizes.
    #[test]
    fn a_session_goes_back_when_its_taker_parts_or_reads_another() {
        for parts in [true, false] {
            let mut two = two(Returning::Retake);
            let [alpha, beta] = two.showing();
            let [first, taker] = two.holders;
            let gamma = discovered(&mut two.monitor, 3);
            two.monitor
                .report(&gamma, ClientEvent::Ended, AT, &two.views);
            let held = authority(4);
            two.chooses(1, &alpha);
            two.accepted(&beta, Request::Yield);
            two.asked();
            if parts {
                two.monitor.part(taker);
                assert_eq!(asked(&mut two), [], "nothing is yielded");
                resizes(&mut two);
            } else {
                chooses(&mut two, taker, &gamma);
            }
            assert_eq!(shows(&two, first), "content, Controlling");
            let resize = Request::Resize(held, SMALL);
            assert_eq!(asked(&mut two), [(alpha.clone(), resize)], "{parts}");
            assert_eq!(two.monitor.authority_for(first), Some(held));
        }
    }

    /// #239, item 7: of several views that held a session in turn, it goes
    /// back to the one that held it most recently and still has it
    /// selected, each time its holder lets go. The order follows who lost
    /// it last, whatever order they joined in, and a view that took it
    /// back is its holder, not in the order. With none left the session
    /// is yielded, once.
    #[test]
    fn of_several_views_the_one_that_held_it_most_recently_has_it_back() {
        let mut two = two(Returning::Retake);
        let alpha = discovered(&mut two.monitor, 1);
        let beta = discovered(&mut two.monitor, 2);
        let [first, second] = two.holders;
        let third = third(&mut two);
        two.chooses(0, &alpha);
        let held = two.controls(&alpha, 4, "shown");
        // The second takes it, the first takes it back, the third takes it.
        for holder in [second, first, third] {
            chooses(&mut two, holder, &alpha);
        }
        two.asked();
        assert_eq!(shows(&two, first), "TakenOver, Not controlling");
        assert_eq!(shows(&two, second), "TakenOver, Not controlling");

        two.monitor.part(third);
        assert_eq!(shows(&two, first), "content, Controlling");
        assert_eq!(shows(&two, second), "TakenOver, Not controlling");
        resizes(&mut two);
        let small = Request::Resize(held, SMALL);
        assert_eq!(asked(&mut two), [(alpha.clone(), small)]);

        chooses(&mut two, first, &beta);
        assert_eq!(shows(&two, second), "content, Controlling");
        let large = (alpha.clone(), Request::Resize(held, LARGE));
        assert_eq!(asked(&mut two), [(beta, Request::Acquire), large]);
        assert_eq!(two.monitor.authority_for(second), Some(held));

        two.monitor.part(second);
        assert_eq!(asked(&mut two), [(alpha, Request::Yield)]);
    }

    /// "Still has it selected": a view that lost a session and selected
    /// another since, one that parted, and one that joined since have no
    /// claim to it. Its holder's letting go yields it.
    #[test]
    fn a_view_that_selected_another_session_or_parted_has_no_claim() {
        for parted in [false, true] {
            let mut two = two(Returning::Retake);
            let [alpha, beta] = two.showing();
            let [first, taker] = two.holders;
            two.chooses(1, &alpha);
            two.accepted(&beta, Request::Yield);
            if parted {
                two.monitor.part(first);
                let joined = two.monitor.join(Returning::Retake);
                assert_ne!(joined, first, "no identity is used twice");
            } else {
                chooses(&mut two, first, &beta);
            }
            two.asked();
            two.monitor.part(taker);
            assert_eq!(asked(&mut two), [(alpha, Request::Yield)], "{parted}");
        }
    }

    /// A session that another client controls is taken from nobody by
    /// going back to a view: nothing is asked of its session daemon, and
    /// the view shows the take control screen. When that client leaves and the
    /// session daemon hands control back to this monitor, the view that
    /// holds the session shows it.
    #[test]
    fn a_session_another_client_controls_goes_back_with_nothing_asked() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let [first, taker] = two.holders;
        two.chooses(1, &alpha);
        two.accepted(&beta, Request::Yield);
        two.hears(&alpha, Presentation::Revoked(Revocation::Takeover));
        two.frame();
        two.asked();
        two.monitor.part(taker);
        resizes(&mut two);
        two.frame();
        assert_eq!(
            asked(&mut two),
            [],
            "neither a Yield nor a request for control"
        );
        assert_eq!(two.selected(0), Some(&alpha));
        assert_eq!(shows(&two, first), "TakenOver, Not controlling");
        assert_eq!(two.monitor.authority_for(first), None);

        let handed = two.controls(&alpha, 6, "handed back");
        assert_eq!(shows(&two, first), "content, Controlling");
        assert_eq!(two.monitor.authority_for(first), Some(handed));
        let asked = asked(&mut two);
        let resize = (alpha.clone(), Request::Resize(handed, SMALL));
        assert!(asked.contains(&resize), "{asked:?}");
        assert!(!asked.contains(&(alpha, Request::Acquire)), "{asked:?}");
    }

    /// Control that the session daemon gives this monitor by itself is
    /// kept only for a session that a view holds. Where the only views
    /// that have it selected show the take control screen for it, because they
    /// came back to it or lost it and its holder is gone, it is yielded at
    /// once, and they show the take control screen still.
    #[test]
    fn control_given_for_a_session_no_view_holds_is_yielded_at_once() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        let [holder, back] = two.holders;
        two.returns(1, &alpha);
        two.monitor.part(holder);
        two.accepted(&alpha, Request::Yield);
        two.asked();
        granted(&mut two.monitor, &alpha, 6);
        assert_eq!(asked(&mut two), [(alpha, Request::Yield)]);
        assert_eq!(shows(&two, back), "NotControlled, Not controlling");
    }

    /// A session that is not connected goes back to nobody: the views
    /// that have it selected read it on, and nothing is asked of it when
    /// it is connected again.
    #[test]
    fn a_session_that_is_not_connected_goes_back_to_nobody() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let [first, taker] = two.holders;
        two.chooses(1, &alpha);
        two.accepted(&beta, Request::Yield);
        two.monitor
            .report(&alpha, ClientEvent::Ended, AT, &two.views);
        two.asked();
        two.monitor.part(taker);
        assert_eq!(two.monitor.holds(first), None, "it reads it still");
        opens(&mut two.monitor, &alpha);
        resizes(&mut two);
        assert_eq!(asked(&mut two), []);
        assert_eq!(shows(&two, first), "NotControlled, Not controlling");
    }

    /// WSEL-04 (Y8): the view of a session is gone for a while. Keys that
    /// it typed over a change of size, and that waited for the session's
    /// restoration, are forgotten: they are not sent when the restoration
    /// is ready, neither while the view is gone nor once its holder parts.
    #[test]
    fn keys_that_waited_are_forgotten_when_their_view_is_gone() {
        for gone in [false, true] {
            let mut two = two(Returning::Retake);
            let [alpha, _] = two.showing();
            let again = Authority {
                restoration: 2,
                ..authority(4)
            };
            let geometry = climon2_vt::Geometry::for_host(SMALL.cols, SMALL.rows).unwrap();
            two.hears(&alpha, Presentation::Begin(again, geometry));
            two.act(0, typed(b"waits"));
            assert_eq!(asked(&mut two), [], "kept until the restoration is ready");
            if gone {
                two.monitor.lapse(two.holders[0]);
                two.views.views[0].presence.set(Presence::Covered);
            }
            two.hears(&alpha, Presentation::Display(b"again".to_vec()));
            two.hears(&alpha, Presentation::Complete);
            two.accepted(&alpha, Request::Ready(again));
            two.frame();
            let input = (alpha.clone(), Request::Input(again, b"waits".to_vec()));
            let asked_now = asked(&mut two);
            assert_eq!(asked_now.contains(&input), !gone, "{gone}: {asked_now:?}");
            two.monitor.part(two.holders[0]);
            assert_eq!(asked(&mut two), [(alpha, Request::Yield)], "{gone}");
        }
    }

    /// The rest of a whole paste, which waits in its session's terminal
    /// (#1376), is dropped when its view is gone: the part that went is
    /// answered and nothing follows it, and an application with bracketed
    /// paste on is given the end of the paste once. Nobody is told that
    /// input was not sent: there is no view to tell.
    #[test]
    fn the_rest_of_a_whole_paste_is_dropped_when_its_view_is_gone() {
        for bracketed in [true, false] {
            let mut two = two(Returning::Retake);
            let [alpha, _] = two.showing();
            let held = authority(4);
            if bracketed {
                two.hears(&alpha, Presentation::Display(b"\x1b[?2004h".to_vec()));
            }
            two.frame();
            two.asked();
            let whole = Action::Drive(Drive::PasteWhole(vec![b'p'; 65_537]));
            assert_eq!(two.act(0, whole), []);
            assert_eq!(asked(&mut two).len(), 1, "its first part");

            two.monitor.lapse(two.holders[0]);
            two.views.views[0].presence.set(Presence::Covered);
            let part = crate::terminal::Paste {
                bracketed,
                starts: true,
                bytes: Vec::new(),
                ends: false,
            };
            two.accepted(&alpha, Request::Paste(held, part));
            let mut said = two.frame();
            // Read before the step, which takes in what the supervisor
            // answered so far, and after it.
            let mut sent = asked(&mut two);
            said.extend(two.monitor.step(&System, &two.views));
            sent.extend(asked(&mut two));
            let sent: Vec<_> = sent.into_iter().map(|(_, sent)| sent).collect();
            let end = Request::Paste(held, crate::terminal::Paste::end());
            match bracketed {
                true => assert_eq!(sent, [end]),
                false => assert_eq!(sent, []),
            }
            assert!(
                !said.contains(&Event::Unsent(alpha)),
                "{bracketed}: {said:?}"
            );
        }
    }

    /// A paste that its view sends in parts is cut when the view is gone:
    /// what is left of it reaches no session, also once the view is back,
    /// and the application is given the end of a bracketed paste once.
    #[test]
    fn a_paste_in_parts_is_cut_when_its_view_is_gone() {
        let pasted = |bytes: &[u8], starts, ends| {
            Action::Drive(Drive::Paste(Part {
                starts,
                bytes: bytes.to_vec(),
                ends,
            }))
        };
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        let held = authority(4);
        two.hears(&alpha, Presentation::Display(b"\x1b[?2004h".to_vec()));
        two.frame();
        two.asked();
        two.act(0, pasted(b"first", true, false));
        assert_eq!(asked(&mut two).len(), 1);
        two.monitor.lapse(two.holders[0]);
        two.act(0, pasted(b"rest", false, true));
        two.frame();
        let sent: Vec<_> = asked(&mut two).into_iter().map(|(_, sent)| sent).collect();
        assert_eq!(sent, [Request::Paste(held, crate::terminal::Paste::end())]);
    }

    /// A view that is gone holds no session and has nothing under way:
    /// saying so of it, and of a holder that parted, changes nothing.
    #[test]
    fn a_view_with_no_session_lapses_with_no_effect() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let [first, second] = two.holders;
        two.chooses(1, &alpha);
        two.accepted(&beta, Request::Yield);
        two.asked();
        two.act(1, typed(b"kept"));
        two.asked();
        // The first view only reads the session now: what its holder has
        // under way is not this view's to end.
        let again = Authority {
            restoration: 2,
            ..authority(4)
        };
        let geometry = climon2_vt::Geometry::for_host(LARGE.cols, LARGE.rows).unwrap();
        two.hears(&alpha, Presentation::Begin(again, geometry));
        two.act(1, typed(b"waits"));
        two.monitor.lapse(first);
        two.monitor.part(first);
        two.monitor.lapse(first);
        two.hears(&alpha, Presentation::Display(b"again".to_vec()));
        two.hears(&alpha, Presentation::Complete);
        two.accepted(&alpha, Request::Ready(again));
        two.frame();
        let input = (alpha, Request::Input(again, b"waits".to_vec()));
        let asked = asked(&mut two);
        assert!(asked.contains(&input), "{asked:?}");
        assert_eq!(two.monitor.holders(), [second]);
    }
}
