//! A restoration on demand, then the live presentation from that point
//! (#1317, ADR 0012): what a consumer that draws sessions with a terminal
//! emulator of its own, such as the web monitor, asks for. It gets the
//! restoration at once, and the bytes the session's model takes after it
//! as events, in order with every other event.
use super::{Event, Monitor};
use crate::{
    machine::SessionAt,
    session::{retained, shown},
    terminal::{Live, Restoration, Terminal, Unrestored},
};

impl Monitor {
    /// A restoration, within `budget` bytes, of the terminal content `id`'s
    /// canvas shows: the live model while this monitor controls it, the
    /// view frozen at its command's end, or the history kept once it is
    /// not connected. From then on, each event since the restoration says
    /// what a copy of the model made from it is to hear:
    /// [`Event::Presentation`] for the bytes the model takes, in order, and
    /// [`Event::Superseded`] once it can follow the model no more. Asking
    /// again gives a new restoration, and the bytes that follow it are the
    /// same events. The restoration holds what the events already returned
    /// brought: a new copy is fed only those returned after it.
    pub fn restoration(
        &mut self,
        id: &SessionAt,
        budget: usize,
    ) -> Result<Restoration, Unrestored> {
        let shows = self.shows_content(id);
        let terminal = self.terminals.get_mut(id).filter(|_| shows);
        terminal.ok_or(Unrestored::Nothing)?.restoration(budget)
    }

    /// Whether `id`'s canvas shows terminal content, as
    /// [`Monitor::session`] paints it.
    fn shows_content(&self, id: &SessionAt) -> bool {
        let terminal = self.terminals.get(id);
        let kept = || {
            let shown = shown(&self.registry, id)?;
            retained(shown.kind, shown.finished, terminal)
        };
        terminal.and_then(Terminal::view).is_some() || kept().is_some()
    }

    /// What a report brought `id`'s copy of its model to hear, as its
    /// event.
    pub(super) fn presented(&mut self, id: &SessionAt) {
        let live = self.terminals.get_mut(id).and_then(Terminal::take_live);
        let event = |live| match live {
            Live::Bytes(bytes) => Event::Presentation(id.clone(), bytes),
            Live::Superseded => Event::Superseded(id.clone()),
        };
        self.events.extend(live.map(event));
    }
}
