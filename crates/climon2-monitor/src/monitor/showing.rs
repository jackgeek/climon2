//! Which holder shows which session (#1314): the one place a session comes
//! to be shown, and the one place it stops. Every way of selecting a
//! session goes through [`Monitor::show`]: an explicit choice, an automatic
//! return, a fall to another session after a Delete, and initial selection.
//! Every way of leaving one goes through [`Monitor::let_go`].
//!
//! A session has one holder at most. One that another holder shows is
//! read instead while it is not connected (`reading`, #1315). While it is
//! connected, its user's choice takes it from that holder (`sharing`,
//! #1368), and an automatic return shows the take control screen for it
//! (`succession`, #1369), as a fall does for a holder that takes nothing
//! from anyone. Any other fall and initial selection are refused it.
use super::*;

impl Monitor {
    /// `holder` comes to show `id`, and lets go of the session it showed
    /// before. It holds `id`, or only reads it where another holder shows
    /// it and it is not connected; one it reads already it reads on. False
    /// when that is refused, because another holder shows `id`, which is
    /// connected, or `holder` has parted: nothing changes for either
    /// holder, the session is sent nothing, and the consumer hears
    /// [`Event::Refused`]. Taking control is the caller's, once it is
    /// shown, and only a connected session is ever taken. A choice of its
    /// user's comes here through [`Monitor::take`], which takes a
    /// connected session from the holder that shows it first, and an
    /// automatic return through [`Monitor::come_back`], which shows the
    /// placeholder for one instead.
    pub(super) fn show(&mut self, holder: HolderId, id: &SessionAt) -> bool {
        let shown = self.holders.showing(id);
        if shown == Some(holder) || self.reads_on(holder, id) {
            return true;
        }
        if self.refuses(holder, id) {
            let id = id.clone();
            self.events.push(Event::Refused { holder, id });
            return false;
        }
        self.let_go(holder);
        if shown.is_some() {
            self.read(holder, id);
        } else {
            self.hold(holder, id);
        }
        true
    }

    /// Whether `holder` has parted, or another holds `id`, which is
    /// connected.
    fn refuses(&self, holder: HolderId, id: &SessionAt) -> bool {
        let held = self.holders.showing(id).is_some() && self.live(id);
        held || self.holders.get(holder).is_none()
    }

    /// `holder` holds `id`, which nobody does. A view that joined starts at
    /// its newest row, wherever the view that held it before had scrolled;
    /// the one holder a monitor starts with finds it as it left it.
    pub(super) fn hold(&mut self, holder: HolderId, id: &SessionAt) {
        if let Some(record) = self.holders.get_mut(holder) {
            record.select(Some(id.clone()));
        }
        let Some(terminal) = self.terminals.get_mut(id) else {
            return;
        };
        terminal.afresh();
        if holder != HolderId::SOLE {
            terminal.return_live();
        }
    }

    /// `holder` lets go of the session it shows, if it shows one: no
    /// session is taken back by itself after a reconnect (#505). The
    /// session, if it held it, goes back to the view that held it before
    /// and still has it selected, or is shown no longer and yielded (ADR
    /// 0019), as [`Monitor::pass_on`] has it; one it only read is not
    /// changed. The control period a yielded session was shown under is
    /// remembered for an automatic return ([`Terminal::hidden`]).
    pub(super) fn let_go(&mut self, holder: HolderId) {
        let record = self.holders.get_mut(holder);
        if let Some(id) = record.and_then(|record| record.select(None)) {
            self.pass_on(holder, &id);
        }
    }

    /// Another view of the consumer's, which shows a session of its own
    /// from its first choice on, and answers for itself
    /// ([`Consumer::view`]). `returning` says what it does about control
    /// of a session its user did not choose.
    pub fn join(&mut self, returning: Returning) -> HolderId {
        let holder = self.holders.join(returning);
        self.toasts.join(holder);
        holder
    }

    /// The view of `holder`, which parted, is there again: it is the same
    /// holder, as it was when it joined. What it held last is known by its
    /// identity, so it may come back to that session
    /// ([`Monitor::come_back`]). For one that is there nothing changes but
    /// that toasts are for it again, if it lapsed ([`Monitor::lapse`]).
    pub fn rejoin(&mut self, holder: HolderId, returning: Returning) {
        self.holders.rejoin(holder, returning);
        self.toasts.join(holder);
    }

    /// `holder` is gone: it lets go of its session at once, and shows
    /// nothing unless it is there again ([`Monitor::rejoin`]). A session that goes back to another view by that
    /// ([`Monitor::pass_on`]) has that view's size with the consumer's
    /// next report of sizes (`Drive::Resize`).
    pub fn part(&mut self, holder: HolderId) {
        self.let_go(holder);
        self.holders.part(holder);
        self.toasts.part(holder);
    }

    /// Every holder there is now, in the order they joined.
    pub fn holders(&self) -> Vec<HolderId> {
        self.holders.ids()
    }
}

#[cfg(test)]
pub(super) mod tests {
    //! Contract tests through the monitor's actions, as a consumer with
    //! several views asks them, each view answering for itself. The
    //! sessions have no client: a test tells what their session daemons
    //! say, and reads what was asked of them.
    use super::*;
    use crate::{
        Presence,
        monitor::choosing::tests::{
            AT, RELAY, asked, discovered, granted, id, local, monitor, opens, opens_for, says,
        },
        toast::Toast,
    };
    use climon2_core::protocol::TerminalSize;
    use climon2_embed::instance::Declined;
    use climon2_test_home::TempHome;
    use std::cell::Cell;

    pub(in crate::monitor) const SMALL: TerminalSize = TerminalSize { cols: 40, rows: 10 };
    pub(in crate::monitor) const LARGE: TerminalSize = TerminalSize {
        cols: 100,
        rows: 30,
    };
    /// The geometry [`granted`] gives a session.
    const GEOMETRY: (u16, u16) = (80, 24);

    /// One view.
    pub(in crate::monitor) struct OneView {
        pub(in crate::monitor) presence: Cell<Presence>,
        focused: Cell<bool>,
        pub(in crate::monitor) size: Cell<TerminalSize>,
        /// It has room for a toast.
        pub(in crate::monitor) room: Cell<bool>,
        /// A toast shown in it covers its session.
        pub(in crate::monitor) covers: Cell<bool>,
    }

    impl OneView {
        pub(in crate::monitor) fn viewed(size: TerminalSize) -> Self {
            Self {
                presence: Cell::new(Presence::Viewed),
                focused: Cell::new(true),
                size: Cell::new(size),
                room: Cell::new(true),
                covers: Cell::new(false),
            }
        }
    }

    impl Consumer for OneView {
        fn presence(&self) -> Presence {
            self.presence.get()
        }

        fn highlighted(&self, _: &[View]) -> Option<Option<SessionAt>> {
            None
        }

        fn focused(&self) -> bool {
            self.focused.get()
        }

        fn size(&self) -> Option<TerminalSize> {
            Some(self.size.get())
        }

        fn fits(&self, _: &Toast) -> bool {
            self.room.get()
        }

        fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
            self.covers.get()
        }
    }

    /// A consumer with two views, and the sole holder's gone.
    pub(in crate::monitor) struct Two {
        pub(in crate::monitor) monitor: Monitor,
        pub(in crate::monitor) holders: [HolderId; 2],
        pub(in crate::monitor) views: Views,
        _home: TempHome,
    }

    /// Several views, by the holder each is.
    pub(in crate::monitor) struct Views {
        holders: Vec<HolderId>,
        pub(in crate::monitor) views: Vec<OneView>,
        outside: OneView,
    }

    impl Views {
        /// A view of each of `sizes`, viewed, for each of `holders`.
        pub(in crate::monitor) fn viewed(holders: &[HolderId], sizes: &[TerminalSize]) -> Self {
            Self {
                holders: holders.to_vec(),
                views: sizes.iter().copied().map(OneView::viewed).collect(),
                outside: OneView::viewed(LARGE),
            }
        }
    }

    impl Consumer for Views {
        fn view(&self, holder: HolderId) -> Option<&dyn Consumer> {
            let at = self.holders.iter().position(|each| *each == holder)?;
            Some(&self.views[at])
        }

        fn presence(&self) -> Presence {
            self.outside.presence()
        }

        fn highlighted(&self, rows: &[View]) -> Option<Option<SessionAt>> {
            self.outside.highlighted(rows)
        }

        fn focused(&self) -> bool {
            self.outside.focused()
        }

        fn size(&self) -> Option<TerminalSize> {
            None
        }

        fn fits(&self, toast: &Toast) -> bool {
            self.outside.fits(toast)
        }

        fn obscures(&self, toast: &Toast, geometry: Option<(u16, u16)>) -> bool {
            self.outside.obscures(toast, geometry)
        }
    }

    pub(in crate::monitor) fn now() -> Instant {
        climon2_platform::clock::epoch()
    }

    pub(in crate::monitor) fn two(returning: Returning) -> Two {
        let (home, mut monitor) = monitor();
        monitor.part(HolderId::SOLE);
        let holders = [monitor.join(returning), monitor.join(returning)];
        assert_eq!(monitor.holders(), holders);
        let views = Views::viewed(&holders, &[SMALL, LARGE]);
        Two {
            monitor,
            holders,
            views,
            _home: home,
        }
    }

    impl Two {
        pub(in crate::monitor) fn act(&mut self, view: usize, action: Action) -> Vec<Event> {
            let holder = self.holders[view];
            self.monitor.act_for(holder, action, now(), &self.views)
        }

        pub(in crate::monitor) fn chooses(&mut self, view: usize, at: &SessionAt) -> Vec<Event> {
            self.act(view, Action::Choose(Choice::Select(at.clone())))
        }

        pub(in crate::monitor) fn returns(&mut self, view: usize, at: &SessionAt) -> Vec<Event> {
            self.act(view, Action::Choose(Choice::Return(at.clone())))
        }

        pub(in crate::monitor) fn reopens(&mut self, view: usize, at: &SessionAt) -> Vec<Event> {
            self.act(view, Action::Choose(Choice::Reopen(at.clone())))
        }

        pub(in crate::monitor) fn selected(&self, view: usize) -> Option<&SessionAt> {
            self.monitor.selected_for(self.holders[view])
        }

        pub(in crate::monitor) fn asked(&mut self) -> Vec<(SessionAt, Request)> {
            asked(&mut self.monitor)
        }

        /// `at`'s client says `presentation`.
        pub(in crate::monitor) fn hears(&mut self, at: &SessionAt, presentation: Presentation) {
            let event = ClientEvent::Presentation(presentation);
            self.monitor.report(at, event, AT, &self.views);
        }

        pub(in crate::monitor) fn accepted(&mut self, at: &SessionAt, request: Request) {
            self.hears(at, Presentation::Answered(request, Ok(())));
        }

        /// The Acquire asked for `at` is granted in `period`, its
        /// restoration shows `text` and is ready, and it is painted.
        pub(in crate::monitor) fn controls(
            &mut self,
            at: &SessionAt,
            period: u64,
            text: &str,
        ) -> Authority {
            let held = authority(period);
            let geometry = climon2_vt::Geometry::for_host(GEOMETRY.0, GEOMETRY.1).unwrap();
            self.hears(at, Presentation::Viewable);
            self.hears(at, Presentation::Focusable);
            self.hears(at, Presentation::Granted(held, geometry));
            self.accepted(at, Request::Acquire);
            self.hears(at, Presentation::Begin(held, geometry));
            self.hears(at, Presentation::Display(text.as_bytes().to_vec()));
            self.hears(at, Presentation::Complete);
            self.accepted(at, Request::Ready(held));
            self.frame();
            held
        }

        pub(in crate::monitor) fn frame(&mut self) -> Vec<Event> {
            self.monitor.frame(now(), &self.views);
            self.monitor.painted(&self.views)
        }

        /// The two views show Alpha and Beta, controlled in periods 4
        /// and 9, and everything asked for that was taken in.
        pub(in crate::monitor) fn showing(&mut self) -> [SessionAt; 2] {
            let each = [1, 2].map(|last| discovered(&mut self.monitor, last));
            for (view, at) in each.iter().enumerate() {
                self.chooses(view, at);
                self.controls(at, [4, 9][view], "shown");
            }
            self.asked();
            each
        }
    }

    pub(in crate::monitor) fn authority(period: u64) -> Authority {
        Authority {
            generation: 1,
            period,
            restoration: 1,
        }
    }

    /// Two holders on two sessions: each choice takes control of its own
    /// session, at its own view's size, and yields nothing of the other's.
    /// Switching one view away yields its session only.
    #[test]
    fn two_holders_each_show_and_control_their_own_session() {
        let mut two = two(Returning::Retake);
        let (alpha, beta) = (local(1), local(2));
        discovered(&mut two.monitor, 1);
        discovered(&mut two.monitor, 2);
        discovered(&mut two.monitor, 3);
        assert_eq!(two.chooses(0, &alpha), [Event::Selected]);
        assert_eq!(two.chooses(1, &beta), [Event::Selected]);
        assert_eq!(
            two.asked(),
            [
                (alpha.clone(), Request::Acquire),
                (beta.clone(), Request::Acquire)
            ]
        );
        let first = two.controls(&alpha, 4, "alpha");
        let second = two.controls(&beta, 9, "beta");
        let asked = two.asked();
        let sizes: Vec<_> = asked
            .iter()
            .filter(|(_, request)| matches!(request, Request::Resize(..)))
            .collect();
        let alphas = (alpha.clone(), Request::Resize(first, SMALL));
        let betas = (beta.clone(), Request::Resize(second, LARGE));
        assert_eq!(sizes, [&alphas, &betas]);
        assert!(!asked.iter().any(|(_, asked)| *asked == Request::Yield));
        let [one, other] = two.holders;
        assert_eq!(two.monitor.authority_for(one), Some(first));
        assert_eq!(two.monitor.authority_for(other), Some(second));
        assert_eq!(two.monitor.selected(), None, "the sole holder is gone");

        two.chooses(0, &local(3));
        let asked = two.asked();
        assert_eq!(asked[0], (alpha, Request::Yield));
        assert_eq!(asked[1], (local(3), Request::Acquire));
        assert!(!asked.iter().any(|(at, _)| *at == beta), "{asked:?}");
        assert_eq!(two.monitor.authority_for(other), Some(second));
    }

    /// Focus, viewing, input, a paste, scrolling and an acknowledgement
    /// belong to one view, and reach its own session only.
    #[test]
    fn reports_and_input_do_not_cross() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let (first, second) = (authority(4), authority(9));
        for (at, held) in [(&alpha, first), (&beta, second)] {
            two.accepted(at, Request::Focus(held, true));
            two.accepted(at, Request::Viewing(held, true));
        }

        two.views.views[0].presence.set(Presence::Covered);
        two.frame();
        assert_eq!(
            two.asked(),
            [
                (alpha.clone(), Request::Focus(first, false)),
                (alpha.clone(), Request::Viewing(first, false)),
            ]
        );
        let typed = |bytes: &[u8]| Action::Drive(Drive::Input(bytes.to_vec()));
        two.act(0, typed(b"lost"));
        two.act(1, typed(b"kept"));
        let input = Request::Input(second, b"kept".to_vec());
        assert_eq!(two.asked(), [(beta.clone(), input)]);

        // INP-07: Ctrl+Break is for the view's own session taking input.
        two.act(0, Action::Drive(Drive::Break));
        two.act(1, Action::Drive(Drive::Break));
        assert_eq!(two.asked(), [(beta.clone(), Request::Break(second))]);

        let pastes = |bytes: &[u8], starts, ends| {
            Action::Drive(Drive::Paste(Part {
                starts,
                bytes: bytes.to_vec(),
                ends,
            }))
        };
        two.act(1, pastes(b"b", true, false));
        two.act(0, pastes(b"a", true, true));
        two.act(1, pastes(b"c", false, true));
        let pasted: Vec<_> = two.asked().into_iter().map(|(at, _)| at).collect();
        assert_eq!(pasted, [beta.clone(), beta.clone()], "one's cut nothing");

        two.act(0, Action::Look(Look::Acknowledge));
        two.frame();
        assert_eq!(two.asked(), []);
        two.act(1, Action::Look(Look::Acknowledge));
        two.frame();
        assert_eq!(two.asked(), [(beta, Request::Acknowledge(second))]);
    }

    /// A whole paste goes to its view's session, bracketed as its program
    /// asked, one part at a time. What that session is given meanwhile is
    /// not sent, and its consumer hears so once for each act; the other
    /// session takes input as ever. A paste with no target is dropped.
    #[test]
    fn a_whole_paste_goes_as_its_session_takes_it() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let held = two.monitor.authority_for(two.holders[0]).unwrap();
        let other = two.monitor.authority_for(two.holders[1]).unwrap();
        two.hears(&alpha, Presentation::Display(b"\x1b[?2004h".to_vec()));
        let paste = |bytes: &[u8]| Action::Drive(Drive::PasteWhole(bytes.to_vec()));
        let typed = |bytes: &[u8]| Action::Drive(Drive::Input(bytes.to_vec()));
        let part = |starts, bytes: &[u8], ends| {
            let paste = crate::terminal::Paste {
                bracketed: true,
                starts,
                bytes: bytes.to_vec(),
                ends,
            };
            (alpha.clone(), Request::Paste(held, paste))
        };
        let whole = [&[b'a'; 65_536][..], b"rest"].concat();
        assert!(!two.monitor.sending());
        assert_eq!(two.act(0, paste(&whole)), []);
        assert_eq!(two.asked(), [part(true, &whole[..65_536], false)]);
        assert!(two.monitor.sending());
        let unsent = [Event::Unsent(alpha.clone())];
        for act in [
            paste(b"more"),
            Action::Drive(Drive::Pointer(b"m".to_vec())),
            typed(b"k"),
            Action::Drive(Drive::Break),
        ] {
            assert_eq!(two.act(0, act), unsent);
        }
        assert_eq!(two.asked(), []);
        two.act(1, typed(b"k"));
        let key = Request::Input(other, b"k".to_vec());
        assert_eq!(two.asked(), [(beta, key)]);

        // Its answer brings the rest, and then it takes input again.
        let (_, answered) = part(false, b"", false);
        two.accepted(&alpha, answered);
        assert_eq!(two.asked(), [part(false, b"rest", true)]);
        assert!(!two.monitor.sending(), "all of it went");
        assert_eq!(two.act(0, Action::Drive(Drive::Pointer(b"m".to_vec()))), []);
        let report = Request::Pointer(held, b"m".to_vec());
        assert_eq!(two.asked(), [(alpha.clone(), report)]);
        assert_eq!(two.act(0, Action::Drive(Drive::Break)), []);
        assert_eq!(two.asked(), [(alpha.clone(), Request::Break(held))]);

        two.views.views[0].presence.set(Presence::Covered);
        assert_eq!(two.act(0, paste(b"dropped")), []);
        assert_eq!(two.asked(), []);
    }

    /// A paste whose session is restored while part of it still has to go
    /// is cut short at the next frame, which its consumer hears.
    #[test]
    fn a_whole_paste_is_cut_short_by_a_new_restoration() {
        let mut two = two(Returning::Retake);
        let [alpha, _] = two.showing();
        let held = two.monitor.authority_for(two.holders[0]).unwrap();
        two.act(0, Action::Drive(Drive::PasteWhole(vec![b'a'; 65_537])));
        assert_eq!(two.asked().len(), 1);
        assert_eq!(two.frame(), []);
        let newer = Authority {
            restoration: held.restoration + 1,
            ..held
        };
        let geometry = climon2_vt::Geometry::for_host(GEOMETRY.0, GEOMETRY.1).unwrap();
        two.hears(&alpha, Presentation::Begin(newer, geometry));
        assert_eq!(two.frame(), [Event::Unsent(alpha)]);
    }

    /// A step cuts a paste for the view whose target changed, and for no
    /// other.
    #[test]
    fn a_step_cuts_only_the_paste_whose_target_changed() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let part = |starts| {
            Action::Drive(Drive::Paste(Part {
                starts,
                bytes: b"x".to_vec(),
                ends: false,
            }))
        };
        two.act(0, part(true));
        two.act(1, part(true));
        assert_eq!(two.asked().len(), 2);
        two.views.views[0].presence.set(Presence::Covered);
        two.monitor.step(&System, &two.views);
        two.views.views[0].presence.set(Presence::Viewed);
        two.act(0, part(false));
        two.act(1, part(false));
        let sent: Vec<_> = two.asked().into_iter().map(|(at, _)| at).collect();
        assert!(!sent.contains(&alpha) && sent.contains(&beta), "{sent:?}");
    }

    /// ADR 0019, #1137: a session shown again without its user choosing it
    /// is retaken by the period it was last shown under, once, and
    /// declined it stays uncontrolled with no error. A choice takes it
    /// afresh, and leaves no period to retake by.
    #[test]
    fn an_automatic_return_retakes_by_period_and_a_choice_takes_afresh() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let gamma = discovered(&mut two.monitor, 3);
        two.chooses(0, &gamma);
        two.accepted(&alpha, Request::Yield);
        two.asked();

        assert_eq!(two.returns(0, &alpha), []);
        let asked = two.asked();
        assert!(asked.contains(&(alpha.clone(), Request::Retake(4))));
        assert_eq!(two.selected(0), Some(&alpha));
        assert_eq!(two.monitor.control(&alpha), Control::Acquiring);
        let declined = Err(Declined::rejected("controlled since".to_owned()));
        two.hears(&alpha, Presentation::Answered(Request::Retake(4), declined));
        assert_eq!(two.monitor.control(&alpha), Control::NotControlling);
        let rows = two.monitor.rows();
        let session = two.monitor.session_for(two.holders[0], &rows).unwrap();
        assert_eq!(session.error, None);
        assert!(matches!(
            session.canvas,
            crate::Canvas::TakeControlScreen(_)
        ));
        two.asked();

        two.returns(0, &alpha);
        assert_eq!(two.asked(), [], "once");
        two.chooses(0, &alpha);
        assert_eq!(two.asked(), [(alpha.clone(), Request::Acquire)]);
        two.returns(0, &alpha);
        assert_eq!(two.asked(), [], "control is awaited already");
        two.returns(1, &beta);
        assert_eq!(two.asked(), [], "still shown and controlled");
    }

    /// A session its view comes back to before its Yield is answered is
    /// asked for only once it is: by a return with a Retake, by a choice
    /// with an Acquire, which outranks a return that still waits.
    #[test]
    fn coming_back_before_the_yield_is_answered_waits_for_the_answer() {
        for (chosen, request) in [(false, Request::Retake(4)), (true, Request::Acquire)] {
            let mut two = two(Returning::Retake);
            let [alpha, beta] = two.showing();
            let gamma = discovered(&mut two.monitor, 3);
            two.chooses(0, &gamma);
            two.asked();
            two.returns(0, &alpha);
            if chosen {
                two.chooses(0, &alpha);
            }
            assert_eq!(two.asked(), []);
            assert_eq!(two.monitor.control(&alpha), Control::Acquiring);
            two.accepted(&alpha, Request::Yield);
            assert_eq!(two.asked(), [(alpha.clone(), request)]);
            assert_eq!(two.monitor.control(&beta), Control::Controlling);
        }
    }

    /// An automatic return to a session this monitor never held while it
    /// was shown, that is not connected, that is remote, or that has no
    /// row, asks for nothing.
    #[test]
    fn an_automatic_return_with_nothing_to_retake_asks_for_nothing() {
        let mut two = two(Returning::Retake);
        let alpha = discovered(&mut two.monitor, 1);
        // Promoted while nobody shows it: that yield leaves nothing.
        granted(&mut two.monitor, &alpha, 4);
        two.accepted(&alpha, Request::Yield);
        assert_eq!(two.asked(), [(alpha.clone(), Request::Yield)]);
        two.returns(0, &alpha);
        assert_eq!(two.asked(), []);
        assert_eq!(two.selected(0), Some(&alpha));
        assert_eq!(two.returns(1, &local(9)), []);
        assert_eq!(two.selected(1), None, "it has no row");
    }

    /// The session daemon's connection of the session each holder shows
    /// ends while the monitor controls it: as its next client opens, a
    /// holder that takes control does so, and one that retakes asks by the
    /// period held.
    #[test]
    fn a_lost_connection_is_taken_back_as_its_holder_does() {
        for (returning, first) in [
            (Returning::TakeControl, Request::Acquire),
            (Returning::Retake, Request::Retake(4)),
        ] {
            let mut two = two(returning);
            let [alpha, beta] = two.showing();
            two.monitor
                .report(&alpha, ClientEvent::Ended, AT, &two.views);
            opens_for(&mut two.monitor, &alpha, &two.views);
            assert_eq!(two.asked(), [(alpha.clone(), first)]);
            assert_eq!(two.monitor.control(&beta), Control::Controlling);

            let taken = Presentation::Revoked(crate::terminal::Revocation::Takeover);
            two.hears(&beta, taken);
            two.monitor
                .report(&beta, ClientEvent::Ended, AT, &two.views);
            opens_for(&mut two.monitor, &beta, &two.views);
            assert_eq!(two.asked(), [], "another client had taken it");
        }
    }

    /// ADR 0019 (#1312): a holder that retakes asks a remote session it
    /// controlled when its link ended for it by the period held, as the
    /// session's next client opens with `yield-v1`; where that client
    /// opens without it, as on a link that carries no Retake, nothing is
    /// asked.
    #[test]
    fn a_remote_session_is_retaken_by_its_period_where_its_link_carries_it() {
        for (carried, asked) in [(true, vec![Request::Retake(4)]), (false, vec![])] {
            a_remote_session_after_its_link_returns(carried, &asked);
        }
    }

    fn a_remote_session_after_its_link_returns(carried: bool, asks: &[Request]) {
        let mut two = two(Returning::Retake);
        let remote = SessionAt::remote(RELAY, id(7));
        let session = climon2_link::Session {
            id: id(7).bytes(),
            encoding: 1,
            command: b"vim".to_vec(),
            arguments: Vec::new(),
            working_directory: b"/".to_vec(),
            depth: 1,
            created_at: *b"2026-11-27T09:30:00.000Z",
            release: "2.4.0".to_owned(),
        };
        let advertised = Heard::Advertised(RELAY, Advertisement::Session(session));
        two.monitor.heard(advertised, AT);
        opens(&mut two.monitor, &remote);
        two.chooses(0, &remote);
        granted(&mut two.monitor, &remote, 4);
        two.monitor.unlinked(RELAY);
        two.monitor
            .report(&remote, ClientEvent::Ended, AT, &two.views);
        two.monitor.holders.relinked(RELAY);
        two.monitor
            .report(&remote, ClientEvent::Controlled(false), AT, &two.views);
        two.asked();
        if carried {
            opens(&mut two.monitor, &remote);
        } else {
            let opened = ClientEvent::Opened { status: false };
            two.monitor.report(&remote, opened, AT, &two.views);
        }
        let asked: Vec<Request> = two.asked().into_iter().map(|(_, asked)| asked).collect();
        assert_eq!(asked, asks);
    }

    /// What the first view keeps through a refusal: its session, control,
    /// focus, viewing and size, with nothing asked of any session.
    fn unmoved(two: &mut Two, alpha: &SessionAt) {
        two.frame();
        assert_eq!(two.asked(), [], "nothing is asked");
        assert_eq!(two.selected(0), Some(alpha));
        assert_eq!(two.monitor.control(alpha), Control::Controlling);
        let taking = two.monitor.taking_for(two.holders[0], &two.views);
        assert_eq!(
            taking.map(|taking| taking.target),
            Some((alpha.clone(), authority(4)))
        );
        assert!(two.monitor.views(alpha, &two.views));
    }

    fn refused(two: &Two, id: &SessionAt) -> Event {
        Event::Refused {
            holder: two.holders[1],
            id: id.clone(),
        }
    }

    /// #1314, #1137 (WSEL-11): a selection falls, as its own row is deleted,
    /// to a session another holder shows. It is taken from nobody, and that
    /// holder's session is sent nothing. A holder that takes control of what
    /// it shows is refused it and left with none; any other has it selected
    /// and shows the take control screen.
    #[test]
    fn a_fall_takes_no_session_from_the_holder_that_shows_it() {
        for returning in [Returning::Retake, Returning::TakeControl] {
            let mut two = two(returning);
            let [alpha, beta] = two.showing();
            let held = authority(4);
            two.accepted(&alpha, Request::Focus(held, true));
            two.accepted(&alpha, Request::Viewing(held, true));
            two.monitor.dismiss(&beta);
            let mut events = two.monitor.events();
            let removed = events.pop();
            assert!(matches!(removed, Some(Event::Removed { id, .. }) if id == beta));
            if returning == Returning::TakeControl {
                assert_eq!(events, [refused(&two, &alpha)]);
                assert_eq!(two.selected(1), None);
            } else {
                assert_eq!(events, []);
                assert_eq!(two.selected(1), Some(&alpha));
                assert!(two.monitor.takes_control_for(two.holders[1], &alpha));
            }
            assert!(!two.monitor.takes_control_for(two.holders[0], &alpha));
            unmoved(&mut two, &alpha);
        }
    }

    /// A selection falls for the holder that had the row selected, and
    /// takes control of the row it falls to only where that holder does.
    #[test]
    fn a_fall_takes_control_only_for_a_holder_that_does() {
        for returning in [Returning::Retake, Returning::TakeControl] {
            let mut two = two(returning);
            let [alpha, beta] = two.showing();
            let gamma = discovered(&mut two.monitor, 3);
            two.monitor.dismiss(&beta);
            assert_eq!(two.selected(1), Some(&gamma));
            assert_eq!(two.selected(0), Some(&alpha));
            let acquired = two.asked().contains(&(gamma, Request::Acquire));
            assert_eq!(acquired, returning == Returning::TakeControl);
        }
    }

    /// Initial selection, once a session is eligible, is refused one
    /// another holder shows, and is made for no holder but the one the
    /// monitor starts with.
    #[test]
    fn a_session_another_holder_shows_is_refused_to_initial_selection() {
        for parted in [false, true] {
            let (_home, mut monitor) = monitor();
            let other = monitor.join(Returning::Retake);
            let alpha = discovered(&mut monitor, 1);
            let view = OneView::viewed(SMALL);
            let choice = Action::Choose(Choice::Select(alpha.clone()));
            monitor.act_for(other, choice, now(), &view);
            granted(&mut monitor, &alpha, 4);
            says(
                &mut monitor,
                &alpha,
                Presentation::Answered(Request::Acquire, Ok(())),
            );
            if parted {
                monitor.part(HolderId::SOLE);
            }
            let status = registry::Status {
                state: registry::State::Idle,
                changed: AT,
                episode: None,
            };
            monitor.report(&alpha, ClientEvent::Opened { status: true }, AT, &view);
            let idle = ClientEvent::Report(Report::Status(status));
            monitor.report(&alpha, idle, AT, &view);
            asked(&mut monitor);
            monitor.events();
            monitor.initial.passed();
            monitor.initialise(now(), &view);
            let refused = Event::Refused {
                holder: HolderId::SOLE,
                id: alpha.clone(),
            };
            let expected = if parted { vec![] } else { vec![refused] };
            assert_eq!(monitor.events(), expected);
            assert_eq!(asked(&mut monitor), []);
            assert_eq!(monitor.selected(), None);
            assert_eq!(monitor.selected_for(other), Some(&alpha));
            assert_eq!(monitor.control(&alpha), Control::Restoring);
        }
    }

    /// A holder that parts lets go of its session at once, and shows
    /// nothing again: a choice for it is refused. Another may then show
    /// the session.
    #[test]
    fn a_holder_that_parts_yields_its_session() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        two.monitor.part(two.holders[1]);
        assert_eq!(two.asked(), [(beta.clone(), Request::Yield)]);
        assert_eq!(two.monitor.holders(), [two.holders[0]]);
        two.accepted(&beta, Request::Yield);
        assert_eq!(two.chooses(1, &beta), [refused(&two, &beta)]);
        assert_eq!(two.asked(), []);
        assert_eq!(two.chooses(0, &beta), [Event::Selected]);
        let asked = two.asked();
        assert_eq!(asked[0], (alpha, Request::Yield));
        assert_eq!(asked[1], (beta, Request::Acquire));
    }

    /// A session every holder shows is inspected, and yields its history
    /// last; one nobody shows does not (#119).
    #[test]
    fn relief_treats_every_shown_session_alike() {
        let mut two = two(Returning::Retake);
        let [alpha, beta] = two.showing();
        let gamma = discovered(&mut two.monitor, 3);
        granted(&mut two.monitor, &gamma, 2);
        let mut caches = two.monitor.caches();
        caches.sort_by_key(|cache| cache.key.clone());
        let seen: Vec<_> = caches
            .iter()
            .map(|cache| (&cache.key, cache.selected, cache.inspected.is_some()))
            .collect();
        assert_eq!(
            seen,
            [
                (&alpha, true, true),
                (&beta, true, true),
                (&gamma, false, false)
            ]
        );
    }

    /// The terminal interface's one holder is never refused, whichever way
    /// it comes to show a session: a choice, the same one again, the
    /// attention jump, a return, a fall and initial selection.
    #[test]
    fn the_one_holder_a_monitor_starts_with_is_never_refused() {
        let (_home, mut monitor) = monitor();
        assert_eq!(monitor.holders(), [HolderId::SOLE]);
        let view = OneView::viewed(SMALL);
        let (alpha, beta) = (discovered(&mut monitor, 1), discovered(&mut monitor, 2));
        let status = registry::Status {
            state: registry::State::NeedsAttention,
            changed: AT,
            episode: Some(1),
        };
        monitor.report(&alpha, ClientEvent::Opened { status: true }, AT, &view);
        let needs = ClientEvent::Report(Report::Status(status));
        monitor.report(&alpha, needs, AT, &view);
        monitor.events();
        monitor.initial.passed();
        monitor.initialise(now(), &view);
        assert_eq!(monitor.selected(), Some(&alpha));
        assert_eq!(monitor.events(), []);
        for way in [
            Choice::Select(beta.clone()),
            Choice::Select(beta.clone()),
            Choice::Jump,
            Choice::Jump,
        ] {
            let events = monitor.act(Action::Choose(way), now(), &view);
            assert_eq!(events, [Event::Selected]);
        }
        let back = Action::Choose(Choice::Return(beta.clone()));
        assert_eq!(monitor.act(back, now(), &view), []);
        assert_eq!(monitor.selected(), Some(&beta));
        monitor.dismiss(&beta);
        assert_eq!(monitor.selected(), Some(&alpha));
        assert!(matches!(monitor.events()[..], [Event::Removed { .. }]));
    }
}
