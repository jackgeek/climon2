//! What choosing a session does to control (spec #73, "Enter"; ADR 0019):
//! the session chosen is selected and taken, and the one selected before is
//! no longer shown, so it is yielded. Whenever the monitor comes to show
//! a session it takes control of it afresh, whoever controls it: when its
//! user chooses it, and when the selection falls to it (owner decisions,
//! 2026-12-22).
use super::*;

impl Monitor {
    /// Enter acts on the row's condition when pressed (spec #73, "Enter"):
    /// a connected row not known to be final is selected and acquired,
    /// whether or not this monitor yielded it and whoever controls it now
    /// (ADR 0019); a
    /// Starting or Unavailable row with no connected client, and a
    /// disconnected or final row, are selected without acquiring, read-only
    /// (#116); one still selected when its client opens is taken then
    /// (#1963). This monitor's own session has no row (owner decision on
    /// #110).
    /// Enter on a connected row also dismisses a toast covering it and
    /// acknowledges its attention once viewed (#114).
    /// A connected session another view holds is taken from that view,
    /// and one this monitor controls already is asked for nothing but its
    /// new view's size ([`Monitor::take`], #1368). The session selected
    /// before goes back to the view that held it before, at that view's
    /// size, or is yielded ([`Monitor::pass_on`], #1369).
    pub(super) fn enter(
        &mut self,
        holder: HolderId,
        id: SessionAt,
        now: Instant,
        consumer: &dyn Consumer,
    ) {
        let kind = self.registry.kind(&id);
        let handed = self.held_elsewhere(holder, &id).is_some();
        if kind.is_none() || !self.choose(holder, &id, now) {
            return;
        }
        self.terminal(&id).afresh();
        if kind == Some(Kind::Connected) {
            self.dismiss_toast(holder, &id, now, consumer);
            self.control_chosen(&id, handed, consumer);
            self.defer_acknowledgement(holder);
        }
        // The session it showed before may have gone back to another view.
        self.resize(consumer);
    }

    /// Selects `id` for `holder` as its user chose, which its consumer
    /// hears. A session selected before is yielded, one another view holds
    /// is taken from it ([`Monitor::take`]), and nothing is selected
    /// automatically any more. With several views, the toast that shows
    /// goes if it is about `id` (#1137). False when it was refused.
    pub(super) fn choose(&mut self, holder: HolderId, id: &SessionAt, now: Instant) -> bool {
        let shown = self.take(holder, id);
        if shown {
            if holder != HolderId::SOLE {
                self.toasts.chosen(id, now);
            }
            self.events.push(Event::Selected);
            self.chosen(holder);
        }
        shown
    }

    /// `holder` has a selection: initial selection, which is the holder's
    /// the monitor starts with, is over.
    fn chosen(&mut self, holder: HolderId) {
        if holder == HolderId::SOLE {
            self.initial.selected();
        }
    }

    /// Whether `holder` may hold `id` again without its user choosing it:
    /// it was the last of this monitor's holders to, and no other does.
    fn may_resume(&self, holder: HolderId, id: &SessionAt) -> bool {
        let terminal = self.terminals.get(id);
        let last = terminal.is_some_and(|terminal| terminal.last_held(holder));
        // One that has parted is refused as it is to be shown the session.
        let parted = self.holders.get(holder).is_none();
        (last || parted) && self.held_elsewhere(holder, id).is_none()
    }

    /// `holder` shows `id` again without its user choosing it (ADR 0019,
    /// #1137). Where it was the last of this monitor's holders to hold
    /// `id` ([`Terminal::last_held`]), and no other does, it holds it
    /// again ([`Monitor::resume`]): a connected one is retaken by its control period, which the
    /// session daemon declines if another client controlled it since, and
    /// one that is not connected is retaken so as its next client opens.
    /// Any other is taken from nobody: `holder` has it selected and shows
    /// the take control screen ([`Monitor::defer`]), also where nobody holds it, so
    /// that it is in the way of no holder that did. Nothing is acknowledged
    /// by it, and `holder` keeps a session that it holds already. The size
    /// of a view that the session it showed before goes back to is asked
    /// for too.
    pub(super) fn come_back(&mut self, holder: HolderId, id: &SessionAt, consumer: &dyn Consumer) {
        if self.registry.kind(id).is_none() {
            return;
        }
        if self.may_resume(holder, id) {
            self.resume(holder, id);
        } else if self.holders.showing(id) != Some(holder) {
            self.defer(holder, id);
        }
        self.resize(consumer);
    }

    /// `holder` shows `id` again, which it was the last to hold, and takes
    /// it back. Where another holder shows it, which is so only while it is
    /// not connected, that one keeps it, and `holder` only reads it.
    fn resume(&mut self, holder: HolderId, id: &SessionAt) {
        if !self.show(holder, id) {
            return;
        }
        self.chosen(holder);
        if self.live(id) {
            self.retake(id);
        } else {
            self.holders.awaits(holder, id);
        }
    }

    /// `holder` opens on `id`, where its user left off (#1370; #1137).
    /// Between the views it is a choice: a connected session another view
    /// holds is taken from that view ([`Monitor::take`]). Towards every
    /// other client it is an automatic return: one this monitor does not
    /// control is only asked for by its control period
    /// ([`Monitor::retake`]), so nobody loses it who took it since. Like
    /// that return it acknowledges nothing.
    pub(super) fn reopen(&mut self, holder: HolderId, id: &SessionAt, consumer: &dyn Consumer) {
        if self.registry.kind(id).is_some() && self.take(holder, id) {
            self.chosen(holder);
            self.retake(id);
        }
        self.resize(consumer);
    }

    /// Takes `id` back by the control period it was last shown under, if
    /// there is one ([`Terminal::back`]). A remote session is retaken as
    /// a local one where its client opened with `yield-v1`, which a hub
    /// monitor asks for only on a link that carries Retake (#1312).
    pub(super) fn retake(&mut self, id: &SessionAt) {
        let connected = self.registry.kind(id) == Some(Kind::Connected);
        let terminal = self.terminals.get_mut(id).filter(|_| connected);
        let request = terminal.and_then(Terminal::back);
        self.request(id, request);
    }

    /// `id`'s row went, and with it the selection of every view that had it
    /// selected, held or read: each falls to the row now at its place
    /// among the rows `before` and `after` ([`Monitor::fall`]), the one
    /// that held it first.
    pub(super) fn fall_each(&mut self, id: &SessionAt, before: &[View], after: &[View]) {
        for holder in self.holders.selecting(id) {
            self.fall(holder, delete::fallback(id, &ids(before), &ids(after)));
        }
    }

    /// `holder`'s selection falls to `id` because the row it selected went
    /// away. Where a holder takes control of every session it comes to
    /// show ([`Returning::TakeControl`]), it takes control of this one as
    /// Enter on its row would, whoever controls it (owner decision,
    /// 2026-12-22): a connected row is acquired, and any other is selected
    /// read-only until its client opens (#1963). Its size follows with its
    /// grant. It is refused one that another holder shows, and has nothing
    /// selected then. Any other holder only selects it (#1137), and shows
    /// the take control screen for one that another holder shows
    /// ([`Monitor::defer`]): it takes nothing from anyone, and is not left
    /// with nothing.
    pub(super) fn fall(&mut self, holder: HolderId, id: Option<SessionAt>) {
        self.let_go(holder);
        let Some(id) = id else {
            return;
        };
        let takes = self.holders.returning(holder) == Some(Returning::TakeControl);
        if !takes && self.held_elsewhere(holder, &id).is_some() {
            self.defer(holder, &id);
        } else if self.show(holder, &id) && takes {
            self.control_fallen(&id);
        }
    }

    /// Control of `id`, which the selection of a holder that takes control
    /// of what it shows fell to: asked for afresh where it is connected.
    fn control_fallen(&mut self, id: &SessionAt) {
        if self.registry.kind(id) == Some(Kind::Connected) {
            let request = self.terminal(id).acquire();
            self.request(id, request);
        }
    }

    /// `id` is not shown (ADR 0019): its client yields it, if it owes a
    /// Yield ([`Terminal::leave`]).
    pub(super) fn leave(&mut self, id: &SessionAt) {
        self.gives_up(id, Terminal::leave);
    }

    /// The view of `from` stops showing `id`: its client yields it, and it
    /// may be retaken ([`Terminal::hidden`]).
    pub(super) fn hide(&mut self, from: HolderId, id: &SessionAt) {
        self.gives_up(id, |terminal| terminal.hidden(from));
    }

    /// Sends the Yield `id`'s terminal owes. A remote session's owes one
    /// as a local one's does, where its client opened with `yield-v1`: a
    /// hub monitor asks for that only on a link that carries Yield, and
    /// declines unsent a Yield no link carries (#1312).
    fn gives_up(&mut self, id: &SessionAt, owes: impl FnOnce(&mut Terminal) -> Option<Request>) {
        let owed = self.terminals.get_mut(id).and_then(owes);
        self.request(id, owed);
    }

    /// Initial selection (spec #73): once collection has ended, the first
    /// eligible row is selected and acquired, at most once and never over
    /// an existing selection. Any open modal stays open over it. It is made
    /// for the holder the monitor starts with, while it has one.
    pub(super) fn initialise(&mut self, now: Instant, consumer: &dyn Consumer) {
        if self.holders.get(HolderId::SOLE).is_none() {
            return;
        }
        let first = self.initial.choose(&self.registry, now);
        if let Some(id) = first.filter(|id| self.show(HolderId::SOLE, id)) {
            self.acquire(&id, consumer);
        }
    }

    /// Takes control of `id` explicitly, as its user chose, whoever
    /// controls it: the last takeover wins. Then keeps the selected
    /// controller's size.
    pub(super) fn acquire(&mut self, id: &SessionAt, consumer: &dyn Consumer) {
        let request = self.terminal(id).acquire();
        self.request(id, request);
        self.resize(consumer);
    }

    /// Taking control acquires the selected session while it shows
    /// `holder` the take control screen; the monitor never takes control back by
    /// itself. A view that only reads the session holds it from then on,
    /// taking it from the view that holds it ([`Monitor::take`]): then a
    /// session this monitor controls already is asked for nothing but its
    /// new view's size, so asking again changes nothing. It acknowledges
    /// the session's attention once viewed, as a choice does (STA-08;
    /// #1137).
    pub(super) fn take_control(&mut self, holder: HolderId, consumer: &dyn Consumer) {
        let selected = self.selected_for(holder).cloned();
        let Some(id) = selected.filter(|id| self.takes_control_for(holder, id)) else {
            return;
        };
        let handed = self.held_elsewhere(holder, &id).is_some();
        if self.take(holder, &id) {
            self.control_chosen(&id, handed, consumer);
            self.defer_acknowledgement(holder);
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    //! The monitor hears only what a test tells it, in the order the test
    //! tells it: its sessions have no client, so the supervisor reports
    //! each request back unsent, and a test reads what was asked.
    use super::*;
    use crate::{Presence, toast::Toast};
    use climon2_core::{layout::ExecutableHome, protocol::TerminalSize};
    use climon2_embed::load;
    use climon2_test_home::{TempHome, temp_home};

    pub(in crate::monitor) const AT: SystemTime = SystemTime::UNIX_EPOCH;
    pub(in crate::monitor) const RELAY: PublicKey = PublicKey::from_bytes([1; 32]);

    /// A consumer that views the selected session on a host too small for
    /// it, so that no Resize is asked for beside what a test looks at.
    pub(in crate::monitor) struct Viewing;

    impl Consumer for Viewing {
        fn presence(&self) -> Presence {
            Presence::Viewed
        }

        fn highlighted(&self, _: &[View]) -> Option<Option<SessionAt>> {
            None
        }

        fn focused(&self) -> bool {
            true
        }

        fn size(&self) -> Option<TerminalSize> {
            None
        }

        fn fits(&self, _: &Toast) -> bool {
            true
        }

        fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
            false
        }
    }

    /// [`Viewing`], with room for 80 by 24.
    pub(in crate::monitor) struct Roomy;

    impl Consumer for Roomy {
        fn presence(&self) -> Presence {
            Viewing.presence()
        }

        fn highlighted(&self, rows: &[View]) -> Option<Option<SessionAt>> {
            Viewing.highlighted(rows)
        }

        fn focused(&self) -> bool {
            Viewing.focused()
        }

        fn size(&self) -> Option<TerminalSize> {
            Some(TerminalSize { cols: 80, rows: 24 })
        }

        fn fits(&self, toast: &Toast) -> bool {
            Viewing.fits(toast)
        }

        fn obscures(&self, toast: &Toast, geometry: Option<(u16, u16)>) -> bool {
            Viewing.obscures(toast, geometry)
        }
    }

    pub(in crate::monitor) fn id(last: u8) -> SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    pub(in crate::monitor) fn local(last: u8) -> SessionAt {
        SessionAt::local(id(last))
    }

    /// A monitor that is never stepped, in a home of its own.
    pub(in crate::monitor) fn monitor() -> (TempHome, Monitor) {
        let directory = temp_home();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let executables = home.join("executables");
        std::fs::create_dir_all(&executables).unwrap();
        let monitor = Monitor::start(Inputs {
            home: HomeLayout::at(&home).unwrap(),
            load: load::loader(ExecutableHome::new(&executables).unwrap()),
            config: MonitorConfig::parse(b"").unwrap(),
            own: None,
            filter: "off".to_owned(),
            dispatch: tracing::Dispatch::none(),
            link_clock: Arc::new(System),
            look_clock: Arc::new(System),
            schedule_clock: Arc::new(System),
            shutdown_clock: Arc::new(crate::Shutdown),
            toasts: Timings::default(),
        })
        .unwrap();
        (directory, monitor)
    }

    pub(in crate::monitor) fn says(
        monitor: &mut Monitor,
        at: &SessionAt,
        presentation: Presentation,
    ) {
        let event = ClientEvent::Presentation(presentation);
        monitor.report(at, event, AT, &Viewing);
    }

    /// `at`'s client opens with `yield-v1` selected: its row is connected.
    pub(in crate::monitor) fn opens(monitor: &mut Monitor, at: &SessionAt) {
        opens_for(monitor, at, &Viewing);
    }

    /// [`opens`], while `consumer` shows the selected session.
    pub(in crate::monitor) fn opens_for(
        monitor: &mut Monitor,
        at: &SessionAt,
        consumer: &dyn Consumer,
    ) {
        says(monitor, at, Presentation::Yielding);
        monitor.report(at, ClientEvent::Opened { status: false }, AT, consumer);
    }

    /// A local session is discovered and its client opens.
    pub(in crate::monitor) fn discovered(monitor: &mut Monitor, last: u8) -> SessionAt {
        let at = starting(monitor, last);
        opens(monitor, &at);
        at
    }

    /// A local session is discovered, its client still starting.
    pub(in crate::monitor) fn starting(monitor: &mut Monitor, last: u8) -> SessionAt {
        let metadata = serde_json::from_value(serde_json::json!({
            "format_version": 1, "session_id": id(last).as_str(), "socket_path": "/tmp/s",
            "daemon_pid": 1, "daemon_start_time": 0, "command": "fake", "args": [],
            "cwd": "/", "depth": 1, "created_at": "2026-11-27T09:30:00.000Z",
            "climon2_version": "0.1.0"
        }))
        .unwrap();
        monitor
            .registry
            .discovered(metadata, registry::Found::Live, AT);
        local(last)
    }

    /// The relay advertises a session, whose client is still starting.
    fn advertised(monitor: &mut Monitor, last: u8) -> SessionAt {
        let session = climon2_link::Session {
            id: id(last).bytes(),
            encoding: 1,
            command: b"vim".to_vec(),
            arguments: Vec::new(),
            working_directory: b"/home/sam".to_vec(),
            depth: 1,
            created_at: *b"2026-11-27T09:30:00.000Z",
            release: "2.4.0".to_owned(),
        };
        monitor.heard(
            Heard::Advertised(RELAY, Advertisement::Session(session)),
            AT,
        );
        SessionAt::remote(RELAY, id(last))
    }

    /// The session daemon grants `at` control in `period`.
    pub(in crate::monitor) fn granted(monitor: &mut Monitor, at: &SessionAt, period: u64) {
        let authority = Authority {
            generation: 1,
            period,
            restoration: 1,
        };
        let geometry = climon2_vt::Geometry::for_host(80, 24).unwrap();
        says(monitor, at, Presentation::Granted(authority, geometry));
    }

    /// The session daemon accepts `at`'s Yield.
    fn yielded(monitor: &mut Monitor, at: &SessionAt) {
        says(monitor, at, Presentation::Answered(Request::Yield, Ok(())));
    }

    /// Enter on `at`'s row.
    pub(in crate::monitor) fn enters(monitor: &mut Monitor, at: &SessionAt) {
        monitor.act(
            Action::Choose(Choice::Select(at.clone())),
            crate::clipboard::tests::epoch(),
            &Viewing,
        );
    }

    /// The requests the monitor asked of each session's client since the
    /// last call, in order: every command it gave has been acted on once
    /// the supervisor answers.
    pub(in crate::monitor) fn asked(monitor: &mut Monitor) -> Vec<(SessionAt, Request)> {
        let _ = monitor.supervisor.answered();
        let mut asked = Vec::new();
        while let Ok((at, event)) = monitor.supervisor.reports.try_recv() {
            if let ClientEvent::Presentation(Presentation::Answered(request, Err(_))) = event {
                asked.push((at, request));
            }
        }
        asked
    }

    /// CTL-02 (Contract): choosing another session yields the one shown
    /// until then, and choosing it again takes control of it afresh, once
    /// its Yield is answered, as choosing any session does: one never yielded, and one chosen where
    /// it already shows (owner decision, 2026-12-22).
    #[test]
    fn ctl_02_switching_away_yields_and_choosing_again_takes_control_afresh() {
        let (_home, mut monitor) = monitor();
        let (alpha, beta) = (discovered(&mut monitor, 1), discovered(&mut monitor, 2));
        enters(&mut monitor, &alpha);
        assert_eq!(asked(&mut monitor), [(alpha.clone(), Request::Acquire)]);
        granted(&mut monitor, &alpha, 4);
        says(
            &mut monitor,
            &alpha,
            Presentation::Answered(Request::Acquire, Ok(())),
        );
        assert_eq!(asked(&mut monitor), [], "a shown session is not yielded");
        assert_eq!(monitor.control(&alpha), Control::Restoring);

        enters(&mut monitor, &beta);
        assert_eq!(
            asked(&mut monitor),
            [
                (alpha.clone(), Request::Yield),
                (beta.clone(), Request::Acquire)
            ]
        );
        assert_eq!(monitor.control(&alpha), Control::NotControlling);
        granted(&mut monitor, &beta, 9);
        says(
            &mut monitor,
            &beta,
            Presentation::Answered(Request::Acquire, Ok(())),
        );
        enters(&mut monitor, &beta);
        assert_eq!(
            asked(&mut monitor),
            [(beta.clone(), Request::Acquire)],
            "chosen where it shows"
        );

        enters(&mut monitor, &alpha);
        assert_eq!(asked(&mut monitor), [(beta.clone(), Request::Yield)]);
        assert_eq!(monitor.control(&alpha), Control::Acquiring);
        yielded(&mut monitor, &alpha);
        assert_eq!(asked(&mut monitor), [(alpha.clone(), Request::Acquire)]);
        assert_eq!(monitor.control(&alpha), Control::Acquiring);

        yielded(&mut monitor, &beta);
        assert_eq!(asked(&mut monitor), [], "Beta is not shown");
        enters(&mut monitor, &beta);
        assert_eq!(
            asked(&mut monitor),
            [(beta.clone(), Request::Acquire)],
            "answered before it is chosen"
        );
    }

    /// CTL-02 (Contract): a selection that falls to a session, because
    /// the row selected went away, shows that session, so the monitor
    /// takes control of it as it does of one its user chooses, whether or
    /// not it ever controlled it (owner decision, 2026-12-22). With no
    /// row left nothing is selected and nothing asked.
    #[test]
    fn a_selection_that_falls_to_a_session_takes_control_of_it() {
        let (_home, mut monitor) = monitor();
        let (alpha, beta) = (discovered(&mut monitor, 1), discovered(&mut monitor, 2));
        let gamma = discovered(&mut monitor, 3);
        enters(&mut monitor, &alpha);
        granted(&mut monitor, &alpha, 4);
        enters(&mut monitor, &beta);
        granted(&mut monitor, &beta, 9);
        asked(&mut monitor);

        monitor.dismiss(&beta);
        assert_eq!(monitor.selected(), Some(&gamma), "the row now at its place");
        assert_eq!(asked(&mut monitor), [(gamma.clone(), Request::Acquire)]);
        assert_eq!(monitor.control(&gamma), Control::Acquiring);

        monitor.dismiss(&gamma);
        assert_eq!(monitor.selected(), Some(&alpha), "the row before it");
        yielded(&mut monitor, &alpha);
        assert_eq!(asked(&mut monitor), [(alpha.clone(), Request::Acquire)]);
        monitor.dismiss(&alpha);
        assert_eq!(monitor.selected(), None);
        assert_eq!(asked(&mut monitor), []);
    }

    /// `at`'s connection ends, and its next client opens.
    pub(in crate::monitor) fn reconnects(monitor: &mut Monitor, at: &SessionAt) {
        monitor.report(at, ClientEvent::Ended, AT, &Viewing);
        opens_for(monitor, at, &Roomy);
    }

    /// LOSS-06 (Contract; owner decision, 2026-12-22): the selected
    /// session's connection ends while the monitor controls it. As its
    /// next client opens the monitor takes control of it again, once. A
    /// session whose control another client had taken is not taken back,
    /// nor is one that is not selected.
    #[test]
    fn a_selected_session_controlled_when_its_connection_ended_is_taken_again() {
        let (_home, mut monitor) = monitor();
        let (alpha, beta) = (discovered(&mut monitor, 1), discovered(&mut monitor, 2));
        enters(&mut monitor, &alpha);
        granted(&mut monitor, &alpha, 4);
        asked(&mut monitor);
        reconnects(&mut monitor, &alpha);
        assert_eq!(asked(&mut monitor), [(alpha.clone(), Request::Acquire)]);
        granted(&mut monitor, &alpha, 5);
        says(
            &mut monitor,
            &alpha,
            Presentation::Answered(Request::Acquire, Ok(())),
        );
        reconnects(&mut monitor, &beta);
        let others = asked(&mut monitor);
        let of_beta = others.iter().any(|(at, _)| *at == beta);
        assert!(!of_beta, "Beta is not selected: {others:?}");

        let taken = Presentation::Revoked(crate::terminal::Revocation::Takeover);
        says(&mut monitor, &alpha, taken);
        reconnects(&mut monitor, &alpha);
        assert_eq!(asked(&mut monitor), [], "another client took it");
        assert_eq!(monitor.control(&alpha), Control::NotControlling);
    }

    /// CTL-04 (Contract): control granted for a session that is not shown
    /// is yielded at once. Choosing that session later takes control of
    /// it, as any choice does.
    #[test]
    fn ctl_04_a_promotion_for_a_session_not_shown_is_yielded_at_once() {
        let (_home, mut monitor) = monitor();
        let (alpha, beta) = (discovered(&mut monitor, 1), discovered(&mut monitor, 2));
        enters(&mut monitor, &alpha);
        granted(&mut monitor, &alpha, 4);
        asked(&mut monitor);
        granted(&mut monitor, &beta, 7);
        assert_eq!(asked(&mut monitor), [(beta.clone(), Request::Yield)]);
        assert_eq!(monitor.control(&beta), Control::NotControlling);
        assert_eq!(monitor.control(&alpha), Control::Restoring);
        yielded(&mut monitor, &beta);

        enters(&mut monitor, &beta);
        assert_eq!(
            asked(&mut monitor),
            [
                (alpha.clone(), Request::Yield),
                (beta.clone(), Request::Acquire)
            ]
        );
        assert_eq!(monitor.control(&beta), Control::Acquiring);
    }

    /// A selection that falls away yields the session it leaves, and the
    /// monitor then shows none.
    #[test]
    fn a_selection_that_falls_away_yields_the_session_it_leaves() {
        let (_home, mut monitor) = monitor();
        let alpha = discovered(&mut monitor, 1);
        enters(&mut monitor, &alpha);
        granted(&mut monitor, &alpha, 4);
        asked(&mut monitor);
        monitor.let_go(HolderId::SOLE);
        assert_eq!(asked(&mut monitor), [(alpha.clone(), Request::Yield)]);
        assert_eq!(monitor.selected(), None);
        monitor.let_go(HolderId::SOLE);
        assert_eq!(asked(&mut monitor), []);
    }

    /// The attention jump takes control of the session it selects, as any
    /// choice of its user does, and asks for nothing where the monitor
    /// already controls the session.
    #[test]
    fn the_attention_jump_takes_control_unless_it_is_held() {
        let (_home, mut monitor) = monitor();
        let (alpha, beta) = (discovered(&mut monitor, 1), discovered(&mut monitor, 2));
        monitor.fall(HolderId::SOLE, Some(alpha));
        let status = registry::Status {
            state: registry::State::NeedsAttention,
            changed: AT,
            episode: Some(1),
        };
        let needs = ClientEvent::Report(registry::Report::Status(status));
        monitor.report(&beta, needs, AT, &Viewing);
        let _ = asked(&mut monitor);
        let jumps = |monitor: &mut Monitor| {
            let now = crate::clipboard::tests::epoch();
            monitor.act(Action::Choose(Choice::Jump), now, &Viewing);
        };
        jumps(&mut monitor);
        assert_eq!(monitor.selected(), Some(&beta));
        assert_eq!(asked(&mut monitor), [(beta.clone(), Request::Acquire)]);
        granted(&mut monitor, &beta, 5);
        jumps(&mut monitor);
        let again = asked(&mut monitor);
        assert!(!again.contains(&(beta, Request::Acquire)), "{again:?}");
    }

    /// ADR 0019 (#1312): a remote session whose client opened with
    /// `yield-v1` is yielded when it stops being shown, and when it is
    /// promoted in the background, as a local one is.
    #[test]
    fn a_remote_session_that_opened_with_yield_is_yielded_as_a_local_one() {
        let (_home, mut monitor) = monitor();
        let remote = advertised(&mut monitor, 1);
        opens(&mut monitor, &remote);
        let beta = discovered(&mut monitor, 2);
        enters(&mut monitor, &remote);
        granted(&mut monitor, &remote, 4);
        asked(&mut monitor);
        enters(&mut monitor, &beta);
        let yielded = (remote.clone(), Request::Yield);
        let acquired = (beta.clone(), Request::Acquire);
        assert_eq!(asked(&mut monitor), [yielded.clone(), acquired]);
        says(
            &mut monitor,
            &remote,
            Presentation::Answered(Request::Yield, Ok(())),
        );
        assert_eq!(monitor.control(&remote), Control::NotControlling);
        granted(&mut monitor, &remote, 5);
        assert_eq!(asked(&mut monitor), [yielded], "promoted while not shown");
    }

    /// A remote session whose client opened without `yield-v1`, as on a
    /// link that carries no Yield, is never yielded: it keeps its control
    /// in the background.
    #[test]
    fn a_remote_session_that_opened_without_yield_is_never_yielded() {
        let (_home, mut monitor) = monitor();
        let remote = advertised(&mut monitor, 1);
        monitor.report(&remote, ClientEvent::Opened { status: false }, AT, &Viewing);
        let beta = discovered(&mut monitor, 2);
        enters(&mut monitor, &remote);
        granted(&mut monitor, &remote, 4);
        asked(&mut monitor);
        enters(&mut monitor, &beta);
        assert_eq!(asked(&mut monitor), [(beta.clone(), Request::Acquire)]);
        assert_eq!(monitor.control(&remote), Control::Restoring);
        granted(&mut monitor, &remote, 5);
        assert_eq!(asked(&mut monitor), []);
        enters(&mut monitor, &remote);
        assert_eq!(asked(&mut monitor), [(remote, Request::Acquire)]);
    }

    /// A row on this machine or behind a relay, its client still starting.
    const ROWS: [fn(&mut Monitor, u8) -> SessionAt; 2] = [starting, advertised];

    /// Another client takes `at` from this monitor.
    fn taken_from(monitor: &mut Monitor, at: &SessionAt) {
        let taken = Presentation::Revoked(crate::terminal::Revocation::Takeover);
        says(monitor, at, taken);
    }

    fn acquired(at: &SessionAt) -> [(SessionAt, Request); 1] {
        [(at.clone(), Request::Acquire)]
    }

    /// CTL-02 (Contract, #1963): a row selected while its client is still
    /// starting, by Enter or by a selection that falls to it, is taken as
    /// that client opens, with nothing pressed and once only.
    #[test]
    fn ctl_02_a_row_selected_while_starting_is_taken_as_its_client_opens() {
        let falls = |monitor: &mut Monitor, at: &SessionAt| {
            monitor.fall(HolderId::SOLE, Some(at.clone()));
        };
        for row in ROWS {
            for selects in [enters, falls] {
                let (_home, mut monitor) = monitor();
                let alpha = row(&mut monitor, 1);
                selects(&mut monitor, &alpha);
                assert_eq!(asked(&mut monitor), [], "it has no client");
                opens_for(&mut monitor, &alpha, &Roomy);
                assert_eq!(asked(&mut monitor), acquired(&alpha));
                assert_eq!(monitor.control(&alpha), Control::Acquiring);
                monitor.resize(&Roomy);
                assert_eq!(asked(&mut monitor), [], "once");
            }
        }
    }

    /// CTL-02 (Contract, #1963): a row whose client failed or was lost
    /// before the monitor controlled it is taken as its next client opens,
    /// each time, and so is one selected, or left and selected again, while
    /// it has none.
    #[test]
    fn ctl_02_an_unavailable_row_is_taken_as_it_connects_again() {
        for row in ROWS {
            let (_home, mut monitor) = monitor();
            let (alpha, beta) = (row(&mut monitor, 1), row(&mut monitor, 2));
            monitor.report(&alpha, ClientEvent::Ended, AT, &Viewing);
            enters(&mut monitor, &alpha);
            for _ in 0..2 {
                opens_for(&mut monitor, &alpha, &Roomy);
                assert_eq!(asked(&mut monitor), acquired(&alpha));
                monitor.report(&alpha, ClientEvent::Ended, AT, &Viewing);
            }
            enters(&mut monitor, &beta);
            enters(&mut monitor, &alpha);
            opens_for(&mut monitor, &alpha, &Roomy);
            assert_eq!(asked(&mut monitor), acquired(&alpha));
        }
    }

    /// CTL-02 (Contract, #1963): a session the monitor stopped showing
    /// before its client opened is not taken.
    #[test]
    fn ctl_02_a_session_left_before_its_client_opens_is_not_taken() {
        for row in ROWS {
            let (_home, mut monitor) = monitor();
            let (alpha, beta) = (row(&mut monitor, 1), row(&mut monitor, 2));
            enters(&mut monitor, &alpha);
            enters(&mut monitor, &beta);
            opens_for(&mut monitor, &alpha, &Roomy);
            assert_eq!(asked(&mut monitor), []);
            monitor.let_go(HolderId::SOLE);
            opens_for(&mut monitor, &beta, &Roomy);
            assert_eq!(asked(&mut monitor), []);
        }
    }

    /// CTL-09 (Contract, #1963): a session another client took from this
    /// monitor is not taken as its client opens, however often its
    /// connection is lost, until the user asks for it again, by Enter on
    /// its row while it has no client, or the selection falls to it anew.
    /// One the session daemon gave back meanwhile is the monitor's as any
    /// other.
    #[test]
    fn ctl_09_a_session_another_client_took_is_not_taken_as_its_client_opens() {
        let falls = |monitor: &mut Monitor, at: &SessionAt| {
            monitor.fall(HolderId::SOLE, Some(at.clone()));
        };
        for row in ROWS {
            for asks in [enters, falls] {
                let (_home, mut monitor) = monitor();
                let alpha = row(&mut monitor, 1);
                opens_for(&mut monitor, &alpha, &Roomy);
                enters(&mut monitor, &alpha);
                granted(&mut monitor, &alpha, 4);
                asked(&mut monitor);
                taken_from(&mut monitor, &alpha);
                for _ in 0..2 {
                    reconnects(&mut monitor, &alpha);
                    assert_eq!(asked(&mut monitor), []);
                    assert_eq!(monitor.control(&alpha), Control::NotControlling);
                }
                monitor.report(&alpha, ClientEvent::Ended, AT, &Viewing);
                asks(&mut monitor, &alpha);
                opens_for(&mut monitor, &alpha, &Roomy);
                assert_eq!(asked(&mut monitor), acquired(&alpha));

                granted(&mut monitor, &alpha, 6);
                taken_from(&mut monitor, &alpha);
                granted(&mut monitor, &alpha, 8);
                asked(&mut monitor);
                reconnects(&mut monitor, &alpha);
                assert_eq!(asked(&mut monitor), acquired(&alpha));
            }
        }
    }

    /// LIM-03 (Contract, #119, #1963): a session whose client the monitor
    /// dropped, for an update over its model's limit, is not taken as its
    /// next clients open, which would bring the same update again, until
    /// the user asks for it. What the dropped client still delivers, a
    /// grant included, changes nothing.
    #[test]
    fn lim_03_a_session_the_monitor_dropped_is_not_taken_as_its_client_opens() {
        for row in ROWS {
            let (_home, mut monitor) = monitor();
            monitor.model.bytes = 1;
            let alpha = row(&mut monitor, 1);
            opens_for(&mut monitor, &alpha, &Roomy);
            enters(&mut monitor, &alpha);
            granted(&mut monitor, &alpha, 4);
            let geometry = climon2_vt::Geometry::for_host(80, 24).unwrap();
            let begun = Authority {
                generation: 1,
                period: 4,
                restoration: 1,
            };
            says(&mut monitor, &alpha, Presentation::Begin(begun, geometry));
            granted(&mut monitor, &alpha, 5);
            asked(&mut monitor);
            for _ in 0..2 {
                reconnects(&mut monitor, &alpha);
                assert_eq!(asked(&mut monitor), []);
            }
            enters(&mut monitor, &alpha);
            assert_eq!(asked(&mut monitor), acquired(&alpha));
        }
    }

    /// What happens to a session on the too small host.
    type Happens = fn(&mut Monitor, &SessionAt);

    /// TRM-04 (Contract, #1963): on a host too small to show the session
    /// it is not taken as its client opens. Once the host has room the
    /// monitor comes to show it, and takes it, once; not if its connection
    /// was lost, its command ended or another was selected meanwhile.
    #[test]
    fn trm_04_a_session_that_opens_on_a_too_small_host_is_taken_once_there_is_room() {
        let ends = |monitor: &mut Monitor, at: &SessionAt| {
            monitor.report(at, ClientEvent::Ended, AT, &Viewing);
        };
        let finishes = |monitor: &mut Monitor, at: &SessionAt| {
            says(monitor, at, Presentation::Final);
        };
        let leaves = |monitor: &mut Monitor, _: &SessionAt| monitor.let_go(HolderId::SOLE);
        let stays = |_: &mut Monitor, _: &SessionAt| {};
        let cases: [(Happens, bool); 4] = [
            (stays, true),
            (ends, false),
            (finishes, false),
            (leaves, false),
        ];
        for row in ROWS {
            for (at, (happens, taken)) in cases.into_iter().enumerate() {
                let (_home, mut monitor) = monitor();
                let alpha = row(&mut monitor, 1);
                enters(&mut monitor, &alpha);
                opens(&mut monitor, &alpha);
                monitor.resize(&Viewing);
                assert_eq!(asked(&mut monitor), []);
                assert_eq!(monitor.control(&alpha), Control::NotControlling);
                happens(&mut monitor, &alpha);
                monitor.resize(&Roomy);
                let expected: &[_] = if taken { &acquired(&alpha) } else { &[] };
                assert_eq!(asked(&mut monitor), expected, "case {at}");
                monitor.resize(&Roomy);
                assert_eq!(asked(&mut monitor), [], "once");
            }
        }
    }
}
