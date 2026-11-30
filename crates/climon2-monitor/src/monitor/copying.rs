//! What the monitor does with the clipboard copies sessions report
//! (`clipboard-v1`, #476): each goes to [`Clipboard`](crate::clipboard),
//! which holds it and raises its toast, or under `"passthrough"` hands the
//! one from the session on screen straight to the consumer; prefix+c sends
//! the active session's held copy, and the notice says it was sent.
use super::{Event, Monitor};
use crate::{
    clipboard::{self, Copy, Offered, Placement},
    consumer::Consumer,
    machine::SessionAt,
};
use std::time::Instant;

impl Monitor {
    /// A clipboard copy `id` reported: a toast, under passthrough bytes
    /// for the user's clipboard, or nothing.
    pub(super) fn copied(&mut self, id: &SessionAt, copy: Copy, consumer: &dyn Consumer) {
        let label = self.registry.label(id).unwrap_or_default();
        let machine = id.machine.relay().map(|relay| self.remote.name(&relay));
        let label = clipboard::named(&label, machine.as_deref());
        let placement = self.placement(id, consumer);
        match self.clipboard.offer(id, copy, &label, placement) {
            Offered::Toast { label, hint } => self.toasts.copied(label, hint),
            Offered::Write(bytes) => self.events.push(Event::Clipboard(bytes)),
            Offered::Nothing => {}
        }
    }

    /// Where `id` is: on screen when selected with the session list
    /// closed, highlighted while the list is open, or elsewhere.
    fn placement(&self, id: &SessionAt, consumer: &dyn Consumer) -> Placement {
        let listing = consumer.highlighted(&self.registry.rows());
        let active = self.active(listing.clone());
        match (active.as_ref() == Some(id), listing.is_some()) {
            (false, _) => Placement::Elsewhere,
            (true, false) => Placement::OnScreen,
            (true, true) => Placement::Highlighted,
        }
    }

    /// The session prefix+c copies from: the session list's highlighted
    /// row while it is open, else the selected session.
    fn active(&self, listing: Option<Option<SessionAt>>) -> Option<SessionAt> {
        listing.unwrap_or_else(|| self.selected.clone())
    }

    /// Prefix+c at `now`: the active session's held copy goes to the
    /// user's clipboard, and the notice says it was sent; with none held,
    /// nothing happens.
    pub(super) fn copy(&mut self, now: Instant, consumer: &dyn Consumer) {
        let active = self.active(consumer.highlighted(&self.registry.rows()));
        if let Some(bytes) = active.and_then(|id| self.clipboard.send(&id)) {
            self.events.push(Event::Clipboard(bytes));
            self.notice.say(now, clipboard::SENT);
        }
    }
}
