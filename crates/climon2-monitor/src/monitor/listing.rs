//! What a consumer that shows no session yet asks of the monitor (#1337):
//! the web monitor lists sessions to its web views, each of which selects
//! for itself.
use super::Monitor;
use crate::{machine::SessionAt, registry::Detail};

impl Monitor {
    /// From now on the monitor selects nothing by itself, so it takes
    /// control of no session that its consumer did not ask for. Its
    /// startup progress is reported as ever.
    pub fn selects_nothing(&mut self) {
        self.initial.selects_nothing();
    }

    /// While the initial collection lasts: how many sessions it connects
    /// to, and how many of them are ready. [`Monitor::progress`] says the
    /// same as text.
    pub fn starting(&self) -> Option<(usize, usize)> {
        let progress = self.initial.progress(&self.registry)?;
        Some(progress.counts())
    }

    /// What `id`'s row lists beyond its view, if it has a row.
    pub fn detail(&self, id: &SessionAt) -> Option<Detail> {
        self.registry.detail(id)
    }
}
