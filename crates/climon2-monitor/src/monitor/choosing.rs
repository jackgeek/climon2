//! What choosing a session does to control (spec #73, "Enter"; ADR 0019):
//! the session chosen is selected and taken, and the one selected before is
//! no longer shown, so it is yielded. Whenever the monitor comes to show
//! a session it takes control of it afresh, whoever controls it: when its
//! user chooses it, and when the selection falls to it (owner decisions,
//! 2026-12-22).
use super::*;
use crate::machine::Machine;

impl Monitor {
    /// Enter acts on the row's condition when pressed (spec #73, "Enter"):
    /// a connected row not known to be final is selected and acquired,
    /// whether or not this monitor yielded it and whoever controls it now
    /// (ADR 0019); a
    /// Starting or Unavailable row with no connected client, and a
    /// disconnected or final row, are selected without acquiring, read-only
    /// (#116). This monitor's own session has no row (owner decision on
    /// #110).
    /// Enter on a connected row also dismisses a toast covering it and
    /// acknowledges its attention once viewed (#114).
    /// A connected session another view holds is taken from that view,
    /// and one this monitor controls already is asked for nothing but its
    /// new view's size ([`Monitor::take`], #1368).
    pub(super) fn enter(
        &mut self,
        holder: HolderId,
        id: SessionAt,
        now: Instant,
        consumer: &dyn Consumer,
    ) {
        let kind = self.registry.kind(&id);
        let handed = self.held_elsewhere(holder, &id).is_some();
        if kind.is_none() || !self.choose(holder, &id) {
            return;
        }
        if kind == Some(Kind::Connected) {
            self.dismiss_toast(&id, now, consumer::view(consumer, holder));
            self.control_chosen(&id, handed, consumer);
            self.defer_acknowledgement(holder);
        }
    }

    /// Selects `id` for `holder` as its user chose, which its consumer
    /// hears. A session selected before is yielded, one another view holds
    /// is taken from it ([`Monitor::take`]), and nothing is selected
    /// automatically any more. False when it was refused.
    pub(super) fn choose(&mut self, holder: HolderId, id: &SessionAt) -> bool {
        let shown = self.take(holder, id);
        if shown {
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

    /// `holder` shows `id` again without its user choosing it (ADR 0019,
    /// #1137): a connected one this monitor held while it was shown is
    /// retaken by its control period, which the session daemon declines if
    /// anyone controlled it since. Nothing is acknowledged by it.
    pub(super) fn come_back(&mut self, holder: HolderId, id: &SessionAt, consumer: &dyn Consumer) {
        let listed = self.registry.kind(id).is_some();
        if listed && self.show(holder, id) {
            self.chosen(holder);
            self.retake(id);
            self.resize(consumer);
        }
    }

    /// Takes `id` back by the control period it was last shown under, if
    /// there is one ([`Terminal::back`]). A remote session is never
    /// retaken: the monitor link carries no Retake until #1312.
    pub(super) fn retake(&mut self, id: &SessionAt) {
        let connected = self.registry.kind(id) == Some(Kind::Connected);
        let taken = connected && id.machine == Machine::Local;
        let terminal = self.terminals.get_mut(id).filter(|_| taken);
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
    /// read-only. Its size follows with its grant. Any other holder only
    /// selects it (#1137). One another holder shows is refused, and
    /// nothing is selected.
    pub(super) fn fall(&mut self, holder: HolderId, id: Option<SessionAt>) {
        self.let_go(holder);
        let Some(id) = id.filter(|id| self.show(holder, id)) else {
            return;
        };
        let takes = self.holders.returning(holder) == Some(Returning::TakeControl);
        if takes && self.registry.kind(&id) == Some(Kind::Connected) {
            let request = self.terminal(&id).acquire();
            self.request(&id, request);
        }
    }

    /// `id` is not shown (ADR 0019): its client yields it, if it owes a
    /// Yield ([`Terminal::leave`]).
    pub(super) fn leave(&mut self, id: &SessionAt) {
        self.gives_up(id, Terminal::leave);
    }

    /// `id` stops being shown: its client yields it, and it may be retaken
    /// ([`Terminal::hidden`]).
    pub(super) fn hide(&mut self, id: &SessionAt) {
        self.gives_up(id, Terminal::hidden);
    }

    /// Sends the Yield `id`'s terminal owes. A remote session is
    /// never yielded, whatever its relay says its client selected: the
    /// monitor link carries no Yield until #1312.
    fn gives_up(&mut self, id: &SessionAt, owes: fn(&mut Terminal) -> Option<Request>) {
        let terminal = self.terminals.get_mut(id);
        let local = terminal.filter(|_| id.machine == Machine::Local);
        let owed = local.and_then(owes);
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
    /// `holder` the placeholder; the monitor never takes control back by
    /// itself. A view that only reads the session holds it from then on,
    /// taking it from the view that holds it ([`Monitor::take`]): then a
    /// session this monitor controls already is asked for nothing but its
    /// new view's size, so asking again changes nothing.
    pub(super) fn take_control(&mut self, holder: HolderId, consumer: &dyn Consumer) {
        let selected = self.selected_for(holder).cloned();
        let Some(id) = selected.filter(|id| self.placeholder_for(holder, id)) else {
            return;
        };
        let handed = self.held_elsewhere(holder, &id).is_some();
        if self.take(holder, &id) {
            self.control_chosen(&id, handed, consumer);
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

    pub(in crate::monitor) const AT: SystemTime = SystemTime::UNIX_EPOCH;
    pub(in crate::monitor) const RELAY: PublicKey = PublicKey::from_bytes([1; 32]);

    /// A consumer with room for 80 by 24 that views the selected session.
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

    pub(in crate::monitor) fn id(last: u8) -> SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    pub(in crate::monitor) fn local(last: u8) -> SessionAt {
        SessionAt::local(id(last))
    }

    /// A monitor that is never stepped, in a home of its own.
    pub(in crate::monitor) fn monitor() -> (tempfile::TempDir, Monitor) {
        let directory = tempfile::tempdir().unwrap();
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
        says(monitor, at, Presentation::Yielding);
        monitor.report(at, ClientEvent::Opened { status: false }, AT, &Viewing);
    }

    /// A local session is discovered and its client opens.
    pub(in crate::monitor) fn discovered(monitor: &mut Monitor, last: u8) -> SessionAt {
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
        opens(monitor, &local(last));
        local(last)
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
        opens(monitor, at);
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
        assert_eq!(asked(&mut monitor), [], "Beta is not selected");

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

    /// Remote sessions stay as they are until the monitor link carries
    /// Yield (#1312): one is never yielded, whatever its relay says its
    /// client selected, and keeps its control in the background.
    #[test]
    fn a_remote_session_is_never_yielded() {
        let (_home, mut monitor) = monitor();
        let remote = SessionAt::remote(RELAY, id(1));
        let session = climon2_link::Session {
            id: id(1).bytes(),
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
        opens(&mut monitor, &remote);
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
}
