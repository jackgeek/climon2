//! The key bindings screen (#853, #1501; docs/for-humans/behaviour/monitor/
//! keys.md, "Key bindings screen"; docs/tui/keyboard.md): `Ctrl+B` opens it,
//! a dialog that lists every command under its group with its keys in Direct
//! and Prefixed mode and where they come from. What is typed goes to the
//! search at its top, which filters the list with the palette's matcher, and
//! Tab walks the list and the [buttons](crate::buttons) under it. Enter, or
//! Change, captures a new key for the highlighted command, refusing keys
//! that cannot be bound with why; Delete, or Remove, removes one of its
//! keys, Reset resets it and Reset all resets every command after a
//! confirmation. A wheel notch over the screen moves the highlight as Up and
//! Down do. While a key is captured every key is the capture's, so neither
//! the search nor a button takes one. Every change is saved to
//! `keybindings.toml` through the library's [`Bindings`].
use crate::{
    buttons::{Button, Foot},
    keys,
    mouse::Mouse,
    press::{Press, Pressing, press},
    query,
    router::Key as HostKey,
    router::Routed,
};
use climon2_monitor::{
    command::{
        Bindings, Capture, Command, Group, Key, KeyMode, Keymap, LibraryCommand, Mark, Ranked,
        Refusal, grouped, marks,
    },
    search::{Edit, Search},
    truncate,
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style, text::Line};
use std::cell::Cell;
use unicode_width::UnicodeWidthStr;

mod capture;
mod draw;

use capture::{Asked, asking};
pub(crate) use draw::Look;

const TAKE: Command = Command::Library(LibraryCommand::TakeControl);

/// What a button under the list does, and Enter and Delete in the list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Act {
    /// Captures a new key for the highlighted command.
    Change,
    /// Removes one of its keys.
    Remove,
    /// Resets its keys to the default.
    Reset,
    ResetAll,
    Close,
}

/// The buttons under the list, in their order.
const BUTTONS: [(Act, Button); 5] = [
    (Act::Change, Button::new("Change")),
    (Act::Remove, Button::new("Remove")),
    (Act::Reset, Button::new("Reset")),
    (Act::ResetAll, Button::new("Reset all")),
    (Act::Close, Button::new("Close")),
];

/// How far each key moves the highlight: by commands and by pages.
const MOVES: [(Press<'static>, isize, isize); 4] = [
    (Press::Up, -1, 0),
    (Press::Down, 1, 0),
    (Press::PageUp, 0, -1),
    (Press::PageDown, 0, 1),
];

/// Forward Delete, as the host sends it.
const DELETE: &[u8] = b"\x1b[3~";

/// The source column's width.
const SOURCE: usize = 9;
/// The commands PageUp and PageDown move by when the screen has not been
/// drawn yet.
const PAGE: usize = 10;

/// What the screen is doing.
enum State {
    Browsing,
    /// Waiting for a key for the command, after the refusal of the last one,
    /// if any.
    Capturing(Command, Option<String>),
    /// Asking before a change, Cancel focused at first.
    Asking(Asked, Foot),
}

/// The key bindings screen and the bindings it changes.
pub(crate) struct KeyBindings {
    bindings: Bindings,
    /// Whether the host speaks the kitty keyboard protocol (#854).
    enhanced: bool,
    open: bool,
    query: Search,
    /// The highlighted command, by its place among those the query lists.
    highlight: usize,
    /// The focus: on the list, whose keys the search shares, or a button.
    foot: Foot,
    state: State,
    /// What the last action has to say: a captured key's notes, a failed
    /// save, or at first the saved file's problem; until the next key.
    message: Option<String>,
    /// The commands the list showed at once when last drawn.
    page: Cell<usize>,
}

/// The focus on the list, with the buttons after it.
fn on_the_list() -> Foot {
    Foot::new(1, BUTTONS.len())
}

impl KeyBindings {
    /// The screen over `bindings`, closed, with the saved file's `problem`
    /// to show when it first opens, whose search holds at most `limit` bytes.
    pub(crate) fn new(bindings: Bindings, problem: Option<String>, limit: usize) -> Self {
        Self {
            bindings,
            enhanced: false,
            open: false,
            query: Search::new(limit),
            highlight: 0,
            foot: on_the_list(),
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

    /// Opens it on an empty search, the first command highlighted.
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.query = Search::new(self.query.limit());
        self.highlight = 0;
        self.foot = on_the_list();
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
        self.open && matches!(self.state, State::Capturing(..))
    }

    /// Whether it asks before a change: the confirmation then has the keys,
    /// not the screen.
    pub(crate) fn asking(&self) -> bool {
        self.open && matches!(self.state, State::Asking(..))
    }

    /// Input while it is open, for the list, the capture or the
    /// confirmation, whichever has the keys. Returns whether the bindings
    /// changed.
    pub(crate) fn input(&mut self, input: &Routed) -> bool {
        match std::mem::replace(&mut self.state, State::Browsing) {
            State::Browsing => self.browse(input),
            State::Capturing(command, refusal) => self.capture(input, command, refusal),
            State::Asking(asked, foot) => self.answer(input, asked, foot),
        }
    }

    /// The commands the query lists, in the screen's order.
    fn listed(&self) -> Vec<Ranked> {
        let all: Vec<Command> = Command::all().collect();
        grouped(self.query.text(), &all)
    }

    /// The highlighted command, unless the query matches none.
    fn highlighted(&self) -> Option<Command> {
        let listed = self.listed();
        listed.get(self.highlight).map(|entry| entry.command)
    }

    /// Input for the list and its buttons: a wheel notch moves the
    /// highlight, what the last action said staying, a click presses the
    /// button it is on, and a key or a paste is the screen's.
    fn browse(&mut self, input: &Routed) -> bool {
        match input {
            Routed::Mouse(mouse) => self.mouse(*mouse),
            Routed::Key(_) | Routed::Paste(_) => self.pressed(input),
            _ => false,
        }
    }

    fn mouse(&mut self, mouse: Mouse) -> bool {
        self.step(mouse.notch().unwrap_or_default());
        let button = self.foot.click(mouse);
        button.is_some_and(|button| self.act(BUTTONS[button].0))
    }

    /// A key or a paste: it acts, moves the highlight, or edits the search,
    /// which a changed query gives the focus back.
    fn pressed(&mut self, input: &Routed) -> bool {
        self.message = None;
        // Left and Right are the button's while one has the focus.
        let beside = self.foot.button().is_some()
            && matches!(press(input), Some(Press::Left | Press::Right));
        if let Some(act) = self.asked(input) {
            return self.act(act);
        }
        if !beside {
            self.moved(input);
            self.search(input);
        }
        false
    }

    /// What `input` asks to do: a pressed button's act, or one of the keys
    /// that act wherever the focus is.
    fn asked(&mut self, input: &Routed) -> Option<Act> {
        match input {
            Routed::Key(HostKey::Escape) => Some(Act::Close),
            Routed::Key(HostKey::Bytes(bytes)) if bytes == DELETE => Some(Act::Remove),
            _ => self.focused(input),
        }
    }

    /// What `input` does where the focus is, moving it if it is Tab: Enter
    /// on the list changes, and on a button, as Space does, presses it.
    fn focused(&mut self, input: &Routed) -> Option<Act> {
        let list = self.foot.field().is_some();
        if list && press(input) == Some(Press::Enter) {
            return Some(Act::Change);
        }
        let button = self.foot.input(input)?;
        Some(BUTTONS[button].0)
    }

    /// Moves the highlight, if `input` is a key that does.
    fn moved(&mut self, input: &Routed) {
        let pressed = press(input);
        let found = MOVES.iter().find(|(each, ..)| Some(*each) == pressed);
        let Some((_, by, pages)) = found else {
            return;
        };
        // A page is the commands last drawn, which always have the
        // highlighted one among them.
        let page = isize::try_from(self.page.get()).unwrap_or(isize::MAX);
        self.step(page.saturating_mul(*pages).saturating_add(*by));
    }

    /// Moves the highlight `by` commands, within the list.
    fn step(&mut self, by: isize) {
        let last = self.listed().len().saturating_sub(1);
        self.highlight = self.highlight.saturating_add_signed(by).min(last);
    }

    /// Edits the search. A changed query highlights the first command it
    /// lists and takes the focus, so that a space typed next is not a press.
    fn search(&mut self, input: &Routed) {
        if query::edit(&mut self.query, input) == Edit::Changed {
            self.highlight = 0;
            self.foot = on_the_list();
        }
    }

    /// Does `act`. Returns whether the bindings changed.
    fn act(&mut self, act: Act) -> bool {
        self.message = None;
        match act {
            Act::Close => self.close(),
            Act::ResetAll => self.state = asking(Asked::ResetAll),
            act => {
                let command = self.highlighted();
                return command.is_some_and(|command| self.act_on(act, command));
            }
        }
        false
    }

    /// Does `act` to `command`.
    fn act_on(&mut self, act: Act, command: Command) -> bool {
        match act {
            Act::Remove => self.saved(|bindings| bindings.remove(command)),
            Act::Reset => self.saved(|bindings| bindings.reset(command)),
            _ => {
                self.state = State::Capturing(command, None);
                false
            }
        }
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(super) use crate::dialog::tests::LINED;
    use crate::{dialog, theme::Theme};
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
        KeyBindings::new(bindings, problem, 64)
    }

    /// The commands `screen` lists, in its order.
    pub(super) fn commands(screen: &KeyBindings) -> Vec<Command> {
        let listed = screen.listed().into_iter();
        listed.map(|entry| entry.command).collect()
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

    pub(super) const UP: Routed = Routed::Key(HostKey::Cursor(b'A'));
    pub(super) const DOWN: Routed = Routed::Key(HostKey::Cursor(b'B'));
    pub(super) const LEFT: Routed = Routed::Key(HostKey::Cursor(b'D'));
    pub(super) const RIGHT: Routed = Routed::Key(HostKey::Cursor(b'C'));
    pub(super) const ESCAPE: Routed = Routed::Key(HostKey::Escape);
    pub(super) const ENTER: &[u8] = b"\r";

    /// What the screen is drawn with, its dialogs as `dialog`, on a host
    /// that reported no colours.
    pub(super) fn look(dialog: dialog::Look) -> Look {
        Look {
            theme: Theme::new(None),
            heading: Style::new().bold().underlined(),
            dialog,
        }
    }

    /// The lines of the screen drawn on a host `cols` by `rows`, without
    /// the top row.
    pub(super) fn drawn(screen: &KeyBindings, cols: u16, rows: u16) -> Vec<String> {
        let area = Rect::new(0, 1, cols, rows - 1);
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));
        screen.render(look(LINED), area, &mut buffer);
        (1..rows)
            .map(|y| {
                let line: String = (0..cols).map(|x| buffer[(x, y)].symbol()).collect();
                line.trim_end().to_owned()
            })
            .collect()
    }

    /// Presses the button named `name` by Tab from the search and Space.
    pub(super) fn button(screen: &mut KeyBindings, name: &str) -> bool {
        let names = ["Change", "Remove", "Reset", "Reset all", "Close"];
        let at = names.iter().position(|each| *each == name).unwrap();
        screen.foot = on_the_list();
        for _ in 0..=at {
            assert!(!screen.input(&bytes(b"\t")));
        }
        screen.input(&bytes(b" "))
    }

    /// Highlights `id`'s row, at or below the highlighted one.
    pub(super) fn highlight(screen: &mut KeyBindings, id: &str) {
        let wanted = Command::by_id(id).unwrap();
        for _ in Command::all() {
            if screen.highlighted() == Some(wanted) {
                return;
            }
            screen.input(&DOWN);
        }
        panic!("{id} is not listed below");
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

    /// The line below the list, above the buttons.
    pub(super) fn reason(screen: &KeyBindings, cols: u16, rows: u16) -> String {
        let lines = drawn(screen, cols, rows);
        let last = lines.iter().rposition(|line| line.contains('╰')).unwrap();
        lines[last - 2].trim().trim_matches('│').trim().to_owned()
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
        assert_eq!(screen.highlighted(), Command::by_id("session.snapshot"));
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

    /// KEY-08: Delete and Remove remove a key, Reset resets the command and
    /// Reset all resets every command after a confirmation, Cancel first;
    /// each change is saved to `keybindings.toml`.
    #[test]
    fn key_08_delete_and_reset_one_and_all_are_saved() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        assert!(screen.input(&bytes(DELETE)));
        let text = || std::fs::read_to_string(home.layout.keybindings()).unwrap();
        assert_eq!(text(), "version = 1\n\n[bindings]\npalette = []\n");
        assert!(button(&mut screen, "Reset"));
        assert_eq!(text(), "version = 1\n\n[bindings]\n");
        assert!(button(&mut screen, "Remove"));
        assert_eq!(text(), "version = 1\n\n[bindings]\npalette = []\n");
        screen.input(&DOWN);
        // Delete acts wherever the focus is, as the button does.
        assert!(screen.input(&bytes(DELETE)));
        assert!(!button(&mut screen, "Reset all"));
        let lines = drawn(&screen, 100, 40).join("\n");
        assert!(
            lines.contains("Reset every command's keys to their defaults?"),
            "{lines}"
        );
        assert!(lines.contains("│ [ Cancel ] [ Reset all ] "), "{lines}");
        assert!(!screen.input(&bytes(ENTER)), "Cancel has the focus");
        assert!(matches!(screen.state, State::Browsing));
        button(&mut screen, "Reset all");
        screen.input(&bytes(b"\x1b[Z"));
        screen.input(&LEFT);
        screen.input(&bytes(b"x"));
        assert!(!screen.input(&bytes(ENTER)), "Left gave Cancel the focus");
        button(&mut screen, "Reset all");
        screen.input(&ESCAPE);
        assert!(screen.is_open(), "Escape cancelled the confirmation alone");
        assert!(text().contains("palette"));
        button(&mut screen, "Reset all");
        screen.input(&bytes(b"\t"));
        assert!(screen.input(&bytes(ENTER)));
        assert_eq!(text(), "version = 1\n\n[bindings]\n");
        let palette = Command::by_id("palette").unwrap();
        assert_eq!(screen.keymap().keys(palette).len(), 1);
    }

    /// KEY-08 (#1501): typed characters go to the search, `R` and `Shift+R`
    /// among them, which lists the best match first in its group; a changed
    /// query highlights the first command and takes the focus back from a
    /// button. With nothing listed no act changes anything. The screen opens
    /// on an empty search again.
    #[test]
    fn key_08_what_is_typed_searches() {
        let home = home();
        let mut screen = closed(&home.layout);
        assert_eq!(screen.highlighted(), Command::by_id("palette"));
        screen.open();
        let ids = |screen: &KeyBindings| -> Vec<&str> {
            let listed = screen.listed().into_iter();
            listed.map(|entry| entry.command.id()).collect()
        };
        screen.input(&DOWN);
        for typed in [b"R", b"e", b"s", b"e"] {
            assert!(!screen.input(&bytes(typed)));
        }
        assert_eq!(screen.query.text(), "Rese");
        screen.input(&bytes(b"\x7f"));
        screen.input(&bytes(b"\x7f"));
        screen.input(&bytes(b"l"));
        assert_eq!(screen.query.text(), "Rel");
        assert_eq!(screen.highlight, 0);
        assert!(ids(&screen).contains(&"links.forget"));
        assert!(!ids(&screen).contains(&"palette"));
        // In the search Left moves the cursor; on a button, the focus.
        screen.input(&LEFT);
        screen.input(&bytes(b"r"));
        assert_eq!(screen.query.text(), "Rerl");
        screen.open();
        assert_eq!(screen.query.text(), "");
        for typed in b"ky" {
            screen.input(&bytes(&[*typed]));
        }
        for _ in 0..2 {
            screen.input(&bytes(b"\t"));
        }
        screen.input(&LEFT);
        assert_eq!(screen.foot.button(), Some(0));
        screen.input(&RIGHT);
        screen.input(&RIGHT);
        assert_eq!(screen.foot.button(), Some(2));
        screen.input(&bytes(b"\x01"));
        assert_eq!(screen.foot.button(), Some(2), "nothing typed");
        screen.input(&DOWN);
        assert_eq!((screen.highlight, screen.foot.button()), (1, Some(2)));
        assert!(!screen.input(&bytes(b"s")));
        assert_eq!(screen.query.text(), "kys", "Left and Right left its cursor");
        assert_eq!((screen.highlight, screen.foot.button()), (0, None));
        assert!(!screen.input(&bytes(b" ")), "typed, not a press");
        assert_eq!(screen.query.text(), "kys ");
        assert_eq!(ids(&screen), ["mode.direct", "mode.prefixed"]);
        for _ in 0..4 {
            screen.input(&DOWN);
        }
        assert_eq!(screen.highlighted(), Command::by_id("mode.prefixed"));
        let paste = Routed::Paste(crate::router::Pasted {
            begin: crate::router::Begin::Started,
            bytes: b"zz\r".to_vec(),
            ends: true,
        });
        assert!(!screen.input(&paste));
        assert_eq!(ids(&screen), [""; 0]);
        for input in [bytes(ENTER), bytes(DELETE), UP, DOWN] {
            assert!(!screen.input(&input));
            assert!(matches!(screen.state, State::Browsing));
        }
        assert!(!button(&mut screen, "Reset"));
        assert!(!home.layout.keybindings().exists());
        screen.input(&ESCAPE);
        screen.open();
        assert_eq!((screen.query.text(), screen.foot.field()), ("", Some(0)));
        assert_eq!(screen.highlighted(), Command::by_id("palette"));
    }

    /// KEY-08 (#1501): Tab and Shift+Tab walk the list and the buttons and
    /// round; Enter and Space press the focused one, and a click the one
    /// under it: Change captures, Close closes; nothing else on the screen
    /// takes a click.
    #[test]
    fn key_08_tab_and_clicks_reach_the_buttons() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        let shown = drawn(&screen, 100, 40);
        let row = shown.iter().position(|line| line.contains("[ Change ]"));
        let row = row.unwrap();
        let foot = "│ [ Change ] [ Remove ] [ Reset ] [ Reset all ] [ Close ]";
        assert!(shown[row].trim_start().starts_with(foot), "{shown:#?}");
        assert!(shown[row + 1].contains('╰'));
        let click = |column: usize, line: usize| {
            let at = |cell: usize| u16::try_from(cell).unwrap();
            Routed::Mouse(Mouse {
                code: 0,
                column: at(column + 1),
                // The lines drawn start below the top row.
                row: at(line + 2),
                released: false,
            })
        };
        let of = |name: &str| {
            let at = shown[row].find(name).unwrap();
            shown[row][..at].chars().count()
        };
        assert!(!screen.input(&click(of("[ Change ]"), row - 1)));
        assert!(!screen.capturing());
        screen.input(&click(of("[ Change ]"), row));
        assert!(screen.capturing());
        screen.input(&ESCAPE);
        drawn(&screen, 100, 40);
        assert!(screen.input(&click(of("[ Remove ]"), row)));
        screen.input(&click(of("[ Close ]"), row));
        assert!(!screen.is_open());

        screen.open();
        screen.input(&bytes(b"\x1b[Z"));
        assert_eq!(screen.foot.button(), Some(4));
        screen.input(&bytes(b"\t"));
        assert_eq!(screen.foot.field(), Some(0), "round to the list");
        assert!(!button(&mut screen, "Change"));
        assert!(screen.capturing());
        screen.input(&ESCAPE);
        assert_eq!(screen.foot.button(), Some(0), "the focus stays");
        screen.input(&bytes(ENTER));
        assert!(screen.capturing());
        screen.input(&ESCAPE);
        button(&mut screen, "Close");
        assert!(!screen.is_open());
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
        let all = commands(&screen);
        assert!(!screen.input(&up));
        assert_eq!(screen.highlighted(), Some(all[0]), "no wrap");
        screen.message = Some("said".to_owned());
        assert!(!screen.input(&down));
        assert_eq!(screen.highlighted(), Some(all[1]));
        assert_eq!(screen.message.as_deref(), Some("said"));
        assert!(!screen.input(&wheel(0)), "a click");
        assert_eq!(screen.highlighted(), Some(all[1]));
        screen.input(&up);
        assert_eq!(screen.highlighted(), Some(all[0]));
        for _ in 0..all.len() {
            screen.input(&down);
        }
        assert_eq!(screen.highlighted().as_ref(), all.last(), "no wrap");

        screen.highlight = 0;
        screen.input(&bytes(ENTER));
        screen.input(&down);
        assert!(screen.capturing(), "still awaited");
        screen.input(&ESCAPE);
        assert_eq!(screen.highlighted(), Some(all[0]), "while capturing");
        button(&mut screen, "Reset all");
        screen.input(&down);
        assert!(matches!(screen.state, State::Asking(Asked::ResetAll, _)));
        screen.input(&ESCAPE);
        assert_eq!(screen.highlighted(), Some(all[0]), "over the confirmation");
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

    /// SET-08 (#975): Reset on a command whose entry is ignored, its keys the
    /// defaults already, removes the entry, and so does Reset all; neither
    /// has anything to say, and the next start has no problem to show.
    #[test]
    fn set08_an_ignored_entry_can_be_reset() {
        let shown = "Direct: Alt+Down, Ctrl+5 then Down  \
                     Prefixed: Ctrl+5 then Alt+Down, Ctrl+5 then Down";
        for name in ["Reset", "Reset all"] {
            let home = home();
            fs_write(
                &home.layout,
                "version = 1\n[bindings]\n\"sessions.next\" = \"F13\"\n\"some.later\" = \"F13\"\n",
            );
            let mut screen = closed(&home.layout);
            screen.open();
            assert!(reason(&screen, 200, 40).starts_with("Saved key bindings: sessions.next: "));
            highlight(&mut screen, "sessions.next");
            if !button(&mut screen, name) {
                screen.input(&bytes(b"\t"));
                assert!(screen.input(&bytes(ENTER)), "{name}");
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

    /// KEY-08: moving the highlight changes no key; the highlight stops at
    /// the last command, and PageUp and PageDown move it by those shown.
    #[test]
    fn key_08_moving_changes_no_key_and_stops_at_the_last_command() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        assert!(!screen.input(&DOWN));
        assert!(!screen.input(&Routed::Focus(true)));
        let all = commands(&screen);
        screen.input(&bytes(b"\x1b[6~"));
        assert_eq!(screen.highlight, 1 + PAGE, "not drawn yet");
        screen.input(&bytes(b"\x1b[5~"));
        assert_eq!(screen.highlight, 1);
        for _ in 0..all.len() + 2 {
            screen.input(&DOWN);
        }
        assert_eq!(screen.highlighted().as_ref(), all.last());
        let lines = drawn(&screen, 100, 40);
        assert!(
            lines
                .iter()
                .any(|line| line.contains(all[all.len() - 1].name())),
            "{lines:#?}"
        );
    }
}
