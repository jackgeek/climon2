//! The sessions drawer's part of the interface, small (#857) and large
//! (#858): its commands, the keys and mouse reports it takes, and what
//! they ask of the library, the preferences and the screen.
use super::*;
use crate::drawer::{Asked, Entered, Place, Stepped, keyed};

impl Interface {
    /// `Ctrl+S`, "Open sessions drawer": brings back hidden drawers, then
    /// opens the small drawer with the focus in it, moves the focus into
    /// it, or closes it. Opening and closing are saved and resize the
    /// session once, after the read's keys ([`Interface::read_resized`]);
    /// the focus coming back to the session acknowledges its attention
    /// once it is viewed.
    pub(super) fn sessions_drawer(&mut self) {
        self.unhide();
        let rows = self.monitor.rows();
        let stepped = self.device.drawer.step(&rows, self.monitor.selected());
        let (saved, returned) = stepped_asks(stepped);
        if let Some(open) = saved {
            self.choose(preferences::Choice::SessionsDrawer(open));
            self.device.resessioned(self.clock.now());
            self.resize = true;
        }
        self.reveal(&rows);
        if returned {
            self.ask(library::Action::Look(Look::Acknowledge));
        }
    }

    /// Focus next area and Focus previous area (#1499; keys.md, "Areas and
    /// Tab"): from the session both give the small drawer the focus, and
    /// from it both give it back, as Escape does. Drawers all hidden come
    /// back first. While the annotations editor is open it keeps the keys:
    /// moving on from it is #1500's.
    pub(super) fn focus_area(&mut self) {
        if self.device.editor.is_some() {
            return;
        }
        if self.device.drawer.is_focused() && !self.device.chrome().hidden {
            self.device.drawer.unfocus();
            return self.drawer_asked(Asked::Returned);
        }
        self.unhide();
        self.enter_drawer();
    }

    /// The small drawer takes the focus from the session, open and not
    /// collapsed: what that changed is saved, and resizes the session once,
    /// after the read's keys.
    fn enter_drawer(&mut self) {
        let rows = self.monitor.rows();
        let entered = self
            .device
            .drawer
            .focus_small(&rows, self.monitor.selected());
        if entered.opened {
            let small = preferences::SessionsDrawer::Small;
            self.choose(preferences::Choice::SessionsDrawer(small));
        }
        if entered.restored {
            let switch = preferences::Switch::DrawerCollapsed;
            self.choose(preferences::Choice::Switch(switch, false));
        }
        if entered != Entered::default() {
            self.device.resessioned(self.clock.now());
            self.resize = true;
        }
        self.reveal(&rows);
    }

    /// Toggle collapsed sessions drawer (#1479), which `≪` and `≫` run too:
    /// collapses the drawer, or restores it to its width, and collapses a
    /// closed or large one; with every drawer hidden only the saved choice
    /// flips. What changed is saved, the session resized once, after the
    /// read's keys, if its area changed, and the keys stay where they were,
    /// or move from the large drawer into the collapsed one.
    pub(super) fn fold_drawer(&mut self) {
        let rows = self.monitor.rows();
        let hidden = self.device.chrome().hidden;
        let drawer = &mut self.device.drawer;
        if hidden {
            drawer.fold();
        } else if drawer.toggle(&rows, self.monitor.selected()) {
            let small = preferences::SessionsDrawer::Small;
            self.choose(preferences::Choice::SessionsDrawer(small));
        }
        let switch = preferences::Switch::DrawerCollapsed;
        let collapsed = self.device.drawer.is_folded();
        self.choose(preferences::Choice::Switch(switch, collapsed));
        self.device.resessioned(self.clock.now());
        self.resize = true;
        self.reveal(&rows);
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

    /// Scrolls the drawer of `rows` to its highlighted row, or else the
    /// selected one, where it is drawn now.
    pub(super) fn reveal(&mut self, rows: &[View]) {
        if let Some(place) = self.drawer_place() {
            let selected = self.monitor.selected();
            self.device.drawer.reveal(rows, selected, place);
        }
    }

    /// Before a frame of `rows`: scrolls the small drawer back to that row
    /// once it is another one or `rows` moved it (#1481).
    pub(super) fn follow(&mut self, rows: &[View]) {
        if let Some(place) = self.drawer_place() {
            let selected = self.monitor.selected();
            self.device.drawer.follow(rows, selected, place);
        }
    }

    /// Input for the open large sessions drawer: the Delete confirmation
    /// takes it while open. Enter or a click switches, and Escape closes,
    /// the drawer back in the state it came from, never resizing the
    /// session (#858); with the focus back in the session its attention is
    /// acknowledged once viewed.
    pub(super) fn large_input(&mut self, input: &Routed) {
        if self.device.deleting.is_some() {
            return self.confirmation_input(input);
        }
        let Some(place) = self.drawer_place() else {
            return;
        };
        let rows = self.monitor.rows();
        let asked = self.device.drawer.large_input(input, &rows, place);
        self.drawer_asked(asked);
    }

    fn drawer_place(&self) -> Option<Place> {
        self.device.screen.drawer(&self.device.drawer)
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
        let taken = on || self.device.drawer.is_dragging();
        if !taken {
            return self.session_clicked(mouse);
        }
        let rows = self.monitor.rows();
        let cols = self.host_cols();
        let asked = self.device.drawer.mouse(mouse, &rows, place, cols);
        self.drawer_asked(asked);
        taken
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
    /// open the drawer large; enter a large drawer's row; or open the
    /// Delete confirmation on the highlighted row.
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

    /// The drawer is `cells` wide: saved, and the session resized after
    /// the read's keys.
    fn rewidened(&mut self, cells: u16) {
        let choice = preferences::Choice::SmallWidth(cells);
        self.choose(choice);
        self.device.resessioned(self.clock.now());
        self.resize = true;
    }

    /// The drawer asked for the large drawer, to enter a row, or the
    /// delete confirmation.
    fn drawer_opened(&mut self, asked: Asked) {
        match asked {
            Asked::Large => self.session_list(),
            // The library acts on the row's condition, acquiring a
            // connected row even when it is selected.
            Asked::Enter(id) => self.ask(library::Action::Choose(Choice::Select(id))),
            Asked::Delete => {
                let rows = self.monitor.rows();
                let target = self.device.drawer.highlighted(&rows);
                self.confirm_delete(target);
            }
            _ => {}
        }
    }
}

/// What a `Ctrl+S` step asks: the drawer's state to save once it opened or
/// closed, and whether the focus came back to the session, whose
/// attention is then acknowledged.
fn stepped_asks(stepped: Stepped) -> (Option<preferences::SessionsDrawer>, bool) {
    match stepped {
        Stepped::Opened => (Some(preferences::SessionsDrawer::Small), false),
        Stepped::Focused => (None, false),
        Stepped::Closed => (Some(preferences::SessionsDrawer::Hidden), true),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, STILL, Stopping, started, started_on};
    use super::*;
    use crate::preferences::{Choices, SessionsDrawer as Saved};

    /// An interface started on `home` with the settings `config`, on a
    /// 100-column host: the default small drawer takes 30 of them.
    fn hosted(home: &std::path::Path, config: &[u8]) -> Interface {
        let size = climon2_core::protocol::TerminalSize {
            cols: 100,
            rows: 12,
        };
        started_on(home, config, size)
    }

    /// DRW-01 and DRW-09 (Monitor supplement, #857): opening or closing
    /// the drawer, and a new width, leave the session to be resized once
    /// after the read's keys, even with animations off, when no slide
    /// ends to resize it; moving the focus into the open drawer does not.
    #[test]
    fn opening_closing_and_widening_the_drawer_resize_the_session_after_the_read() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        // What the read's end takes to ask one resize.
        let resized = |interface: &mut Interface, act: &dyn Fn(&mut Interface)| {
            act(interface);
            std::mem::take(&mut interface.resize)
        };
        assert!(
            resized(interface, &|interface| interface.sessions_drawer()),
            "opened"
        );
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(
            !resized(interface, &|interface| interface.sessions_drawer()),
            "focused"
        );
        assert!(
            resized(interface, &|interface| interface.rewidened(31)),
            "widened"
        );
        assert!(
            resized(interface, &|interface| interface.sessions_drawer()),
            "closed"
        );
        assert_eq!(saved(interface).sessions_drawer, Saved::Hidden);
    }

    /// KEY-14 (Monitor supplement, #1499) on a 60-column host, in both key
    /// modes: from the session prefix `Tab` and prefix `Shift+Tab` both give
    /// the small drawer the keys: a closed drawer opens small, a collapsed
    /// one, open or closed, is restored to its width with the collapse
    /// saved as cleared, and an open one takes them with no resize and
    /// nothing saved; from it both give the keys back, the drawer staying
    /// open.
    #[test]
    fn key_14_the_focus_commands_give_the_small_drawer_the_keys_and_back() {
        for (mode, typed) in [
            (&b"\x1d1"[..], &b"\x1d\t"[..]),
            (b"\x1d1", b"\x1d\x1b[Z"),
            (b"\x1d2", b"\x1d\t"),
            (b"\x1d2", b"\x1d\x1b[Z"),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let home = std::fs::canonicalize(directory.path()).unwrap();
            let runtime = Runtime::prepared(&home);
            let mut stopping = Stopping(hosted(&home, STILL), runtime);
            let interface = &mut stopping.0;
            let kept = |interface: &Interface| {
                let choices = saved(interface);
                (choices.sessions_drawer, choices.sessions_drawer_collapsed)
            };
            let (glanced, viewed) = (Presence::Glanced, Presence::Viewed);
            let (small, back) = ((Some(66), glanced, true), (Some(66), viewed, false));
            interface.input(mode).unwrap();
            interface.input(typed).unwrap();
            assert_eq!(state(interface), small, "from closed");
            assert_eq!(kept(interface), (Saved::Small, false));
            interface.input(typed).unwrap();
            assert_eq!(state(interface), back, "back to the session");
            interface.resize = false;
            interface.focus_area();
            assert!(!interface.resize, "only the keys moved");
            interface.focus_area();

            interface.fold_drawer();
            assert_eq!(state(interface), (Some(91), viewed, false));
            assert_eq!(kept(interface), (Saved::Small, true));
            interface.input(typed).unwrap();
            assert_eq!(state(interface), small, "from collapsed");
            assert_eq!(kept(interface), (Saved::Small, false));
            interface.input(typed).unwrap();

            interface.fold_drawer();
            interface.device.drawer.step(&[], None);
            interface.sessions_drawer();
            assert_eq!(state(interface), (Some(96), viewed, false));
            assert_eq!(kept(interface), (Saved::Hidden, true));
            interface.resize = false;
            interface.focus_area();
            assert!(interface.resize, "once, after the read");
            assert_eq!(state(interface), small, "from closed and collapsed");
            assert_eq!(kept(interface), (Saved::Small, false));
            interface.collected();
            interface.show().unwrap();
        }
    }

    /// KEY-14 and CHR-04 (Monitor supplement, #1499): with every drawer
    /// hidden prefix `Tab` brings them all back, the sessions drawer small
    /// with the keys, whether or not it had them when it was hidden; and
    /// with the drawer last used large it is the small one that opens.
    #[test]
    fn key_14_prefix_tab_brings_hidden_drawers_back_with_the_small_one() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let small = (Some(66), Presence::Glanced, true);
        interface.input(b"\x07\x1b\x1b[I\x1d\t").unwrap();
        assert!(!interface.device.drawer.is_large());
        assert_eq!(state(interface), small, "last used large");
        for keys_first in [false, true] {
            if !keys_first {
                interface.input(b"\x1d\t").unwrap();
            }
            interface.input(b"\x0f").unwrap();
            assert_eq!(state(interface).0, Some(100), "hidden");
            interface.input(b"\x1d\t").unwrap();
            assert_eq!(state(interface), small, "{keys_first}");
            assert!(!saved(interface).drawers_hidden);
        }
        interface.collected();
        interface.show().unwrap();
    }

    /// KEY-04 (Monitor supplement, #1499): under a dialog, a confirmation
    /// on the key bindings screen included, the focus commands do nothing
    /// and use up their key; a form's field keeps the focus.
    #[test]
    fn key_04_the_focus_commands_do_nothing_under_a_dialog() {
        use climon2_monitor::command::Modal;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let modal = |interface: &Interface| interface.device.context().modal;
        for (opens, open, closes) in [
            (&b"\x10"[..], Modal::Palette, 1),
            (b"\x07", Modal::SessionsList, 1),
            (b"\x0c", Modal::LinksDialog, 1),
            (b"\x0cp", Modal::LinksDialog, 2),
            (b"\x02", Modal::KeyBindings, 1),
            (b"\x02\t\t\t\t ", Modal::Confirmation, 2),
        ] {
            interface.input(opens).unwrap();
            assert_eq!(modal(interface), Some(open));
            interface.input(b"\x1d\t\x1d\x1b[Z").unwrap();
            assert_eq!(modal(interface), Some(open));
            assert!(!interface.device.drawer.is_focused(), "{open:?}");
            for _ in 0..closes {
                interface.input(b"\x1b\x1b[I").unwrap();
            }
            assert_eq!(modal(interface), None);
        }
        assert_eq!(saved(interface).sessions_drawer, Saved::Hidden);
        interface.collected();
        interface.show().unwrap();
    }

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

    /// DRW-01 and DRW-11 (Monitor supplement; owner decision of 2026-12-12
    /// on #858): the large drawer opened from hidden covers the full-width
    /// session, its highlight offered to session commands, and Escape
    /// closes it back to hidden: neither resizes the session.
    #[test]
    fn the_large_drawer_opened_from_hidden_never_resizes_the_session() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, b""), runtime);
        let interface = &mut stopping.0;
        let highlighted = |interface: &Interface| {
            let rows = interface.monitor.rows();
            library::Consumer::highlighted(&interface.device, &rows)
        };
        interface.input(b"\x07").unwrap();
        assert_eq!(state(interface), (Some(96), Presence::Covered, true));
        assert_eq!(highlighted(interface), Some(None));
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(state(interface), (Some(96), Presence::Viewed, false));
        assert_eq!(highlighted(interface), None);
    }

    /// DRW-11 (Monitor supplement, #860): with animations on, `Ctrl+S`
    /// puts the focus in the drawer at once, so keys go to it, while the
    /// session keeps its 100 columns until the drawer stops; it is then
    /// resized once, to 70. Closing gives the 100 columns back at once.
    #[test]
    fn with_animations_on_the_focus_moves_at_once_and_the_resize_waits_for_the_drawer() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, b""), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(96), Presence::Glanced, true));
        // Long after the drawer stopped, on no real clock: the interface
        // started before the drawer opened.
        let later = interface.asked + std::time::Duration::from_secs(3600);
        interface.settle(later);
        assert_eq!(state(interface), (Some(66), Presence::Glanced, true));
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(96), Presence::Viewed, false));
    }

    /// DRW-01, DRW-03, DRW-05 and DRW-09 (Monitor supplement, #857) on a
    /// 100-column host: `Ctrl+S` opens the drawer 30 columns wide, with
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
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let (glanced, viewed) = (Presence::Glanced, Presence::Viewed);
        assert_eq!(state(interface), (Some(96), viewed, false));
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(66), glanced, true));
        assert_eq!(saved(interface).sessions_drawer, Saved::Small);
        interface.input(b"ab\x1b[200~cd\x1b[201~\t").unwrap();
        assert_eq!(state(interface), (Some(66), glanced, true));
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(state(interface), (Some(66), viewed, false));
        interface.input(b"\x13+").unwrap();
        assert_eq!(state(interface), (Some(65), glanced, true));
        assert_eq!(saved(interface).small_width, Some(31));
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(96), viewed, false));
        assert_eq!(saved(interface).sessions_drawer, Saved::Hidden);
        interface.input(b"\x13\x1b\x1b[I").unwrap();
        interface.collected();
        interface.show().unwrap();
        drop(stopping);

        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        assert_eq!(state(interface), (Some(65), viewed, false));
        interface.collected();
        interface.show().unwrap();
    }

    /// DRW-01 and DRW-05 (pure supplement, #857): opening saves the small drawer and
    /// closing the hidden one, focusing saves nothing, and only closing
    /// gives the focus back to the session.
    #[test]
    fn each_step_saves_its_state_and_only_closing_returns_the_focus() {
        assert_eq!(stepped_asks(Stepped::Opened), (Some(Saved::Small), false));
        assert_eq!(stepped_asks(Stepped::Focused), (None, false));
        assert_eq!(stepped_asks(Stepped::Closed), (Some(Saved::Hidden), true));
    }

    /// DRW-01 (Monitor supplement, #929): opening and closing the drawer
    /// each ask for the session's resize after the read; moving the focus
    /// into it does not.
    #[test]
    fn opening_and_closing_ask_for_a_resize_and_focusing_does_not() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let step = |interface: &mut Interface| {
            interface.sessions_drawer();
            std::mem::take(&mut interface.resize)
        };
        assert!(step(interface), "opened");
        interface.device.drawer.unfocus();
        assert!(!step(interface), "focused");
        assert!(step(interface), "closed");
    }

    /// DRW-09 (Monitor supplement, #857): `+` with the focus in the drawer
    /// widens it and asks for the session's resize after the read.
    #[test]
    fn a_width_change_asks_for_a_resize() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        interface.sessions_drawer();
        interface.resize = false;
        interface.drawer_key(&Routed::Key(crate::router::Key::Bytes(b"+".to_vec())));
        assert!(interface.resize);
        assert_eq!(saved(interface).small_width, Some(31));
    }

    /// CHR-06, DRW-01 and SET-06 (Monitor supplement, #1478) on a 100-column
    /// host: a click on `≪` collapses the drawer to 5 columns, the keys
    /// staying in it, and one on `≫` restores its 30, each saved and
    /// resizing the session once, after the read; a release or a click under
    /// a dialog does neither. Hidden with `Ctrl+S` it comes back collapsed,
    /// `+` changes nothing, the large drawer over it does not resize the
    /// session, and a restart starts collapsed.
    #[test]
    fn chr_06_the_headings_marks_collapse_and_restore_the_drawer() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let (glanced, viewed) = (Presence::Glanced, Presence::Viewed);
        let collapsed = |interface: &Interface| saved(interface).sessions_drawer_collapsed;
        interface.input(b"\x13").unwrap();
        paint(interface);
        interface.input(&report(0, 28, 0, 'm')).unwrap();
        assert!(!collapsed(interface), "a release");
        interface.input(&report(0, 28, 0, 'M')).unwrap();
        assert_eq!(state(interface), (Some(91), glanced, true));
        assert!(collapsed(interface));
        interface.input(b"+").unwrap();
        assert_eq!(state(interface), (Some(91), glanced, true));
        assert_eq!(saved(interface).small_width, None);
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(96), viewed, false));
        assert!(collapsed(interface), "hidden, still collapsed");
        interface.input(b"\x13/").unwrap();
        assert_eq!(state(interface).0, Some(91), "under the large drawer");
        paint(interface);
        interface.input(&report(0, 2, 0, 'M')).unwrap();
        assert!(collapsed(interface), "a click under a dialog");
        interface.input(b"\x1b\x1b[I").unwrap();
        paint(interface);
        interface.resize = false;
        interface.fold_drawer();
        assert!(interface.resize, "once, after the read");
        assert_eq!(state(interface).0, Some(66));
        assert!(!collapsed(interface));
        paint(interface);
        interface.input(&report(0, 28, 0, 'M')).unwrap();
        drop(stopping);

        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        assert_eq!(state(interface), (Some(91), viewed, false));
        paint(interface);
        interface.input(&report(0, 2, 0, 'M')).unwrap();
        assert_eq!(state(interface), (Some(66), viewed, false));
    }

    /// `Ctrl+T`, which [`bound`] gives Toggle collapsed sessions drawer.
    const TOGGLE: &[u8] = b"\x14";

    /// Has the interface `home` starts give [`TOGGLE`] its command.
    fn bound(home: &std::path::Path) {
        let bindings = "version = 1\n[bindings]\n\"sessions.collapse\" = [\"Ctrl+T\"]\n";
        std::fs::write(home.join("keybindings.toml"), bindings).unwrap();
    }

    /// The drawer's saved state, whether it is saved collapsed, and whether
    /// every drawer is saved hidden.
    fn kept(interface: &Interface) -> (Saved, bool, bool) {
        let saved = saved(interface);
        let collapsed = saved.sessions_drawer_collapsed;
        (saved.sessions_drawer, collapsed, saved.drawers_hidden)
    }

    /// DRW-12, DRW-01, DRW-05 and CHR-04 (Monitor supplement, #1479) on a
    /// 100-column host: Toggle collapsed sessions drawer, by its key and in
    /// the palette, from every state. Each step's session columns say
    /// whether it resizes: small and collapsed swap; a closed drawer opens
    /// collapsed; the large one closes to collapsed, over collapsed with no
    /// resize; and with every drawer hidden only the saved choice flips.
    /// The keys stay where they were, but move from the large drawer into
    /// the collapsed one.
    #[test]
    fn drw_12_the_command_toggles_the_drawer_from_every_state() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        bound(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let (covered, glanced, viewed) = (Presence::Covered, Presence::Glanced, Presence::Viewed);
        let (session, drawer, list) = ((viewed, false), (glanced, true), (covered, true));
        let palette: &[u8] = b"\x10toggle collapsed\r";
        let escape: &[u8] = b"\x1b\x1b[I";
        let (closed, open, folded) = (
            (Saved::Hidden, false, false),
            (Saved::Small, false, false),
            (Saved::Small, true, false),
        );
        let away = |collapsed| (Saved::Small, collapsed, true);
        for (step, (typed, cols, (presence, focused), saved)) in [
            (&b""[..], 96, session, closed),
            (TOGGLE, 91, session, folded),
            (palette, 66, session, open),
            (b"\x13", 66, drawer, open),
            (TOGGLE, 91, drawer, folded),
            (palette, 66, drawer, open),
            // Large over the focused small drawer, then over the collapsed.
            (b"/", 66, list, open),
            (TOGGLE, 91, drawer, folded),
            (b"/", 91, list, folded),
            (TOGGLE, 91, drawer, folded),
            (escape, 91, session, folded),
            (b"\x07", 91, list, folded),
            (escape, 91, session, folded),
            (b"\x07", 91, list, folded),
            (TOGGLE, 91, drawer, folded),
            // Large over a closed drawer.
            (b"\x13", 96, session, (Saved::Hidden, true, false)),
            (b"\x07", 96, list, (Saved::Hidden, true, false)),
            (TOGGLE, 91, drawer, folded),
            // Every drawer hidden, each choice coming back.
            (escape, 91, session, folded),
            (b"\x0f", 100, session, away(true)),
            (TOGGLE, 100, session, away(false)),
            (palette, 100, session, away(true)),
            (TOGGLE, 100, session, away(false)),
            (b"\x0f", 66, session, open),
            (b"\x0f", 100, session, away(false)),
            (TOGGLE, 100, session, away(true)),
            (b"\x0f", 91, session, folded),
        ]
        .into_iter()
        .enumerate()
        {
            interface.input(typed).unwrap();
            assert_eq!(state(interface), (Some(cols), presence, focused), "{step}");
            assert_eq!(kept(interface), saved, "{step}");
            assert_eq!(interface.device.drawer.is_large(), presence == covered);
        }
        interface.sessions_drawer();
        interface.sessions_drawer();
        interface.resize = false;
        interface.fold_drawer();
        assert!(interface.resize, "opened, once after the read");
        interface.collected();
        interface.show().unwrap();
    }

    /// CHR-04 and DRW-12 (Monitor supplement, #1479): a drawer closed when
    /// every drawer was hidden stays closed as the saved choice flips.
    #[test]
    fn drw_12_hidden_drawers_come_back_with_a_closed_one_closed() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        bound(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x0f\x14").unwrap();
        assert_eq!(state(interface).0, Some(100));
        assert_eq!(kept(interface), (Saved::Hidden, true, true));
        interface.input(b"\x0f").unwrap();
        assert_eq!(state(interface).0, Some(96));
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface).0, Some(91));
        interface.collected();
        interface.show().unwrap();
    }

    /// DRW-09 and DRW-12 (Monitor supplement, #1479): on a host that shows
    /// the small drawer collapsed, the command flips the user's own choice,
    /// resizing nothing: a wider host shows what was chosen.
    #[test]
    fn drw_09_on_a_narrow_host_the_command_flips_only_the_users_choice() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        bound(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x13").unwrap();
        for (collapsed, wide) in [(true, 91), (false, 66)] {
            narrowed(interface, 89);
            interface.input(TOGGLE).unwrap();
            assert_eq!(state(interface), (Some(80), Presence::Glanced, true));
            assert_eq!(kept(interface), (Saved::Small, collapsed, false));
            narrowed(interface, 100);
            assert_eq!(state(interface).0, Some(wide));
        }
        interface.collected();
        interface.show().unwrap();
    }

    /// DRW-11 and DRW-12 (Monitor supplement, #1479): with animations on,
    /// the large drawer opened from hidden closes to collapsed with the
    /// keys at once, and the session keeps its 96 columns until the drawer
    /// stops, then has 91; over the small drawer it has them at once.
    #[test]
    fn drw_12_with_animations_the_session_is_resized_once_the_drawer_stops() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        bound(&home);
        let mut stopping = Stopping(hosted(&home, b""), runtime);
        let interface = &mut stopping.0;
        let drawer = |cols| (Some(cols), Presence::Glanced, true);
        interface.input(b"\x07").unwrap();
        paint(interface);
        interface.input(TOGGLE).unwrap();
        assert_eq!(state(interface), drawer(96));
        paint(interface);
        let later = interface.asked + std::time::Duration::from_secs(3600);
        interface.settle(later);
        assert_eq!(state(interface), drawer(91));
        interface.input(TOGGLE).unwrap();
        assert_eq!(state(interface), drawer(66));
        interface.input(b"/").unwrap();
        interface.input(TOGGLE).unwrap();
        assert_eq!(state(interface), drawer(91));
        paint(interface);
    }

    /// DRW-13 (Monitor supplement, #1481) on a 12-row host, where the small
    /// drawer shows five one-line rows: it scrolls to the highlighted row,
    /// and before a frame does so only once that row is another one, so that
    /// the wheel may scroll it out of sight.
    #[test]
    fn drw_13_the_drawer_scrolls_to_its_highlight_before_a_frame() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x13").unwrap();
        let rows = crate::drawer::tests::letters(9);
        let top = |interface: &Interface| interface.device.drawer.top();
        let highlight = |interface: &mut Interface, at: usize| {
            interface.device.drawer.unfocus();
            interface.device.drawer.step(&rows, Some(&rows[at].id));
        };
        highlight(interface, 8);
        assert_eq!(top(interface), 0);
        interface.follow(&rows);
        assert_eq!(top(interface), 4);
        let place = interface.drawer_place().unwrap();
        let notch = Mouse {
            code: 64,
            column: 3,
            row: 5,
            released: false,
        };
        interface.device.drawer.mouse(notch, &rows, place, 100);
        interface.follow(&rows);
        assert_eq!(top(interface), 3, "the wheel's");
        interface.reveal(&rows);
        assert_eq!(top(interface), 4);
        highlight(interface, 0);
        interface.reveal(&rows);
        assert_eq!(top(interface), 0);
    }

    /// Resizes `interface`'s host to `cols` columns.
    fn narrowed(interface: &mut Interface, cols: u16) {
        let size = climon2_core::protocol::TerminalSize { cols, rows: 12 };
        interface.handle(crate::host::Event::Resize(size)).unwrap();
    }

    /// DRW-01, DRW-09 and TRM-03 (Monitor supplement, #1480): the default
    /// small drawer shows at 90 columns, collapsed at 89 and not at all at
    /// 14, and comes back as the host widens; meanwhile `+` and `-` do
    /// nothing, the focus stays, and nothing is saved.
    #[test]
    fn drw_09_a_narrow_host_shows_the_drawer_collapsed_and_saves_nothing() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x13").unwrap();
        let before = saved(interface);
        for (cols, session) in [(90, 56), (89, 80), (15, 6), (14, 10), (89, 80), (90, 56)] {
            narrowed(interface, cols);
            assert_eq!(state(interface).0, Some(session), "{cols}");
            if cols < 90 {
                interface.input(b"+-").unwrap();
                assert_eq!(state(interface).0, Some(session), "{cols}");
            }
        }
        assert!(state(interface).2, "the focus stayed");
        assert_eq!(saved(interface), before);
    }

    /// DRW-09 (Monitor supplement, #1481; owner decision of 2026-12-23) on a
    /// 100-column host, with chrome on and off: `+` and a drag widen the
    /// drawer until the session beside it has 60 columns, frame included,
    /// and no further: there `+` saves and resizes nothing, and a drag stops
    /// on screen and in what is saved. A host one column narrower shows the
    /// drawer collapsed and saves nothing, and a width set wider than the
    /// host has room for stays as set.
    #[test]
    fn drw_09_plus_and_a_drag_leave_the_session_60_columns() {
        for (chrome, frame) in [(true, 4), (false, 0)] {
            let directory = tempfile::tempdir().unwrap();
            let home = std::fs::canonicalize(directory.path()).unwrap();
            let runtime = Runtime::prepared(&home);
            let choices = format!("version = 1\nchrome = {chrome}\n");
            std::fs::write(home.join("monitor-preferences.toml"), choices).unwrap();
            let config = b"[tui]\nanimations = false\n\
                [tui.chrome_dimensions.session_drawer]\nsmall = { width = \"10%\", min_width = 39 }\n";
            let mut stopping = Stopping(hosted(&home, config), runtime);
            let interface = &mut stopping.0;
            let cols = |interface: &Interface| state(interface).0.unwrap() + frame;
            interface.input(b"\x13").unwrap();
            assert_eq!(cols(interface), 61, "the floor set");
            interface.input(b"+").unwrap();
            assert_eq!(
                (cols(interface), saved(interface).small_width),
                (60, Some(40))
            );
            interface.resize = false;
            interface.drawer_key(&Routed::Key(crate::router::Key::Bytes(b"+".to_vec())));
            assert!(!interface.resize, "at the limit");
            assert_eq!(
                (cols(interface), saved(interface).small_width),
                (60, Some(40))
            );

            interface.input(b"-").unwrap();
            interface.input(&report(0, 38, 6, 'M')).unwrap();
            for column in [39, 40, 90] {
                interface.input(&report(32, column, 6, 'M')).unwrap();
                let width = interface.drawer_place().unwrap().area.width;
                assert_eq!(width, 40, "dragged to {column}");
            }
            interface.input(&report(0, 90, 6, 'm')).unwrap();
            assert_eq!(
                (cols(interface), saved(interface).small_width),
                (60, Some(40))
            );

            narrowed(interface, 99);
            assert_eq!(cols(interface), 94, "collapsed");
            assert_eq!(saved(interface).small_width, Some(40));
            assert!(!saved(interface).sessions_drawer_collapsed);
            narrowed(interface, 100);
            assert_eq!(cols(interface), 60);
        }
    }

    /// Draws a frame: the host has taken all that came before it.
    fn paint(interface: &mut Interface) {
        interface.output = crate::host::Output::default();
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
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x13").unwrap();
        // A wheel notch on the session, and a click on its frame, leave
        // the focus in the drawer.
        interface.input(&report(64, 50, 6, 'M')).unwrap();
        interface.input(&report(0, 50, 1, 'M')).unwrap();
        interface.input(&report(0, 50, 1, 'm')).unwrap();
        assert_eq!(state(interface), (Some(66), Presence::Glanced, true));
        interface.input(&report(0, 50, 6, 'M')).unwrap();
        interface.input(&report(0, 50, 6, 'm')).unwrap();
        assert_eq!(state(interface), (Some(66), Presence::Viewed, false));
        interface.input(&report(0, 29, 6, 'M')).unwrap();
        interface.input(&report(32, 32, 6, 'M')).unwrap();
        assert_eq!(state(interface).0, Some(66), "not during the drag");
        interface.show().unwrap();
        interface.input(&report(32, 34, 2, 'M')).unwrap();
        interface.input(&report(0, 34, 2, 'm')).unwrap();
        assert_eq!(state(interface).0, Some(61));
        assert_eq!(saved(interface).small_width, Some(35));
        interface.input(b"\x0f").unwrap();
        assert_eq!(state(interface).0, Some(100));
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(61), Presence::Glanced, true));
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
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x13\x0b\x1b[3~").unwrap();
        assert!(interface.device.deleting.is_none());
        let context = interface.device.context();
        assert!(context.drawer_focused && context.highlighted.is_none());
        interface.input(b"\x10").unwrap();
        assert!(interface.device.palette.is_open());
        interface.input(b"\x1b\x1b[I\x06").unwrap();
        assert_eq!(state(interface), (Some(66), Presence::Viewed, false));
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

    /// DRW-01, DRW-03 and DRW-10 (Monitor supplement, #858) on a 100-column
    /// host: `Ctrl+G` from hidden covers the full-width session and Escape
    /// returns it to hidden, neither resizing it (owner decision of
    /// 2026-12-12), and nothing is saved as large. From the focused small drawer `/` opens
    /// it large without a resize, and Escape returns to the focused small
    /// drawer; `Ctrl+G` from the small drawer, then the attention jump,
    /// returns to it with the focus in the session; typed and pasted text
    /// reaches the search, not the session.
    #[test]
    fn ctrl_g_opens_large_over_hidden_or_small_and_closes_back() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let (covered, glanced, viewed) = (Presence::Covered, Presence::Glanced, Presence::Viewed);
        interface.input(b"\x07").unwrap();
        assert_eq!(large(interface), (true, Some(96), covered, Saved::Hidden));
        let context = interface.device.context();
        assert_eq!(
            context.modal,
            Some(climon2_monitor::command::Modal::SessionsList)
        );
        interface.input(b"ab\x1b[200~cd\x1b[201~").unwrap();
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(large(interface), (false, Some(96), viewed, Saved::Hidden));
        interface.input(b"\x13/").unwrap();
        assert_eq!(large(interface), (true, Some(66), covered, Saved::Small));
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(large(interface), (false, Some(66), glanced, Saved::Small));
        interface.input(b"\x07").unwrap();
        assert_eq!(large(interface), (true, Some(66), covered, Saved::Small));
        interface.input(b"\x06").unwrap();
        assert_eq!(large(interface), (false, Some(66), viewed, Saved::Small));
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
