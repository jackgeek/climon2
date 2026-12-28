//! Snapshot mode in the interface (#1508; text-selection.md, "Snapshot
//! mode"): the command freezes the screen as the next frame draws it, and
//! from then on the frozen frame is what shows. While it does, and nothing
//! covers it, every mouse report is the picture's, so none reaches a
//! session or the drawers, and the wheel does nothing; a key or a paste
//! ends the mode and then goes where it would have gone; so does a command
//! other than Copy selection, the palette and the toggle. Nothing a
//! session sends changes the picture or what a copy of it holds. New
//! toasts wait, and one that rings rings when it is first held.
use super::*;
use crate::snapshot::Snapshot;
use screen::Subject;

/// Whether running `command` leaves Snapshot mode on: Copy selection and
/// the palette do, and the toggle turns it off itself.
fn keeps(command: Command) -> bool {
    let kept = [
        ConsumerCommand::Palette,
        ConsumerCommand::CopySelection,
        ConsumerCommand::Snapshot,
    ];
    kept.map(Command::Consumer).contains(&command)
}

/// Whether `routed` is typed: a key that runs no command.
pub(super) fn typed(routed: &Routed) -> bool {
    !matches!(routed, Routed::Command(_) | Routed::Shared(..))
}

impl Interface {
    /// Whether Snapshot mode is on.
    pub(super) fn frozen(&self) -> bool {
        self.device.snapshot.is_some()
    }

    /// Whether the frozen picture shows with nothing over it: the palette
    /// is the one thing that opens over it.
    fn exposed(&self) -> bool {
        self.frozen() && !self.device.palette.is_open()
    }

    /// The Toggle snapshot mode command: off turns the mode on with the
    /// next frame, which is drawn at once; on turns it off. Turning it on
    /// ends the session's text selection and any mouse gesture under way,
    /// so the picture shows neither and no later report continues one.
    pub(super) fn toggle_snapshot(&mut self) {
        if self.frozen() {
            return self.thaw();
        }
        self.selecting.end();
        self.gestures = Gestures::default();
        self.freezing = true;
    }

    /// Draws the frame a command asked Snapshot mode to freeze, at once.
    pub(super) fn freeze(&mut self) -> io::Result<()> {
        if self.freezing {
            return self.show();
        }
        Ok(())
    }

    /// The frame `scene` is to be frozen, if the command asked: Snapshot
    /// mode is on from here. Says whether it froze it.
    pub(super) fn frozen_now(
        freezing: bool,
        device: (&mut Screen, &mut Option<Snapshot>),
        scene: &Scene<'_>,
    ) -> bool {
        let (screen, snapshot) = device;
        let froze = freezing && snapshot.is_none();
        if froze {
            let subject = Subject::of(scene.session.as_ref());
            *snapshot = Some(Snapshot::of(screen.freeze(scene), subject));
        }
        froze
    }

    /// After a frame: if Snapshot mode came on with it, `froze`, the
    /// library learns at once that the session no longer shows, and where
    /// the frozen frame has the status bar, with no control slot to say
    /// `Snapshot` in, a notice says it.
    pub(super) fn froze(&mut self, froze: bool) {
        if !froze {
            return;
        }
        let now = self.clock.now();
        self.monitor.frame(now, &self.device);
        let snapshot = self.device.snapshot.as_ref();
        if snapshot.is_some_and(Snapshot::notices) {
            self.monitor.notify(now, crate::snapshot::CUE);
        }
    }

    /// Ends Snapshot mode, and any wait for it to begin: the library
    /// learns at once that the session shows again, so a key that ended
    /// the mode goes on to the session, and the next frame draws it live.
    pub(super) fn thaw(&mut self) {
        self.freezing = false;
        if self.device.snapshot.take().is_some() {
            self.monitor.frame(self.clock.now(), &self.device);
        }
    }

    /// Before `command` runs: any command but those that
    /// [keep](keeps) Snapshot mode turns it off first.
    pub(super) fn thaw_for(&mut self, command: Command) {
        if !keeps(command) {
            self.thaw();
        }
    }

    /// A key or a paste, `typed`, over the frozen picture ends Snapshot
    /// mode before it goes anywhere, so nothing is typed into a frozen
    /// screen. Over the palette it is the palette's.
    pub(super) fn typing(&mut self, typed: bool) {
        if typed && self.exposed() {
            self.thaw();
        }
    }

    /// Gives the frozen picture a mouse report, while it shows with
    /// nothing over it: every report is its own, the copy a right-click
    /// asks for is written, and nothing else hears of the report. Gives
    /// back anything it did not take.
    pub(super) fn pictured(&mut self, routed: Routed) -> Option<Routed> {
        let exposed = self.exposed();
        let snapshot = self.device.snapshot.as_mut().filter(|_| exposed);
        let (Routed::Mouse(mouse), Some(snapshot)) = (&routed, snapshot) else {
            return Some(routed);
        };
        let copy = snapshot.picture.report(*mouse);
        self.clicked(copy);
        None
    }

    /// Each turn: Snapshot mode ends once the selected session is no
    /// longer the one the picture was taken of, or stopped showing its
    /// live view, as when it ends or loses its link, or started to.
    pub(super) fn outlive(&mut self) {
        let rows = self.monitor.rows();
        let subject = Subject::of(self.monitor.session(&rows).as_ref());
        let snapshot = self.device.snapshot.as_ref();
        if snapshot.is_some_and(|snapshot| snapshot.outlived(&subject)) {
            self.thaw();
        }
    }

    /// Before a frame: in Snapshot mode, each toast held that rings a bell
    /// rings it now, once (PR #1458, decision 4): those waiting, and one
    /// that began with its title not yet written. The bells remembered
    /// are those of toasts still shown or waiting.
    pub(super) fn held_bells(&mut self, now: Instant) {
        let toasts = self.monitor.toasts();
        let unwritten =
            |showing: &library::toast::Showing<'_>| showing.schedule.fade == Duration::MAX;
        let beginning = toasts.showing(now).filter(unwritten);
        let beginning = beginning.map(|showing| showing.toast);
        self.bells
            .keep(toasts.shown().into_iter().chain(toasts.waiting()));
        let held = beginning.into_iter().chain(toasts.waiting());
        // Outside the mode nothing is held, and no bell is kept back.
        let frozen = self.device.snapshot.as_ref();
        let rings = frozen.map_or(0, |_| self.bells.hold(held));
        for _ in 0..rings {
            self.sound();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Still, Stopping, started_with};
    use super::super::{Event, Interface};
    use super::{Command, ConsumerCommand};
    use crate::selection::Copy;
    use climon2_core::protocol::TerminalSize;
    use climon2_monitor::command::Unavailable;
    use climon2_monitor::toast::Kind;
    use climon2_monitor::{Clock, Consumer, Presence};
    use std::sync::Arc;
    use std::time::Duration;

    const TOGGLE: Command = Command::Consumer(ConsumerCommand::Snapshot);
    const COPY: Command = Command::Consumer(ConsumerCommand::CopySelection);
    const PALETTE: Command = Command::Consumer(ConsumerCommand::Palette);
    const SENT: Option<&str> = Some("Sent to your terminal's clipboard");

    /// An interface with no session, on a host of 100 columns by 12 rows
    /// that has taken everything, with `preferences` saved and a clock
    /// that only the test moves.
    fn quiet(preferences: &str) -> (tempfile::TempDir, Stopping, Arc<Still>) {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let saved = format!("version = 1\nfirst_run_hint_shown = true\n{preferences}");
        std::fs::write(home.join("monitor-preferences.toml"), saved).unwrap();
        let config = b"[tui]\nshow_key_hints = false\nanimations = false\n";
        let mut stopping = Stopping(started_with(&home, config), runtime);
        let interface = &mut stopping.0;
        let clock = Arc::new(Still::at(climon2_platform::clock::epoch()));
        interface.clock = clock.clone();
        let size = TerminalSize {
            cols: 100,
            rows: 12,
        };
        interface.handle(Event::Resize(size)).unwrap();
        taken(interface);
        (directory, stopping, clock)
    }

    /// The host takes everything `interface` has for it, and the frame
    /// that waited for that.
    fn taken(interface: &mut Interface) {
        interface.output = crate::host::Output::default();
        while interface.hand_on().unwrap() {
            interface.output = crate::host::Output::default();
        }
    }

    /// What the host is handed since it last took everything, as text.
    fn handed(interface: &Interface) -> String {
        String::from_utf8_lossy(interface.output.pending()).into_owned()
    }

    /// Runs the toggle as its key does: the command, then the frame it
    /// asks for at once.
    fn toggle(interface: &mut Interface) {
        assert_eq!(interface.command(TOGGLE), None);
        interface.freeze().unwrap();
    }

    /// The whole frozen picture as a copy gives it.
    fn whole(interface: &mut Interface) -> String {
        let snapshot = interface.device.snapshot.as_mut().unwrap();
        match snapshot.picture.copy() {
            Some(Copy::Text(text)) => text,
            other => panic!("{other:?}"),
        }
    }

    fn report(code: u16, column: u16, row: u16, last: char) -> Vec<u8> {
        format!("\x1b[<{code};{column};{row}{last}").into_bytes()
    }

    /// The one clipboard write of `text`.
    fn write(text: &str) -> String {
        String::from_utf8(crate::clipboard::write(text.as_bytes())).unwrap()
    }

    /// CLP-05 (Monitor supplement): this interface offers the toggle, which
    /// freezes the screen with the frame it draws at once: from then on the
    /// session counts as covered, so it is not viewed and takes no input,
    /// new toasts have no room, the context says the mode is on and Copy
    /// selection can run with no text selection. The toggle, a typed key,
    /// a paste and a resize each end it; a key that runs no command and a
    /// host report do not turn it on.
    #[test]
    fn clp_05_the_toggle_freezes_the_screen_and_typing_or_a_resize_ends_it() {
        let (_home, mut stopping, _clock) = quiet("");
        let interface = &mut stopping.0;
        assert!(crate::keys::offered(TOGGLE));
        let off = |interface: &mut Interface| {
            assert!(!interface.frozen());
            let now = interface.now();
            assert!(!now.snapshot);
            assert_eq!(interface.device.presence(), Presence::Viewed);
            let refused = interface.monitor.available(COPY, &now);
            assert_eq!(refused, Err(Unavailable::NoTextSelected));
        };
        let on = |interface: &mut Interface| {
            assert!(interface.frozen());
            let now = interface.now();
            assert!(now.snapshot && !now.text_selected);
            assert_eq!(interface.device.presence(), Presence::Covered);
            assert_eq!(interface.monitor.available(COPY, &now), Ok(()));
            assert_eq!(interface.monitor.available(TOGGLE, &now), Ok(()));
        };
        off(interface);
        assert_eq!(interface.command(TOGGLE), None);
        assert!(!interface.frozen(), "the next frame freezes");
        interface.freeze().unwrap();
        on(interface);
        interface.show().unwrap();
        on(interface);
        toggle(interface);
        off(interface);
        interface.freeze().unwrap();
        interface.show().unwrap();
        off(interface);

        toggle(interface);
        assert_eq!(interface.input(b"\x1b[I").unwrap(), None);
        on(interface);
        assert_eq!(interface.input(b"x").unwrap(), None);
        off(interface);
        toggle(interface);
        assert_eq!(interface.input(b"\x1b[200~pasted\x1b[201~").unwrap(), None);
        off(interface);
        toggle(interface);
        let size = TerminalSize { cols: 90, rows: 12 };
        interface.handle(Event::Resize(size)).unwrap();
        off(interface);
        // The picture is of what was selected: once that is something
        // else, the mode ends.
        toggle(interface);
        interface.outlive();
        on(interface);
        let other = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-000000000001".parse().unwrap(),
        );
        let session = climon2_monitor::Session {
            id: &other,
            label: "Text",
            annotations: &climon2_monitor::annotations::Annotations::default(),
            status: "Idle",
            state: climon2_monitor::SessionState::Idle,
            control: "Controlling",
            error: None,
            canvas: climon2_monitor::Canvas::Nothing,
        };
        let snapshot = interface.device.snapshot.as_mut().unwrap();
        snapshot.subject = crate::screen::Subject::of(Some(&session));
        interface.outlive();
        off(interface);
        // A toggle asked for and not yet drawn is ended the same way.
        assert_eq!(interface.command(TOGGLE), None);
        interface.thaw();
        interface.show().unwrap();
        off(interface);
    }

    /// CLP-05 (Monitor supplement): turning the mode on says how to use it
    /// in a notice only where the status bar shows: with chrome on the
    /// control slot says the mode, and with the drawers hidden there is no
    /// slot for a notice.
    #[test]
    fn clp_05_turning_the_mode_on_shows_its_notice_with_chrome_off() {
        let cue = Some("Snapshot: select and right-click to copy, type to return");
        let cases = [
            ("", None),
            ("chrome = false\n", cue),
            ("drawers_hidden = true\n", None),
            ("chrome = false\ndrawers_hidden = true\n", None),
        ];
        for (preferences, said) in cases {
            let (_home, mut stopping, clock) = quiet(preferences);
            let interface = &mut stopping.0;
            assert_eq!(interface.monitor.notice(clock.now()), None);
            toggle(interface);
            assert!(interface.frozen());
            assert_eq!(interface.monitor.notice(clock.now()), said, "{preferences}");
            clock.moved(Duration::from_secs(3));
            interface.show().unwrap();
            assert_eq!(interface.monitor.notice(clock.now()), None, "once");
        }
    }

    /// CLP-05 (Monitor supplement, #2030): with the drawers hidden, chrome
    /// on or off, and with the status bar showing, the frame that turns
    /// the mode on hands the host the marker, the frame that turns it off
    /// hands the host those cells as they are without it, and a copy of
    /// the whole screen made meanwhile does not hold the marker's text.
    /// With the band's control slot saying the mode no frame hands the
    /// host a marker.
    #[test]
    fn clp_05_the_marker_shows_with_the_mode_where_no_control_slot_says_it() {
        // Bold and reversed, then the marker's text.
        let marker = "\x1b[0;1;7;39;49m Snapshot ";
        let cases = [
            ("drawers_hidden = true\n", true),
            ("chrome = false\ndrawers_hidden = true\n", true),
            ("", false),
            ("chrome = false\n", true),
        ];
        for (preferences, marked) in cases {
            let (_home, mut stopping, _clock) = quiet(preferences);
            let interface = &mut stopping.0;
            interface.show().unwrap();
            taken(interface);
            toggle(interface);
            interface.hand_on().unwrap();
            let on = handed(interface);
            assert_eq!(on.contains(marker), marked, "{preferences}: {on:?}");
            assert!(!whole(interface).contains("Snapshot"), "{preferences}");
            taken(interface);
            interface.show().unwrap();
            interface.hand_on().unwrap();
            assert_eq!(handed(interface), "", "{preferences}: it stays as it is");
            toggle(interface);
            interface.show().unwrap();
            interface.hand_on().unwrap();
            let off = handed(interface);
            assert!(!off.contains(" Snapshot "), "{preferences}: {off:?}");
            assert!(
                !marked || off.contains("\x1b[1;1H"),
                "its row is drawn again"
            );
        }
    }

    /// CLP-05 (Monitor supplement): the frozen frame is what the host is
    /// shown from then on. What the screen would draw next changes nothing
    /// of it, and the frame after the mode ends draws the screen as it is
    /// then.
    #[test]
    fn clp_05_what_changes_under_the_frozen_frame_is_not_drawn_until_it_ends() {
        let (_home, mut stopping, clock) = quiet("");
        let interface = &mut stopping.0;
        interface.show().unwrap();
        taken(interface);
        toggle(interface);
        interface.hand_on().unwrap();
        let cue = handed(interface);
        assert!(cue.contains("Snapshot"), "the control slot says so: {cue}");
        taken(interface);
        let picture = whole(interface);
        assert!(!picture.contains("Snapshot"), "the cue is not in it");
        assert!(picture.contains("No session selected"), "{picture}");
        clock.moved(Duration::from_secs(4));
        interface.show().unwrap();
        taken(interface);
        interface.show().unwrap();
        interface.hand_on().unwrap();
        assert_eq!(handed(interface), "", "nothing new to draw");
        assert_eq!(whole(interface), picture);
        toggle(interface);
        interface.show().unwrap();
        assert!(!interface.frozen());
    }

    /// CLP-05 and CLP-04 (Monitor supplement, #2048): a paste between a
    /// right button's press that copied and its release reaches nothing:
    /// Snapshot mode stays on, and an open palette does not get it, also
    /// where the copy was too large to write. A paste after the release,
    /// after Copy selection, or in a right-click that copied nothing is
    /// the user's.
    #[test]
    fn clp_05_the_paste_a_host_makes_of_a_right_click_that_copied_reaches_nothing() {
        let (_home, mut stopping, _clock) = quiet("");
        let interface = &mut stopping.0;
        toggle(interface);
        taken(interface);
        let picture = whole(interface);
        let press = report(2, 9, 9, 'M');
        let release = report(2, 9, 9, 'm');
        let read = [&press[..], b"\x1b[200~hosts\x1b[201~"].concat();
        assert_eq!(interface.input(&read).unwrap(), None);
        assert_eq!(handed(interface), write(&picture));
        assert!(interface.frozen(), "a dropped paste is no typing");
        assert_eq!(interface.input(&release).unwrap(), None);
        assert_eq!(interface.command(COPY), None);
        assert!(interface.frozen());
        interface.input(b"\x1b[200~users\x1b[201~").unwrap();
        assert!(!interface.frozen(), "nor is Copy selection a right-click");

        // The palette's search shows what was pasted into it.
        let searched = |interface: &mut Interface, copy: Option<Copy>| {
            taken(interface);
            let context = interface.now();
            interface.device.palette.open(context);
            interface.clicked(copy);
            interface.input(b"\x1b[200~hosts\x1b[201~").unwrap();
            interface.input(&release).unwrap();
            interface.input(b"\x1b[200~users\x1b[201~").unwrap();
            interface.show().unwrap();
            // The copy's write goes first, then the frame that waited.
            let mut shown = handed(interface);
            interface.output = crate::host::Output::default();
            interface.hand_on().unwrap();
            shown += &handed(interface);
            interface.device.palette.close();
            ["hosts", "users"].map(|text| shown.contains(text))
        };
        let copied = Some(Copy::Text("one".to_owned()));
        assert_eq!(searched(interface, copied), [false, true]);
        assert_eq!(searched(interface, Some(Copy::TooLarge)), [false, true]);
        assert_eq!(searched(interface, None), [true, true]);
    }

    /// CLP-05 (Monitor supplement): over the frozen picture every mouse
    /// report is the picture's. A right-click with no text selection, and
    /// Copy selection, write the whole screen, by one clipboard write
    /// each, with the notice; a drag selects, which the context says, and
    /// its copy is its text; the wheel and a click do nothing else: no
    /// palette opens from the band and nothing is asked of the library.
    /// Each copy leaves the mode on.
    #[test]
    fn clp_05_the_mouse_selects_and_copies_from_the_picture_and_reaches_nothing_else() {
        let (_home, mut stopping, clock) = quiet("");
        let interface = &mut stopping.0;
        toggle(interface);
        taken(interface);
        let picture = whole(interface);
        let first = picture.lines().next().unwrap().to_owned();
        assert!(first.contains("No session selected"), "{first}");
        assert_eq!(interface.monitor.notice(clock.now()), None);

        assert_eq!(interface.input(&report(2, 9, 9, 'M')).unwrap(), None);
        assert_eq!(handed(interface), write(&picture));
        assert_eq!(interface.monitor.notice(clock.now()), SENT);
        assert_eq!(interface.input(&report(2, 9, 9, 'm')).unwrap(), None);
        assert_eq!(handed(interface), write(&picture), "one write");
        assert!(interface.frozen());
        taken(interface);
        assert_eq!(interface.command(COPY), None);
        assert_eq!(handed(interface), write(&picture));
        assert!(interface.frozen());
        taken(interface);

        // Every cell of the top row, by a drag across it and past it.
        for (code, column, last) in [(0, 1, 'M'), (32, 100, 'M'), (0, 100, 'm')] {
            assert_eq!(
                interface.input(&report(code, column, 1, last)).unwrap(),
                None
            );
        }
        let now = interface.now();
        assert!(now.text_selected && now.snapshot);
        assert!(!interface.device.palette.is_open(), "no click on the band");
        interface.show().unwrap();
        taken(interface);
        assert_eq!(interface.command(COPY), None);
        assert_eq!(handed(interface), write(&first));
        assert!(!interface.now().text_selected, "the copy ended it");
        assert!(interface.frozen());
        taken(interface);

        for code in [64, 65, 1, 35] {
            assert_eq!(interface.input(&report(code, 5, 5, 'M')).unwrap(), None);
        }
        assert_eq!(handed(interface), "");
        assert!(interface.frozen());
        assert_eq!(whole(interface), picture);
    }

    /// CLP-05 (Monitor supplement): the palette opens over the picture and
    /// keeps the mode on, and a key typed into it is the palette's; Copy
    /// selection run from it copies and keeps the mode; any other command
    /// turns the mode off and then runs, as the toggle run from it does.
    #[test]
    fn clp_05_the_palette_keeps_the_mode_and_any_other_command_ends_it() {
        let (_home, mut stopping, _clock) = quiet("");
        let interface = &mut stopping.0;
        toggle(interface);
        taken(interface);
        let picture = whole(interface);
        assert_eq!(interface.command(PALETTE), None);
        assert!(interface.device.palette.is_open() && interface.frozen());
        assert_eq!(interface.input(b"copy selection").unwrap(), None);
        assert!(interface.frozen(), "typed into the palette");
        // A click under the open palette is not the picture's.
        assert_eq!(interface.input(&report(2, 1, 1, 'M')).unwrap(), None);
        interface.show().unwrap();
        taken(interface);
        assert_eq!(interface.input(b"\r").unwrap(), None);
        assert!(!interface.device.palette.is_open());
        assert_eq!(handed(interface), write(&picture));
        assert!(interface.frozen(), "a copy keeps the mode");
        taken(interface);

        assert_eq!(interface.command(PALETTE), None);
        assert_eq!(interface.input(b"snapshot\r").unwrap(), None);
        assert!(!interface.device.palette.is_open());
        assert!(!interface.frozen(), "the toggle from the palette");

        // From the palette the toggle freezes the screen without it.
        assert_eq!(interface.command(PALETTE), None);
        assert_eq!(interface.input(b"snapshot\r").unwrap(), None);
        assert!(interface.frozen());
        assert!(!whole(interface).contains("Type a command"));
        let bell = Command::Consumer(ConsumerCommand::Bell);
        assert!(interface.device.preferences.choices().bell);
        assert_eq!(interface.command(bell), None);
        assert!(!interface.frozen(), "another command ends the mode");
        let choices = interface.device.preferences.choices();
        assert!(!choices.bell, "and then runs");

        // A command that cannot run leaves the mode as it is.
        toggle(interface);
        let take = Command::Library(climon2_monitor::command::LibraryCommand::TakeControl);
        assert_eq!(interface.command(take), None);
        assert!(interface.frozen());
    }

    /// CLP-05 with KEY-14, DRW-12 and KEY-07 (Monitor supplement, #1508
    /// with #1499, #1479 and bundle 4's palette over the key bindings
    /// screen): prefix `Tab`, prefix `Shift+Tab` and Toggle collapsed
    /// sessions drawer are commands as any other, so each ends the mode and
    /// then runs. While the small drawer has the keys a press on the frozen
    /// picture is the picture's: the keys stay in the drawer. Under the key
    /// bindings screen the toggle is covered, by its key and from the
    /// palette opened over that screen, and the command that opens the
    /// screen ends the mode first.
    #[test]
    fn clp_05_the_focus_and_collapse_commands_end_the_mode_and_the_bindings_screen_covers_it() {
        let (_home, mut stopping, _clock) = quiet("sessions_drawer = \"small\"\n");
        let interface = &mut stopping.0;
        let focused = |interface: &Interface| interface.device.drawer.is_focused();
        toggle(interface);
        assert_eq!(interface.input(b"\x1d\t").unwrap(), None);
        assert!(!interface.frozen() && focused(interface), "prefix Tab");
        toggle(interface);
        assert!(interface.frozen() && focused(interface));
        for (code, last) in [(0, 'M'), (32, 'M'), (0, 'm')] {
            assert_eq!(interface.input(&report(code, 60, 6, last)).unwrap(), None);
        }
        assert!(interface.frozen() && focused(interface), "the picture's");
        assert_eq!(interface.input(b"\x1d\x1b[Z").unwrap(), None);
        assert!(!interface.frozen() && !focused(interface), "Shift+Tab");

        toggle(interface);
        let collapse = Command::Consumer(ConsumerCommand::CollapseDrawer);
        assert_eq!(interface.command(collapse), None);
        assert!(!interface.frozen() && interface.device.drawer.is_folded());

        toggle(interface);
        let bindings = Command::Consumer(ConsumerCommand::KeyBindings);
        assert_eq!(interface.command(bindings), None);
        assert!(!interface.frozen() && interface.device.bindings.is_open());
        assert_eq!(interface.command(TOGGLE), None);
        interface.freeze().unwrap();
        assert!(!interface.frozen(), "covered");
        assert_eq!(interface.command(PALETTE), None);
        assert!(interface.device.palette.is_open(), "over the screen");
        assert_eq!(interface.input(b"snapshot\r").unwrap(), None);
        assert!(interface.device.palette.is_open() && !interface.frozen());
    }

    /// TST-06 and TST-07 (Monitor supplement): a toast raised in Snapshot
    /// mode waits in the queue, and one that rings rings the host's bell
    /// once, when it is first held; once the mode ends it shows, and the
    /// bell the library reports for it then is not heard again. A notice
    /// toast held rings nothing.
    #[test]
    fn tst_07_a_toast_held_in_snapshot_mode_rings_once_and_shows_after_it() {
        let (_home, mut stopping, clock) = quiet("");
        let interface = &mut stopping.0;
        toggle(interface);
        taken(interface);
        let raise = |interface: &mut Interface, kind, text: &str| {
            let notice = climon2_monitor::Toasting::Notice(kind, text.to_owned());
            let look = climon2_monitor::Look::Toast(notice);
            interface.ask(climon2_monitor::Action::Look(look));
        };
        raise(interface, Kind::Notice, "Quiet");
        interface.show().unwrap();
        assert_eq!(handed(interface), "", "a notice toast is held in silence");
        raise(interface, Kind::Failed, "Build failed");
        interface.show().unwrap();
        assert_eq!(handed(interface), "\x07", "it rings when it is held");
        taken(interface);
        clock.moved(Duration::from_secs(30));
        interface.show().unwrap();
        assert_eq!(handed(interface), "", "and once only");
        let toasts = interface.monitor.toasts();
        assert_eq!(toasts.shown(), None, "none shows in the mode");
        let waiting: Vec<_> = toasts.waiting().map(|toast| toast.label.clone()).collect();
        assert_eq!(waiting, ["Quiet", "Build failed"]);

        toggle(interface);
        interface.show().unwrap();
        let shown = |interface: &Interface| {
            let shown = interface.monitor.toasts().shown();
            shown.map(|toast| toast.label.clone())
        };
        assert_eq!(shown(interface).as_deref(), Some("Quiet"));
        // Each toast shows in full in its turn, on the test's clock.
        let mut rung = String::new();
        for _ in 0..200 {
            clock.moved(Duration::from_millis(100));
            interface.show().unwrap();
            interface.output = crate::host::Output::default();
            interface.hand_on().unwrap();
            let failed = shown(interface).as_deref() == Some("Build failed");
            let bells = handed(interface).matches('\x07').count();
            rung.push_str(["", "shown "][usize::from(failed && rung.is_empty())]);
            rung.push_str(&"bell ".repeat(bells));
        }
        assert_eq!(rung, "shown ", "it showed, and its bell did not ring again");
        assert_eq!(shown(interface), None);
    }

    /// TST-07 (Monitor supplement): a toast that had begun when the mode
    /// started, with its title not yet written, is held too: it rings once
    /// then, and the bell the library reports for it is not heard again. A
    /// toast whose title was written before the mode rang then, and is not
    /// rung for again in the mode.
    #[test]
    fn tst_07_a_toast_begun_before_the_mode_rings_once_when_it_is_held() {
        let raise = |interface: &mut Interface| {
            let notice = climon2_monitor::Toasting::Notice(Kind::Failed, "Build failed".to_owned());
            let look = climon2_monitor::Look::Toast(notice);
            interface.ask(climon2_monitor::Action::Look(look));
        };
        let (_home, mut stopping, clock) = quiet("");
        let interface = &mut stopping.0;
        raise(interface);
        // The host has not taken the frame the toast begins in, so its
        // title is not written yet.
        interface.show().unwrap();
        assert!(interface.monitor.toasts().shown().is_some(), "it began");
        let bells = |interface: &Interface| handed(interface).matches('\x07').count();
        toggle(interface);
        let before = bells(interface);
        interface.show().unwrap();
        assert_eq!(bells(interface), before + 1, "it rings when it is held");
        interface.show().unwrap();
        assert_eq!(bells(interface), before + 1, "once");
        interface.ring();
        assert_eq!(bells(interface), before + 1, "the library's bell for it");
        drop(stopping);

        let (_home, mut stopping, _clock) = quiet("");
        let interface = &mut stopping.0;
        raise(interface);
        let mut rung = 0;
        // Its title is written, on the test's clock, before the mode.
        for _ in 0..8 {
            clock.moved(Duration::from_millis(100));
            interface.clock = clock.clone();
            interface.show().unwrap();
            interface.output = crate::host::Output::default();
            interface.hand_on().unwrap();
            rung += handed(interface).matches('\x07').count();
        }
        assert_eq!(rung, 1, "the library rang for it");
        assert!(
            interface.monitor.toasts().shown().is_some(),
            "it still shows"
        );
        taken(interface);
        toggle(interface);
        interface.show().unwrap();
        interface.output = crate::host::Output::default();
        interface.hand_on().unwrap();
        assert_eq!(handed(interface).matches('\x07').count(), 0, "not again");
    }

    /// TST-07 (Monitor supplement): with the bell off a held toast rings
    /// nothing; and outside Snapshot mode a waiting toast rings only as
    /// the library reports, when its title is written.
    #[test]
    fn tst_07_a_held_toast_is_silent_with_the_bell_off_and_outside_the_mode() {
        let raise = |interface: &mut Interface| {
            let notice = climon2_monitor::Toasting::Notice(Kind::Failed, "Build failed".to_owned());
            let look = climon2_monitor::Look::Toast(notice);
            interface.ask(climon2_monitor::Action::Look(look));
        };
        let (_home, mut stopping, clock) = quiet("bell = false\n");
        let interface = &mut stopping.0;
        toggle(interface);
        taken(interface);
        raise(interface);
        interface.show().unwrap();
        assert_eq!(handed(interface), "");
        drop(stopping);

        let (_home, mut stopping, _clock) = quiet("");
        let interface = &mut stopping.0;
        raise(interface);
        interface.held_bells(clock.now());
        assert_eq!(handed(interface), "", "nothing is held outside the mode");
        // The toast shows, and the bell the library reports for it rings.
        interface.show().unwrap();
        assert!(interface.monitor.toasts().shown().is_some());
        let before = handed(interface).matches('\x07').count();
        interface.ring();
        let after = handed(interface).matches('\x07').count();
        assert_eq!(after, before + 1, "the library's bell rings");
    }
}
