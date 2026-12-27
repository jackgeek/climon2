//! Input to the session that takes it: pastes, submitted bytes, the
//! target taking input, and Delete.
use super::*;

impl Monitor {
    /// Gives the session `holder` selected the user's keys or paste, or
    /// what only a [target](Monitor::strike) takes.
    pub(super) fn give(&mut self, holder: HolderId, input: Drive, consumer: &dyn Consumer) {
        match input {
            Drive::Input(bytes) => self.submit(holder, bytes, consumer),
            Drive::Paste(part) => self.paste(holder, part, consumer),
            Drive::PasteWhole(bytes) => self.paste_whole(holder, bytes, consumer),
            fleeting => self.strike(holder, fleeting, consumer),
        }
    }

    /// Gives a mouse report or Ctrl+Break to the target taking input now:
    /// neither is kept for one that takes input later.
    fn strike(&mut self, holder: HolderId, input: Drive, consumer: &dyn Consumer) {
        match input {
            Drive::Pointer(bytes) => self.point(holder, bytes, consumer),
            Drive::Break => self.interrupt(holder, consumer),
            _ => {}
        }
    }

    /// A paste is data for the target that took input when it began, sent
    /// with that target's markers while it still takes input; once it does
    /// not, the paste is [cut](Monitor::cut) (spec #73, "Paste rules",
    /// "Target changes"). A consumer's modal owns a paste it covers: one
    /// covered part-way is cut.
    pub(super) fn paste(&mut self, holder: HolderId, part: Part, consumer: &dyn Consumer) {
        let consumer = consumer::view(consumer, holder);
        if !consumer.presence().painted() {
            return self.cut(holder, None);
        }
        let taking = self.taking_for(holder, consumer);
        if part.starts {
            let began = taking.as_ref();
            let began = began.map(|taking| (taking.target.clone(), taking.modes.bracketed_paste));
            self.holders.paste(holder, began);
        }
        let current = taking.map(|taking| taking.target);
        self.cut(holder, current.as_ref());
        if let Some(((id, authority), paste)) = self.holders.pasted(holder, part) {
            self.terminal(&id).return_live();
            self.request(&id, Some(Request::Paste(authority, paste)));
        }
    }

    /// A whole paste of `bytes` for the target taking input now, whose
    /// terminal sends it part by part. Without a target it is discarded.
    pub(super) fn paste_whole(
        &mut self,
        holder: HolderId,
        bytes: Vec<u8>,
        consumer: &dyn Consumer,
    ) {
        let Some(taking) = self.taking_for(holder, consumer) else {
            return;
        };
        let (id, authority) = taking.target;
        let terminal = self.terminal(&id);
        terminal.return_live();
        // A paste cut short ends before the one after it.
        let end = terminal.paste_end();
        let part = terminal.pastes(authority, taking.modes.bracketed_paste, bytes);
        self.request(&id, end);
        self.request(&id, part);
    }

    /// A paste whose target no longer takes input as `current` (spec #73,
    /// "Target changes") is cut: the rest of it is discarded through its
    /// end, never sent elsewhere, even if the target takes input again. An
    /// application that had bracketed paste on is owed the end marker
    /// (owner decision on #111), which its terminal pays.
    pub(super) fn cut(&mut self, holder: HolderId, current: Option<&Target>) {
        if let Some((id, authority)) = self.holders.cut(holder, current) {
            self.terminal(&id).cut_paste(authority);
        }
    }

    /// The target taking application input, its modes and its canvas's
    /// area: its geometry, which its consumer shows as far as it has room,
    /// so no cell beyond it is reported. There is one only while no modal
    /// is open over the selected session, its consumer has room for it,
    /// and its control period's restoration is applied, ready and painted.
    pub fn taking(&self, consumer: &dyn Consumer) -> Option<Taking> {
        self.taking_for(HolderId::SOLE, consumer)
    }

    /// [`Monitor::taking`] for `holder`: the session it selected, while its
    /// view shows it.
    pub fn taking_for(&self, holder: HolderId, consumer: &dyn Consumer) -> Option<Taking> {
        let (id, terminal, authority) = self.target(holder, consumer)?;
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

    /// The session `holder` shows ([`Holder::shown`]), its terminal and the
    /// authority it takes input with, while it may take input.
    /// `Terminal::input` alone learns of a modal or a small consumer only at
    /// the next frame; within one read of its device, input after a modal
    /// opened must already reach the modal.
    pub(super) fn target(
        &self,
        holder: HolderId,
        consumer: &dyn Consumer,
    ) -> Option<(&SessionAt, &Terminal, Authority)> {
        let view = consumer::view(consumer, holder);
        let id = self.holders.get(holder)?.shown(view)?;
        let terminal = self.terminals.get(id)?;
        terminal.input().map(|authority| (id, terminal, authority))
    }

    /// The modes keys are typed in for the selected session, while they are
    /// for it: its consumer shows its canvas, and its control period took
    /// input. A resize that restores the session again changes nothing:
    /// [`Monitor::taking`] has no target then, but keys typed are kept for
    /// it (#1919).
    pub fn typing(&self, consumer: &dyn Consumer) -> Option<Modes> {
        self.typing_for(HolderId::SOLE, consumer)
    }

    /// [`Monitor::typing`] for `holder`: the session it selected, while its
    /// view shows it.
    pub fn typing_for(&self, holder: HolderId, consumer: &dyn Consumer) -> Option<Modes> {
        let view = consumer::view(consumer, holder);
        let id = self.holders.get(holder)?.shown(view)?;
        let terminal = self.terminals.get(id)?;
        let view = terminal.view().filter(|_| terminal.typing())?;
        Some(view.modes())
    }

    /// Submits the keys in `bytes` to the session `holder` types them for
    /// ([`Monitor::typing_for`]), at once or when its restoration is ready;
    /// without one they are discarded.
    pub(super) fn submit(&mut self, holder: HolderId, bytes: Vec<u8>, consumer: &dyn Consumer) {
        if bytes.is_empty() || self.typing_for(holder, consumer).is_none() {
            return;
        }
        if let Some(id) = self.holds(holder).cloned() {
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
    pub(super) fn point(&mut self, holder: HolderId, bytes: Vec<u8>, consumer: &dyn Consumer) {
        if bytes.is_empty() {
            return;
        }
        let target = self
            .target(holder, consumer)
            .map(|(id, _, authority)| (id.clone(), authority));
        if let Some((id, authority)) = target {
            let terminal = self.terminal(&id);
            terminal.return_live();
            let refused = terminal.refuses(bytes.len());
            let report = Request::Pointer(authority, bytes);
            self.request(&id, Some(report).filter(|_| !refused));
        }
    }

    /// Asks for Ctrl+Break on the console of the target taking input now;
    /// without one it is dropped, never kept for a later one (#326). It is
    /// refused while a whole paste still goes, as a key is (#2373).
    fn interrupt(&mut self, holder: HolderId, consumer: &dyn Consumer) {
        let target = self
            .target(holder, consumer)
            .map(|(id, _, authority)| (id.clone(), authority));
        if let Some((id, authority)) = target {
            let terminal = self.terminal(&id);
            terminal.return_live();
            let refused = terminal.refuses_break();
            let stop = Request::Break(authority);
            self.request(&id, Some(stop).filter(|_| !refused));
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
