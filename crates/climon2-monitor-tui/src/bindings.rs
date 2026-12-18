//! The key bindings screen (#853; docs/for-humans/behaviour/monitor/keys.md,
//! "Key bindings screen"; docs/tui/keyboard.md): prefix `?` opens it, a
//! modal box below the top row that lists every command under its group
//! with its keys in Direct and Prefixed mode and where they come from.
//! Enter captures a new key for the highlighted command, refusing keys
//! that cannot be bound with why; Delete removes one of its keys, `R`
//! resets it and `Shift+R` resets every command after a confirmation.
//! Every change is saved to `keybindings.toml` through the library's
//! [`Bindings`].
use crate::{keys, router::Key as HostKey, router::Routed};
use climon2_monitor::{
    command::{
        Bindings, Capture, Code, Command, Key, KeyMode, Keymap, LibraryCommand, Mark, marks,
    },
    truncate,
};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Clear, Padding, Paragraph, Widget, Wrap},
};
use std::cell::Cell;
use unicode_width::UnicodeWidthStr;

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

    /// Input while it is open; pastes and mouse reports do nothing, and a
    /// paste is never captured. Returns whether the keys changed.
    pub(crate) fn input(&mut self, input: &Routed) -> bool {
        let Some((key, named)) = named(input) else {
            return false;
        };
        let message = self.message.take();
        match std::mem::replace(&mut self.state, State::Browsing) {
            State::Browsing => self.browse(key, message),
            State::Capturing(_) => self.capture(key, named),
            State::Replacing(capture, replace) => self.replacing(key, capture, replace),
            State::ResettingAll(reset) => self.resetting(key, reset),
        }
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

    /// Draws the screen in `area`, below the top row, while it is open.
    /// Returns where it drew the capture prompt and any confirmation, which
    /// a toast keeps clear of (#859).
    pub(crate) fn render(&self, area: Rect, buffer: &mut Buffer) -> Vec<Rect> {
        if !self.open {
            return Vec::new();
        }
        let width = u16::try_from(u32::from(area.width) * 4 / 5).unwrap_or(area.width);
        let inner = usize::from(width.saturating_sub(4));
        let mut lines = vec![self.header(), self.headings(inner)];
        let list = self.list(inner);
        // The rows below the top row, less the borders, the header, the
        // headings and the reason line; the highlighted row at least.
        let visible = usize::from(area.height.saturating_sub(8)).max(1);
        let at = list
            .iter()
            .take_while(|(_, index)| *index != Some(self.highlight))
            .count();
        let skip = (at + 1).saturating_sub(visible);
        let shown: Vec<_> = list.into_iter().skip(skip).take(visible).collect();
        self.page
            .set(shown.iter().filter(|(_, index)| index.is_some()).count());
        lines.extend(shown.into_iter().map(|(line, _)| line));
        lines.push(Line::from(
            truncate(&self.reason(inner), inner).into_owned(),
        ));
        let height = lines.len() + 2;
        let screen = Rect {
            y: area.y + 1,
            height: area.height.saturating_sub(1),
            ..area
        };
        let boxed = screen
            .centered_horizontally(Constraint::Length(width))
            .intersection(Rect {
                height: length(height),
                ..screen
            });
        Clear.render(boxed, buffer);
        Paragraph::new(lines)
            .block(
                Block::bordered()
                    .title(" key bindings ")
                    .padding(Padding::horizontal(1)),
            )
            .render(boxed, buffer);
        let capturing = matches!(self.state, State::Capturing(_));
        let prompt = Rect {
            y: boxed.bottom().saturating_sub(2),
            height: 1,
            ..boxed
        };
        let prompt = capturing.then_some(prompt.intersection(boxed));
        prompt
            .into_iter()
            .chain(self.confirmation(area, buffer))
            .collect()
    }

    /// `Enhanced keys` or `Legacy keys`, and the prefix.
    fn header(&self) -> Line<'static> {
        let keys = ["Legacy keys", "Enhanced keys"][usize::from(self.enhanced)];
        Line::from(format!("{keys}  Prefix {}", self.keymap().prefix()))
    }

    fn headings(&self, inner: usize) -> Line<'static> {
        let widths = widths(inner);
        let cells = ["Command", "Direct", "Prefixed", "Source"];
        Line::from(row(&cells.map(str::to_owned), widths)).style(Style::new().bold())
    }

    /// Each group's bold heading and its commands' rows, with the place in
    /// [`commands`] of each row's command.
    fn list(&self, inner: usize) -> Vec<(Line<'static>, Option<usize>)> {
        let widths = widths(inner);
        let mut lines = Vec::new();
        let mut group = None;
        for (index, command) in commands().into_iter().enumerate() {
            if group != Some(command.group()) {
                group = Some(command.group());
                let heading = Line::from(command.group().name()).style(Style::new().bold());
                lines.push((heading, None));
            }
            let text = row(&self.cells(command), widths);
            let style =
                [Style::new(), Style::new().reversed()][usize::from(index == self.highlight)];
            lines.push((Line::from(Span::styled(text, style)), Some(index)));
        }
        lines
    }

    /// A command's name, its keys in each mode, a marked key with `*`,
    /// and their source.
    fn cells(&self, command: Command) -> [String; 4] {
        let spelled = |mode| {
            let keys = self.keymap().spelled_keys(command, mode);
            let marked = keys.into_iter().map(|(key, text)| {
                let mark = key.is_some_and(|key| !marks(key).is_empty());
                format!("{text}{}", ["", "*"][usize::from(mark)])
            });
            marked.collect::<Vec<_>>().join(", ")
        };
        [
            command.name().to_owned(),
            spelled(KeyMode::Direct),
            spelled(KeyMode::Prefixed),
            self.keymap().source(command).name().to_owned(),
        ]
    }

    /// The line below the list: the capture prompt or its refusal, the
    /// last action's message, or the highlighted command's keys in full
    /// when cut, and why each marked key is marked.
    fn reason(&self, inner: usize) -> String {
        if let State::Capturing(refusal) = &self.state {
            return self.prompt(refusal.as_deref());
        }
        let message = self.message.clone();
        message.unwrap_or_else(|| self.details(inner))
    }

    /// The capture prompt, after the last key's refusal if it was refused.
    fn prompt(&self, refusal: Option<&str>) -> String {
        match refusal {
            Some(refusal) => format!("{refusal}; press another key"),
            None => format!(
                "Press a key for {}; Escape cancels",
                self.highlighted().name()
            ),
        }
    }

    /// The highlighted command's keys in full when cut, why each marked
    /// key is marked, and where take control's key is set.
    fn details(&self, inner: usize) -> String {
        let command = self.highlighted();
        let mut parts: Vec<String> = self.cut(command, inner).into_iter().collect();
        let keys = self.keymap().keys(command);
        let only = keys.len() == 1;
        parts.extend(keys.iter().flat_map(|(key, _)| marked(*key, only)));
        if command == TAKE {
            parts.push("Set client.take_control_key instead".to_owned());
        }
        parts.join("; ")
    }

    /// `command`'s keys in full, when its row cuts them.
    fn cut(&self, command: Command, inner: usize) -> Option<String> {
        let [_, direct, prefixed, _] = self.cells(command);
        let [_, direct_width, prefixed_width, _] = widths(inner);
        let cut = direct.width() > direct_width || prefixed.width() > prefixed_width;
        cut.then(|| format!("Direct: {direct}  Prefixed: {prefixed}"))
    }

    /// The open confirmation, centred over the screen: where it drew it.
    fn confirmation(&self, area: Rect, buffer: &mut Buffer) -> Option<Rect> {
        let (title, question, confirm, focused) = match &self.state {
            State::Replacing(capture, replace) => (
                " Replace key ",
                capture.question().unwrap_or_default(),
                "[ Replace ]",
                *replace,
            ),
            State::ResettingAll(reset) => (
                " Reset all ",
                "Reset every command's keys to their defaults?".to_owned(),
                "[ Reset all ]",
                *reset,
            ),
            _ => return None,
        };
        let width = area.width.saturating_sub(4).min(60);
        let text_width = usize::from(width.saturating_sub(4)).max(1);
        let rows = question.width().div_ceil(text_width) + 3;
        let styles = [Style::new(), Style::new().reversed()];
        let buttons = Line::from(vec![
            Span::styled("[ Cancel ]", styles[usize::from(!focused)]),
            Span::raw("  "),
            Span::styled(confirm, styles[usize::from(focused)]),
        ]);
        let dialog = area.centered(
            Constraint::Length(width),
            Constraint::Length(length(rows + 2)),
        );
        Clear.render(dialog, buffer);
        let lines = vec![Line::from(question), Line::default(), buttons];
        // Wrap::default() does not trim a line's leading whitespace, and
        // none of these lines has any: trimming would change nothing.
        Paragraph::new(lines)
            .wrap(Wrap::default())
            .block(
                Block::bordered()
                    .title(title)
                    .padding(Padding::horizontal(1)),
            )
            .render(dialog, buffer);
        Some(dialog)
    }
}

/// Why `key` is marked, in full; a key that needs the kitty protocol and
/// is its command's `only` key says the palette alone reaches it elsewhere.
fn marked(key: Key, only: bool) -> Vec<String> {
    marks(key)
        .into_iter()
        .map(|mark| {
            let elsewhere = ["", ", so elsewhere only the command palette reaches it"]
                [usize::from(only && mark == Mark::Kitty)];
            format!("{key}: {mark}{elsewhere}")
        })
        .collect()
}

/// The command column as wide as the longest name, the source 9 cells,
/// and Direct and Prefixed sharing the rest of `inner`, a cell apart.
fn widths(inner: usize) -> [usize; 4] {
    let name = Command::all()
        .map(|command| command.name().width())
        .max()
        .unwrap_or_default();
    let rest = inner.saturating_sub(name + SOURCE + 3);
    let direct = rest / 2;
    [name, direct, rest - direct, SOURCE]
}

/// `cells` cut to `widths` with `…`, each padded and a cell apart.
fn row(cells: &[String; 4], widths: [usize; 4]) -> String {
    let cut: Vec<String> = cells
        .iter()
        .zip(widths)
        .map(|(cell, width)| {
            let cell = truncate(cell, width);
            format!("{cell}{}", " ".repeat(width.saturating_sub(cell.width())))
        })
        .collect();
    cut.join(" ")
}

fn length(cells: usize) -> u16 {
    u16::try_from(cells).unwrap_or(u16::MAX)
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
    use climon2_core::{
        keys::{ControlKey, TakeControlKey},
        layout::HomeLayout,
    };

    /// A closed screen over `home`'s bindings with the default prefix.
    pub(crate) fn closed(home: &HomeLayout) -> KeyBindings {
        taking(home, "t")
    }

    /// [`closed`], with `take` the take-control key.
    fn taking(home: &HomeLayout, take: &str) -> KeyBindings {
        let prefix = ControlKey::from_name("Ctrl+]").unwrap();
        let take = TakeControlKey::from_name(take).unwrap();
        let patience = &mut climon2_platform::patience::Patience::default();
        let opened = climon2_monitor::saved::open(home.keybindings(), patience);
        let (bindings, problem) = Bindings::load(opened, prefix, take);
        KeyBindings::new(bindings, problem)
    }

    struct Home {
        _directory: tempfile::TempDir,
        layout: HomeLayout,
    }

    fn home() -> Home {
        let directory = tempfile::tempdir().unwrap();
        let layout = HomeLayout::at(directory.path()).unwrap();
        Home {
            _directory: directory,
            layout,
        }
    }

    fn bytes(bytes: &[u8]) -> Routed {
        Routed::Key(HostKey::Bytes(bytes.to_vec()))
    }

    const UP: Routed = Routed::Key(HostKey::Cursor(b'A'));
    const DOWN: Routed = Routed::Key(HostKey::Cursor(b'B'));
    const ESCAPE: Routed = Routed::Key(HostKey::Escape);
    const ENTER: &[u8] = b"\r";
    const DELETE: &[u8] = b"\x1b[3~";

    /// The lines of the screen drawn on a host `cols` by `rows`, without
    /// the top row.
    fn drawn(screen: &KeyBindings, cols: u16, rows: u16) -> Vec<String> {
        let area = Rect::new(0, 1, cols, rows - 1);
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));
        screen.render(area, &mut buffer);
        (1..rows)
            .map(|y| {
                let line: String = (0..cols).map(|x| buffer[(x, y)].symbol()).collect();
                line.trim_end().to_owned()
            })
            .collect()
    }

    /// Highlights `id`'s row.
    fn highlight(screen: &mut KeyBindings, id: &str) {
        let wanted = Command::by_id(id).unwrap();
        while screen.highlighted() != wanted {
            screen.input(&DOWN);
        }
    }

    fn row_of<'a>(lines: &'a [String], name: &str) -> &'a str {
        lines
            .iter()
            .find(|line| line.starts_with(&format!("│ {name} ")))
            .unwrap_or_else(|| panic!("{name}: {lines:#?}"))
    }

    /// KEY-08: on a legacy host the header says `Legacy keys` and the
    /// prefix as `Ctrl+5`; each row shows a command's name, its keys in
    /// Direct and Prefixed mode, `*` on a marked key, and the source, in
    /// columns: the command as wide as the longest name, the source 9, the
    /// keys sharing the rest; groups under bold headings, the relay
    /// commands under `Links dialog`.
    #[test]
    fn key_08_the_screen_lists_every_command_by_group() {
        let home = home();
        fs_write(
            &home.layout,
            "version = 1\n[bindings]\n\"clipboard.copy\" = [\"Ctrl+Shift+Y\"]\n",
        );
        let mut screen = closed(&home.layout);
        assert!(drawn(&screen, 100, 40).iter().all(String::is_empty));
        screen.open();
        let lines = drawn(&screen, 100, 40);
        // 80 cells wide, centred, one row below the top row.
        assert_eq!(lines[0], "");
        assert_eq!(
            lines[1],
            format!("{:10}┌ key bindings {}┐", "", "─".repeat(64))
        );
        assert_eq!(
            lines[2],
            format!("{:10}│ Legacy keys  Prefix Ctrl+5{:51}│", "", "")
        );
        // 76 cells inside: the longest name 33, the source 9, three gaps,
        // and Direct 15 and Prefixed 16 sharing the rest.
        let (name, direct, prefixed) = (33, 15, 16);
        let row = |cells: [&str; 4]| {
            format!(
                "{:10}│ {:name$} {:direct$} {:prefixed$} {:9} │",
                "", cells[0], cells[1], cells[2], cells[3]
            )
        };
        assert_eq!(lines[3], row(["Command", "Direct", "Prefixed", "Source"]));
        assert_eq!(lines[4], format!("{:10}│ General{:70}│", "", ""));
        assert_eq!(
            lines[5],
            row([
                "Command palette",
                "Ctrl+P, Ctrl+5…",
                "Ctrl+5 then P, …",
                "default"
            ])
        );
        let lines = drawn(&screen, 100, 50);
        let trimmed: Vec<String> = lines.iter().map(|line| line.trim().to_owned()).collect();
        let exit = row_of(&trimmed, "Exit the monitor");
        assert!(exit.ends_with(" default   │"), "{exit}");
        let take = row_of(&trimmed, "Take control");
        assert!(take.contains(" T ") && take.contains("default"), "{take}");
        // Only take control's key comes from a setting.
        let mut set = taking(&home.layout, "Ctrl+T");
        set.open();
        let lines: Vec<String> = drawn(&set, 100, 50);
        let lines: Vec<String> = lines.iter().map(|line| line.trim().to_owned()).collect();
        let take = row_of(&lines, "Take control");
        assert!(
            take.contains("Ctrl+T") && take.contains("settings"),
            "{take}"
        );
        let copy = row_of(&trimmed, "Copy session clipboard");
        assert!(
            copy.contains("Ctrl+Shift+Y* ") && copy.contains("saved"),
            "{copy}"
        );
        let forget = row_of(&trimmed, "Forget relay");
        assert!(
            forget.contains("Delete") && forget.contains("default"),
            "{forget}"
        );
        let headings: Vec<&str> = trimmed
            .iter()
            .map(|line| line.trim_matches('│').trim())
            .filter(|line| ["General", "Sessions", "Annotations", "Links dialog"].contains(line))
            .collect();
        assert_eq!(
            headings,
            ["General", "Sessions", "Annotations", "Links dialog"]
        );
        // The palette's commands sit in their groups: the palette under
        // General, Send next key last under Sessions.
        let at = |name: &str| {
            let row = format!("│ {name} ");
            trimmed
                .iter()
                .position(|line| line.starts_with(&row))
                .unwrap()
        };
        assert!(at("General") < at("Command palette"));
        assert!(at("Command palette") < at("Sessions"));
        assert_eq!(at("Send next key to session") + 1, at("Annotations"));
        let pair = trimmed
            .iter()
            .position(|line| line.starts_with("│ Pair relay"))
            .unwrap();
        assert!(
            trimmed[pair - 1].starts_with("│ Links dialog"),
            "{trimmed:#?}"
        );
        // The heading is bold and the highlighted row reversed.
        let area = Rect::new(0, 1, 100, 39);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
        screen.render(area, &mut buffer);
        let style = |x, y| buffer[(x, y)].style();
        assert!(
            style(12, 5)
                .add_modifier
                .contains(ratatui::style::Modifier::BOLD)
        );
        assert!(
            style(12, 6)
                .add_modifier
                .contains(ratatui::style::Modifier::REVERSED)
        );
        screen.enhance(true);
        assert!(drawn(&screen, 100, 40)[2].contains("Enhanced keys  Prefix Ctrl+5"));
    }

    fn fs_write(home: &HomeLayout, text: &str) {
        std::fs::write(home.keybindings(), text).unwrap();
    }

    /// The line below the list.
    fn reason(screen: &KeyBindings, cols: u16, rows: u16) -> String {
        let lines = drawn(screen, cols, rows);
        let last = lines.iter().rposition(|line| line.contains('└')).unwrap();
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
            reason(&screen, 200, 20),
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
            Command::by_id("clipboard.copy").unwrap()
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
        let wide = reason(&screen, 200, 20);
        assert_eq!(
            wide,
            "Ctrl+W: This key may not reach the web monitor; \
             Alt+Q: May not work on macOS unless Option sends Alt"
        );
        assert!(!screen.input(&ESCAPE), "closing changes no key");
        assert!(!screen.is_open());
    }

    /// KEY-08: only a command's one key that needs the kitty protocol says
    /// the palette alone reaches the command elsewhere: a lone key marked
    /// for another reason, or a kitty key beside another key, does not.
    #[test]
    fn key_08_only_a_lone_kitty_key_says_the_palette_alone_reaches_it() {
        let home = home();
        fs_write(
            &home.layout,
            "version = 1\n[bindings]\n\"clipboard.copy\" = [\"Ctrl+Shift+Y\", \"Ctrl+G\"]\n\
             \"exit\" = [\"Ctrl+W\"]\n",
        );
        let mut screen = closed(&home.layout);
        screen.open();
        highlight(&mut screen, "clipboard.copy");
        assert_eq!(
            reason(&screen, 200, 20),
            "Ctrl+Shift+Y: Needs the kitty keyboard protocol"
        );
        screen.highlight = 0;
        highlight(&mut screen, "exit");
        assert_eq!(
            reason(&screen, 200, 20),
            "Ctrl+W: This key may not reach the web monitor"
        );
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
        assert_eq!(
            text(),
            "version = 1\n\n[bindings]\npalette = [\"Ctrl+P\"]\n"
        );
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
        assert_eq!(screen.keymap().keys(palette).len(), 2);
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
        assert_eq!(shown, ["J", "Ctrl+Shift+S"]);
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
        assert_eq!(shown, ["J", "Alt+Right"]);
        screen.input(&bytes(ENTER));
        assert!(screen.input(&bytes(b"U")));
        let shown: Vec<String> = screen
            .keymap()
            .keys(jump)
            .iter()
            .map(|(key, _)| key.to_string())
            .collect();
        assert_eq!(shown, ["J", "Shift+U"]);
        assert_eq!(
            screen.keymap().spelled(jump, KeyMode::Direct),
            ["Ctrl+5 then J", "Ctrl+5 then Shift+U"]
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
        assert_eq!(screen.keymap().keys(palette).len(), 1);
    }

    /// SET-08 (#975): `R` on a command whose entry is ignored, its keys the
    /// defaults already, removes the entry, and so does `Shift+R`; neither
    /// has anything to say, and the next start has no problem to show.
    #[test]
    fn set08_an_ignored_entry_can_be_reset() {
        let one: &[&[u8]] = &[b"r"];
        let all: &[&[u8]] = &[b"R", b"\t", ENTER];
        for resetting in [one, all] {
            let home = home();
            fs_write(
                &home.layout,
                "version = 1\n[bindings]\npalette = \"F13\"\n\"some.later\" = \"F13\"\n",
            );
            let mut screen = closed(&home.layout);
            screen.open();
            assert!(reason(&screen, 200, 40).starts_with("Saved key bindings: palette: "));
            for key in resetting {
                screen.input(&bytes(key));
            }
            assert_eq!(reason(&screen, 200, 40), "");
            assert_eq!(
                std::fs::read_to_string(home.layout.keybindings()).unwrap(),
                "version = 1\n[bindings]\n\"some.later\" = \"F13\"\n"
            );
            let mut again = closed(&home.layout);
            again.open();
            assert_eq!(reason(&again, 200, 40), "");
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

    /// KEY-08: on a short host the list shows the highlighted row, and the
    /// screen draws nothing below the area it is given.
    #[test]
    fn key_08_a_short_host_shows_the_highlighted_row_within_its_area() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        highlight(&mut screen, "exit");
        let lines = drawn(&screen, 100, 8);
        let rows: Vec<&String> = lines.iter().filter(|line| line.contains("│ ")).collect();
        assert!(
            rows.iter().any(|line| line.contains("Exit the monitor")),
            "{lines:#?}"
        );
        // PageUp moves by the one row shown.
        screen.input(&Routed::Key(HostKey::Bytes(b"\x1b[5~".to_vec())));
        assert_eq!(screen.highlighted(), before("exit"));
        let area = Rect::new(0, 1, 100, 4);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 10));
        screen.render(area, &mut buffer);
        let blank = |y| (0..100).all(|x| buffer[(x, y)].symbol() == " ");
        assert!(!blank(4), "the box's last row is the area's");
        assert!((5..10).all(blank), "nothing below the area");
    }

    /// The command before `id` in the screen's order.
    fn before(id: &str) -> Command {
        let all = commands();
        let at = all.iter().position(|each| each.id() == id).unwrap();
        all[at - 1]
    }

    /// KEY-08: a row's keys are cut only when they are wider than their
    /// column, and then shown in full on the reason line.
    #[test]
    fn key_08_keys_are_shown_in_full_only_when_cut() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        highlight(&mut screen, "attention.jump");
        // 94 columns: Direct and Prefixed are 13 cells each, as wide as
        // `Ctrl+5 then J`.
        assert_eq!(reason(&screen, 94, 40), "");
        // 93 columns: Direct is 12 cells, Prefixed still 13.
        assert_eq!(
            reason(&screen, 93, 40),
            "Direct: Ctrl+5 then J  Prefixed: Ctrl+5 then J"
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
        assert_eq!(screen.keymap().keys(palette).len(), 2);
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
        // Ctrl+U, which a legacy host sends as it sends Ctrl+Shift+U.
        assert!(screen.input(&bytes(b"\x15")));
        assert!(reason(&screen, 200, 40).starts_with("Could not save key bindings: "));
    }

    /// The text drawn in `rect` of `buffer`, row by row.
    fn within(buffer: &Buffer, rect: Rect) -> Vec<String> {
        (rect.top()..rect.bottom())
            .map(|y| {
                (rect.left()..rect.right())
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect()
    }

    /// KEY-09 and #859: while capturing, the screen says where it drew
    /// the prompt, its one row, for a toast to keep clear of; with a
    /// confirmation open, where the dialog is.
    #[test]
    fn key_09_the_screen_says_where_the_prompt_and_a_confirmation_are() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        highlight(&mut screen, "attention.jump");
        screen.input(&bytes(ENTER));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
        let drawn = screen.render(Rect::new(0, 1, 100, 39), &mut buffer);
        let [prompt] = drawn[..] else {
            panic!("{drawn:?}")
        };
        let rows = within(&buffer, prompt);
        assert_eq!(rows.len(), 1, "{rows:#?}");
        assert!(rows[0].contains("Press a key for Jump"), "{rows:#?}");
        screen.input(&bytes(b"\x19"));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
        let drawn = screen.render(Rect::new(0, 1, 100, 39), &mut buffer);
        let [dialog] = drawn[..] else {
            panic!("{drawn:?}")
        };
        let rows = within(&buffer, dialog);
        assert!(rows[0].starts_with("┌ Replace key "), "{rows:#?}");
        assert!(rows[rows.len() - 1].starts_with('└'), "{rows:#?}");
    }

    /// KEY-08: on a host too narrow for a confirmation's text, the dialog
    /// is still drawn, within the host.
    #[test]
    fn key_08_a_confirmation_on_a_narrow_host_still_draws() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        screen.input(&bytes(DELETE));
        screen.input(&bytes(b"R"));
        let area = Rect::new(0, 1, 8, 11);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 12));
        let drawn = screen.render(area, &mut buffer);
        let [dialog] = drawn[..] else {
            panic!("{drawn:?}")
        };
        assert_eq!(dialog.intersection(area), dialog);
        let rows = within(&buffer, dialog);
        assert!(rows[0].starts_with('┌'), "{rows:#?}");
    }
}
