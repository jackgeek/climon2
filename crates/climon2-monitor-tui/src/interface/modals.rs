//! Input no application takes: the command palette, the key bindings
//! screen, the dialogs, the large sessions drawer, the Delete confirmation
//! and the take control screen's command, and the canvas a closed modal uncovers.
use super::*;

impl Interface {
    /// Input no application takes goes to [`Interface::modal_input`]. When
    /// it closes the last modal, the uncovered session is painted at once,
    /// so the rest of the same read meets the screen now in force and a key
    /// typed straight after Escape reaches the session (owner decision on
    /// #109). That frame's state is in force at once; on a backed-up host
    /// its draw waits until the host has room (owner decision on #420,
    /// option A). Nothing is kept beyond the read but the bytes of a
    /// character typed so far, which goes there whole.
    pub(super) fn modal(&mut self, input: &Routed) -> io::Result<Option<Ending>> {
        let Some(input) = self.characters.whole(input) else {
            return Ok(None);
        };
        let covered = self.device.covered();
        let ending = self.modal_input(&input);
        if revealed(covered, self.device.covered()) || self.freezing {
            self.show()?;
        }
        Ok(ending)
    }

    /// Input no application takes goes to the command palette while it is
    /// open, over whatever else is; otherwise to what lies under it.
    fn modal_input(&mut self, input: &Routed) -> Option<Ending> {
        match input {
            Routed::Mouse(mouse) if self.device.screen.on_backdrop(mouse.host_cell()) => {
                self.backdrop_input(*mouse)
            }
            _ => self.topmost_input(input),
        }
    }

    /// A mouse report on the backdrop, which nothing beneath gets: a click
    /// is Escape to the topmost dialog, or nothing to a form (chrome.md,
    /// "Closing with a click"), and the wheel and any other report do
    /// nothing.
    fn backdrop_input(&mut self, mouse: Mouse) -> Option<Ending> {
        let click = mouse.gesture() == mouse::Gesture::Click;
        if click && self.device.dismissible() {
            return self.topmost_input(&Routed::Key(router::Key::Escape));
        }
        None
    }

    fn topmost_input(&mut self, input: &Routed) -> Option<Ending> {
        if self.device.palette.is_open() {
            return self.palette_input(input);
        }
        self.under_palette(input)
    }

    /// Input for the open palette: a command it runs, runs on what it was
    /// opened over (KEY-05), with the text selection as it is now.
    fn palette_input(&mut self, input: &Routed) -> Option<Ending> {
        self.upkeep();
        let under = self.device.screen.dialogs();
        let monitor = &self.monitor;
        let available = |command, context: &Context| monitor.available(command, context);
        let ran = self.device.palette.input(input, under, &available)?;
        self.run(ran.command, &ran.over)
    }

    /// Input no application takes goes to the open key bindings screen,
    /// links dialog or large sessions drawer; outside them the take-control
    /// key takes control, and anything else is discarded, never kept for
    /// later. Inside a modal the take-control key does nothing.
    fn under_palette(&mut self, input: &Routed) -> Option<Ending> {
        if self.device.bindings.is_open() {
            self.bindings_input(input);
            return None;
        }
        self.below_bindings(input)
    }

    /// Input for what is open below the key bindings screen, if anything.
    fn below_bindings(&mut self, input: &Routed) -> Option<Ending> {
        if self.device.editing() {
            self.editor_input(input);
        } else if self.device.links.is_open() {
            return self.links_input(input);
        } else if self.device.drawer.is_large() {
            self.large_input(input);
        } else {
            return self.below_dialogs(input);
        }
        None
    }

    /// Input with no dialog open: for the confirmation, the focused
    /// sessions drawer, or the session ([`Interface::session_key`]).
    fn below_dialogs(&mut self, input: &Routed) -> Option<Ending> {
        if self.device.deleting.is_some() {
            self.confirmation_input(input);
        } else if self.device.drawer.is_focused() {
            self.drawer_key(input);
        } else {
            return self.session_key(input);
        }
        None
    }

    /// The command `input` runs as a key of the element that holds the keys
    /// now, which comes before one that acts everywhere: the
    /// annotations editor's, the links dialog's, or, with nothing open, the
    /// take control screen's.
    pub(super) fn local_command(&self, input: &Routed) -> Option<Command> {
        if self.device.palette.is_open() || self.device.bindings.is_open() {
            return None;
        }
        if self.device.editing() {
            return self.editor_command(input);
        }
        self.relay_command(input).or_else(|| {
            let command = self.take_control_command(input)?;
            self.runnable(command, &self.now()).then_some(command)
        })
    }

    /// The command a key runs on the take control screen: the take-control
    /// key's, which Tab is where that is `Ctrl+I`.
    pub(super) fn take_control_command(&self, input: &Routed) -> Option<Command> {
        let Routed::Key(key) = input else {
            return None;
        };
        let key = keys::decode(key)?;
        let same = keys::same_byte(key);
        let mut keys = [Some(key), same].into_iter().flatten();
        keys.find_map(|key| self.keymap.local(Scope::TakeControlScreen, key))
    }

    /// Input for the key bindings screen (#853): changed keys take effect
    /// at once everywhere, and while it captures, the router hands it
    /// every key as the host sent it.
    fn bindings_input(&mut self, input: &Routed) {
        if self.device.bindings.input(input) {
            self.rebound();
        }
        self.router.capture(self.device.bindings.capturing());
    }

    /// Every user of the keys takes the key bindings screen's.
    fn rebound(&mut self) {
        let keymap = self.device.bindings.keymap().clone();
        self.router.rebind(keymap.clone());
        self.device.screen.rehint(&keymap);
        self.device.links.rehint(&keymap);
        self.keymap = keymap;
    }

    /// Opens the Delete confirmation on `target`, unless a Delete of it is
    /// already under way: repeating it sends nothing.
    pub(super) fn confirm_delete(&mut self, target: Option<library::SessionAt>) {
        let offered = target.filter(|id| self.monitor.offer(id).is_some());
        self.device.deleting = offered.map(Confirmation::new);
    }

    /// Input for the open confirmation. Either decision returns to the
    /// sessions drawer or session it was opened over; cancelling sends nothing and never acknowledges attention
    /// (Confirmed 2026-11-08), and confirming asks the library to Delete
    /// the row.
    pub(super) fn confirmation_input(&mut self, input: &Routed) {
        let deleting = self.device.deleting.as_mut();
        let decision = deleting.and_then(|asked| asked.input(input));
        if let Some(decision) = decision {
            self.device.deleting = None;
            if let Decision::Confirm(id) = decision {
                self.ask(library::Action::Choose(Choice::Delete(id)));
            }
        }
    }
}

/// The open Delete confirmation, its row as `rows` show it now and what
/// `monitor` offers for it now.
pub(super) fn asking<'a>(
    confirmation: Option<&'a Confirmation>,
    monitor: &Monitor,
    rows: &'a [View],
) -> Option<Asking<'a>> {
    let confirmation = confirmation?;
    let row = rows.iter().find(|row| &row.id == confirmation.target())?;
    let offer = monitor.offer(&row.id)?;
    Some(Asking {
        confirmation,
        row,
        offer,
    })
}

/// Whether a key uncovered the canvas: a modal was open before it and none
/// is after it.
fn revealed(covered_before: bool, covered_after: bool) -> bool {
    covered_before && !covered_after
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Stopping, started, started_with};
    use super::{Command, ConsumerCommand, revealed};

    /// KEY-08 (Monitor supplement, #853): Ctrl+B opens the key bindings
    /// screen; a key captured there for exit takes effect at once, is shown
    /// in the hints and is saved; while capturing, a command's key is
    /// captured, not run.
    #[test]
    fn a_key_captured_on_the_key_bindings_screen_acts_at_once() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        interface.input(b"\x02").unwrap();
        assert!(interface.device.bindings.is_open());
        assert_eq!(
            interface.device.context().modal,
            Some(super::Modal::KeyBindings)
        );
        // Exit is the fifth command; Enter captures, and Ctrl+A is
        // captured for it.
        interface.input(&b"\x1b[B".repeat(4)).unwrap();
        interface.input(b"\r").unwrap();
        assert!(interface.device.bindings.capturing());
        assert_eq!(interface.input(b"\x01").unwrap(), None);
        assert!(!interface.device.bindings.capturing());
        let saved = std::fs::read_to_string(home.join("keybindings.toml")).unwrap();
        assert_eq!(
            saved,
            "version = 1\n\n[bindings]\nexit = [\"X\", \"Ctrl+A\"]\n"
        );
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(!interface.device.bindings.is_open());
        interface.collected();
        interface.show().unwrap();
        assert_eq!(interface.input(b"\x01").unwrap(), Some(super::Ending::Exit));
    }

    /// KEY-07, KEY-08, DRW-03 and LNK-04 (Monitor supplement, #2068): a
    /// character of two, three or four bytes typed into the command
    /// palette, the key bindings screen, the sessions list's search or a
    /// links form goes in whole, a byte at a time and wherever two reads
    /// split it; so does one a kitty host reports by its code. Backspace
    /// takes all of it off, and bytes of no character leave no trace.
    #[test]
    fn key_07_every_text_field_takes_whole_characters() {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        interface.router.enhance();
        let shown = |interface: &mut super::Interface| {
            // The host has taken all it was handed.
            interface.output = super::Output::default();
            interface.show().unwrap();
            interface.hand_on().unwrap();
            let frame = interface.output.pending();
            String::from_utf8_lossy(frame).into_owned()
        };
        for opens in [&b"\x10"[..], b"\x02", b"\x07", b"\x0cp"] {
            for character in ["é", "界", "🦀"] {
                let code = format!("\x1b[{}u", u32::from(character.chars().next().unwrap()));
                let mut reads: Vec<Vec<&[u8]>> = (1..character.len())
                    .map(|at| character.as_bytes().split_at(at))
                    .map(|(first, rest)| vec![first, rest])
                    .collect();
                reads.push(character.as_bytes().chunks(1).collect());
                reads.push(vec![code.as_bytes()]);
                reads.push(vec![b"\xf0\x9f", character.as_bytes()]);
                for reads in reads {
                    interface.input(opens).unwrap();
                    for read in &reads {
                        interface.input(read).unwrap();
                    }
                    let frame = shown(interface);
                    let whole = frame.contains(character) && !frame.contains('\u{fffd}');
                    assert!(whole, "{opens:x?} {reads:x?}:\n{frame}");
                    interface.input(b"q\x7f\x7f").unwrap();
                    let frame = shown(interface);
                    assert!(!frame.contains(character), "{opens:x?}:\n{frame}");
                    // The first Escape leaves a links form.
                    interface.input(&b"\x1b\x1b[I".repeat(2)).unwrap();
                    assert!(interface.device.context().modal.is_none());
                }
            }
        }
    }

    /// KEY-07 and KEY-04 (Monitor supplement, #852): Ctrl+P opens the
    /// palette, which covers the session and takes every key: a command's
    /// key does nothing under it, and Escape closes it. A command run from
    /// it runs as its key does, on what it was opened over: Monitor links
    /// opens the links dialog, over which the palette opens again and its
    /// commands are those of the dialog; Exit the monitor ends it. Over the
    /// large sessions drawer the palette does not open.
    #[test]
    fn the_palette_runs_a_command_as_its_key_does() {
        use climon2_monitor::command::Modal;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let modal = |interface: &super::Interface| interface.device.context().modal;
        interface.input(b"\x10").unwrap();
        assert_eq!(modal(interface), Some(Modal::Palette));
        assert_eq!(
            super::Consumer::presence(&interface.device),
            super::Presence::Covered
        );
        interface.input(b"\x0c\x07").unwrap();
        assert_eq!(modal(interface), Some(Modal::Palette), "covered keys");
        interface.input(b"links\r").unwrap();
        assert_eq!(modal(interface), Some(Modal::LinksDialog));
        interface.input(b"\x10").unwrap();
        assert_eq!(modal(interface), Some(Modal::Palette), "over the dialog");
        interface.input(b"\x1b\x1b[I").unwrap();
        assert_eq!(modal(interface), Some(Modal::LinksDialog));
        interface.input(b"\x1b\x1b[I\x07\x10").unwrap();
        assert_eq!(modal(interface), Some(Modal::SessionsList), "not over it");
        interface.input(b"\x1b\x1b[I\x10exit").unwrap();
        interface.show().unwrap();
        assert_eq!(interface.input(b"\r").unwrap(), Some(super::Ending::Exit));
        interface.collected();
    }

    /// KEY-04 and CHR-11 (Monitor supplement, #1499): the palette opens over
    /// the key bindings screen, which is there again, its search kept, once
    /// it closes; while the screen captures a key the palette's key is
    /// captured, and while it asks for a confirmation it does nothing. From
    /// that palette only what acts over the screen runs.
    #[test]
    fn key_04_the_palette_opens_over_the_key_bindings_screen() {
        use climon2_monitor::command::Modal;
        on_a_host(|interface| {
            let modal = |interface: &super::Interface| interface.device.context().modal;
            interface.input(b"\x02toggle\x10").unwrap();
            assert_eq!(modal(interface), Some(Modal::Palette));
            interface.input(b"links\r").unwrap();
            assert_eq!(modal(interface), Some(Modal::Palette), "covered");
            interface.input(b"\x1b\x1b[I").unwrap();
            assert_eq!(modal(interface), Some(Modal::KeyBindings));
            interface.input(b"\r").unwrap();
            assert!(interface.device.bindings.capturing());
            interface.input(b"\x10").unwrap();
            assert!(!interface.device.palette.is_open(), "captured");
            assert!(interface.device.bindings.asking(), "to replace it");
            assert_eq!(modal(interface), Some(Modal::Confirmation));
            interface.input(b"\x10").unwrap();
            assert_eq!(modal(interface), Some(Modal::Confirmation));
            interface.input(b"\x1b\x1b[I").unwrap();
            assert_eq!(modal(interface), Some(Modal::KeyBindings));
            interface.input(b"\x10exit").unwrap();
            shown(interface);
            assert_eq!(interface.input(b"\r").unwrap(), Some(super::Ending::Exit));
        });
    }

    /// CTL-02 (pure supplement, #1499): with `Ctrl+I` as the take-control
    /// key, Tab, which sends the same byte, still is that key.
    #[test]
    fn ctl_02_tab_is_the_take_control_key_ctrl_i() {
        use climon2_monitor::command::LibraryCommand;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let config = b"client.take_control_key = \"Ctrl+I\"\n";
        let mut stopping = Stopping(started_with(&home, config), runtime);
        let interface = &mut stopping.0;
        let tab = super::Routed::Key(crate::router::Key::Bytes(b"\t".to_vec()));
        let taking = Command::Library(LibraryCommand::TakeControl);
        assert_eq!(interface.take_control_command(&tab), Some(taking));
        interface.collected();
        interface.show().unwrap();
    }

    /// Draws what `interface` shows now, the host having taken all before.
    fn shown(interface: &mut super::Interface) {
        interface.output = crate::host::Output::default();
        interface.show().unwrap();
    }

    /// A click, its press and release, on the host cell `(column, row)`,
    /// from 1, once the host shows what is open.
    fn click(interface: &mut super::Interface, (column, row): (u16, u16)) {
        shown(interface);
        for end in ['M', 'm'] {
            let report = format!("\x1b[<0;{column};{row}{end}");
            assert_eq!(interface.input(report.as_bytes()).unwrap(), None);
        }
    }

    /// Runs `test` on an interface on an empty home, on a host 60 by 12.
    fn on_a_host(test: impl FnOnce(&mut super::Interface)) {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        test(&mut stopping.0);
        stopping.0.collected();
        stopping.0.show().unwrap();
    }

    /// CHR-11, INP-05, KEY-07 and DRW-04 (Monitor supplement, #1485): a
    /// click on the backdrop, the band's part a click acts on included,
    /// closes the topmost dialog alone and does nothing else; one inside
    /// it, a release, another button and the wheel close nothing.
    #[test]
    fn chr_11_a_click_on_the_backdrop_closes_the_topmost_dialog_alone() {
        use climon2_monitor::command::Modal;
        const BACKDROP: (u16, u16) = (1, 6);
        on_a_host(|interface| {
            let modal = |interface: &super::Interface| interface.device.context().modal;
            for (keys, open) in [
                (&b"\x10"[..], Modal::Palette),
                (b"\x0c", Modal::LinksDialog),
                (b"\x02", Modal::KeyBindings),
                (b"\x07", Modal::SessionsList),
            ] {
                shown(interface);
                let mut spots = (1..=60).filter(|column| {
                    let spot = interface.device.screen.on_status((column - 1, 0));
                    spot.flatten().is_some()
                });
                let spot = spots.next_back().expect("the palette's hint");
                for outside in [BACKDROP, (spot, 1)] {
                    interface.input(keys).unwrap();
                    assert_eq!(modal(interface), Some(open));
                    shown(interface);
                    for still in ["2;1;6M", "0;1;6m", "64;1;6M", "65;1;6M"] {
                        interface
                            .input(format!("\x1b[<{still}").as_bytes())
                            .unwrap();
                        assert_eq!(modal(interface), Some(open), "{still}");
                    }
                    let screen = &interface.device.screen;
                    let edge = (0..60)
                        .rev()
                        .find(|column| !screen.on_backdrop((*column, 5)));
                    click(interface, (edge.expect("the dialog's line") + 1, 6));
                    assert_eq!(modal(interface), Some(open), "its own line");
                    click(interface, outside);
                    assert_eq!(modal(interface), None, "{open:?} at {outside:?}");
                }
            }
            interface.input(b"\x0c\x10").unwrap();
            click(interface, BACKDROP);
            assert_eq!(modal(interface), Some(Modal::LinksDialog), "alone");
            click(interface, BACKDROP);
            assert_eq!(modal(interface), None);
        });
    }

    /// INP-05, KEY-07 and KEY-08 (Monitor supplement, #1488): a wheel notch
    /// over the dialog moves its highlight and leaves it open; one on the
    /// backdrop moves nothing. Enter and Delete tell what is highlighted.
    #[test]
    fn inp_05_the_wheel_moves_a_dialogs_highlight_but_not_from_the_backdrop() {
        use climon2_monitor::command::Modal;
        const OVER: (u16, u16) = (30, 6);
        const BACKDROP: (u16, u16) = (1, 6);
        on_a_host(|interface| {
            let down = |interface: &mut super::Interface, (column, row): (u16, u16)| {
                shown(interface);
                let notch = format!("\x1b[<65;{column};{row}M");
                assert_eq!(interface.input(notch.as_bytes()).unwrap(), None);
            };
            let mode =
                |interface: &super::Interface| interface.device.preferences.choices().key_mode;
            let first = mode(interface);
            interface.input(b"\x10keys mode").unwrap();
            down(interface, BACKDROP);
            interface.input(b"\r").unwrap();
            assert_eq!(mode(interface), first, "Direct keys mode");
            interface.input(b"\x10keys mode").unwrap();
            down(interface, OVER);
            let open = interface.device.context().modal;
            assert_eq!(open, Some(Modal::Palette), "nothing ran");
            interface.input(b"\r").unwrap();
            assert_ne!(mode(interface), first, "Prefixed keys mode");

            interface.input(b"\x1d\x02").unwrap();
            down(interface, BACKDROP);
            down(interface, OVER);
            down(interface, OVER);
            interface.input(b"\x1b[3~").unwrap();
            let keys = |id: &str| {
                let command = Command::by_id(id).unwrap();
                interface.device.bindings.keymap().keys(command).len()
            };
            assert_eq!([keys("mode.direct"), keys("mode.prefixed")], [1, 0]);
        });
    }

    /// CHR-11, LNK-06 and KEY-08 (Monitor supplement, #1485): a click on
    /// the backdrop leaves a links form as it is and a key being captured
    /// still awaited, and cancels a confirmation, back to what it was over.
    #[test]
    fn chr_11_a_click_on_the_backdrop_leaves_a_form_and_cancels_a_confirmation() {
        const BACKDROP: (u16, u16) = (1, 6);
        on_a_host(|interface| {
            interface.input(b"\x0cp").unwrap();
            click(interface, BACKDROP);
            assert!(interface.device.links.typing(), "the pair form");
            interface.input(b"\x1b\x1b[I\x1b\x1b[I").unwrap();
            assert!(!interface.device.links.is_open());

            interface.input(b"\x02\r").unwrap();
            click(interface, BACKDROP);
            assert!(interface.device.bindings.capturing());
            interface.input(b"\x1b\x1b[I").unwrap();
            // Reset all's confirmation has the backdrop within the screen.
            interface.input(b"\t\t\t\t ").unwrap();
            click(interface, BACKDROP);
            assert!(interface.device.bindings.is_open(), "only cancelled");
            click(interface, BACKDROP);
            assert!(!interface.device.bindings.is_open());
        });
    }

    /// CHR-11 (Monitor supplement, #1485): with no dialog, or on a host too
    /// small to show one, no click is on a backdrop; an open dialog the
    /// host cannot show stays open.
    #[test]
    fn chr_11_a_dialog_the_host_cannot_show_has_no_backdrop() {
        on_a_host(|interface| {
            shown(interface);
            assert!(!interface.device.screen.on_backdrop((0, 5)));
            assert!(!interface.device.dismissible(), "nothing is open");
            let id = "00000000-0000-4000-8000-0000000000d1".parse().unwrap();
            let id = climon2_monitor::SessionAt::local(id);
            interface.device.deleting = Some(super::Confirmation::new(id));
            assert!(interface.device.dismissible(), "a confirmation");
            interface.device.deleting = None;
            interface.input(b"\x10").unwrap();
            shown(interface);
            assert!(interface.device.screen.on_backdrop((0, 5)));
            let small = climon2_core::protocol::TerminalSize { cols: 60, rows: 3 };
            interface.handle(super::Event::Resize(small)).unwrap();
            click(interface, (1, 2));
            assert!(interface.device.palette.is_open());
        });
    }

    /// INP-05 (pure supplement, #851): on the take control screen only the
    /// take-control key is a command, and only as a key; with no session
    /// selected it does nothing.
    #[test]
    fn only_the_take_control_key_is_a_take_control_screen_command() {
        use crate::router::Key;
        use climon2_monitor::command::LibraryCommand;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let take = super::Routed::Key(Key::Bytes(b"t".to_vec()));
        let other = super::Routed::Key(Key::Bytes(b"u".to_vec()));
        let focus = super::Routed::Focus(true);
        let taking = Command::Library(LibraryCommand::TakeControl);
        assert_eq!(interface.take_control_command(&take), Some(taking));
        assert_eq!(interface.take_control_command(&other), None);
        assert_eq!(interface.take_control_command(&focus), None);
        interface.modal_input(&other);
        interface.modal_input(&take);
        assert_eq!(interface.device.context().modal, None);
        interface.collected();
        interface.show().unwrap();
    }

    /// DLG-01 (#474, item 1) and KEY-04 (#851): Ctrl+L opens the links
    /// dialog, which owns what is typed while it is open: Ctrl+G opens no
    /// large sessions drawer under it and Ctrl+B no key bindings over it, and Escape closes
    /// what is on top. A selection closes it, the library's link news
    /// reaches it, and inside a Delete confirmation Ctrl+L does nothing.
    #[test]
    fn ctrl_l_opens_the_links_dialog_over_what_is_shown() {
        use climon2_monitor::{Event, LinkNews};
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let escape = b"\x1b\x1b[I";
        interface.input(b"\x0c").unwrap();
        assert!(interface.device.links.is_open());
        assert_eq!(
            super::Consumer::presence(&interface.device),
            super::Presence::Covered
        );
        interface.input(b"\x07").unwrap();
        assert!(!interface.device.drawer.is_large(), "the dialog owns keys");
        interface.input(b"\x02").unwrap();
        assert!(
            !interface.device.bindings.is_open(),
            "no key bindings over it"
        );
        interface.input(b"p").unwrap();
        interface.input(escape).unwrap();
        assert!(interface.device.links.is_open(), "Escape left the form");
        interface.input(escape).unwrap();
        assert!(!interface.device.links.is_open());
        assert_eq!(
            super::Consumer::presence(&interface.device),
            super::Presence::Viewed
        );

        interface.input(b"\x0c").unwrap();
        let refused = LinkNews::Refused("refused".to_owned());
        interface.deliver(vec![Event::Link(refused), Event::Bell]);
        assert!(interface.output.pending().ends_with(super::BEL));
        interface.device.delivered(Event::Bell);
        assert!(interface.device.links.is_open());
        interface.deliver(vec![Event::Selected]);
        assert!(!interface.device.links.is_open(), "a selection closes it");

        let id = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-0000000000d1".parse().unwrap(),
        );
        interface.device.deleting = Some(super::Confirmation::new(id.clone()));
        let links = Command::Consumer(ConsumerCommand::Links);
        assert_eq!(interface.command(links), None);
        assert!(!interface.device.links.is_open());
        interface.device.deleting = None;
        // A removed row moves only the sessions drawer's highlight.
        interface.input(b"\x07").unwrap();
        let (before, after) = (Vec::new(), Vec::new());
        interface.deliver(vec![Event::Removed { id, before, after }]);
        assert!(interface.device.drawer.is_large());
        interface.collected();
        interface.show().unwrap();
    }

    /// Owner decision on #109 (Monitor supplement): the Escape that closes
    /// the last modal paints what it covered at once, with no other frame
    /// asked for, and that frame is whole: the next has nothing to add.
    /// One that leaves a modal open paints nothing yet.
    #[test]
    fn closing_the_last_modal_paints_what_it_covered_at_once() {
        on_a_host(|interface| {
            let handed = |interface: &mut super::Interface| {
                interface.output = crate::host::Output::default();
                interface.hand_on().unwrap();
                String::from_utf8_lossy(interface.output.pending()).into_owned()
            };
            for (keys, open) in [(&b"\x10"[..], 1), (b"\x0c", 1), (b"\x0c\x10", 2)] {
                interface.input(keys).unwrap();
                shown(interface);
                handed(interface);
                assert_eq!(handed(interface), "", "{keys:x?}: all is shown");
                for left in (0..open).rev() {
                    interface.input(b"\x1b\x1b[I").unwrap();
                    assert_eq!(interface.device.covered(), left > 0, "{keys:x?}");
                    let painted = !handed(interface).is_empty();
                    assert_eq!(painted, left == 0, "{keys:x?}: {left} left");
                }
                shown(interface);
                assert_eq!(handed(interface), "", "{keys:x?}: it was whole");
            }
        });
    }

    /// Owner decision on #109 (pure supplement): only a key that closes the
    /// last modal uncovers the canvas and paints before the rest of the read;
    /// one that opens a modal, or leaves the canvas as it was, does not.
    #[test]
    fn only_closing_the_last_modal_reveals_the_canvas() {
        assert!(revealed(true, false));
        assert!(!revealed(true, true));
        assert!(!revealed(false, true));
        assert!(!revealed(false, false));
    }
}
