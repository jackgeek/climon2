//! Areas and stops (#1499, #1500; keys.md, "Areas and Tab"): the focus
//! commands, prefix `Tab` and prefix `Shift+Tab`, move the keys between the
//! session, the small sessions drawer and the open annotations editor, and
//! plain `Tab` and `Shift+Tab` walk on from the drawer's list and from the
//! editor's first and last fields.
use super::*;
use crate::annotations::{Editor, Leave, Part, Spot};
use crate::drawer::{Asked, Entered};

/// The part of the screen that has the keys, with no dialog open.
#[derive(Clone, Copy)]
enum Area {
    Session,
    Drawer,
    Editor,
}

impl Interface {
    /// The area that has the keys: a drawer hidden with them has not.
    fn area(&self) -> Area {
        if self.device.editing() {
            Area::Editor
        } else if self.device.drawer.is_focused() && !self.device.chrome().hidden {
            Area::Drawer
        } else {
            Area::Session
        }
    }

    /// Focus next area, going `forward`, and Focus previous area: from the
    /// session both give the small drawer the keys, and inside the
    /// interface they go a whole area on, the session after the last.
    pub(super) fn focus_area(&mut self, forward: bool) {
        match self.area() {
            Area::Session => {
                self.unhide();
                self.enter_drawer();
            }
            Area::Drawer => self.leave_drawer(forward),
            Area::Editor => self.leave_editor(forward),
        }
    }

    /// A focus command in the drawer: `forward` to an open editor, or else
    /// back to the session.
    fn leave_drawer(&mut self, forward: bool) {
        if forward && self.device.editor.is_some() {
            self.keys_to_editor(None);
        } else {
            self.keys_to_session();
        }
    }

    /// A focus command in the editor: `forward` to the session, or back to
    /// a drawer that shows, once the field is saved.
    fn leave_editor(&mut self, forward: bool) {
        let leave = if !forward && self.drawer_shows() {
            Leave::Drawer
        } else {
            Leave::Session
        };
        self.editor_left(leave);
    }

    /// Whether a small or collapsed drawer shows, for the editor to give it
    /// the keys: not while it is closed or hidden, or has no row left above
    /// the editor.
    pub(super) fn drawer_shows(&self) -> bool {
        let place = self.drawer_place();
        place.is_some_and(|place| !place.area.is_empty())
    }

    /// What the drawer asked for `Tab` or `Shift+Tab` in its list: on to the
    /// open editor's first or last field; with none open the list is the
    /// only stop. It asked nothing else.
    pub(super) fn walk_on(&mut self, asked: &Asked) {
        if let Asked::Walk(forward) = asked {
            self.keys_to_editor(Some([Part::Note, Part::Name][usize::from(*forward)]));
        }
    }

    /// The open editor takes the keys from the drawer, on the field `stop`
    /// or the one it last had, for the session it shows.
    fn keys_to_editor(&mut self, stop: Option<Part>) {
        let at = stop.map(Spot::Field);
        if let Some((values, writable)) = self.editing()
            && let Some(editor) = &mut self.device.editor
        {
            editor.pressed(at, &values, writable);
            self.device.drawer.unfocus();
        }
    }

    /// The editor has let the keys go to the drawer, which highlights the
    /// session edited; the editor goes on to show the selected one.
    pub(super) fn keys_to_drawer(&mut self) {
        let rows = self.monitor.rows();
        let edited = self.device.editor.as_ref().map(Editor::id);
        self.device.drawer.arrive(&rows, edited);
        self.reveal(&rows);
        self.follow_selected();
    }

    /// The small drawer takes the focus from the session, open and not
    /// collapsed: what that changed is saved, and resizes the session once,
    /// after the read's keys.
    pub(super) fn enter_drawer(&mut self) {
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
}

#[cfg(test)]
mod tests {
    use super::super::annotations::tests::{keys, listing, painted};
    use super::super::drawer::tests::{hosted, narrowed, saved, state};
    use super::super::tests::{Runtime, STILL, Stopping, started};
    use super::*;
    use crate::annotations::Press;
    use crate::preferences::SessionsDrawer as Saved;
    use library::annotations::Annotations;

    /// KEY-14 (Monitor supplement, #1499) on a 100-column host, in both key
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
            interface.focus_area(true);
            assert!(!interface.resize, "only the keys moved");
            interface.focus_area(true);

            interface.fold_drawer();
            assert_eq!(state(interface), (Some(91), viewed, false));
            assert_eq!(kept(interface), (Saved::Small, true));
            interface.input(typed).unwrap();
            assert_eq!(state(interface), small, "from collapsed");
            assert_eq!(kept(interface), (Saved::Small, false));
            interface.input(typed).unwrap();

            let width = climon2_core::config::tui::Width::Cells(30);
            let closed = crate::drawer::SessionsDrawer::new(false, width).folded(true);
            interface.device.drawer = closed;
            interface.device.resessioned(interface.clock.now());
            assert_eq!(state(interface), (Some(96), viewed, false));
            interface.resize = false;
            interface.focus_area(true);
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

    /// KEY-14 and DRW-09 (Monitor supplement, #1499 with #1480): on a host
    /// too narrow for the small drawer, prefix `Tab` still opens the drawer,
    /// gives it the keys and clears the saved collapse, and the drawer shows
    /// collapsed, under `c2`, until the host is wider; both commands give
    /// the keys back, the drawer staying as it is.
    #[test]
    fn key_14_on_a_narrow_host_prefix_tab_clears_the_collapse_and_the_drawer_stays_folded() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(hosted(&home, STILL), runtime);
        let interface = &mut stopping.0;
        let kept = |interface: &Interface| {
            let choices = saved(interface);
            (choices.sessions_drawer, choices.sessions_drawer_collapsed)
        };
        // The drawer's columns, and whether the user's choice collapsed it.
        let drawn = |interface: &Interface| {
            let width = interface.drawer_place().map(|place| place.area.width);
            (width, interface.device.drawer.is_folded())
        };
        let (glanced, viewed) = (Presence::Glanced, Presence::Viewed);
        narrowed(interface, 89);
        assert_eq!(state(interface), (Some(85), viewed, false), "closed");

        interface.input(b"\x1d\t").unwrap();
        assert_eq!(state(interface), (Some(80), glanced, true), "from closed");
        assert_eq!(kept(interface), (Saved::Small, false));
        assert_eq!(drawn(interface), (Some(5), false), "collapsed by the host");
        interface.input(b"\x1d\x1b[Z").unwrap();
        assert_eq!(state(interface), (Some(80), viewed, false), "the keys back");

        // The user's own collapse is cleared, and nothing is drawn anew.
        interface.fold_drawer();
        assert_eq!(kept(interface), (Saved::Small, true));
        interface.input(b"\x1d\x1b[Z").unwrap();
        assert_eq!(
            state(interface),
            (Some(80), glanced, true),
            "from collapsed"
        );
        assert_eq!(kept(interface), (Saved::Small, false));
        assert_eq!(drawn(interface), (Some(5), false));

        // Collapsed, the keys in the session, as Ctrl+S in it leaves it.
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(80), viewed, false));
        assert_eq!(kept(interface), (Saved::Small, true));
        interface.input(b"\x1d\t").unwrap();
        assert_eq!(state(interface), (Some(80), glanced, true));
        assert_eq!(kept(interface), (Saved::Small, false));

        narrowed(interface, 100);
        assert_eq!(state(interface), (Some(66), glanced, true), "a wider host");
        assert_eq!(drawn(interface), (Some(30), false));
        interface.collected();
        interface.show().unwrap();
    }

    /// DRW-12 and KEY-14 (Monitor supplement, #1479 with #1499): Toggle
    /// collapsed sessions drawer and the focus commands keep one saved
    /// collapse between them. The command collapses the drawer under the
    /// keys, which stay in it; a focus command then gives them back and
    /// leaves the collapse, and from the session clears it. With every
    /// drawer hidden the command saves a collapse that prefix `Tab` clears
    /// as it brings the drawers back.
    #[test]
    fn drw_12_the_collapse_command_and_the_focus_commands_share_the_saved_collapse() {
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
        interface.input(b"\x1d\t").unwrap();
        assert_eq!(state(interface), (Some(66), glanced, true));
        interface.fold_drawer();
        assert_eq!(state(interface), (Some(91), glanced, true), "collapsed");
        assert_eq!(kept(interface), (Saved::Small, true));
        interface.input(b"\x1d\x1b[Z").unwrap();
        assert_eq!(state(interface), (Some(91), viewed, false), "the keys back");
        assert_eq!(kept(interface), (Saved::Small, true), "still collapsed");
        interface.input(b"\x1d\t").unwrap();
        assert_eq!(state(interface), (Some(66), glanced, true), "widened");
        assert_eq!(kept(interface), (Saved::Small, false));

        // Every drawer hidden: the command flips only the saved choice.
        interface.input(b"\x1d\t\x0f").unwrap();
        assert_eq!(state(interface).0, Some(100), "hidden");
        interface.fold_drawer();
        assert_eq!(state(interface).0, Some(100));
        assert_eq!(kept(interface), (Saved::Small, true));
        interface.input(b"\x1d\t").unwrap();
        assert_eq!(state(interface), (Some(66), glanced, true), "back, small");
        assert_eq!(kept(interface), (Saved::Small, false));
        assert!(!saved(interface).drawers_hidden);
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

    const NEXT: &[u8] = b"\x1d\t";
    const PREVIOUS: &[u8] = b"\x1d\x1b[Z";
    const TAB: &[u8] = b"\t";
    const BACK_TAB: &[u8] = b"\x1b[Z";

    /// What has the keys: the editor's field, or whether the small drawer
    /// does; and how the selected session is seen.
    type Held = (Option<Part>, bool, Presence);

    /// What has the keys now.
    fn held(interface: &Interface) -> Held {
        let drawer = interface.device.drawer.is_focused();
        let presence = interface.device.presence();
        (keys(interface).0, drawer, presence)
    }

    const SESSION: Held = (None, false, Presence::Viewed);
    const DRAWER: Held = (None, true, Presence::Glanced);

    fn on(part: Part) -> Held {
        (Some(part), false, Presence::Covered)
    }

    /// Reads each of `reads` in turn; after it the keys are where it says.
    fn walks(interface: &mut Interface, reads: &[(&[u8], Held)]) {
        for (at, (read, wanted)) in reads.iter().enumerate() {
            interface.input(read).unwrap();
            painted(interface);
            assert_eq!(held(interface), *wanted, "read {at}: {read:x?}");
        }
    }

    /// KEY-14 and ANN-04 (Monitor supplement, #1500), in both key modes and
    /// with chrome on and off: with the editor open the focus commands go
    /// session, drawer, editor and round, or back from the editor to the
    /// drawer, the editor taking the keys on the field it last had; plain
    /// `Tab` and `Shift+Tab` walk the drawer's list and the three fields,
    /// wrapping, and never reach the session.
    #[test]
    fn key_14_the_keys_go_round_the_areas_and_tab_round_the_stops() {
        for mode in [b"\x1d1", b"\x1d2"] {
            for chrome in [true, false] {
                let directory = tempfile::tempdir().unwrap();
                let home = std::fs::canonicalize(directory.path()).unwrap();
                let runtime = Runtime::prepared(&home);
                let (interface, _) = listing(&home);
                let mut stopping = Stopping(interface, runtime);
                let interface = &mut stopping.0;
                if !chrome {
                    interface.command(Command::Consumer(ConsumerCommand::Chrome));
                }
                let (name, colour, note) = (on(Part::Name), on(Part::Colour), on(Part::Note));
                interface.input(mode).unwrap();
                walks(
                    interface,
                    &[
                        (b"\x1dn", note),
                        (NEXT, SESSION),
                        (NEXT, DRAWER),
                        (NEXT, note),
                        (PREVIOUS, DRAWER),
                        (PREVIOUS, SESSION),
                        (PREVIOUS, DRAWER),
                        (TAB, name),
                        (TAB, colour),
                        (TAB, note),
                        (TAB, DRAWER),
                        (BACK_TAB, note),
                        (BACK_TAB, colour),
                        (NEXT, SESSION),
                        (NEXT, DRAWER),
                        (NEXT, colour),
                        (BACK_TAB, name),
                        (BACK_TAB, DRAWER),
                        (b"\x1b\x1b[I", SESSION),
                    ],
                );
                // The editor reached from the drawer closes to the session.
                walks(interface, &[(NEXT, DRAWER), (TAB, name)]);
                interface.input(b"\x1b\x1b[I").unwrap();
                assert!(interface.device.editor.is_none());
                assert_eq!(interface.device.presence(), Presence::Viewed);
                // With it closed the drawer's list is the only stop.
                interface.input(NEXT).unwrap();
                for tab in [TAB, BACK_TAB] {
                    interface.input(tab).unwrap();
                    assert!(interface.device.drawer.is_focused());
                    assert!(interface.device.editor.is_none());
                }
            }
        }
    }

    /// KEY-14 and ANN-04 (Monitor supplement, #1500): the editor opened
    /// from the drawer on the row it highlights leaves the drawer on that
    /// row, and, as it shows the selected session without the keys, has
    /// them back on that one, in one read too; the focus commands take them
    /// on to the session.
    #[test]
    fn key_14_the_drawer_has_the_keys_on_the_session_edited() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, [first, second]) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        let edited = |interface: &Interface| interface.device.editor.as_ref().unwrap().id().clone();
        interface.input(b"\x13\x1b[B\x12").unwrap();
        assert_eq!(edited(interface), second);
        interface.input(BACK_TAB).unwrap();
        assert_eq!(held(interface), DRAWER);
        assert_eq!(interface.device.drawer.highlight(), Some(&second));
        assert_eq!(edited(interface), first, "the selected session's");
        for back in [&b"\x12\x1b[Z\t"[..], b"\x12\x1d\x1b[Z\t"] {
            interface.input(b"\x1b\x1b[I\x13\x1b[B").unwrap();
            interface.input(back).unwrap();
            assert_eq!(held(interface), on(Part::Name));
            assert_eq!(edited(interface), first, "in one read");
            interface.input(BACK_TAB).unwrap();
        }
        interface.input(TAB).unwrap();
        interface.input(BACK_TAB).unwrap();
        assert_eq!(interface.device.drawer.highlight(), Some(&first));

        interface.input(b"\x1b[B\x12\x1d\t").unwrap();
        assert_eq!(held(interface), SESSION, "opened from the drawer");
        assert_eq!(edited(interface), first);
        interface.collected();
        painted(interface);
    }

    /// KEY-14 and ANN-04 (Monitor supplement, #1500): the collapsed drawer
    /// is one like any other, and stays collapsed as the keys come from the
    /// editor. With no drawer showing, closed, hidden or with no row left
    /// above the editor, `Tab` wraps among the fields and Focus previous
    /// area goes on to the session.
    #[test]
    fn key_14_the_editor_passes_a_drawer_that_does_not_show() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, _) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        let (name, note) = (on(Part::Name), on(Part::Note));
        interface.fold_drawer();
        walks(interface, &[(b"\x12", name), (PREVIOUS, DRAWER)]);
        assert!(interface.device.drawer.is_folded());
        walks(interface, &[(BACK_TAB, note), (TAB, DRAWER)]);
        assert!(interface.device.drawer.is_folded());
        walks(interface, &[(NEXT, note), (NEXT, SESSION)]);

        // Closed, then open again and hidden, the editor's keys by a click
        // as no command gives them there.
        let click = |interface: &mut Interface| {
            interface.keys_to_editor(Some(Part::Name));
            assert_eq!(held(interface), name);
        };
        let passes = |interface: &mut Interface| {
            click(interface);
            walks(interface, &[(BACK_TAB, note), (TAB, name)]);
            walks(interface, &[(PREVIOUS, SESSION)]);
            click(interface);
            walks(interface, &[(NEXT, SESSION)]);
        };
        let width = climon2_core::config::tui::Width::Cells(30);
        interface.device.drawer = crate::drawer::SessionsDrawer::new(false, width);
        interface.device.resessioned(interface.clock.now());
        passes(interface);
        interface.input(b"\x13\x1b\x1b[I\x0f").unwrap();
        assert!(interface.device.chrome().hidden);
        passes(interface);
        // Hidden with the keys in it, the drawer comes back with them.
        interface.input(b"\x0f\x13\x0f").unwrap();
        walks(interface, &[(NEXT, DRAWER)]);
        assert!(!interface.device.chrome().hidden);

        // At 5 rows and 44 columns the editor is under the drawer, and
        // takes every row the band leaves.
        interface.input(b"\x1b\x1b[I").unwrap();
        let size = climon2_core::protocol::TerminalSize { cols: 44, rows: 5 };
        interface.handle(crate::host::Event::Resize(size)).unwrap();
        painted(interface);
        assert_eq!(interface.drawer_place().map(|at| at.area.height), Some(0));
        passes(interface);
    }

    /// KEY-14 and DRW-13 (Monitor supplement, #1500), where the drawer has
    /// room for one row: the wheel turned it to the second session, and the
    /// keys coming from the editor bring the first, edited, back in sight.
    #[test]
    fn key_14_the_drawer_brings_the_session_edited_in_sight() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, _) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        let size = climon2_core::protocol::TerminalSize { cols: 44, rows: 9 };
        interface.handle(crate::host::Event::Resize(size)).unwrap();
        interface.input(b"\x12\x1d\t").unwrap();
        painted(interface);
        assert_eq!(held(interface), SESSION);
        assert_eq!(interface.drawer_place().map(|at| at.area.height), Some(2));
        interface.input(b"\x1b[<65;2;3M").unwrap();
        painted(interface);
        assert_eq!(interface.device.drawer.top(), 1);
        interface.keys_to_editor(Some(Part::Name));
        interface.input(BACK_TAB).unwrap();
        assert_eq!(held(interface), DRAWER);
        assert_eq!(interface.device.drawer.top(), 0);
    }

    /// KEY-14 and ANN-04 (Monitor supplement, #1500): a field that cannot
    /// be saved keeps the keys from the focus commands and from `Tab` and
    /// `Shift+Tab`, to the drawer or to another field, with its draft and
    /// its message.
    #[test]
    fn key_14_a_field_that_cannot_be_saved_keeps_the_keys() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, _) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        for (opens, part) in [(&b"\x12"[..], Part::Name), (b"\x1dn", Part::Note)] {
            interface.input(opens).unwrap();
            let values = Annotations::default();
            let editor = interface.device.editor.as_mut().unwrap();
            editor.key(Press::Typed(b"kept"), &values, true);
            for read in [NEXT, PREVIOUS, TAB, BACK_TAB] {
                interface.input(read).unwrap();
                assert_eq!(held(interface), on(part), "{read:x?}");
                let editor = interface.device.editor.as_ref().unwrap();
                assert!(editor.edited(&values), "{read:x?}");
                assert!(interface.editor_message(&values).is_some());
            }
            interface.input(b"\x1b\x1b[I").unwrap();
            assert!(interface.device.editor.is_none(), "discarded");
        }
    }

    /// KEY-14 and ANN-04 (Monitor supplement, #1500): the keys that wait for
    /// a save go where the last field's `Tab`, or Focus previous area, sent
    /// them once it is answered, and not before.
    #[test]
    fn key_14_the_drawer_has_the_keys_once_the_save_is_answered() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let (interface, [first, _]) = listing(&home);
        let mut stopping = Stopping(interface, runtime);
        let interface = &mut stopping.0;
        let values = Annotations::default();
        interface.input(b"\x1dn").unwrap();
        let editor = interface.device.editor.as_mut().unwrap();
        editor.key(Press::Typed(b"kept"), &values, true);
        let change = editor
            .moves_on(Leave::Drawer, &values, true)
            .saves
            .remove(0);
        for read in [TAB, NEXT, PREVIOUS] {
            interface.input(read).unwrap();
            assert_eq!(held(interface), on(Part::Note), "{read:x?}");
        }
        let saved = library::annotations::Annotated::Saved {
            change,
            result: Ok(()),
        };
        interface.annotated(&first, saved);
        assert_eq!(held(interface), DRAWER);
        interface.collected();
        painted(interface);
    }
}
