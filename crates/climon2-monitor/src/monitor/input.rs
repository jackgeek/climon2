//! Input to the session that takes it: pastes, submitted bytes, the
//! target taking input, and Delete.
use super::*;

impl Monitor {
    /// Gives the selected session the user's keys or mouse report.
    pub(super) fn give(&mut self, input: Drive, consumer: &dyn Consumer) {
        match input {
            Drive::Input(bytes) => self.submit(bytes, consumer),
            Drive::Pointer(bytes) => self.point(bytes, consumer),
            _ => {}
        }
    }

    /// A paste is data for the target that took input when it began, sent
    /// with that target's markers while it still takes input; once it does
    /// not, the paste is [cut](Monitor::cut) (spec #73, "Paste rules",
    /// "Target changes"). A consumer's modal owns a paste it covers: one
    /// covered part-way is cut.
    pub(super) fn paste(&mut self, part: Part, consumer: &dyn Consumer) {
        if !consumer.presence().painted() {
            return self.cut(None);
        }
        let taking = self.taking(consumer);
        if part.starts {
            self.pasting = taking.as_ref().map(|taking| Pasting {
                target: taking.target.clone(),
                bracketed: taking.modes.bracketed_paste,
            });
        }
        let current = taking.map(|taking| taking.target);
        self.cut(current.as_ref());
        let ends = part.ends;
        if let Some(Pasting { target, bracketed }) = &self.pasting {
            terminal(&mut self.terminals, self.model, &target.0).return_live();
            let part = Paste {
                bracketed: *bracketed,
                starts: part.starts,
                bytes: part.bytes,
                ends,
            };
            self.supervisor
                .request(&target.0, Request::Paste(target.1, part));
        }
        self.pasting = self.pasting.take().filter(|_| !ends);
    }

    /// A paste whose target no longer takes input as `current` (spec #73,
    /// "Target changes") is cut: the rest of it is discarded through its
    /// end, never sent elsewhere, even if the target takes input again. An
    /// application that had bracketed paste on is owed the end marker
    /// (owner decision on #111), which its terminal pays.
    pub(super) fn cut(&mut self, current: Option<&Target>) {
        let cut = self
            .pasting
            .take_if(|pasting| Some(&pasting.target) != current);
        if let Some(Pasting {
            target: (id, authority),
            bracketed,
        }) = cut
            && bracketed
        {
            self.terminal(&id).cut_paste(authority);
        }
    }

    /// The target taking application input, its modes and its canvas's
    /// area: its geometry, which its consumer shows as far as it has room,
    /// so no cell beyond it is reported. There is one only while no modal
    /// is open over the selected session, its consumer has room for it,
    /// and its control period's restoration is applied, ready and painted.
    pub fn taking(&self, consumer: &dyn Consumer) -> Option<Taking> {
        let (id, terminal, authority) = self.target(consumer)?;
        let geometry = terminal.geometry();
        terminal
            .view()
            .zip(geometry)
            .map(|(view, geometry)| Taking {
                target: (id.clone(), authority),
                modes: view.modes(),
                alternate: matches!(view.screen(), vt::Screen::Alternate { .. }),
                cols: geometry.cols(),
                rows: geometry.rows(),
            })
    }

    /// The [`Monitor::shown`] session, its terminal and the authority it
    /// takes input with, while it may take input. `Terminal::input` alone
    /// learns of a modal or a small consumer only at the next frame; within
    /// one read of its device, input after a modal opened must already
    /// reach the modal.
    pub(super) fn target(
        &self,
        consumer: &dyn Consumer,
    ) -> Option<(&SessionAt, &Terminal, Authority)> {
        let id = self.shown(consumer)?;
        let terminal = self.terminals.get(id)?;
        terminal.input().map(|authority| (id, terminal, authority))
    }

    /// The modes keys are typed in for the selected session, while they are
    /// for it: its consumer shows its canvas, and its control period took
    /// input. A resize that restores the session again changes nothing:
    /// [`Monitor::taking`] has no target then, but keys typed are kept for
    /// it (#1919).
    pub fn typing(&self, consumer: &dyn Consumer) -> Option<Modes> {
        let terminal = self.terminals.get(self.shown(consumer)?)?;
        let view = terminal.view().filter(|_| terminal.typing())?;
        Some(view.modes())
    }

    /// Submits the keys in `bytes` to the session they are typed for
    /// ([`Monitor::typing`]), at once or when its restoration is ready;
    /// without one they are discarded.
    pub(super) fn submit(&mut self, bytes: Vec<u8>, consumer: &dyn Consumer) {
        if bytes.is_empty() || self.typing(consumer).is_none() {
            return;
        }
        if let Some(id) = self.selected.clone() {
            let terminal = self.terminal(&id);
            terminal.return_live();
            // A paste cut short ends before the keys typed after it.
            let (end, keys) = (terminal.paste_end(), terminal.typed(&bytes));
            self.request(&id, end);
            self.request(&id, keys);
        }
    }

    /// Submits a mouse report to the target taking input now, under its
    /// current authority; without one it is discarded.
    pub(super) fn point(&mut self, bytes: Vec<u8>, consumer: &dyn Consumer) {
        if bytes.is_empty() {
            return;
        }
        let target = self
            .target(consumer)
            .map(|(id, _, authority)| (id.clone(), authority));
        if let Some((id, authority)) = target {
            self.terminal(&id).return_live();
            self.request(&id, Some(Request::Pointer(authority, bytes)));
        }
    }

    /// A confirmed Delete submits what the row offers now, its row showing
    /// the Delete under way; a row that offers nothing sends nothing.
    pub(super) fn delete(&mut self, id: &SessionAt) {
        if let Some((subject, offer)) = self.registry.confirm(id) {
            let kill = offer == Offer::TerminateAndRemove;
            self.supervisor.remove(subject, kill);
        }
    }
}
