//! Acknowledging attention: what is viewed, when an acknowledgement is
//! deferred, and the attention jump (#114).
use super::*;

impl Monitor {
    /// An acknowledgement that a newer restoration of its control period
    /// superseded, as a resize can bring, is deferred again while its
    /// session stays selected. Reselecting a session is an explicit action
    /// that defers one anyway.
    pub(super) fn reacknowledge(&mut self) {
        let Some(id) = self.selected.clone() else {
            return;
        };
        let owed = self.terminals.get_mut(&id);
        if owed.is_some_and(Terminal::take_unacknowledged) {
            self.acknowledging = Some(Deferred::new(id));
        }
    }

    /// The selected session while the monitor views it: its target takes
    /// input (controlling, ready, painted uncovered with room, not ended),
    /// its view is live, it has the user's focus in its consumer
    /// (`Presence::attended`), whose window has focus (assumed until it
    /// reports otherwise), and no toast covers its canvas.
    pub(super) fn viewed(&self, consumer: &dyn Consumer) -> Option<&SessionAt> {
        let (id, terminal, _) = self.target(consumer)?;
        let live = terminal.view().is_some_and(|view| view.scrolled() == 0);
        let covered = self.obscured(id, consumer);
        let attended = consumer.presence().attended() && consumer.focused();
        (live && attended && !covered).then_some(id)
    }

    /// Whether the shown toast covers `id`'s canvas, as its consumer
    /// places both.
    pub(super) fn obscured(&self, id: &SessionAt, consumer: &dyn Consumer) -> bool {
        let terminal = self.terminals.get(id);
        let geometry = terminal.and_then(Terminal::geometry);
        let geometry = geometry.map(|geometry| (geometry.cols(), geometry.rows()));
        let shown = self.toasts.shown();
        shown.is_some_and(|toast| consumer.obscures(toast, geometry))
    }

    /// The attention jump and Enter dismiss a toast covering their
    /// target's canvas (owner decision on #114).
    pub(super) fn dismiss_toast(&mut self, id: &SessionAt, now: Instant, consumer: &dyn Consumer) {
        if self.obscured(id, consumer) {
            self.toasts.dismiss(now);
        }
    }

    /// Advances a deferred acknowledgement against the selected target as
    /// this frame left it: submitted once `viewing`, kept while not, dropped
    /// once the target context changed.
    pub(super) fn acknowledge(&mut self, viewing: bool, consumer: &dyn Consumer) {
        let Some(deferred) = self.acknowledging.take() else {
            return;
        };
        match deferred.next(&self.attended(viewing, consumer)) {
            Next::Wait(deferred) => self.acknowledging = Some(deferred),
            Next::Submit(id, authority) => {
                self.supervisor
                    .request(&id, Request::Acknowledge(authority));
            }
            Next::Cancel => {}
        }
    }

    /// The selected target as the frame just painted left it.
    pub(super) fn attended(&self, viewing: bool, consumer: &dyn Consumer) -> attention::Target<'_> {
        let id = self.selected.as_ref();
        let terminal = id.and_then(|id| self.terminals.get(id));
        attention::Target {
            id,
            covered: !consumer.presence().painted(),
            control: control(terminal),
            authority: terminal.and_then(Terminal::authority),
            viewing,
        }
    }

    /// An explicit action on the selected session acknowledges its pending
    /// attention once it is viewed (#114).
    pub(super) fn defer_acknowledgement(&mut self) {
        self.acknowledging = self.selected.clone().map(Deferred::new);
    }

    /// The attention jump (spec #73, "Attention jump target"; #114): the
    /// connected session that needs attention with the newest daemon
    /// change at the action. The jump dismisses a toast covering it,
    /// selects it, takes control only while the monitor neither holds nor
    /// is acquiring it ([`Monitor::take`]: a session this monitor yielded is
    /// retaken only if nobody controlled it since, ADR 0019), shows its
    /// live view and acknowledges its attention once viewed. With none, the selection stays and `No sessions need
    /// attention` shows for a while.
    pub(super) fn jump(&mut self, now: Instant, consumer: &dyn Consumer) {
        let Some(id) = self.registry.attention() else {
            self.notice.show(now);
            return;
        };
        self.notice.clear();
        self.dismiss_toast(&id, now, consumer);
        let returning = self.choose(id.clone());
        if self.control(&id) == Control::NotControlling {
            self.take(&id, returning, consumer);
        }
        self.resize(consumer);
        self.terminal(&id).return_live();
        self.defer_acknowledgement();
    }
}
