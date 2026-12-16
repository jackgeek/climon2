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
                Standing::Dialling => self.dialling(&relay),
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
        let reason = format!("{}: {}", self.remote.name(&relay), ending.why);
        let recovery = if redialled {
            Recovery::Retrying(reason)
        } else {
            Recovery::Rejected(reason)
        };
        self.registry.down(relay, &recovery, ending.label, now);
    }

    /// A new link connection to `relay`: its fresh snapshot starts what it
    /// still serves, so nothing retries what it held before. The ends of
    /// clients that went with the old one may still come (#1163).
    pub(super) fn relinked(&mut self, relay: PublicKey, now: SystemTime) {
        let registry::Relinked { held, unheard } = self.registry.relinked(relay, now);
        self.reacquire.relinked(relay, unheard);
        for id in held {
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

    /// Control and display go to the session's terminal, a confirmed
    /// Delete's end dismisses its row (#117), and every other event goes to
    /// [`Monitor::beside`].
    pub(super) fn report(
        &mut self,
        id: &SessionAt,
        event: ClientEvent,
        now: SystemTime,
        consumer: &dyn Consumer,
    ) {
        match event {
            ClientEvent::Presentation(Presentation::Answered(
                Request::Annotate(change),
                result,
            )) => {
                self.saved(id, change, result);
            }
            ClientEvent::Presentation(presentation) => self.present(id, presentation, consumer),
            ClientEvent::Removed => self.dismiss(id),
            event => self.beside(id, event, now, consumer),
        }
    }

    /// Whether the session had a controller goes to the take-back after a
    /// reconnect (#505), a clipboard copy to the clipboard (#476), and
    /// every other event to [`Monitor::client`].
    pub(super) fn beside(
        &mut self,
        id: &SessionAt,
        event: ClientEvent,
        now: SystemTime,
        consumer: &dyn Consumer,
    ) {
        match event {
            ClientEvent::Controlled(controlled) => self.reacquire.found(id, controlled),
            ClientEvent::Copy(copy) => self.copied(id, copy),
            ClientEvent::Annotations(annotating) => self.annotated(id, annotating),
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
        let viewed = self.viewed(consumer) == Some(id);
        let opened = self.opening(id, &event);
        if let Some(presentation) = ending(&event) {
            self.lost(id, &event);
            self.present(id, presentation, consumer);
        }
        if let Some(news) = self.registry.client(id, event, now) {
            self.announce(id, news, viewed);
        }
        if opened && self.reacquire.opened(id) {
            self.acquire(id, consumer);
        }
    }

    /// Whether `event` opened `id`'s client: a new connection selects
    /// `annotations-v1` afresh (#861).
    fn opening(&mut self, id: &SessionAt, event: &ClientEvent) -> bool {
        let opened = matches!(event, ClientEvent::Opened { .. });
        if opened {
            self.annotated(id, Annotating::Selected(false));
        }
        opened
    }

    /// `id`'s client ended as `event` says: its unanswered saves are told
    /// so (#1203), and a remote session the monitor controlled while it was
    /// selected may be taken back after its relay links again (#505).
    pub(super) fn lost(&mut self, id: &SessionAt, event: &ClientEvent) {
        let selected = self.selected.as_ref() == Some(id);
        let held = matches!(self.control(id), Control::Restoring | Control::Controlling);
        if matches!(event, ClientEvent::Ended) {
            self.reacquire.lost(id, selected, held);
            for saved in self.annotations.lost(id) {
                self.events.push(Event::Annotations(id.clone(), saved));
            }
        }
    }

    /// A confirmed Delete is done (#117): the row is dismissed for the run
    /// and its retained cache discarded. A selected row's selection falls
    /// back to the row now at its place, else the one before it, else none,
    /// and its consumer hears of the removal to move its own highlight;
    /// neither acquires anything.
    pub(super) fn dismiss(&mut self, id: &SessionAt) {
        let before = self.registry.rows();
        self.registry.dismiss(id);
        self.terminals.remove(id);
        self.clipboard.forget(id);
        self.annotations.forget(id);
        let after = self.registry.rows();
        if self.selected.as_ref() == Some(id) {
            self.select(delete::fallback(id, &ids(&before), &ids(&after)));
        }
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
