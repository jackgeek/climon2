//! The sessions drawer's part of the interface, small (#857) and large
//! (#858): its commands, the keys and mouse reports it takes, and what
//! they ask of the library, the preferences and the screen.
use super::*;
use crate::drawer::{Asked, Place, Stepped, keyed};

impl Interface {
    /// `Ctrl+S`, "Open sessions drawer": brings back hidden drawers, then
    /// opens the small drawer with the focus in it, moves the focus into
    /// it, or closes it. Opening and closing are saved and resize the
    /// session once; the focus coming back to the session acknowledges its
    /// attention once it is viewed.
    pub(super) fn sessions_drawer(&mut self) {
        self.unhide();
        let rows = self.monitor.rows();
        let stepped = self.device.drawer.step(&rows, self.monitor.selected());
        if stepped != Stepped::Focused {
            let open = [
                preferences::SessionsDrawer::Hidden,
                preferences::SessionsDrawer::Small,
            ][usize::from(stepped == Stepped::Opened)];
            let choice = preferences::Choice::SessionsDrawer(open);
            self.choose(choice);
            self.device.resessioned();
            self.ask(library::Action::Drive(Drive::Resize));
        }
        self.reveal();
        if stepped == Stepped::Closed {
            self.ask(library::Action::Look(Look::Acknowledge));
        }
    }

    /// "Delete session" opens the Delete confirmation on the highlighted
    /// row while the small sessions drawer has the focus, otherwise on the
    /// selected session (KEY-05).
    pub(super) fn delete_command(&mut self) {
        let context = self.device.context();
        let target = if context.drawer_focused {
            context.highlighted
        } else {
            self.monitor.selected().cloned()
        };
        self.confirm_delete(target);
    }

    /// Scrolls the drawer to its highlighted row where it is drawn now.
    pub(super) fn reveal(&mut self) {
        if let Some(place) = self.drawer_place() {
            let rows = self.monitor.rows();
            self.device.drawer.reveal(&rows, place);
        }
    }

    /// Changes the device with `change`, opening or closing the large
    /// drawer; when that changes the columns the session gives the
    /// sessions drawer, the session is resized to what is left, once and
    /// at once.
    pub(super) fn resized_by(&mut self, change: impl FnOnce(&mut Device)) {
        let before = self.device.drawer.committed();
        change(&mut self.device);
        if self.device.drawer.committed() != before {
            self.device.resessioned_at_once();
            self.ask(library::Action::Drive(Drive::Resize));
        }
    }

    /// Input for the open large sessions drawer: the Delete confirmation
    /// takes it while open. Enter or a click switches, and Escape closes,
    /// the drawer back in the state it came from: back to hidden the
    /// session gets its columns again, once, before a switch or after the
    /// read's keys, and with the focus back in the session its attention
    /// is acknowledged once viewed.
    pub(super) fn large_input(&mut self, input: &Routed) {
        if self.device.deleting.is_some() {
            return self.confirmation_input(input);
        }
        let Some(place) = self.drawer_place() else {
            return;
        };
        let rows = self.monitor.rows();
        let before = self.device.drawer.committed();
        let asked = self.device.drawer.large_input(input, &rows, place);
        if self.device.drawer.committed() != before {
            self.device.resessioned_at_once();
            self.widen = true;
        }
        self.large_asked(asked);
    }

    /// What the large drawer asked: Enter on a row widens the session it
    /// leaves first, then the library acts on the row's condition,
    /// acquiring a connected row even when it is selected.
    fn large_asked(&mut self, asked: Asked) {
        match asked {
            Asked::Enter(id) => {
                self.widened();
                self.ask(library::Action::Choose(Choice::Select(id)));
            }
            other => self.drawer_asked(other),
        }
    }

    /// The session gets the columns the closed large drawer gave back,
    /// once: before Enter selects another, or once the read's keys are
    /// submitted.
    pub(super) fn widened(&mut self) {
        if std::mem::take(&mut self.widen) {
            self.ask(library::Action::Drive(Drive::Resize));
        }
    }

    /// Where the sessions drawer is drawn now, small or large, while it
    /// is.
    fn drawer_place(&self) -> Option<Place> {
        let shown = self.device.drawer.shown(self.host_cols());
        self.device.screen.drawer(shown)
    }

    /// The host's width.
    fn host_cols(&self) -> u16 {
        self.device.screen.overlay().width
    }

    /// A key while the small sessions drawer has the focus; pastes and
    /// anything else reach nothing.
    pub(super) fn drawer_key(&mut self, input: &Routed) {
        let (Some(key), Some(place)) = (keyed(input), self.drawer_place()) else {
            return;
        };
        let rows = self.monitor.rows();
        let cols = self.host_cols();
        let asked = self.device.drawer.key(key, &rows, place, cols);
        self.drawer_asked(asked);
    }

    /// A mouse report the small sessions drawer takes, with no modal open:
    /// one on the drawer or within a drag of its border, and a click on the
    /// session while the drawer has the focus, which gives the session the
    /// focus and goes no further. Says whether it took it.
    pub(super) fn drawer_mouse(&mut self, mouse: Mouse) -> bool {
        let place = self.drawer_place().filter(|_| !self.device.covered());
        let Some(place) = place else {
            return false;
        };
        let (column, row) = mouse.host_cell();
        let on = place
            .area
            .contains(ratatui::layout::Position::new(column, row));
        if on || self.device.drawer.is_dragging() {
            let rows = self.monitor.rows();
            let cols = self.host_cols();
            let asked = self.device.drawer.mouse(mouse, &rows, place, cols);
            self.drawer_asked(asked);
            return true;
        }
        self.session_clicked(mouse)
    }

    /// A click on the session's area while the drawer has the focus gives
    /// the session the focus, and is used up.
    fn session_clicked(&mut self, mouse: Mouse) -> bool {
        let (column, row) = mouse.host_cell();
        let area = self.device.screen.session_area();
        let click = mouse.gesture() == mouse::Gesture::Click;
        let taken = self.device.drawer.is_focused()
            && click
            && area.contains(ratatui::layout::Position::new(column, row));
        if taken {
            self.device.drawer.unfocus();
            self.drawer_asked(Asked::Returned);
        }
        taken
    }

    /// Does what the drawer asked: switch to a row, or acknowledge the
    /// selected session's attention when it already is; acknowledge as the
    /// focus comes back; save a new width and resize the session once;
    /// open the drawer large; or open the Delete confirmation on the
    /// highlighted row.
    fn drawer_asked(&mut self, asked: Asked) {
        match asked {
            Asked::Switch(id) => self.switched(id),
            Asked::Returned => self.ask(library::Action::Look(Look::Acknowledge)),
            Asked::Width(cells) => self.rewidened(cells),
            other => self.drawer_opened(other),
        }
    }

    /// The drawer switched to `id`: the library selects it, or, already
    /// selected, the session gets the focus back.
    fn switched(&mut self, id: climon2_monitor::SessionAt) {
        if self.monitor.selected() == Some(&id) {
            self.ask(library::Action::Look(Look::Acknowledge));
        } else {
            self.ask(library::Action::Choose(Choice::Select(id)));
        }
    }

    /// The drawer is `cells` wide: saved, and the session resized.
    fn rewidened(&mut self, cells: u16) {
        let choice = preferences::Choice::SmallWidth(cells);
        self.choose(choice);
        self.device.resessioned();
        self.ask(library::Action::Drive(Drive::Resize));
    }

    /// The drawer asked for the large drawer or the delete confirmation.
    fn drawer_opened(&mut self, asked: Asked) {
        match asked {
            Asked::Large => self.session_list(),
            Asked::Delete => {
                let rows = self.monitor.rows();
                let target = self.device.drawer.highlighted(&rows);
                self.confirm_delete(target);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Stopping, started, started_with};
    use super::*;
    use crate::preferences::{Choices, SessionsDrawer as Saved};

    /// The session's columns, the presence and whether session commands
    /// act on the drawer's highlight.
    fn state(interface: &Interface) -> (Option<u16>, Presence, bool) {
        let cols = interface.device.screen.desire().map(|size| size.cols);
        let presence = interface.device.presence();
        (cols, presence, interface.device.context().drawer_focused)
    }

    fn saved(interface: &Interface) -> Choices {
        interface.device.preferences.choices()
    }

    /// DRW-01 and DRW-11 (Monitor supplement, #858): with animations on,
    /// the large drawer opened from hidden narrows the session at once,
    /// covering it with its highlight offered to session commands, and
    /// Escape widens it again at once: its moves are not animated yet.
    #[test]
    fn with_animations_on_the_large_drawer_resizes_the_session_at_once() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, b""), runtime);
        let interface = &mut stopping.0;
        let highlighted = |interface: &Interface| {
            let rows = interface.monitor.rows();
            library::Consumer::highlighted(&interface.device, &rows)
        };
        interface.input(b"\x1dg").unwrap();
        assert_eq!(state(interface), (Some(48), Presence::Covered, true));
        assert_eq!(highlighted(interface), Some(None));
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(state(interface), (Some(60), Presence::Viewed, false));
        assert_eq!(highlighted(interface), None);
    }

    /// DRW-11 (Monitor supplement, #860): with animations on, `Ctrl+S`
    /// puts the focus in the drawer at once, so keys go to it, while the
    /// session keeps its 60 columns until the drawer stops; it is then
    /// resized once, to 48. Closing gives the 60 columns back at once.
    #[test]
    fn with_animations_on_the_focus_moves_at_once_and_the_resize_waits_for_the_drawer() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, b""), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(60), Presence::Glanced, true));
        // Long after the drawer stopped, on no real clock: the interface
        // started before the drawer opened.
        let later = interface.asked + std::time::Duration::from_secs(3600);
        interface.settle(later);
        assert_eq!(state(interface), (Some(48), Presence::Glanced, true));
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(60), Presence::Viewed, false));
    }

    /// DRW-01, DRW-03, DRW-05 and DRW-09 (Monitor supplement, #857) on a
    /// 60-column host: `Ctrl+S` opens the drawer at 20%, 12 columns, with
    /// the focus in it and the session glanced at, Escape gives the focus
    /// back, `Ctrl+S` moves it in again and then closes the drawer; typed
    /// characters and a paste reach nothing; `+` widens it a cell; each
    /// open, close and width is saved, and a restart opens the saved drawer
    /// at its width with the focus in the session.
    #[test]
    fn ctrl_s_opens_focuses_and_closes_the_drawer_and_it_is_saved() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let (glanced, viewed) = (Presence::Glanced, Presence::Viewed);
        assert_eq!(state(interface), (Some(60), viewed, false));
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(48), glanced, true));
        assert_eq!(saved(interface).sessions_drawer, Saved::Small);
        interface.input(b"ab\x1b[200~cd\x1b[201~\t").unwrap();
        assert_eq!(state(interface), (Some(48), glanced, true));
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(state(interface), (Some(48), viewed, false));
        interface.input(b"\x13+").unwrap();
        assert_eq!(state(interface), (Some(47), glanced, true));
        assert_eq!(saved(interface).small_width, Some(13));
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(60), viewed, false));
        assert_eq!(saved(interface).sessions_drawer, Saved::Hidden);
        interface.input(b"\x13\x1b\x1b[I").unwrap();
        interface.collected();
        interface.show().unwrap();
        drop(stopping);

        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        assert_eq!(state(interface), (Some(47), viewed, false));
        interface.collected();
        interface.show().unwrap();
    }

    fn report(code: u8, column: u16, row: u16, end: char) -> Vec<u8> {
        format!("\x1b[<{code};{};{}{end}", column + 1, row + 1).into_bytes()
    }

    /// DRW-04 and DRW-09 (Monitor supplement, #857): a click on the session
    /// while the drawer has the focus gives the session the focus; a drag
    /// of the drawer's right border keeps the session's columns until the
    /// release, which resizes it once and saves the width; with every
    /// drawer hidden the drawer takes no columns, and `Ctrl+S` brings the
    /// drawers back.
    #[test]
    fn a_click_returns_the_focus_and_a_drag_resizes_once_at_the_release() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x13").unwrap();
        interface.input(&report(0, 30, 6, 'M')).unwrap();
        interface.input(&report(0, 30, 6, 'm')).unwrap();
        assert_eq!(state(interface), (Some(48), Presence::Viewed, false));
        interface.input(&report(0, 11, 6, 'M')).unwrap();
        interface.input(&report(32, 20, 6, 'M')).unwrap();
        assert_eq!(state(interface).0, Some(48), "not during the drag");
        interface.show().unwrap();
        interface.input(&report(32, 30, 2, 'M')).unwrap();
        interface.input(&report(0, 30, 2, 'm')).unwrap();
        assert_eq!(state(interface).0, Some(29));
        assert_eq!(saved(interface).small_width, Some(31));
        interface.input(b"\x1dh").unwrap();
        assert_eq!(state(interface).0, Some(60));
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(29), Presence::Glanced, true));
        assert!(!saved(interface).drawers_hidden);
        interface.collected();
        interface.show().unwrap();
    }

    /// KEY-05 and DRW-10 (Monitor supplement, #857): while the drawer has
    /// the focus the library is told so with its highlight; the attention
    /// jump gives the session the focus first; Delete with no row
    /// highlighted opens nothing, and the palette opened over the drawer
    /// remembers it.
    #[test]
    fn commands_know_the_drawer_has_the_focus() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x13\x1dk\x1b[3~").unwrap();
        assert!(interface.device.deleting.is_none());
        let context = interface.device.context();
        assert!(context.drawer_focused && context.highlighted.is_none());
        interface.input(b"\x10").unwrap();
        assert!(interface.device.palette.is_open());
        interface.input(b"\x1b\x1b[I\x1dj").unwrap();
        assert_eq!(state(interface), (Some(48), Presence::Viewed, false));
        interface.collected();
        interface.show().unwrap();
    }

    /// Whether the large drawer is open, and the session's columns, the
    /// presence and the saved state.
    fn large(interface: &Interface) -> (bool, Option<u16>, Presence, Saved) {
        let (cols, presence, _) = state(interface);
        let open = interface.device.drawer.is_large();
        (open, cols, presence, saved(interface).sessions_drawer)
    }

    /// DRW-01, DRW-03 and DRW-10 (Monitor supplement, #858) on a 60-column
    /// host: `Ctrl+G` from hidden narrows the session to the small width
    /// once and covers it; Escape returns it to hidden, widened once, and
    /// nothing is saved as large. From the focused small drawer `/` opens
    /// it large without a resize, and Escape returns to the focused small
    /// drawer; prefix `G` from the small drawer, then the attention jump,
    /// returns to it with the focus in the session; typed and pasted text
    /// reaches the search, not the session.
    #[test]
    fn ctrl_g_opens_large_over_hidden_or_small_and_closes_back() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let (covered, glanced, viewed) = (Presence::Covered, Presence::Glanced, Presence::Viewed);
        interface.input(b"\x07").unwrap();
        assert_eq!(large(interface), (true, Some(48), covered, Saved::Hidden));
        let context = interface.device.context();
        assert_eq!(
            context.modal,
            Some(climon2_monitor::command::Modal::SessionsList)
        );
        interface.input(b"ab\x1b[200~cd\x1b[201~").unwrap();
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(large(interface), (false, Some(60), viewed, Saved::Hidden));
        interface.input(b"\x13/").unwrap();
        assert_eq!(large(interface), (true, Some(48), covered, Saved::Small));
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(large(interface), (false, Some(48), glanced, Saved::Small));
        interface.input(b"\x1dg").unwrap();
        assert_eq!(large(interface), (true, Some(48), covered, Saved::Small));
        interface.input(b"\x1dj").unwrap();
        assert_eq!(large(interface), (false, Some(48), viewed, Saved::Small));
        interface.input(b"\x07").unwrap();
        interface.input(b"\x13").unwrap();
        assert!(
            interface.device.drawer.is_large(),
            "Ctrl+S acts not over it"
        );
        interface.collected();
        interface.show().unwrap();
    }
}
