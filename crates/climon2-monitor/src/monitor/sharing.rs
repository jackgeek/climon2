//! A session passes from one view to another (#1368; #239, items 3, 4, 8
//! and 9; #1137). A consumer has one user, so a choice its user makes in a
//! view says where the user is: that view shows the session from then on,
//! and the view that showed it shows the take control screen, with nothing of the
//! session.
//!
//! Only what the user does on purpose takes a session from another view:
//! choosing it, the attention jump, taking control, and opening a view
//! that goes to it ([`Monitor::take`]). That last one takes it from no
//! other client ([`Monitor::reopen`]). An automatic return, a selection
//! that falls to it ([`Monitor::fall`]) and initial selection never do
//! ([`Monitor::show`]).
//!
//! The monitor stays one client of the session. So a session it controls
//! already is asked for nothing but the new view's size: no control period
//! begins. One it does not control is taken as any choice takes it.
use super::*;

impl Monitor {
    /// `holder` comes to show `id` because its user chose it. A connected
    /// session that another view holds is taken from that view
    /// ([`Monitor::hand`]). Any other is shown as [`Monitor::show`] has
    /// it. False when it was refused: `holder` has parted.
    pub(super) fn take(&mut self, holder: HolderId, id: &SessionAt) -> bool {
        match self.held_elsewhere(holder, id) {
            Some(from) => {
                self.hand(from, holder, id);
                true
            }
            None => self.show(holder, id),
        }
    }

    /// The view that `holder`, another one, would take `id` from by a
    /// choice: the one that holds it, while it is connected.
    pub(super) fn held_elsewhere(&self, holder: HolderId, id: &SessionAt) -> Option<HolderId> {
        let from = self.holders.showing(id).filter(|from| *from != holder)?;
        let takes = self.live(id) && self.holders.get(holder).is_some();
        takes.then_some(from)
    }

    /// `id` passes from the view `from` to the view `to`. `from` keeps it
    /// selected and only reads it from now on, which shows the take control screen
    /// while it is connected: none of its focus, size or input is the
    /// session's any more. A paste it had under way is cut, in parts of
    /// its own or whole, and keys of its that waited for a restoration are
    /// forgotten. The session is not
    /// yielded, since it is still shown. `to` lets go of the session it
    /// showed before.
    fn hand(&mut self, from: HolderId, to: HolderId, id: &SessionAt) {
        self.interrupt(from);
        self.holders.lose(from);
        self.let_go(to);
        self.hold(to, id);
    }

    /// Control of `id` for a view that came to show it by its user's
    /// choice, and took it from another view or not (`handed`). Taken from
    /// a view of this monitor's, which controls it or has asked to, it is
    /// asked for nothing but its size: no control period begins (#239,
    /// item 8). Otherwise control is taken afresh, whoever has it.
    pub(super) fn control_chosen(&mut self, id: &SessionAt, handed: bool, consumer: &dyn Consumer) {
        if handed && self.control(id) != Control::NotControlling {
            self.resize(consumer);
        } else {
            self.acquire(id, consumer);
        }
    }

    /// Whether the session `id`, which `holder` selected, shows `holder`
    /// the take control screen: it is connected, and this monitor does not control
    /// it or another view holds it.
    pub(super) fn takes_control_for(&self, holder: HolderId, id: &SessionAt) -> bool {
        let uncontrolled = self.control(id) == Control::NotControlling;
        self.live(id) && (uncontrolled || self.reads(holder, id))
    }
}

#[cfg(test)]
mod tests {
    //! Contract tests of the arbitration between views (#1368), through
    //! the monitor's actions, as a consumer with two views asks them. Each
    //! expectation is written from #239 (items 3, 4, 8 and 9), #1137 and
    //! WSEL-01 and WSEL-09 of the web monitor acceptance documents.
    use super::*;
    use crate::{
        Canvas, Presence,
        command::{Context, LibraryCommand},
        monitor::{
            choosing::tests::discovered,
            showing::tests::{LARGE, SMALL, Two, authority, two},
        },
        terminal::Revocation,
    };

    /// What a view shows in its session's place: `content` for anything of
    /// the session, or what its take control screen says.
    fn shows(two: &Two, view: usize) -> String {
        let rows = two.monitor.rows();
        let session = two.monitor.session_for(two.holders[view], &rows);
        let session = session.expect("a session is selected");
        match session.canvas {
            Canvas::TakeControlScreen(says) => format!("{says:?}, {}", session.control),
            _ => format!("content, {}", session.control),
        }
    }

    fn typed(bytes: &[u8]) -> Action {
        Action::Drive(Drive::Input(bytes.to_vec()))
    }

    fn pasted(bytes: &[u8], starts: bool, ends: bool) -> Action {
        Action::Drive(Drive::Paste(Part {
            starts,
            bytes: bytes.to_vec(),
            ends,
        }))
    }

    const TAKE: Action = Action::Drive(Drive::TakeControl);

    /// The requests that are no Focus and no Viewing, which follow the
    /// frame and not the choice.
    fn asked(two: &mut Two) -> Vec<(SessionAt, Request)> {
        let presented =
            |request: &Request| matches!(request, Request::Focus(..) | Request::Viewing(..));
        let asked = two.asked().into_iter();
        asked.filter(|(_, request)| !presented(request)).collect()
    }

    /// WSEL-01 (H3, H4, H8): a view's user chooses the session another
    /// view holds. It is taken at once: no Take control is sent and no
    /// control period begins, the size becomes the new view's, and the
    /// view that lost it shows the take control screen with nothing of the
    /// session. Its own session is yielded as ever.
    #[test]
    fn a_choice_takes_the_session_from_the_view_that_holds_it() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let held = authority(4);
        assert_eq!(two.chooses(1, &alpha), [Event::Selected]);
        assert_eq!(
            asked(&mut two),
            [
                (beta, Request::Yield),
                (alpha.clone(), Request::Resize(held, LARGE)),
            ]
        );
        assert_eq!(two.selected(0), Some(&alpha), "it stays selected");
        assert_eq!(two.selected(1), Some(&alpha));
        let [loser, taker] = two.holders;
        assert_eq!(two.monitor.authority_for(loser), None);
        assert_eq!(
            two.monitor.authority_for(taker),
            Some(held),
            "no new period"
        );
        assert_eq!(shows(&two, 0), "TakenOver, Not controlling");
        assert_eq!(shows(&two, 1), "content, Controlling");
        assert!(two.monitor.taking_for(loser, &two.views).is_none());
        assert!(two.monitor.typing_for(loser, &two.views).is_none());
        let taking = two.monitor.taking_for(taker, &two.views);
        assert_eq!(taking.map(|taking| taking.target), Some((alpha, held)));
    }

    /// H8, WSEL-09: nothing the view that lost a session sends reaches a
    /// session, by keys, a mouse report, a paste, a change of size or an
    /// acknowledgement, and the view that took it drives it.
    #[test]
    fn what_the_view_that_lost_a_session_sends_reaches_no_session() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        let held = authority(4);
        two.chooses(1, &alpha);
        two.frame();
        two.asked();
        two.act(0, typed(b"late"));
        two.act(0, Action::Drive(Drive::Pointer(b"late".to_vec())));
        two.act(0, pasted(b"late", true, true));
        two.act(0, Action::Drive(Drive::Resize));
        two.act(0, Action::Look(Look::Acknowledge));
        two.act(0, Action::Look(Look::Scroll(3)));
        two.frame();
        assert_eq!(two.asked(), []);
        two.act(1, typed(b"mine"));
        assert_eq!(
            two.asked(),
            [(alpha, Request::Input(held, b"mine".to_vec()))]
        );
    }

    /// The focus and the viewing of a session are its new view's: the
    /// view that lost it says nothing of it by being focused or covered.
    #[test]
    fn focus_and_viewing_follow_the_view_that_took_the_session() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        let held = authority(4);
        two.accepted(&alpha, Request::Focus(held, true));
        two.accepted(&alpha, Request::Viewing(held, true));
        two.chooses(1, &alpha);
        two.frame();
        two.asked();
        two.views.views[0].presence.set(Presence::Covered);
        two.frame();
        assert_eq!(two.asked(), [], "the loser's presence is not the session's");
        two.views.views[1].presence.set(Presence::Covered);
        two.frame();
        assert_eq!(
            two.asked(),
            [
                (alpha.clone(), Request::Focus(held, false)),
                (alpha, Request::Viewing(held, false)),
            ]
        );
    }

    /// WSEL-01 (H4): the attention jump is a deliberate act too, and takes
    /// the session that needs attention from the view that holds it.
    #[test]
    fn the_attention_jump_takes_the_session_from_the_view_that_holds_it() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let status = registry::Status {
            state: registry::State::NeedsAttention,
            changed: choosing::tests::AT,
            episode: Some(1),
        };
        let needs = ClientEvent::Report(Report::Status(status));
        two.monitor
            .report(&alpha, needs, choosing::tests::AT, &two.views);
        two.asked();
        two.monitor.events();
        let events = two.act(1, Action::Choose(Choice::Jump));
        assert!(events.contains(&Event::Selected), "{events:?}");
        assert_eq!(
            asked(&mut two),
            [
                (beta, Request::Yield),
                (alpha.clone(), Request::Resize(authority(4), LARGE)),
            ]
        );
        assert_eq!(shows(&two, 0), "TakenOver, Not controlling");
        assert_eq!(shows(&two, 1), "content, Controlling");
    }

    /// WSEL-09 (H9): taking control on the take control screen takes the session
    /// back from the view that holds it, once however often it is asked,
    /// with no Take control sent. The two views take it from each other
    /// only as often as their users ask: nothing takes it back by itself.
    #[test]
    fn taking_control_acts_once_and_nothing_takes_a_session_back_by_itself() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        let held = authority(4);
        two.chooses(1, &alpha);
        // Its choice acknowledges the session once it is viewed.
        two.frame();
        two.asked();
        // The view that holds it has no take control screen to take control on.
        assert_eq!(two.act(1, TAKE), []);
        assert_eq!(asked(&mut two), []);
        for _ in 0..3 {
            two.frame();
            // Read before the step, which takes in what the supervisor
            // answered so far.
            assert_eq!(asked(&mut two), [], "nothing is taken back by itself");
            two.monitor.step(&System, &two.views);
        }
        assert_eq!(asked(&mut two), [], "nothing is taken back by itself");
        assert_eq!(shows(&two, 0), "TakenOver, Not controlling");

        assert_eq!(two.act(0, TAKE), []);
        assert_eq!(
            asked(&mut two),
            [(alpha.clone(), Request::Resize(held, SMALL))]
        );
        assert_eq!(shows(&two, 0), "content, Controlling");
        assert_eq!(shows(&two, 1), "TakenOver, Not controlling");
        for _ in 0..3 {
            assert_eq!(two.act(0, TAKE), []);
            two.frame();
        }
        // It acknowledges the session once it is viewed.
        let acknowledged = (alpha.clone(), Request::Acknowledge(held));
        assert_eq!(asked(&mut two), [acknowledged], "it acts once");
        assert_eq!(shows(&two, 0), "content, Controlling");
        assert_eq!(two.monitor.authority_for(two.holders[0]), Some(held));
    }

    /// WSEL-01, WSEL-09 (H9): another client took the session from this
    /// monitor. A view's choice of it is then a Take control, which begins
    /// a control period, and the last view to ask shows it: a second view
    /// that asks while the first one's request is under way sends no
    /// second one.
    #[test]
    fn a_session_another_client_controls_is_taken_with_one_take_control() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        two.hears(&alpha, Presentation::Revoked(Revocation::Takeover));
        two.frame();
        two.asked();
        assert_eq!(shows(&two, 0), "TakenOver, Not controlling");
        two.chooses(1, &alpha);
        let asked_now = asked(&mut two);
        assert!(
            asked_now.contains(&(alpha.clone(), Request::Acquire)),
            "{asked_now:?}"
        );
        assert_eq!(shows(&two, 0), "TakenOver, Not controlling");
        // The first view asks for it back before control is granted.
        assert_eq!(two.act(0, TAKE), []);
        let again = asked(&mut two);
        assert!(
            !again.contains(&(alpha.clone(), Request::Acquire)),
            "{again:?}"
        );
        let held = two.controls(&alpha, 5, "back");
        assert_eq!(two.monitor.authority_for(two.holders[0]), Some(held));
        assert_eq!(two.monitor.authority_for(two.holders[1]), None);
        assert_eq!(shows(&two, 0), "content, Controlling");
        assert_eq!(shows(&two, 1), "TakenOver, Not controlling");
    }

    /// WSEL-09: the command that takes control is there for the view whose
    /// session another view holds, and not for the one that holds it.
    #[test]
    fn the_take_control_command_is_for_the_view_that_shows_its_screen() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        two.chooses(1, &alpha);
        let context = Context::default();
        let [loser, taker] = two.holders;
        let command = |holder| {
            let command = LibraryCommand::TakeControl;
            two.monitor.command_for(holder, command, &context)
        };
        assert_eq!(command(loser), Some(TAKE));
        assert_eq!(command(taker), None);
    }

    /// WKEY-06 and WSEL-09 (#1391): every command, in the palette's order,
    /// is judged for each view by itself. The view whose session another
    /// view took can take control and the one that took it cannot, and a
    /// view that selected nothing has no session to act on.
    #[test]
    fn the_commands_are_judged_for_each_view_by_itself() {
        use crate::command::{Command, Unavailable};
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        two.chooses(1, &alpha);
        let third = two.monitor.join(Returning::Retake);
        let context = Context::default();
        let take = Command::Library(LibraryCommand::TakeControl);
        let copy = Command::Library(LibraryCommand::Copy);
        let [loser, taker] = two.holders;
        for (holder, expected) in [
            (loser, [Ok(()), Ok(())]),
            (taker, [Err(Unavailable::NoTakeControlScreen), Ok(())]),
            (third, [Err(Unavailable::NoSession); 2]),
        ] {
            let listed = two.monitor.availability_for(holder, &context);
            let commands: Vec<Command> = listed.iter().map(|(command, _)| *command).collect();
            assert_eq!(commands, Command::all().collect::<Vec<_>>());
            let found = |command| listed.iter().find(|(each, _)| *each == command).unwrap().1;
            assert_eq!([found(take), found(copy)], expected);
        }
        let unselected = Monitor::availability_unselected(&context);
        assert_eq!(unselected, two.monitor.availability_for(third, &context));
        // A row that such a view highlights shows no take control screen.
        let over = Context {
            drawer_focused: true,
            highlighted: Some(alpha),
            ..context
        };
        let unselected = Monitor::availability_unselected(&over);
        let took = unselected.iter().find(|(command, _)| *command == take);
        assert_eq!(took.unwrap().1, Err(Unavailable::NoTakeControlScreen));
    }

    /// WSEL-07 (H12, #1137) and STA-08: Take control acknowledges the
    /// session's attention, once its view has drawn it and views it, and
    /// not again. Where there is no take control screen it is nothing, and so
    /// acknowledges nothing.
    #[test]
    fn take_control_acknowledges_once_the_session_is_viewed() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        two.act(0, TAKE);
        two.frame();
        let acknowledges = |asked: Vec<(SessionAt, Request)>| {
            let mut asked = asked.into_iter();
            asked.any(|(_, request)| matches!(request, Request::Acknowledge(_)))
        };
        assert!(
            !acknowledges(asked(&mut two)),
            "it was no take control screen"
        );
        let first = authority(4);
        two.accepted(&alpha, Request::Focus(first, true));
        two.accepted(&alpha, Request::Viewing(first, true));

        two.hears(&alpha, Presentation::Revoked(Revocation::Takeover));
        two.frame();
        two.act(0, TAKE);
        two.views.views[0].presence.set(Presence::Undrawn);
        let held = two.controls(&alpha, 5, "back");
        two.frame();
        assert!(!acknowledges(asked(&mut two)), "it is not drawn yet");
        two.views.views[0].presence.set(Presence::Viewed);
        two.frame();
        let asked_now = two.asked();
        let viewing = (alpha.clone(), Request::Viewing(held, true));
        let acknowledged = (alpha, Request::Acknowledge(held));
        assert!(
            asked_now.ends_with(&[viewing, acknowledged]),
            "{asked_now:?}"
        );
        two.frame();
        assert!(!acknowledges(asked(&mut two)), "once");
    }

    /// A session is taken while control of it is asked for, and while its
    /// first restoration is under way: nothing is asked twice, and the
    /// restoration is the new view's when it is ready.
    #[test]
    fn a_session_is_taken_while_it_is_acquired_and_while_it_is_restored() {
        for granted in [false, true] {
            let mut two = two(Returning::Retake);
            let alpha = discovered(&mut two.monitor, 1);
            two.chooses(0, &alpha);
            if granted {
                choosing::tests::granted(&mut two.monitor, &alpha, 4);
                two.accepted(&alpha, Request::Acquire);
                assert_eq!(two.monitor.control(&alpha), Control::Restoring);
            }
            two.asked();
            assert_eq!(two.chooses(1, &alpha), [Event::Selected]);
            let asked_now = asked(&mut two);
            assert!(
                !asked_now.contains(&(alpha.clone(), Request::Acquire)),
                "{granted}: {asked_now:?}"
            );
            let held = two.controls(&alpha, 4, "ready");
            assert_eq!(two.monitor.authority_for(two.holders[0]), None);
            assert_eq!(two.monitor.authority_for(two.holders[1]), Some(held));
            assert_eq!(shows(&two, 0), "TakenOver, Not controlling");
            let taking = two.monitor.taking_for(two.holders[1], &two.views);
            assert_eq!(taking.map(|taking| taking.target), Some((alpha, held)));
        }
    }

    /// A session is taken while a change of size restores it again. Keys
    /// that its view typed meanwhile, and that waited for the restoration,
    /// are forgotten: they reach no session once the view has lost it.
    #[test]
    fn keys_that_waited_for_a_restoration_are_forgotten_when_the_session_is_taken() {
        for taken in [false, true] {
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
            if taken {
                two.chooses(1, &alpha);
            }
            two.hears(&alpha, Presentation::Display(b"again".to_vec()));
            two.hears(&alpha, Presentation::Complete);
            two.accepted(&alpha, Request::Ready(again));
            two.frame();
            let input = (alpha.clone(), Request::Input(again, b"waits".to_vec()));
            let asked_now = asked(&mut two);
            assert_eq!(asked_now.contains(&input), !taken, "{taken}: {asked_now:?}");
        }
    }

    /// A paste that a view had under way when it lost its session is cut
    /// there: the rest of it reaches no session, and the application is
    /// given the end of a bracketed paste once.
    #[test]
    fn a_paste_under_way_is_cut_when_its_session_is_taken() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        let held = authority(4);
        two.hears(&alpha, Presentation::Display(b"\x1b[?2004h".to_vec()));
        two.frame();
        two.asked();
        two.act(0, pasted(b"first", true, false));
        assert_eq!(asked(&mut two).len(), 1);
        two.chooses(1, &alpha);
        two.asked();
        two.act(0, pasted(b"rest", false, true));
        assert_eq!(asked(&mut two), [], "the rest reaches nothing");
        two.act(1, typed(b"x"));
        let sent: Vec<_> = asked(&mut two).into_iter().map(|(_, sent)| sent).collect();
        assert_eq!(
            sent,
            [
                Request::Paste(held, crate::terminal::Paste::end()),
                Request::Input(held, b"x".to_vec()),
            ]
        );
    }

    /// A whole paste goes in parts, and the rest of one waits in its
    /// session's terminal (#1376). When a view of the same size takes the
    /// session there is no new restoration to end it: the hand-over does.
    /// The rest reaches no session, the application is given the end of a
    /// bracketed paste once, and the view that took the session types at
    /// once. Nobody is told that input was not sent: the view that pasted
    /// shows the session no more, and the other pasted nothing.
    #[test]
    fn the_rest_of_a_whole_paste_is_dropped_when_its_session_is_taken() {
        for bracketed in [true, false] {
            let mut two = two(Returning::Retake);
            let [alpha, _] = two.showing();
            let held = authority(4);
            two.views.views[1].size.set(SMALL);
            if bracketed {
                two.hears(&alpha, Presentation::Display(b"\x1b[?2004h".to_vec()));
            }
            two.frame();
            two.asked();
            let whole = Action::Drive(Drive::PasteWhole(vec![b'p'; 65_537]));
            assert_eq!(two.act(0, whole), []);
            assert_eq!(asked(&mut two).len(), 1, "its first part");

            let unsent = Event::Unsent(alpha.clone());
            let mut said = two.chooses(1, &alpha);
            two.asked();
            said.extend(two.act(1, typed(b"x")));
            let sent: Vec<_> = asked(&mut two).into_iter().map(|(_, sent)| sent).collect();
            let key = Request::Input(held, b"x".to_vec());
            let end = Request::Paste(held, crate::terminal::Paste::end());
            match bracketed {
                true => assert_eq!(sent, [end, key]),
                false => assert_eq!(sent, [key]),
            }

            // The part that went is answered: nothing follows it.
            let part = crate::terminal::Paste {
                bracketed,
                starts: true,
                bytes: Vec::new(),
                ends: false,
            };
            two.accepted(&alpha, Request::Paste(held, part));
            assert_eq!(asked(&mut two), [], "{bracketed}");
            said.extend(two.frame());
            two.asked();
            said.extend(two.act(1, typed(b"y")));
            assert_eq!(
                asked(&mut two),
                [(alpha.clone(), Request::Input(held, b"y".to_vec()))]
            );
            assert!(!said.contains(&unsent), "{bracketed}: {said:?}");
        }
    }

    /// Once the view that took a session lets go of it while it is not
    /// connected, nobody holds it and nothing is known of who views it:
    /// connected again, the view that lost it says only that the session
    /// is not controlled here, and takes it by taking control, as a Take
    /// control of a session nobody holds. A connected session goes back
    /// to the view that lost it instead (`succession`, #1369).
    #[test]
    fn a_session_its_taker_left_is_no_longer_said_to_be_viewed_elsewhere() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        two.chooses(1, &alpha);
        two.accepted(&beta, Request::Yield);
        assert_eq!(shows(&two, 0), "TakenOver, Not controlling");
        let ended = ClientEvent::Ended;
        two.monitor
            .report(&alpha, ended, choosing::tests::AT, &two.views);
        two.asked();
        two.chooses(1, &beta);
        assert_eq!(asked(&mut two), [(beta, Request::Acquire)]);
        choosing::tests::opens(&mut two.monitor, &alpha);
        assert_eq!(shows(&two, 0), "NotControlled, Not controlling");
        assert_eq!(two.act(0, TAKE), []);
        assert_eq!(asked(&mut two), [(alpha, Request::Acquire)]);
    }

    /// What is not a choice takes nothing from a view: an automatic return
    /// to a session another view holds shows the take control screen for it, and
    /// the view that holds it is not changed. A view that has parted is
    /// refused whatever it asks.
    #[test]
    fn only_a_choice_takes_a_session_from_a_view() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        let refused = Event::Refused {
            holder: two.holders[1],
            id: alpha.clone(),
        };
        assert_eq!(two.returns(1, &alpha), []);
        two.asked();
        assert_eq!(shows(&two, 0), "content, Controlling");
        assert_eq!(shows(&two, 1), "NotControlled, Not controlling");

        two.monitor.part(two.holders[1]);
        assert_eq!(two.chooses(1, &alpha), std::slice::from_ref(&refused));
        assert_eq!(two.returns(1, &alpha), [refused]);
        assert_eq!(asked(&mut two), []);
        assert_eq!(shows(&two, 0), "content, Controlling");
        assert_eq!(two.monitor.held_elsewhere(two.holders[0], &alpha), None);
    }

    /// #1370; #239, items 5 and 9; WSEL-03: a view opens on the session
    /// that another view holds. It is taken from that view as by a choice:
    /// with no new control period, at the new view's size, and the view
    /// that lost it shows the take control screen.
    #[test]
    fn a_view_that_opens_on_a_session_takes_it_from_the_view_that_holds_it() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let held = authority(4);
        two.reopens(1, &alpha);
        assert_eq!(
            asked(&mut two),
            [
                (beta, Request::Yield),
                (alpha.clone(), Request::Resize(held, LARGE)),
            ]
        );
        assert_eq!(two.monitor.authority_for(two.holders[1]), Some(held));
        assert_eq!(shows(&two, 0), "TakenOver, Not controlling");
        assert_eq!(shows(&two, 1), "content, Controlling");
        two.act(1, typed(b"mine"));
        let input = Request::Input(held, b"mine".to_vec());
        assert_eq!(asked(&mut two), [(alpha, input)]);
    }

    /// #1370; #1137; WSEL-03: another client controls the session, whether
    /// another view has it selected still or none has. A view that opens on
    /// it shows the take control screen, and control is never asked for afresh: at
    /// most the session daemon is asked for the control period this monitor
    /// held, which it gives only when nobody controlled the session since.
    #[test]
    fn a_view_that_opens_on_a_session_takes_it_from_no_other_client() {
        for held in [true, false] {
            let mut two = two(Returning::Retake);
            let [alpha, beta] = two.showing();
            two.hears(&alpha, Presentation::Revoked(Revocation::Takeover));
            if !held {
                two.monitor.part(two.holders[0]);
            }
            two.frame();
            two.asked();
            two.reopens(1, &alpha);
            assert_eq!(asked(&mut two), [(beta, Request::Yield)], "{held}");
            assert_eq!(two.selected(1), Some(&alpha));
            assert!(shows(&two, 1).ends_with(", Not controlling"), "{held}");
            assert_eq!(two.monitor.authority_for(two.holders[1]), None);
        }
    }

    /// #1370; ADR 0019: nobody holds the session any more, and this monitor
    /// yielded it. A view that opens on it takes it back by the control
    /// period it was shown under, as an automatic return does. A session
    /// that this monitor never held is only selected. One with no row is no
    /// session to open on: the view keeps what it has.
    #[test]
    fn a_view_that_opens_on_a_session_nobody_holds_retakes_it() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let gamma = discovered(&mut two.monitor, 3);
        two.monitor.part(two.holders[0]);
        two.accepted(&alpha, Request::Yield);
        two.asked();
        two.reopens(1, &alpha);
        assert_eq!(
            asked(&mut two),
            [(beta, Request::Yield), (alpha.clone(), Request::Retake(4))]
        );
        two.controls(&alpha, 5, "back");
        assert_eq!(shows(&two, 1), "content, Controlling");
        two.asked();

        two.reopens(1, &choosing::tests::local(9));
        assert_eq!(asked(&mut two), []);
        assert_eq!(two.selected(1), Some(&alpha));

        two.reopens(1, &gamma);
        assert_eq!(asked(&mut two), [(alpha, Request::Yield)]);
        assert_eq!(shows(&two, 1), "NotControlled, Not controlling");
    }
}
