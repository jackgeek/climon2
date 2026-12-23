//! The focus commands' part of the interface (#1499; keys.md, "Areas and
//! Tab"): prefix `Tab` and prefix `Shift+Tab` take the keys from the session
//! to the small sessions drawer and back.
use super::*;
use crate::drawer::{Asked, Entered};

impl Interface {
    /// Focus next area and Focus previous area (#1499; keys.md, "Areas and
    /// Tab"): from the session both give the small drawer the focus, and
    /// from it both give it back, as Escape does. Drawers all hidden come
    /// back first. While the annotations editor holds the keys it keeps them:
    /// moving on from it, and to it, is #1500's.
    pub(super) fn focus_area(&mut self) {
        if self.device.editing() {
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
}

#[cfg(test)]
mod tests {
    use super::super::drawer::tests::{hosted, narrowed, saved, state};
    use super::super::tests::{Runtime, STILL, Stopping, started};
    use super::*;
    use crate::preferences::SessionsDrawer as Saved;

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

        // Closed and collapsed, as Ctrl+S twice leaves it.
        interface.fold_drawer();
        interface.input(b"\x13").unwrap();
        assert_eq!(state(interface), (Some(85), viewed, false));
        assert_eq!(kept(interface), (Saved::Hidden, true));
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
}
