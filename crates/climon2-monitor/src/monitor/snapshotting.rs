//! Plain-text snapshots of a session's screen and history for its
//! consumer (#1318): of what the session's canvas paints, at most the
//! consumer's limit, and only while `memory.total_bytes` has room for it.
use super::{Monitor, within};
use crate::{
    machine::SessionAt,
    session::{retained, shown},
    snapshot::{self, Refused, Snapshot},
    terminal::Terminal,
};
use climon2_vt::view as vt;

impl Monitor {
    /// A plain-text snapshot of `id`'s screen and history, as its canvas
    /// paints them: its live or frozen view, or its retained history read
    /// only. At most `limit` bytes ([`Snapshot::bytes`]): its screen whole,
    /// then history from newest to oldest, cut at whole rows. Its memory
    /// counts against `memory.total_bytes` until it is dropped, and a
    /// snapshot over what is left of it is refused.
    pub fn snapshot(&self, id: &SessionAt, limit: usize) -> Result<Snapshot, Refused> {
        let view = self.canvas_view(id).ok_or(Refused::NoContent)?;
        snapshot::take(&view, limit, self.room(), &self.snapshots)
    }

    /// What `id`'s canvas paints of its terminal, if anything.
    pub(super) fn canvas_view(&self, id: &SessionAt) -> Option<vt::View<'_>> {
        let shown = shown(&self.registry, id)?;
        let terminal = self.terminals.get(id);
        let retained = || retained(shown.kind, shown.finished, terminal);
        terminal.and_then(Terminal::view).or_else(retained)
    }

    /// Everything the monitor tracks of `memory.total_bytes`.
    pub(super) fn tracked(&self) -> usize {
        let models = self.terminals.values().map(Terminal::footprint);
        models.fold(self.unmodelled(), usize::saturating_add)
    }

    /// What is left of `memory.total_bytes` beside everything the monitor
    /// tracks.
    fn room(&self) -> usize {
        within(self.memory.total_bytes).saturating_sub(self.tracked())
    }
}
