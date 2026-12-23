//! The key bindings screen (#853; docs/for-humans/behaviour/monitor/keys.md,
//! "Key bindings screen"; docs/tui/keyboard.md): `Ctrl+B` opens it, a
//! modal box below the top row that lists every command under its group
//! with its keys in Direct and Prefixed mode and where they come from.
//! Enter captures a new key for the highlighted command, refusing keys
//! that cannot be bound with why; Delete removes one of its keys, `R`
//! resets it and `Shift+R` resets every command after a confirmation. A
//! wheel notch over the list moves the highlight as Up and Down do.
//! Every change is saved to `keybindings.toml` through the library's
//! [`Bindings`].
use crate::{keys, mouse::Mouse, router::Key as HostKey, router::Routed};
use climon2_monitor::{
    command::{
        Bindings, Capture, Code, Command, Key, KeyMode, Keymap, LibraryCommand, Mark, marks,
    },
    truncate,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Paragraph, Widget, Wrap},
};
use std::cell::Cell;
use unicode_width::UnicodeWidthStr;

mod draw;

const TAKE: Command = Command::Library(LibraryCommand::TakeControl);

/// What a key does in the list, by its key, Ctrl and Shift.
type Browsing = fn(&mut KeyBindings, Command) -> bool;
const BROWSING: [((Code, bool, bool), Browsing); 8] = [
    ((Code::Up, false, false), |screen, _| screen.step(-1)),
    ((Code::Down, false, false), |screen, _| screen.step(1)),
    ((Code::PageUp, false, false), |screen, _| screen.page(-1)),
    ((Code::PageDown, false, false), |screen, _| screen.page(1)),
    ((Code::Char('m'), true, false), |screen, _| {
        screen.ask(State::Capturing(None))
    }),
    ((Code::Delete, false, false), |screen, command| {
        screen.saved(|bindings| bindings.remove(command))
    }),
    ((Code::Char('r'), false, false), |screen, command| {
        screen.saved(|bindings| bindings.reset(command))
    }),
    ((Code::Char('r'), false, true), |screen, _| {
        screen.ask(State::ResettingAll(false))
    }),
];

/// What `key` does in the list, if anything: Enter is `Ctrl+M`.
fn browsing(key: Key) -> Option<Browsing> {
    let held = (key.code(), key.ctrl(), key.shift());
    let found = BROWSING.iter().find(|(each, _)| *each == held);
    found.filter(|_| !key.alt()).map(|(_, action)| *action)
}

/// The source column's width.
const SOURCE: usize = 9;
/// The commands PageUp and PageDown move by when the screen has not been
/// drawn yet.
const PAGE: usize = 10;

/// What the screen is doing.
enum State {
    Browsing,
    /// Waiting for a key for the highlighted command, after the refusal of
    /// the last one, if any.
    Capturing(Option<String>),
    /// Asking whether a captured key may be taken from another command;
    /// whether Replace has the focus.
    Replacing(Capture, bool),
    /// Asking whether to reset every command; whether Reset all has the
    /// focus.
    ResettingAll(bool),
}

/// The key bindings screen and the bindings it changes.
pub(crate) struct KeyBindings {
    bindings: Bindings,
    /// Whether the host speaks the kitty keyboard protocol (#854).
    enhanced: bool,
    open: bool,
    /// The highlighted command, by its place in [`commands`].
    highlight: usize,
    state: State,
    /// What the last action has to say: a captured key's notes, a failed
    /// save, or at first the saved file's problem; until the next key.
    message: Option<String>,
    /// The commands the list showed at once when last drawn.
    page: Cell<usize>,
}

/// Every command in the screen's order: by group, then the table's.
fn commands() -> Vec<Command> {
    let mut commands: Vec<Command> = Command::all().collect();
    commands.sort_by_key(|command| command.group());
    commands
}

/// The key `input` is, as the host sent it, and the key it names: decoded
/// by the router for a captured key, which on a kitty host tells apart
/// keys legacy bytes cannot (#854).
fn named(input: &Routed) -> Option<(&HostKey, Option<Key>)> {
    match input {
        Routed::Key(key) => Some((key, keys::decode(key))),
        Routed::Captured(key, named) => Some((key, *named)),
        _ => None,
    }
}

impl KeyBindings {
    /// The screen over `bindings`, closed, with the saved file's `problem`
    /// to show when it first opens.
    pub(crate) fn new(bindings: Bindings, problem: Option<String>) -> Self {
        Self {
            bindings,
            enhanced: false,
            open: false,
            highlight: 0,
            state: State::Browsing,
            message: problem,
            page: Cell::new(PAGE),
        }
    }

    pub(crate) fn keymap(&self) -> &Keymap {
        self.bindings.keymap()
    }

    /// Whether the host's keys are enhanced: the kitty keyboard protocol.
    pub(crate) fn enhance(&mut self, enhanced: bool) {
        self.enhanced = enhanced;
    }

    pub(crate) fn open(&mut self) {
        self.open = true;
    }

    /// Closes it, cancelling a capture or a confirmation.
    pub(crate) fn close(&mut self) {
        self.open = false;
        self.state = State::Browsing;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Whether it waits for a key to capture: every key then comes to it
    /// as the host sent it, none running a command.
    pub(crate) fn capturing(&self) -> bool {
        self.open && matches!(self.state, State::Capturing(_))
    }

    /// Input while it is open; pastes do nothing, and are never captured.
    /// Returns whether the keys changed.
    pub(crate) fn input(&mut self, input: &Routed) -> bool {
        if let Routed::Mouse(mouse) = input {
            return self.mouse(*mouse);
        }
        named(input).is_some_and(|(key, named)| self.pressed(key, named))
    }

    /// A key for the list, the capture or the confirmation, whichever is
    /// open. Returns whether the keys changed.
    fn pressed(&mut self, key: &HostKey, named: Option<Key>) -> bool {
        let message = self.message.take();
        match std::mem::replace(&mut self.state, State::Browsing) {
            State::Browsing => self.browse(key, message),
            State::Capturing(_) => self.capture(key, named),
            State::Replacing(capture, replace) => self.replacing(key, capture, replace),
            State::ResettingAll(reset) => self.resetting(key, reset),
        }
    }

    /// A wheel notch in the list moves the highlight a command, what the
    /// last action said staying; one while a key is captured or a
    /// confirmation asks, and any other report, does nothing.
    fn mouse(&mut self, mouse: Mouse) -> bool {
        let browsing = matches!(self.state, State::Browsing);
        let notch = mouse.notch().filter(|_| browsing);
        notch.is_some_and(|by| self.step(by))
    }

    fn highlighted(&self) -> Command {
        commands()[self.highlight]
    }

    /// A key in the list.
    fn browse(&mut self, key: &HostKey, message: Option<String>) -> bool {
        if *key == HostKey::Escape {
            self.close();
            return false;
        }
        let action = keys::decode(key).and_then(browsing);
        let Some(action) = action else {
            self.message = message;
            return false;
        };
        action(self, self.highlighted())
    }

    /// Moves the highlight `by` commands, within the list.
    fn step(&mut self, by: isize) -> bool {
        let last = commands().len() - 1;
        self.highlight = self.highlight.saturating_add_signed(by).min(last);
        false
    }

    /// Moves the highlight `pages` lists' worth: the rows last drawn, which
    /// always hold the highlighted one.
    fn page(&mut self, pages: isize) -> bool {
        let page = isize::try_from(self.page.get()).unwrap_or(isize::MAX);
        self.step(page.saturating_mul(pages))
    }

    /// Waits for `state`'s answer.
    fn ask(&mut self, state: State) -> bool {
        self.state = state;
        false
    }

    /// A key to capture: Escape cancels, a refused key says why and
    /// capture goes on, a key another command has asks first.
    fn capture(&mut self, key: &HostKey, named: Option<Key>) -> bool {
        if *key == HostKey::Escape {
            return false;
        }
        let command = self.highlighted();
        match self.bindings.check(command, named, self.enhanced) {
            Err(refusal) => {
                self.state = State::Capturing(Some(refusal.to_string()));
                false
            }
            Ok(capture) if capture.taken.is_some() => {
                self.state = State::Replacing(capture, false);
                false
            }
            Ok(capture) => self.bind(command, capture),
        }
    }

    /// Binds the captured key, saying its notes.
    fn bind(&mut self, command: Command, capture: Capture) -> bool {
        let notes = capture.notes.join("; ");
        let changed = self.saved(|bindings| bindings.bind(command, capture.key));
        if self.message.is_none() && !notes.is_empty() {
            self.message = Some(notes);
        }
        changed
    }

    fn replacing(&mut self, key: &HostKey, capture: Capture, replace: bool) -> bool {
        match confirmed(key, replace) {
            Answer::Focus(replace) => self.state = State::Replacing(capture, replace),
            Answer::Cancel => {}
            Answer::Confirm => return self.bind(self.highlighted(), capture),
        }
        false
    }

    fn resetting(&mut self, key: &HostKey, reset: bool) -> bool {
        match confirmed(key, reset) {
            Answer::Focus(reset) => self.state = State::ResettingAll(reset),
            Answer::Cancel => {}
            Answer::Confirm => return self.saved(Bindings::reset_all),
        }
        false
    }

    /// Makes `change`, which holds for the run whether or not it is saved;
    /// a failed save is the message.
    fn saved(&mut self, change: impl FnOnce(&mut Bindings) -> std::io::Result<()>) -> bool {
        if let Err(error) = change(&mut self.bindings) {
            tracing::warn!(%error, "key bindings not saved");
            self.message = Some(format!("Could not save key bindings: {error}"));
        }
        true
    }
}

/// What a key in a confirmation answers, by which button has the focus.
type Answering = fn(bool) -> Answer;

/// What a key does in a confirmation.
#[derive(Clone, Copy)]
enum Answer {
    /// Moves the focus: whether the confirming button has it now.
    Focus(bool),
    Cancel,
    Confirm,
}

/// Enter runs the focused button, Escape cancels, Tab and Right move the
/// focus on, Shift+Tab and Left back; anything else changes nothing.
fn confirmed(key: &HostKey, confirming: bool) -> Answer {
    let answers: [(HostKey, Answering); 6] = [
        (HostKey::Escape, |_| Answer::Cancel),
        (HostKey::Cursor(b'C'), |_| Answer::Focus(true)),
        (HostKey::Cursor(b'D'), |_| Answer::Focus(false)),
        (HostKey::Bytes(b"\r".to_vec()), |confirming| {
            [Answer::Cancel, Answer::Confirm][usize::from(confirming)]
        }),
        (HostKey::Bytes(b"\t".to_vec()), |confirming| {
            Answer::Focus(!confirming)
        }),
        (HostKey::Bytes(b"\x1b[Z".to_vec()), |confirming| {
            Answer::Focus(!confirming)
        }),
    ];
    let found = answers.into_iter().find(|(each, _)| each == key);
    found.map_or(Answer::Focus(confirming), |(_, answer)| answer(confirming))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(super) use crate::dialog::tests::LINED;
    use climon2_core::{
        keys::{ControlKey, TakeControlKey},
        layout::HomeLayout,
    };

    /// A closed screen over `home`'s bindings with the default prefix.
    pub(crate) fn closed(home: &HomeLayout) -> KeyBindings {
        taking(home, "t")
    }

    /// [`closed`], with `take` the take-control key.
    pub(super) fn taking(home: &HomeLayout, take: &str) -> KeyBindings {
        let prefix = ControlKey::from_name("Ctrl+]").unwrap();
        let take = TakeControlKey::from_name(take).unwrap();
        let patience = &mut climon2_platform::patience::Patience::default();
        let opened = climon2_monitor::saved::open(home.keybindings(), patience);
        let (bindings, problem) = Bindings::load(opened, prefix, take);
        KeyBindings::new(bindings, problem)
    }

    pub(super) struct Home {
        _directory: tempfile::TempDir,
        pub(super) layout: HomeLayout,
    }

    pub(super) fn home() -> Home {
        let directory = tempfile::tempdir().unwrap();
        let layout = HomeLayout::at(directory.path()).unwrap();
        Home {
            _directory: directory,
            layout,
        }
    }

    pub(super) fn bytes(bytes: &[u8]) -> Routed {
        Routed::Key(HostKey::Bytes(bytes.to_vec()))
    }

    const UP: Routed = Routed::Key(HostKey::Cursor(b'A'));
    const DOWN: Routed = Routed::Key(HostKey::Cursor(b'B'));
    const ESCAPE: Routed = Routed::Key(HostKey::Escape);
    pub(super) const ENTER: &[u8] = b"\r";
    pub(super) const DELETE: &[u8] = b"\x1b[3~";

    /// The lines of the screen drawn on a host `cols` by `rows`, without
    /// the top row.
    pub(super) fn drawn(screen: &KeyBindings, cols: u16, rows: u16) -> Vec<String> {
        let area = Rect::new(0, 1, cols, rows - 1);
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));
        screen.render(area, LINED, &mut buffer);
        (1..rows)
            .map(|y| {
                let line: String = (0..cols).map(|x| buffer[(x, y)].symbol()).collect();
                line.trim_end().to_owned()
            })
            .collect()
    }

    /// Highlights `id`'s row.
    pub(super) fn highlight(screen: &mut KeyBindings, id: &str) {
        let wanted = Command::by_id(id).unwrap();
        while screen.highlighted() != wanted {
            screen.input(&DOWN);
        }
    }

    pub(super) fn row_of<'a>(lines: &'a [String], name: &str) -> &'a str {
        lines
            .iter()
            .find(|line| line.starts_with(&format!("│ {name} ")))
            .unwrap_or_else(|| panic!("{name}: {lines:#?}"))
    }

    pub(super) fn fs_write(home: &HomeLayout, text: &str) {
        std::fs::write(home.keybindings(), text).unwrap();
    }

    /// The line below the list.
    pub(super) fn reason(screen: &KeyBindings, cols: u16, rows: u16) -> String {
        let lines = drawn(screen, cols, rows);
        let last = lines.iter().rposition(|line| line.contains('╰')).unwrap();
        lines[last - 1].trim().trim_matches('│').trim().to_owned()
    }

    /// KEY-08: Up and Down move the highlight and the list scrolls with
    /// it; keys that do not fit are cut with `…` and shown in full on the
    /// reason line, with why a marked key is marked; Escape closes.
    #[test]
    fn key_08_the_highlighted_row_shows_its_keys_and_reasons_in_full() {
        let home = home();
        fs_write(
            &home.layout,
            "version = 1\n[bindings]\n\"clipboard.copy\" = [\"Ctrl+Shift+Y\"]\n\"exit\" = [\"Ctrl+W\", \"Alt+Q\"]\n",
        );
        let mut screen = closed(&home.layout);
        screen.open();
        highlight(&mut screen, "clipboard.copy");
        assert_eq!(
            screen.details(200),
            "Ctrl+Shift+Y: Needs the kitty keyboard protocol, so elsewhere only the command \
             palette reaches it"
        );
        let lines = drawn(&screen, 100, 20);
        assert!(
            lines
                .iter()
                .any(|line| line.contains("Copy session clipboard")),
            "scrolled"
        );
        highlight(&mut screen, "session.take_control");
        assert_eq!(
            reason(&screen, 100, 20),
            "Set client.take_control_key instead"
        );
        screen.input(&UP);
        assert_eq!(
            screen.highlighted(),
            Command::by_id("session.snapshot").unwrap()
        );
        screen.highlight = 0;
        highlight(&mut screen, "exit");
        let narrow = reason(&screen, 70, 20);
        assert!(
            narrow.starts_with("Direct: Ctrl+W*, Alt+Q*  Prefixed: Ctrl+5 then Ctrl"),
            "{narrow}"
        );
        let lines = drawn(&screen, 70, 20);
        let exit = lines
            .iter()
            .find(|line| line.contains("Exit the monitor"))
            .unwrap();
        assert!(exit.contains('…'), "{exit}");
        let wide = screen.details(200);
        assert_eq!(
            wide,
            "Ctrl+W: This key may not reach the web monitor; \
             Alt+Q: May not work on macOS unless Option sends Alt"
        );
        assert!(!screen.input(&ESCAPE), "closing changes no key");
        assert!(!screen.is_open());
    }

    /// KEY-08: Delete removes a key, `R` resets the command and `Shift+R`
    /// resets every command after a confirmation, Cancel first; each change
    /// is saved to `keybindings.toml`.
    #[test]
    fn key_08_delete_and_reset_one_and_all_are_saved() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        assert!(screen.input(&bytes(DELETE)));
        let text = || std::fs::read_to_string(home.layout.keybindings()).unwrap();
        assert_eq!(text(), "version = 1\n\n[bindings]\npalette = []\n");
        assert!(screen.input(&bytes(b"r")));
        assert_eq!(text(), "version = 1\n\n[bindings]\n");
        screen.input(&bytes(DELETE));
        screen.input(&DOWN);
        screen.input(&bytes(DELETE));
        assert!(!screen.input(&bytes(b"R")));
        let lines = drawn(&screen, 100, 40).join("\n");
        assert!(
            lines.contains("Reset every command's keys to their defaults?"),
            "{lines}"
        );
        assert!(lines.contains("[ Cancel ]  [ Reset all ]"), "{lines}");
        assert!(!screen.input(&bytes(ENTER)), "Cancel has the focus");
        screen.input(&bytes(b"R"));
        screen.input(&bytes(b"\x1b[Z"));
        screen.input(&Routed::Key(HostKey::Cursor(b'D')));
        screen.input(&bytes(b"x"));
        assert!(!screen.input(&bytes(ENTER)), "Left gave Cancel the focus");
        screen.input(&bytes(b"R"));
        screen.input(&ESCAPE);
        assert!(screen.is_open(), "Escape cancelled the confirmation alone");
        screen.input(&Routed::Key(HostKey::Bytes(b"\x1b[6~".to_vec())));
        screen.input(&Routed::Key(HostKey::Bytes(b"\x1b[5~".to_vec())));
        assert_eq!(screen.highlighted(), Command::by_id("mode.direct").unwrap());
        assert!(text().contains("palette"));
        screen.input(&bytes(b"R"));
        screen.input(&bytes(b"\t"));
        assert!(screen.input(&bytes(ENTER)));
        assert_eq!(text(), "version = 1\n\n[bindings]\n");
        let palette = Command::by_id("palette").unwrap();
        assert_eq!(screen.keymap().keys(palette).len(), 1);
    }

    /// KEY-08 (pure supplement, #1488): each wheel notch moves the
    /// highlight one command, never wrapping and changing no key, and what
    /// the last action said stays until the next key; it does nothing while
    /// a key is captured or a confirmation asks.
    #[test]
    fn key_08_the_wheel_moves_the_highlight_only_in_the_list() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        let wheel = |code: u16| {
            Routed::Mouse(crate::mouse::Mouse {
                code,
                column: 9,
                row: 9,
                released: false,
            })
        };
        let (up, down) = (wheel(64), wheel(65));
        let all = commands();
        assert!(!screen.input(&up));
        assert_eq!(screen.highlighted(), all[0], "no wrap");
        screen.message = Some("said".to_owned());
        assert!(!screen.input(&down));
        assert_eq!(screen.highlighted(), all[1]);
        assert_eq!(screen.message.as_deref(), Some("said"));
        assert!(!screen.input(&wheel(0)), "a click");
        assert_eq!(screen.highlighted(), all[1]);
        screen.input(&up);
        assert_eq!(screen.highlighted(), all[0]);
        for _ in 0..all.len() {
            screen.input(&down);
        }
        assert_eq!(Some(&screen.highlighted()), all.last(), "no wrap");

        screen.highlight = 0;
        screen.input(&bytes(ENTER));
        screen.input(&down);
        assert!(screen.capturing(), "still awaited");
        screen.input(&ESCAPE);
        assert_eq!(screen.highlighted(), all[0], "while capturing");
        screen.input(&bytes(b"R"));
        screen.input(&down);
        assert!(matches!(screen.state, State::ResettingAll(false)));
        screen.input(&ESCAPE);
        assert_eq!(screen.highlighted(), all[0], "over the confirmation");
    }

    /// KEY-09 (pure supplement, #854): on a kitty host the screen binds the
    /// key the router decoded, not what its legacy bytes would name.
    #[test]
    fn key_09_a_kitty_host_captures_the_key_it_names() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.enhance(true);
        screen.open();
        highlight(&mut screen, "attention.jump");
        screen.input(&bytes(ENTER));
        let named = Key::parse("Ctrl+Shift+S").unwrap();
        assert!(screen.input(&Routed::Captured(
            HostKey::Bytes(b"\x13".to_vec()),
            Some(named)
        )));
        let jump = Command::by_id("attention.jump").unwrap();
        let shown: Vec<String> = screen
            .keymap()
            .keys(jump)
            .iter()
            .map(|(key, _)| key.to_string())
            .collect();
        assert_eq!(shown, ["Ctrl+F", "Ctrl+Shift+S"]);
    }

    /// KEY-09: Enter captures a key: refused keys say why and capture
    /// goes on; a paste is ignored; Escape cancels; an Alt key is captured
    /// with its note; Shift and a letter becomes a prefix command; a key
    /// another command has asks first, Cancel focused.
    #[test]
    fn key_09_capture_refuses_with_reasons_and_asks_before_replacing() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        highlight(&mut screen, "attention.jump");
        screen.input(&bytes(ENTER));
        assert!(screen.capturing());
        assert_eq!(
            reason(&screen, 100, 40),
            "Press a key for Jump to session needing attention; Escape cancels"
        );
        for (key, why) in [
            (&b"\x1d"[..], "This is the prefix"),
            (b"\t", "Ctrl+I is Tab"),
            (b"\x1b[15~", "The monitor cannot bind this key"),
        ] {
            assert!(!screen.input(&bytes(key)));
            assert_eq!(
                reason(&screen, 100, 40),
                format!("{why}; press another key")
            );
            assert!(screen.capturing());
        }
        let paste = Routed::Paste(crate::router::Pasted {
            begin: crate::router::Begin::Started,
            bytes: b"q".to_vec(),
            ends: true,
        });
        assert!(!screen.input(&paste));
        assert!(screen.capturing());
        assert!(!screen.input(&ESCAPE), "cancelling changes no key");
        assert!(!screen.capturing() && screen.is_open());
        screen.input(&bytes(ENTER));
        assert!(screen.input(&bytes(b"\x1b[1;3C")));
        let jump = Command::by_id("attention.jump").unwrap();
        let shown: Vec<String> = screen
            .keymap()
            .keys(jump)
            .iter()
            .map(|(key, _)| key.to_string())
            .collect();
        assert_eq!(shown, ["Ctrl+F", "Alt+Right"]);
        screen.input(&bytes(ENTER));
        assert!(screen.input(&bytes(b"U")));
        let shown: Vec<String> = screen
            .keymap()
            .keys(jump)
            .iter()
            .map(|(key, _)| key.to_string())
            .collect();
        assert_eq!(shown, ["Ctrl+F", "Shift+U"]);
        assert_eq!(
            screen.keymap().spelled(jump, KeyMode::Direct),
            ["Ctrl+F", "Ctrl+5 then Shift+U"]
        );
        screen.input(&bytes(ENTER));
        assert!(!screen.input(&bytes(b"\x19")));
        let lines = drawn(&screen, 100, 40).join("\n");
        assert!(
            lines.contains("Ctrl+Y is bound to Copy session clipboard. Replace it?"),
            "{lines}"
        );
        assert!(lines.contains("[ Cancel ]  [ Replace ]"), "{lines}");
        assert!(!screen.input(&bytes(ENTER)));
        assert!(!screen.capturing());
        screen.input(&bytes(ENTER));
        screen.input(&bytes(b"\x19"));
        screen.input(&Routed::Key(HostKey::Cursor(b'C')));
        assert!(screen.input(&bytes(ENTER)));
        assert_eq!(
            reason(&screen, 100, 40),
            "Your terminal sends this as Ctrl+Y"
        );
        let copy = Command::by_id("clipboard.copy").unwrap();
        assert!(screen.keymap().keys(copy).is_empty());
        highlight(&mut screen, "session.take_control");
        screen.input(&bytes(ENTER));
        screen.input(&bytes(b"u"));
        assert_eq!(
            reason(&screen, 100, 40),
            "Set client.take_control_key instead; press another key"
        );
    }

    /// SET-08: the saved file's problem shows on the screen until a key,
    /// and a failed save says why and keeps the change for the run.
    #[test]
    fn set08_problems_and_failed_saves_show_on_the_screen() {
        let home = home();
        fs_write(
            &home.layout,
            "version = 1\n[bindings]\nexit = [\"Ctrl+F1\"]\n",
        );
        let mut screen = closed(&home.layout);
        screen.open();
        assert_eq!(
            reason(&screen, 200, 40),
            "Saved key bindings: exit: invalid key string \"Ctrl+F1\"; using defaults for exit"
        );
        screen.input(&DOWN);
        assert_eq!(reason(&screen, 200, 40), "");
        let gone = HomeLayout::at(&home.layout.root().join("gone")).unwrap();
        let mut screen = closed(&gone);
        screen.open();
        assert!(screen.input(&bytes(DELETE)));
        assert!(reason(&screen, 200, 40).starts_with("Could not save key bindings: "));
        let palette = Command::by_id("palette").unwrap();
        assert!(screen.keymap().keys(palette).is_empty());
    }

    /// SET-08 (#975): `R` on a command whose entry is ignored, its keys the
    /// defaults already, removes the entry, and so does `Shift+R`; neither
    /// has anything to say, and the next start has no problem to show.
    #[test]
    fn set08_an_ignored_entry_can_be_reset() {
        let one: &[&[u8]] = &[b"r"];
        let all: &[&[u8]] = &[b"R", b"\t", ENTER];
        let shown = "Direct: Alt+Down, Ctrl+5 then Down  \
                     Prefixed: Ctrl+5 then Alt+Down, Ctrl+5 then Down";
        for resetting in [one, all] {
            let home = home();
            fs_write(
                &home.layout,
                "version = 1\n[bindings]\n\"sessions.next\" = \"F13\"\n\"some.later\" = \"F13\"\n",
            );
            let mut screen = closed(&home.layout);
            screen.open();
            assert!(reason(&screen, 200, 40).starts_with("Saved key bindings: sessions.next: "));
            highlight(&mut screen, "sessions.next");
            for key in resetting {
                screen.input(&bytes(key));
            }
            assert_eq!(reason(&screen, 200, 40), shown);
            assert_eq!(
                std::fs::read_to_string(home.layout.keybindings()).unwrap(),
                "version = 1\n[bindings]\n\"some.later\" = \"F13\"\n"
            );
            let mut again = closed(&home.layout);
            again.open();
            assert_eq!(reason(&again, 200, 40), "");
            highlight(&mut again, "sessions.next");
            assert_eq!(reason(&again, 200, 40), shown);
        }
    }

    /// KEY-08: moving the highlight and keys the list does not use change
    /// no key; the highlight stops at the last command.
    #[test]
    fn key_08_moving_changes_no_key_and_stops_at_the_last_command() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        assert!(!screen.input(&DOWN));
        assert!(!screen.input(&bytes(b"x")));
        let all = commands();
        for _ in 0..all.len() + 2 {
            screen.input(&DOWN);
        }
        assert_eq!(screen.highlighted(), all[all.len() - 1]);
        let lines = drawn(&screen, 100, 40);
        assert!(
            lines
                .iter()
                .any(|line| line.contains(all[all.len() - 1].name())),
            "{lines:#?}"
        );
    }

    /// KEY-08: in a confirmation Shift+Tab moves the focus from Cancel to
    /// the confirming button; the question sits a cell in from the border.
    #[test]
    fn key_08_shift_tab_moves_the_focus_to_confirm() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        screen.input(&bytes(DELETE));
        screen.input(&bytes(b"R"));
        let lines = drawn(&screen, 100, 40);
        assert!(
            lines
                .iter()
                .any(|line| line.contains("│ Reset every command")),
            "{lines:#?}"
        );
        screen.input(&bytes(b"\x1b[Z"));
        assert!(screen.input(&bytes(ENTER)), "Reset all had the focus");
        let palette = Command::by_id("palette").unwrap();
        assert_eq!(screen.keymap().keys(palette).len(), 1);
    }

    /// SET-08: a failed save's message is not replaced by the captured
    /// key's notes.
    #[test]
    fn set08_a_failed_save_outranks_a_captured_keys_notes() {
        let home = home();
        let gone = HomeLayout::at(&home.layout.root().join("gone")).unwrap();
        let mut screen = closed(&gone);
        screen.open();
        highlight(&mut screen, "attention.jump");
        screen.input(&bytes(ENTER));
        // Ctrl+A, which a legacy host sends as it sends Ctrl+Shift+A.
        assert!(screen.input(&bytes(b"\x01")));
        assert!(reason(&screen, 200, 40).starts_with("Could not save key bindings: "));
    }
}
