//! The commands keys and the palette run (#851): a library command asks
//! the library for its action, and a consumer command is what this
//! interface does for it, by [`HANDLERS`].
use super::*;
use crate::annotations::Part;

impl Interface {
    /// A command a key ran (#851): nothing, its key used up, unless the
    /// library says it can run now; then its library action, or what this
    /// interface does for it. A text selection that no longer shows what
    /// was selected has ended by then.
    pub(super) fn command(&mut self, command: Command) -> Option<Ending> {
        self.upkeep();
        let context = self.now();
        self.run(command, &context)
    }

    /// What the library is told of this interface now: the device's
    /// context, the links dialog's highlighted relay, and whether the
    /// selected session has a text selection.
    pub(super) fn now(&self) -> Context {
        let relay = self.device.links.relay(&self.monitor.relays());
        Context {
            relay,
            text_selected: self.text_selected(),
            ..self.device.context()
        }
    }

    /// Runs `command` in `context`, the interface's now or what the palette
    /// was opened over (KEY-05), if it can run there. In Snapshot mode any
    /// command but Copy selection, the palette and the toggle turns the
    /// mode off first (#1508).
    pub(super) fn run(&mut self, command: Command, context: &Context) -> Option<Ending> {
        if !self.runnable(command, context) {
            return None;
        }
        self.thaw_for(command);
        match command {
            Command::Library(command) => {
                self.library_command(command, context);
                None
            }
            Command::Consumer(command) => self.consumer_command(command, context),
        }
    }

    /// Whether `command` runs now: this interface offers it and the library
    /// says it is available in `context`.
    pub(super) fn runnable(&self, command: Command, context: &Context) -> bool {
        keys::offered(command) && self.monitor.available(command, context).is_ok()
    }

    /// A library command asks the library for its action; the attention
    /// jump closes every modal element first (KEY-04).
    fn library_command(&mut self, command: LibraryCommand, context: &Context) {
        if command == LibraryCommand::Jump {
            self.jumping();
            self.device.close_modals();
        }
        if let Some(action) = self.monitor.command(command, context) {
            self.ask(action);
        }
    }

    /// The consumer command `command` as this interface carries it out, by
    /// [`HANDLERS`]; one it does not offer yet ([`keys::offered`], which
    /// names every consumer command, so one the library adds fails this
    /// build until it is placed) does nothing.
    fn consumer_command(&mut self, command: ConsumerCommand, context: &Context) -> Option<Ending> {
        let (_, handler) = HANDLERS.iter().find(|(each, _)| *each == command)?;
        handler(self, context)
    }

    /// Switches the key mode at once and saves it (KEY-06); the mode in
    /// use already does nothing.
    fn switch(&mut self, mode: KeyMode) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        self.router.switch(mode);
        self.choose(preferences::Choice::KeyMode(mode));
    }

    /// Turns chrome or hidden drawers on or off, saves it, and resizes the
    /// selected session to the area that leaves it after the read's keys
    /// (CHR-03, CHR-04, #929);
    /// chrome toggled while the drawers are hidden says so (#859).
    fn toggle(&mut self, switch: preferences::Switch) {
        let chrome = self.device.chrome();
        let on = match switch {
            preferences::Switch::Chrome => !chrome.on,
            _ => !chrome.hidden,
        };
        self.choose(preferences::Choice::Switch(switch, on));
        let chrome = self.device.chrome();
        self.device.screen.chrome_at(chrome, self.clock.now());
        self.resize = true;
        if switch == preferences::Switch::Chrome {
            self.chrome_toggled();
        }
    }

    /// Hide all drawers: hides them, a small drawer that had the keys
    /// giving them to the session, or brings them back (#2259).
    fn hide_drawers(&mut self) {
        self.toggle(preferences::Switch::DrawersHidden);
        if self.device.drawer.is_focused() {
            self.keys_to_session();
        }
    }

    /// A command that gives the small drawer or the editor the keys first
    /// brings back every hidden drawer (CHR-04).
    pub(super) fn unhide(&mut self) {
        if self.device.chrome().hidden {
            self.toggle(preferences::Switch::DrawersHidden);
        }
    }

    /// Opens the sessions drawer large over the state it is in, as a dialog:
    /// hidden drawers stay hidden (DRW-01; owner decision of 2026-12-25).
    pub(super) fn session_list(&mut self) {
        let rows = self.monitor.rows();
        let selected = self.monitor.selected().cloned();
        self.device.drawer.enlarge(&rows, selected.as_ref());
        self.reveal(&rows);
    }

    /// Sends one prefix to the selected session.
    fn send_prefix(&mut self) {
        let prefix = vec![self.prefix];
        self.ask(library::Action::Drive(Drive::Input(prefix)));
    }
}

/// What this interface does for a consumer command.
type Handler = fn(&mut Interface, &Context) -> Option<Ending>;

/// Each consumer command this interface offers ([`keys::offered`]), and
/// what it does for it.
const HANDLERS: [(ConsumerCommand, Handler); 30] = [
    (ConsumerCommand::Exit, |interface, _| {
        interface.finish_editor();
        Some(Ending::Exit)
    }),
    (ConsumerCommand::Palette, |interface, _| {
        let over = interface.now();
        interface.device.palette.open(over);
        None
    }),
    (ConsumerCommand::SendKey, |interface, _| {
        interface.router.send_next();
        None
    }),
    (ConsumerCommand::DirectMode, |interface, _| {
        interface.switch(KeyMode::Direct);
        None
    }),
    (ConsumerCommand::PrefixedMode, |interface, _| {
        interface.switch(KeyMode::Prefixed);
        None
    }),
    (ConsumerCommand::SessionsList, |interface, _| {
        interface.session_list();
        None
    }),
    (ConsumerCommand::SessionsDrawer, |interface, _| {
        interface.sessions_drawer();
        None
    }),
    (ConsumerCommand::CollapseDrawer, |interface, _| {
        interface.fold_drawer();
        None
    }),
    (ConsumerCommand::Delete, |interface, _| {
        interface.delete_command();
        None
    }),
    (ConsumerCommand::KeyBindings, |interface, _| {
        interface.device.bindings.open();
        None
    }),
    (ConsumerCommand::Links, |interface, _| {
        interface.device.links.open();
        None
    }),
    (ConsumerCommand::SendPrefix, |interface, _| {
        interface.send_prefix();
        None
    }),
    (ConsumerCommand::Chrome, |interface, _| {
        interface.toggle(preferences::Switch::Chrome);
        None
    }),
    (ConsumerCommand::HideDrawers, |interface, _| {
        interface.hide_drawers();
        None
    }),
    (ConsumerCommand::FocusNext, |interface, _| {
        interface.focus_area(true);
        None
    }),
    (ConsumerCommand::FocusPrevious, |interface, _| {
        interface.focus_area(false);
        None
    }),
    (ConsumerCommand::Bell, |interface, _| {
        interface.toggle_bell();
        None
    }),
    (ConsumerCommand::Pair, |interface, context| {
        interface.relay(ConsumerCommand::Pair, context);
        None
    }),
    (ConsumerCommand::Edit, |interface, context| {
        interface.relay(ConsumerCommand::Edit, context);
        None
    }),
    (ConsumerCommand::Disconnect, |interface, context| {
        interface.relay(ConsumerCommand::Disconnect, context);
        None
    }),
    (ConsumerCommand::Reconnect, |interface, context| {
        interface.relay(ConsumerCommand::Reconnect, context);
        None
    }),
    (ConsumerCommand::Answer, |interface, context| {
        interface.relay(ConsumerCommand::Answer, context);
        None
    }),
    (ConsumerCommand::Forget, |interface, context| {
        interface.relay(ConsumerCommand::Forget, context);
        None
    }),
    (ConsumerCommand::Annotations, |interface, context| {
        interface.annotate(Part::Name, context);
        None
    }),
    (ConsumerCommand::Rename, |interface, context| {
        interface.annotate(Part::Name, context);
        None
    }),
    (ConsumerCommand::Colour, |interface, context| {
        interface.annotate(Part::Colour, context);
        None
    }),
    (ConsumerCommand::Note, |interface, context| {
        interface.annotate(Part::Note, context);
        None
    }),
    (ConsumerCommand::RevertField, |interface, _| {
        interface.revert_field();
        None
    }),
    (ConsumerCommand::CopySelection, |interface, _| {
        interface.copy_selection();
        None
    }),
    (ConsumerCommand::Snapshot, |interface, _| {
        interface.toggle_snapshot();
        None
    }),
];

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Stopping, started};
    use super::{Command, ConsumerCommand};

    /// KEY-06 and the consumer commands (#851): prefix+2 and prefix+1
    /// switch the key mode at once and save it, the same mode again
    /// changing nothing; Ctrl+G, Ctrl+B and Ctrl+L open what they
    /// name; Send prefix sends one prefix; exit ends; a consumer command
    /// whose element a later ticket builds does nothing. Every consumer
    /// command this interface offers has a handler, and only those.
    #[test]
    fn consumer_commands_switch_modes_and_open_what_they_name() {
        use super::{HANDLERS, KeyMode, keys};
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let saved = |interface: &super::Interface| interface.device.preferences.choices().key_mode;
        for (typed, mode) in [
            (&b"\x1d2"[..], KeyMode::Prefixed),
            (b"\x1d2", KeyMode::Prefixed),
            (b"\x1d1", KeyMode::Direct),
        ] {
            interface.input(typed).unwrap();
            assert_eq!((interface.mode, saved(interface)), (mode, Some(mode)));
        }
        interface.input(b"\x07").unwrap();
        assert!(interface.device.drawer.is_large());
        interface.input(b"\x1b\x1b[I\x02").unwrap();
        assert!(!interface.device.drawer.is_large());
        assert!(interface.device.bindings.is_open());
        interface.input(b"\x1b\x1b[I\x0c").unwrap();
        assert!(interface.device.links.is_open());
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(!interface.device.links.is_open());
        let send = Command::Consumer(ConsumerCommand::SendPrefix);
        assert_eq!(interface.command(send), None);
        let chrome = Command::Consumer(ConsumerCommand::Chrome);
        assert_eq!(interface.command(chrome), None);
        assert_eq!(interface.device.context().modal, None);
        let exit = Command::Consumer(ConsumerCommand::Exit);
        assert_eq!(interface.command(exit), Some(super::Ending::Exit));
        for command in Command::all() {
            let Command::Consumer(consumer) = command else {
                continue;
            };
            let handled = HANDLERS.iter().any(|(each, _)| *each == consumer);
            assert_eq!(handled, keys::offered(command), "{command:?}");
        }
        interface.collected();
        interface.show().unwrap();
    }

    /// ANN-01 and CLP-04 (Monitor supplement, #1507): the library is told
    /// the host is too small for the annotations editor under 5 rows and
    /// not at 5, and of no relay or text selection while the links dialog
    /// is closed and nothing is selected.
    #[test]
    fn ann_01_the_library_is_told_a_host_under_five_rows_is_too_small() {
        use climon2_core::protocol::TerminalSize;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        for (rows, too_small) in [(12, false), (5, false), (4, true)] {
            let size = TerminalSize { cols: 60, rows };
            interface.device.screen.resize(size);
            let expected = super::Context {
                too_small,
                ..super::Context::default()
            };
            assert_eq!(interface.now(), expected, "{rows} rows");
        }
    }

    /// CHR-03 and CHR-04 (#855): Toggle chrome switches between the status
    /// drawer and the status bar, and Hide all drawers gives the session
    /// the whole host, each saved at once; Toggle chrome while hidden saves
    /// the choice and leaves the drawers hidden, as the sessions list opened
    /// and closed over them does; a second hide brings them back as they
    /// were. Hiding is unavailable while a modal element is open.
    #[test]
    fn chr_04_toggle_chrome_and_hide_all_drawers_are_saved() {
        use crate::screen::Top;
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started(&home), runtime);
        let interface = &mut stopping.0;
        let chrome = Command::Consumer(ConsumerCommand::Chrome);
        let hide = Command::Consumer(ConsumerCommand::HideDrawers);
        let state = |interface: &super::Interface| {
            let choices = interface.device.preferences.choices();
            let screen = &interface.device.screen;
            let rows = screen.desire().map(|size| size.rows);
            (screen.top(), rows, choices.chrome, choices.drawers_hidden)
        };
        assert_eq!(state(interface), (Top::Band, Some(7), true, false));
        interface.command(chrome);
        assert_eq!(state(interface), (Top::Bar, Some(11), false, false));
        interface.command(chrome);
        assert_eq!(state(interface), (Top::Band, Some(7), true, false));
        interface.command(hide);
        assert_eq!(state(interface), (Top::Hidden, Some(12), true, true));
        interface.command(chrome);
        assert_eq!(state(interface), (Top::Hidden, Some(12), false, true));
        interface.command(hide);
        assert_eq!(state(interface), (Top::Bar, Some(11), false, false));
        interface.command(hide);
        interface.input(b"\x07").unwrap();
        assert!(interface.device.drawer.is_large());
        let hidden = (Top::Hidden, Some(12), false, true);
        assert_eq!(state(interface), hidden);
        interface.command(hide);
        assert_eq!(state(interface), hidden, "unavailable under a modal");
        interface.input(b"\x1b\x1b[I").unwrap();
        assert!(!interface.device.drawer.is_large());
        assert_eq!(state(interface), hidden);
        interface.command(hide);
        assert_eq!(state(interface), (Top::Bar, Some(11), false, false));
        let saved = crate::preferences::Preferences::read(
            &climon2_core::layout::HomeLayout::at(&home).unwrap(),
            &mut climon2_platform::patience::Patience::default(),
        );
        assert!(!saved.choices().chrome);
        interface.collected();
        interface.show().unwrap();
    }
}
