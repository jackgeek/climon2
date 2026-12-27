//! What the monitor hears as it is stepped: discovery's batches, its
//! clients' reports and what the relays' links heard.
use super::*;
use crate::annotations::Annotating;

impl Monitor {
    /// Applies what discovery reported since the last step, asking for a
    /// client for each session that now needs one, then client reports in
    /// fair turns: each client's at most `ui.client_quantum_ms` at a time,
    /// all at most `ui.background_quantum_ms` this step (#119). The rest
    /// waits for the next step, still charged to its client, which is not
    /// drained meanwhile once its reports fill its allowance.
    pub(super) fn collect(&mut self, clock: &dyn Clock, consumer: &dyn Consumer) {
        let now = clock.wall();
        self.discover(now, clock);
        self.hear(now);
        self.pairing();
        self.watched();
        self.follow_shown(now);
        self.remote.publish();
        while let Ok((id, event)) = self.supervisor.reports.try_recv() {
            self.work.push(id, event);
        }
        self.work.begin(clock.now());
        while let Some((id, event)) = self.work.next(clock.now()) {
            let bytes = supervisor::footprint(&id, &event);
            self.report(&id, event, now, consumer);
            self.supervisor.processed(&id, bytes);
        }
        self.copy_ended(clock.now());
        self.initialise(clock.now(), consumer);
    }

    /// What discovery found since the last step: batches of sessions, and
    /// the end of each pass.
    pub(super) fn discover(&mut self, now: SystemTime, clock: &dyn Clock) {
        while let Ok(found) = self.discovery.found.try_recv() {
            match found {
                Found::Batch(batch) => self.batch(batch, now, clock),
                Found::Pass(progress) => {
                    self.registry.pass(incomplete(&progress));
                    self.initial.passed();
                }
            }
        }
    }

    /// What the relays' links heard since the last step: a new link
    /// connection discards what its relay advertised before, and nothing
    /// retries those sessions' clients; each advertisement adds, replaces
    /// or withdraws a remote row; a relay that refused its link as
    /// incompatible has its rows say so.
    pub(super) fn hear(&mut self, now: SystemTime) {
        for heard in self.remote.heard() {
            self.heard(heard, now);
        }
    }

    /// Applies one thing a relay's link heard at `now`.
    pub(super) fn heard(&mut self, heard: Heard, now: SystemTime) {
        match heard {
            Heard::Linked { relay, .. } => self.relinked(relay, now),
            Heard::Advertised(relay, advertisement) => {
                self.advertised(relay, advertisement, now);
            }
            Heard::Reported(..) | Heard::Down { .. } => {}
        }
    }

    /// Each relay's rows follow how it is shown, once that moves (#789):
    /// a relay being dialled says so, and one whose link is down says
    /// why; a linked one's rows come back with what it advertises.
    pub(super) fn follow_shown(&mut self, now: SystemTime) {
        for (relay, standing) in self.remote.moved() {
            match standing {
                Standing::Dialling => self.dialling(&relay, now),
                Standing::Linked => {}
                Standing::Down { ending, next } => self.down(relay, ending, next.is_some(), now),
            }
        }
    }

    /// `relay`'s link went down at `now` as `ending` says, and is dialled
    /// again when `redialled`: its rows recover while it is redialled or
    /// for good, naming the relay and why, and say its label (#511).
    pub(super) fn down(
        &mut self,
        relay: PublicKey,
        ending: Ending,
        redialled: bool,
        now: SystemTime,
    ) {
        self.unlinked(relay);
        let reason = format!("{}: {}", self.remote.name(&relay), ending.why);
        let recovery = if redialled {
            Recovery::Retrying(reason)
        } else {
            Recovery::Rejected(reason)
        };
        self.registry.down(relay, &recovery, ending.label, now);
    }

    /// The link to `relay` that its open clients came over has ended: they
    /// went with it, though their own ends may still come, even after the
    /// next link (#1163). A selection change counts from here on (#737).
    pub(super) fn unlinked(&mut self, relay: PublicKey) {
        let mut open = self.registry.held(relay);
        open.retain(|id| self.registry.connected(id));
        self.holders.unlinked(&open);
    }

    /// A new link connection to `relay`: its fresh snapshot starts what it
    /// still serves, so nothing retries what it held before. The old one
    /// has ended, if nothing said so yet.
    pub(super) fn relinked(&mut self, relay: PublicKey, now: SystemTime) {
        self.unlinked(relay);
        self.holders.relinked(relay);
        for id in self.registry.relinked(relay, now) {
            self.supervisor.forget(id);
        }
    }

    /// Applies one advertisement from `relay`: a session that needs a
    /// client gets one through a session stream (#503), and one withdrawn
    /// is proven gone, so nothing retries it. Until a relay's snapshot
    /// completes its list may be incomplete; nothing shows that yet (#511).
    pub(super) fn advertised(
        &mut self,
        relay: PublicKey,
        advertisement: Advertisement,
        now: SystemTime,
    ) {
        match advertisement {
            Advertisement::Session(session) => {
                if let Some(subject) = self.registry.advertised(relay, session, now) {
                    self.supervisor.start_client(subject);
                }
            }
            Advertisement::Withdrawn(id) => {
                self.registry.withdrawn(relay, id);
                let id = SessionAt::remote(relay, SessionId::from_bytes(id));
                self.supervisor.forget(id);
            }
            Advertisement::SnapshotComplete => {}
        }
    }

    /// Control, display and every request's answer go to the session's
    /// terminal, a save's answer to its consumer too, a confirmed
    /// Delete's end dismisses its row (#117), typed input a client left
    /// unanswered is told to the consumer (#2114), and every other event goes
    /// to [`Monitor::beside`].
    pub(super) fn report(
        &mut self,
        id: &SessionAt,
        event: ClientEvent,
        now: SystemTime,
        consumer: &dyn Consumer,
    ) {
        match event {
            ClientEvent::Presentation(presentation) => {
                self.saved(id, &presentation);
                self.pulled(id, &presentation);
                self.unsettled(id, &presentation);
                self.present(id, presentation, consumer);
            }
            ClientEvent::Removed => self.dismiss(id),
            ClientEvent::Unanswered => self.unconfirmed(id),
            event => self.beside(id, event, now, consumer),
        }
    }

    /// A clipboard copy goes to the clipboard (#476), annotations to their
    /// row, and every other event to [`Monitor::returning`].
    fn beside(
        &mut self,
        id: &SessionAt,
        event: ClientEvent,
        now: SystemTime,
        consumer: &dyn Consumer,
    ) {
        match event {
            ClientEvent::Copy(copy) => self.copied(id, copy),
            ClientEvent::Annotations(annotating) => self.annotated(id, annotating),
            event => self.returning(id, event, now, consumer),
        }
    }

    /// Whether the session had a controller after a reconnect (#505), and
    /// that its stream fell behind (#2139), go to the take-back, and every
    /// other event to [`Monitor::client`].
    fn returning(
        &mut self,
        id: &SessionAt,
        event: ClientEvent,
        now: SystemTime,
        consumer: &dyn Consumer,
    ) {
        match event {
            ClientEvent::Controlled(_) => self.holders.found(id),
            ClientEvent::FellBehind => self.holders.behind(id),
            event => self.client(id, event, now, consumer),
        }
    }

    /// Any other client event goes to the session's row, and the command's
    /// final result and the end of the client to its terminal too. What
    /// the row announces goes to the toasts, with whether the monitor
    /// viewed the session before the event changed it.
    pub(super) fn client(
        &mut self,
        id: &SessionAt,
        event: ClientEvent,
        now: SystemTime,
        consumer: &dyn Consumer,
    ) {
        let viewed = self.views(id, consumer);
        let opened = self.opening(id, &event);
        if let Some(presentation) = ending(&event) {
            self.lost(id, &event);
            self.unsettled(id, &presentation);
            self.present(id, presentation, consumer);
        }
        if let Some(news) = self.registry.client(id, event, now) {
            self.announce(id, news, viewed);
        }
        if opened {
            self.reopened(id, consumer);
        }
    }

    /// Tells the consumer of typed input that `presentation` leaves
    /// unsettled (#2114): an answer that settles nothing, keys kept for a
    /// restoration that the end of the client takes away, or the rest of a
    /// paste under way, which a new restoration or that end cuts.
    fn unsettled(&mut self, id: &SessionAt, presentation: &Presentation) {
        let unsettled = match presentation {
            Presentation::Begin(..) => self.holders.pasting(id),
            Presentation::Ended => self.forsaken(id),
            answer => unconfirmed::unsettled(answer),
        };
        if unsettled {
            self.unconfirmed(id);
        }
    }

    /// Whether the end of `id`'s client takes away keys kept for a
    /// restoration, or the rest of a paste.
    fn forsaken(&mut self, id: &SessionAt) -> bool {
        self.terminal(id).forsakes_keys() || self.holders.pasting(id)
    }

    /// Input typed into `id` may not have arrived: its consumer hears so
    /// once a step, however much of it there is, unless the command it was
    /// for has ended.
    fn unconfirmed(&mut self, id: &SessionAt) {
        let event = Event::Unconfirmed(id.clone());
        let over = self.control(id) == Control::Ended;
        if !over && !self.events.contains(&event) {
            self.events.push(event);
        }
    }

    /// `id`'s client is open: control of it is taken as its holder does.
    /// One that takes control of what it shows does so now, or once it has
    /// room ([`Monitor::resize`]), unless that is withheld
    /// ([`Terminal::opened`]).
    fn reopened(&mut self, id: &SessionAt, consumer: &dyn Consumer) {
        let taken = self.taken(id);
        #[cfg(feature = "test-hooks")]
        crate::hooks::take_back(&id.id, taken);
        #[cfg(not(feature = "test-hooks"))]
        let _ = taken;
        self.resize(consumer);
    }

    /// Whether control of `id`, whose client is open, is to be taken by
    /// itself, settled once (#505). A test build logs what was settled
    /// (`hooks::take_back`), so that a packaged scenario knows the monitor
    /// will take nothing more by itself.
    fn taken(&mut self, id: &SessionAt) -> bool {
        match self.holders.opened(id) {
            Some(Returning::TakeControl) => self.terminal(id).opened(),
            Some(Returning::Retake) => {
                self.retake(id);
                true
            }
            None => false,
        }
    }

    /// Whether `event` opened `id`'s client: a new connection selects
    /// `annotations-v1` afresh (#861).
    fn opening(&mut self, id: &SessionAt, event: &ClientEvent) -> bool {
        let opened = matches!(event, ClientEvent::Opened { .. });
        if opened {
            self.annotated(id, Annotating::Selected(false));
            self.clipboard.opened(id);
        }
        opened
    }

    /// `id`'s client ended as `event` says: its unanswered saves are told
    /// so (#1203), and what a holder that retakes a session needs is
    /// noted: whether the monitor controlled it (#505). A client the
    /// monitor dropped itself, for an update its model refused (#119),
    /// does not count.
    pub(super) fn lost(&mut self, id: &SessionAt, event: &ClientEvent) {
        if matches!(event, ClientEvent::Ended) {
            let held = self.held_at_the_end(id);
            self.holders.lost(id, held);
            let reach = self.reach(id);
            self.clipboard.lost(id, reach);
            for saved in self.annotations.lost(id) {
                self.events.push(Event::Annotations(id.clone(), saved));
            }
        }
    }

    /// Whether the monitor controls `id`, whose client ended, so that its
    /// next client takes it back. The control period of a session shown
    /// until now is remembered for that.
    fn held_at_the_end(&mut self, id: &SessionAt) -> bool {
        let shown = self.holders.showing(id);
        let terminal = self.terminals.get_mut(id);
        let Some(terminal) = terminal.filter(|terminal| terminal.takes_back()) else {
            return false;
        };
        if let Some(holder) = shown {
            terminal.remember(holder);
        }
        true
    }

    /// A confirmed Delete is done (#117): the row is dismissed for the run
    /// and its retained cache discarded. A selected row's selection falls
    /// back to the row now at its place, else the one before it, else none,
    /// and its consumer hears of the removal to move its own highlight;
    /// the row the selection falls to is taken as a row chosen is
    /// ([`Monitor::fall`]).
    pub(super) fn dismiss(&mut self, id: &SessionAt) {
        let before = self.registry.rows();
        self.registry.dismiss(id);
        self.terminals.remove(id);
        self.clipboard.forget(id);
        self.annotations.forget(id);
        let after = self.registry.rows();
        self.fall_each(id, &before, &after);
        self.events.push(Event::Removed {
            id: id.clone(),
            before,
            after,
        });
    }

    pub(super) fn batch(&mut self, batch: Batch, now: SystemTime, clock: &dyn Clock) {
        for invalid in &batch.invalid {
            tracing::warn!(path = ?invalid.path, reason = ?invalid.reason, "invalid session metadata");
        }
        for outcome in batch.sessions {
            self.discovered(outcome, now, clock);
        }
    }

    pub(super) fn discovered(&mut self, outcome: Outcome, now: SystemTime, clock: &dyn Clock) {
        let (metadata, found) = match outcome {
            Outcome::Live(live) => (live.metadata, registry::Found::Live),
            Outcome::Uncertain(metadata, uncertainty) => {
                tracing::info!(session = %metadata.session_id, ?uncertainty, "session uncertain");
                (metadata, registry::Found::Uncertain)
            }
            Outcome::Stale(metadata, _) => {
                self.supervisor
                    .forget(SessionAt::local(metadata.session_id.clone()));
                (metadata, registry::Found::Stale)
            }
        };
        if let Some(metadata) = self.registry.discovered(metadata, found, now) {
            let id = SessionAt::local(metadata.session_id.clone());
            self.initial.started(id, clock.now());
            self.supervisor
                .start_client(Subject::Local(Box::new(metadata)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Presence, consumer::Consumer, monitor::showing::tests::now, redial, terminal::Authority,
        toast::Toast,
    };
    use climon2_core::{layout::ExecutableHome, protocol::TerminalSize};
    use climon2_embed::load;
    use climon2_test_home::temp_home;

    const RELAY: PublicKey = PublicKey::from_bytes([1; 32]);
    const AT: SystemTime = SystemTime::UNIX_EPOCH;

    /// A consumer with room for 80 by 24 that views the selected session.
    struct Viewing;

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
            Some(TerminalSize { cols: 80, rows: 24 })
        }

        fn fits(&self, _: &Toast) -> bool {
            true
        }

        fn obscures(&self, _: &Toast, _: Option<(u16, u16)>) -> bool {
            false
        }
    }

    fn id(last: u8) -> SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    fn remote(last: u8) -> SessionAt {
        SessionAt::remote(RELAY, id(last))
    }

    /// A monitor that is never stepped: it hears only what a test tells
    /// it, in the order the test tells it.
    fn monitor(home: &std::path::Path) -> Monitor {
        let executables = home.join("executables");
        std::fs::create_dir_all(&executables).unwrap();
        Monitor::start(Inputs {
            home: HomeLayout::at(home).unwrap(),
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
        .unwrap()
    }

    /// The relay advertises both its sessions.
    fn advertises(monitor: &mut Monitor) {
        for last in [1, 2] {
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
            let advertised = Advertisement::Session(session);
            monitor.heard(Heard::Advertised(RELAY, advertised), AT);
        }
    }

    /// The client of `last` says `event`.
    fn says(monitor: &mut Monitor, last: u8, event: ClientEvent) {
        monitor.report(&remote(last), event, AT, &Viewing);
    }

    /// A fresh client of `last` opens, its relay having found the session
    /// with no controller.
    fn opens(monitor: &mut Monitor, last: u8) {
        says(monitor, last, ClientEvent::Controlled(false));
        says(monitor, last, ClientEvent::Opened { status: false });
    }

    /// Selects `last`, and asks for control of it while its row is
    /// connected, as Enter does.
    fn selects(monitor: &mut Monitor, last: u8) {
        monitor.choose(HolderId::SOLE, &remote(last), now());
        if monitor.registry.connected(&remote(last)) {
            monitor.acquire(&remote(last), &Viewing);
        }
    }

    /// Control of `last` is granted.
    fn granted(monitor: &mut Monitor, last: u8) {
        let authority = Authority {
            generation: 1,
            period: 1,
            restoration: 1,
        };
        let geometry = climon2_vt::Geometry::for_host(80, 24).unwrap();
        let granted = Presentation::Granted(authority, geometry);
        says(monitor, last, ClientEvent::Presentation(granted));
    }

    /// What can come between the loss of a link and the session's return.
    #[derive(Clone, Copy, Debug)]
    enum Step {
        /// The relay's rows say its link is lost.
        Down,
        /// They say it is dialled, its loss and that dial heard together.
        Dialling,
        /// The user selects the relay's other session, then this one again.
        AwayAndBack,
        /// The end of the session's old client is heard.
        Ended,
        /// The relay links again and advertises its sessions afresh.
        Relinked,
    }

    fn take(monitor: &mut Monitor, step: Step) {
        match step {
            Step::Down => monitor.down(RELAY, redial::LOST, true, AT),
            Step::Dialling => monitor.dialling(&RELAY, AT),
            Step::AwayAndBack => {
                selects(monitor, 2);
                selects(monitor, 1);
            }
            Step::Ended => says(monitor, 1, ClientEvent::Ended),
            Step::Relinked => {
                monitor.relinked(RELAY, AT);
                advertises(monitor);
            }
        }
    }

    /// Whether the monitor takes control back by itself of the session it
    /// controlled and had selected, once `steps` have come in their order
    /// and the session's new client opens.
    fn taken_back(steps: &[Step]) -> bool {
        let home = temp_home();
        let mut monitor = monitor(&std::fs::canonicalize(home.path()).unwrap());
        advertises(&mut monitor);
        opens(&mut monitor, 1);
        opens(&mut monitor, 2);
        selects(&mut monitor, 1);
        granted(&mut monitor, 1);
        assert_eq!(monitor.control(&remote(1)), Control::Restoring);
        for step in steps {
            take(&mut monitor, *step);
        }
        assert_eq!(monitor.control(&remote(1)), Control::NotControlling);
        opens(&mut monitor, 1);
        assert_eq!(monitor.selected(), Some(&remote(1)));
        monitor.control(&remote(1)) == Control::Acquiring
    }

    /// DEL-02 (#117, #1373): why a Delete ended no session is said of its
    /// row while that holds: with the offer made again once its Kill was
    /// refused, and with none while its outcome is not known. A row with no
    /// Delete, and a session with no row, say nothing.
    #[test]
    fn a_delete_that_ended_no_session_says_why() {
        use crate::{
            monitor::choosing::tests::{discovered, local, monitor},
            registry::Termination,
        };
        for (termination, why, offered) in [
            (
                Termination::Refused("busy".to_owned()),
                "Termination refused: busy",
                true,
            ),
            (
                Termination::Unconfirmed("lost".to_owned()),
                "Termination not confirmed: lost",
                false,
            ),
        ] {
            let (_home, mut monitor) = monitor();
            let alpha = discovered(&mut monitor, 1);
            assert_eq!(monitor.undeleted(&alpha), None);
            monitor.act(
                Action::Choose(Choice::Delete(alpha.clone())),
                crate::clipboard::tests::epoch(),
                &Viewing,
            );
            assert_eq!(monitor.offer(&alpha), None);
            assert_eq!(monitor.undeleted(&alpha), None);
            let ended = ClientEvent::Termination(termination);
            monitor.report(&alpha, ended, AT, &Viewing);
            assert_eq!(monitor.undeleted(&alpha), Some(why));
            assert_eq!(monitor.offer(&alpha).is_some(), offered);
            assert_eq!(monitor.undeleted(&local(2)), None);
        }
    }

    /// LOSS-06 (#1963): a session the selection moved away from and back to
    /// after the link ended is taken too: the user selected it while it had
    /// no client. So it is before the end of the session's old client is
    /// heard, whichever way the link's end is heard.
    #[test]
    fn loss_06_a_session_selected_again_before_the_clients_end_is_taken() {
        use Step::*;
        for steps in [
            [Down, AwayAndBack, Ended, Relinked],
            [Dialling, AwayAndBack, Ended, Relinked],
            [Down, AwayAndBack, Relinked, Ended],
            [Down, Relinked, AwayAndBack, Ended],
            [Down, Ended, AwayAndBack, Relinked],
        ] {
            assert!(taken_back(&steps), "{steps:?}");
        }
        assert!(taken_back(&[Relinked, AwayAndBack, Ended]));
    }

    /// LOSS-06 (#737, #1163): with nothing but the link ended, the session
    /// is taken back, in whichever order the link's end, the client's end
    /// and the relink are heard, and however often the link's end is.
    #[test]
    fn loss_06_an_unmoved_selection_is_taken_back_in_any_order() {
        use Step::*;
        for steps in [
            [Down, Ended, Relinked].as_slice(),
            &[Ended, Down, Relinked],
            &[Down, Relinked, Ended],
            &[Relinked, Ended],
            &[Down, Dialling, Down, Ended, Relinked],
            &[Down, Ended, Dialling, Down, Relinked],
            &[Down, Ended, Relinked, Down, Relinked],
        ] {
            assert!(taken_back(steps), "{steps:?}");
        }
    }

    /// LOSS-06 (ADR 0019): a holder that takes nothing from anyone has the
    /// session it shows retaken after a reconnect only where the monitor
    /// controlled it as its client ended, and once.
    #[test]
    fn loss_06_a_holder_that_retakes_has_back_only_what_was_controlled() {
        for controlled in [true, false] {
            let home = temp_home();
            let mut monitor = monitor(&std::fs::canonicalize(home.path()).unwrap());
            monitor.part(HolderId::SOLE);
            let holder = monitor.join(Returning::Retake);
            advertises(&mut monitor);
            opens(&mut monitor, 1);
            monitor.choose(holder, &remote(1), now());
            if controlled {
                granted(&mut monitor, 1);
            }
            for step in [Step::Ended, Step::Relinked] {
                take(&mut monitor, step);
            }
            says(&mut monitor, 1, ClientEvent::Controlled(false));
            assert_eq!(monitor.taken(&remote(1)), controlled);
            assert!(!monitor.taken(&remote(1)), "once");
        }
    }

    /// LIM-15 (#2139): a holder that retakes has the session it shows and
    /// controls retaken, by the control period it held, as the session's
    /// new client opens after its stream fell behind, with no reconnect;
    /// once for that end. After any other end of the client without a
    /// reconnect, nothing is asked.
    #[test]
    fn lim_15_a_holder_that_retakes_has_back_a_session_whose_stream_fell_behind() {
        for behind in [true, false] {
            let home = temp_home();
            let mut monitor = monitor(&std::fs::canonicalize(home.path()).unwrap());
            monitor.part(HolderId::SOLE);
            let holder = monitor.join(Returning::Retake);
            let yielding = || ClientEvent::Presentation(Presentation::Yielding);
            advertises(&mut monitor);
            says(&mut monitor, 1, yielding());
            opens(&mut monitor, 1);
            monitor.choose(holder, &remote(1), now());
            granted(&mut monitor, 1);
            if behind {
                says(&mut monitor, 1, ClientEvent::FellBehind);
            }
            says(&mut monitor, 1, ClientEvent::Ended);
            assert_eq!(monitor.control(&remote(1)), Control::NotControlling);
            says(&mut monitor, 1, yielding());
            opens(&mut monitor, 1);
            let asked = monitor.control(&remote(1)) == Control::Acquiring;
            assert_eq!(asked, behind, "asked by itself");
            says(&mut monitor, 1, ClientEvent::Ended);
            says(&mut monitor, 1, yielding());
            opens(&mut monitor, 1);
            let again = monitor.control(&remote(1)) == Control::Acquiring;
            assert!(!again, "the next end did not fall behind");
        }
    }

    /// #2114: input a session's client left unanswered is told once a step,
    /// and not once the command it was for has ended.
    #[test]
    fn unanswered_input_is_told_once_unless_the_command_ended() {
        for ended in [false, true] {
            let home = temp_home();
            let mut monitor = monitor(&std::fs::canonicalize(home.path()).unwrap());
            advertises(&mut monitor);
            opens(&mut monitor, 1);
            if ended {
                let last = registry::Final {
                    outcome: registry::Outcome::Exit(0),
                    changed: None,
                };
                says(&mut monitor, 1, ClientEvent::Report(Report::Final(last)));
            }
            for _ in 0..2 {
                says(&mut monitor, 1, ClientEvent::Unanswered);
            }
            let told = Event::Unconfirmed(remote(1));
            let count = monitor.events.iter().filter(|event| **event == told);
            assert_eq!(count.count(), usize::from(!ended));
        }
    }
}
