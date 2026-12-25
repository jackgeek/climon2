//! Acknowledging attention: what is viewed, when an acknowledgement is
//! deferred, and the attention jump (#114).
use super::*;

impl Monitor {
    /// An acknowledgement that a newer restoration of its control period
    /// superseded, as a resize can bring, is deferred again while its
    /// session stays selected. Reselecting a session is an explicit action
    /// that defers one anyway.
    pub(super) fn reacknowledge(&mut self, holder: HolderId) {
        let id = self.holds(holder).cloned();
        let owed = id.as_ref().and_then(|id| self.terminals.get_mut(id));
        if owed.is_some_and(Terminal::take_unacknowledged) {
            self.defer_acknowledgement(holder);
        }
    }

    /// The session `holder` selected while the monitor views it: its target
    /// takes input (controlling, ready, painted uncovered with room, not
    /// ended), its view is live, it has the user's focus in its consumer
    /// (`Presence::attended`), whose window has focus (assumed until it
    /// reports otherwise), and no toast covers its canvas.
    pub(super) fn viewed(&self, holder: HolderId, consumer: &dyn Consumer) -> Option<&SessionAt> {
        let consumer = consumer::view(consumer, holder);
        let (id, terminal, _) = self.target(holder, consumer)?;
        let live = terminal.view().is_some_and(|view| view.scrolled() == 0);
        let covered = self.obscured(holder, id, consumer);
        let focused = self.holders.get(holder)?.focused(consumer) == Some(id);
        (live && focused && !covered).then_some(id)
    }

    /// Whether the monitor views `id`, in its holder's view.
    pub(super) fn views(&self, id: &SessionAt, consumer: &dyn Consumer) -> bool {
        let holder = self.holders.showing(id);
        holder.is_some_and(|holder| self.viewed(holder, consumer) == Some(id))
    }

    /// Whether the shown toast covers `id`'s canvas in `holder`'s view, as
    /// its `consumer` places both: one that is not for it covers nothing
    /// there.
    fn obscured(&self, holder: HolderId, id: &SessionAt, consumer: &dyn Consumer) -> bool {
        let terminal = self.terminals.get(id);
        let geometry = terminal.and_then(Terminal::geometry);
        let geometry = geometry.map(|geometry| (geometry.cols(), geometry.rows()));
        let shown = self.toasts.shown_in(holder);
        shown.is_some_and(|(_, toast)| consumer.obscures(toast, geometry))
    }

    /// The attention jump and Enter dismiss a toast covering their
    /// target's canvas (owner decision on #114).
    pub(super) fn dismiss_toast(
        &mut self,
        holder: HolderId,
        id: &SessionAt,
        now: Instant,
        consumer: &dyn Consumer,
    ) {
        if self.obscured(holder, id, consumer::view(consumer, holder)) {
            self.toasts.dismiss_in(holder, now);
        }
    }

    /// Advances a deferred acknowledgement against the selected target as
    /// this frame left it: submitted once `viewing`, kept while not, dropped
    /// once the target context changed.
    pub(super) fn acknowledge(&mut self, holder: HolderId, viewing: bool, consumer: &dyn Consumer) {
        let consumer = consumer::view(consumer, holder);
        let Some(holder) = self.holders.get_mut(holder) else {
            return;
        };
        let terminal = holder.held().and_then(|id| self.terminals.get(id));
        if let Some((id, authority)) = holder.acknowledge(terminal, viewing, consumer) {
            self.supervisor
                .request(&id, Request::Acknowledge(authority));
        }
    }

    /// An explicit action on the selected session acknowledges its pending
    /// attention once it is viewed (#114).
    pub(super) fn defer_acknowledgement(&mut self, holder: HolderId) {
        if let Some(holder) = self.holders.get_mut(holder) {
            holder.defer();
        }
    }

    /// The attention jump (spec #73, "Attention jump target"; #114): the
    /// connected session that needs attention with the newest daemon
    /// change at the action. The jump dismisses a toast covering it,
    /// selects it, takes control only while the monitor neither holds nor
    /// is acquiring it (a fresh Take control, whoever controls it, as any
    /// choice of its user is; ADR 0019), shows its
    /// live view and acknowledges its attention once viewed. With none, the selection stays and `No sessions need
    /// attention` shows for a while. A session another holder shows is
    /// refused, and nothing of that happens.
    pub(super) fn jump(&mut self, holder: HolderId, now: Instant, consumer: &dyn Consumer) {
        let Some(id) = self.registry.attention() else {
            self.notice.show(now);
            return;
        };
        if !self.choose(holder, &id, now) {
            return;
        }
        self.notice.clear();
        self.dismiss_toast(holder, &id, now, consumer);
        if self.control(&id) == Control::NotControlling {
            self.acquire(&id, consumer);
        }
        self.resize(consumer);
        self.terminal(&id).return_live();
        self.defer_acknowledgement(holder);
    }
}
