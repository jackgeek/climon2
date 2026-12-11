//! The modal key introduction (selector document, "Key introduction and
//! help"): every command the registry gives a key, with its keys spelled
//! for the key mode (#851), the selector's own keys (owner decision on
//! #113), the **Don't show again** checkbox showing the saved choice, and
//! the Continue action that Enter takes. It opens at startup or on the key
//! bindings command, prefix `?`, until the key bindings screen replaces it
//! (#853). Until the first-run toast replaces it (#859), **Don't show
//! again** is saved as `first_run_hint_shown` in the preferences file,
//! which it holds.
use crate::{
    links,
    preferences::{Choice, Preferences, Switch},
    router::Key,
    selector,
};
use climon2_core::keys::ControlKey;
use climon2_monitor::command::{Command, KeyMode, Keymap, Scope};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Rect},
    text::Line,
    widgets::{Block, Clear, Padding, Paragraph, Widget},
};

/// The key introduction, open or closed, and the choice it shows.
pub(crate) struct KeyIntroduction {
    prefix: ControlKey,
    keymap: Keymap,
    preferences: Preferences,
    open: bool,
}

impl KeyIntroduction {
    /// At startup the key introduction opens only when key hints are on and
    /// **Don't show again** is not saved.
    pub(crate) fn new(
        prefix: ControlKey,
        keymap: Keymap,
        preferences: Preferences,
        hints: bool,
    ) -> Self {
        let open = hints && !preferences.choices().first_run_hint_shown;
        Self {
            prefix,
            keymap,
            preferences,
            open,
        }
    }

    /// The keys it lists from now on (#853).
    pub(crate) fn rebind(&mut self, keymap: Keymap) {
        self.keymap = keymap;
    }

    /// Opens it; prefix+? opens the key bindings screen instead (#853).
    #[cfg(test)]
    /// Prefix+?, even with key hints off or **Don't show again** saved; while
    /// the key introduction is open it changes nothing.
    pub(crate) fn open(&mut self) {
        self.open = true;
    }

    /// Prefix+j closes it (#114), as it closes every overlay.
    pub(crate) fn close(&mut self) {
        self.open = false;
    }

    /// Whether it is open, owning typed keys.
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// A typed key while the key introduction is open, the only time the
    /// monitor gives it one: Enter continues, a bare Escape (never the
    /// prefix's) closes, and Space reverses the saved choice.
    pub(crate) fn key(&mut self, key: &Key) {
        match key {
            Key::Escape => self.open = false,
            Key::Bytes(bytes) if bytes == b"\r" => self.open = false,
            Key::Bytes(bytes) if bytes == b" " => {
                let shown = self.preferences.choices().first_run_hint_shown;
                self.preferences
                    .choose(Choice::Switch(Switch::FirstRunHintShown, !shown));
            }
            _ => {}
        }
    }

    /// Why the saved choices are unknown, or one was not saved, if so.
    pub(crate) fn problem(&self) -> Option<&str> {
        self.preferences.problem()
    }

    /// The saved preferences, which the key introduction holds until the
    /// redesign gives them their own home.
    pub(crate) fn preferences(&self) -> &Preferences {
        &self.preferences
    }

    /// Saves `choice` in the preferences it holds.
    pub(crate) fn choose(&mut self, choice: Choice) {
        self.preferences.choose(choice);
    }

    /// Draws the dialog centred in `area`, over whatever `buffer` holds there,
    /// while the key introduction is open, its keys spelled for `mode`.
    pub(crate) fn render(&self, area: Rect, buffer: &mut Buffer, mode: KeyMode) {
        if !self.open {
            return;
        }
        let lines = fitted(self.lines(mode), usize::from(area.height));
        // Each side has a border and a column of space.
        let width = lines.iter().map(Line::width).max().unwrap_or_default() + 4;
        let height = lines.len() + 2;
        let dialog = area.centered(length(width), length(height));
        Clear.render(dialog, buffer);
        Paragraph::new(lines)
            .block(
                Block::bordered()
                    .title(" Keys ")
                    .padding(Padding::horizontal(1)),
            )
            .render(dialog, buffer);
    }

    /// Each command with a key that acts everywhere, in the registry's
    /// order, then the take-control key, then the elements' own keys.
    fn lines(&self, mode: KeyMode) -> Vec<Line<'static>> {
        let prefix = self.prefix;
        let mut lines: Vec<_> = Command::all()
            .filter(|command| command.scope() == Scope::Everywhere)
            .filter(|command| crate::keys::offered(*command))
            .filter(|command| *command != PALETTE)
            .filter(|command| !self.keymap.keys(*command).is_empty())
            .map(|command| {
                let keys = self.keymap.spelled(command, mode).join(", ");
                Line::from(format!("{keys}  {}", command.name()))
            })
            .collect();
        let take = Command::all().find(|command| command.scope() == Scope::Placeholder);
        lines.extend(take.map(|take| {
            let keys = self.keymap.spelled(take, mode).join(", ");
            Line::from(format!("{keys}  {}", take.name()))
        }));
        lines.push(Line::default());
        lines.extend(selector::help(prefix).into_iter().map(Line::from));
        lines.push(Line::default());
        lines.extend(links::help(prefix).into_iter().map(Line::from));
        let mark = if self.preferences.choices().first_run_hint_shown {
            'x'
        } else {
            ' '
        };
        lines.push(Line::default());
        lines.push(Line::from(format!("[{mark}] Don't show again (Space)")));
        lines.extend(
            self.preferences
                .problem()
                .map(|problem| Line::from(problem.to_owned())),
        );
        lines.push(Line::default());
        lines.push(Line::from("Continue (Enter)"));
        lines
    }
}

/// The command palette, which the introduction leaves out: its rows are
/// already the most a 29-row host shows, and the key bindings screen that
/// replaces it (#853) lists every command.
const PALETTE: Command = Command::Consumer(climon2_monitor::command::ConsumerCommand::Palette);

/// `lines` as they fit `room` rows with the dialog's border: the blank
/// separators go when the lines would not otherwise fit.
fn fitted(lines: Vec<Line<'static>>, room: usize) -> Vec<Line<'static>> {
    if lines.len() + 2 <= room {
        return lines;
    }
    lines.into_iter().filter(|line| line.width() > 0).collect()
}

fn length(cells: usize) -> Constraint {
    Constraint::Length(u16::try_from(cells).unwrap_or(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> ControlKey {
        ControlKey::from_name(name).unwrap()
    }

    fn keymap(take_control: &str) -> Keymap {
        let take = climon2_core::keys::TakeControlKey::from_name(take_control).unwrap();
        let settings = climon2_core::config::tui::KeySettings::default();
        Keymap::new(key("Ctrl+]"), take, &settings)
    }

    fn introduction(take_control: &str) -> KeyIntroduction {
        let home = tempfile::tempdir().unwrap();
        let layout = climon2_core::layout::HomeLayout::at(home.path()).unwrap();
        let preferences = Preferences::read(&layout);
        KeyIntroduction::new(key("Ctrl+]"), keymap(take_control), preferences, true)
    }

    /// HLP-01: Enter and a bare Escape close the key introduction, Space
    /// reverses Don't show again and saves it, and any other key does
    /// nothing.
    #[test]
    fn enter_and_escape_close_and_space_reverses_the_saved_choice() {
        let home = tempfile::tempdir().unwrap();
        let layout = climon2_core::layout::HomeLayout::at(home.path()).unwrap();
        let mut introduction =
            KeyIntroduction::new(key("Ctrl+]"), keymap("t"), Preferences::read(&layout), true);
        let shown = |introduction: &KeyIntroduction| {
            introduction.preferences().choices().first_run_hint_shown
        };
        for (typed, open, checked) in [
            (Key::Bytes(b"x".to_vec()), true, false),
            (Key::Cursor(b'A'), true, false),
            (Key::Bytes(b" ".to_vec()), true, true),
            (Key::Bytes(b" ".to_vec()), true, false),
            (Key::Bytes(b" ".to_vec()), true, true),
            (Key::Bytes(b"\r".to_vec()), false, true),
        ] {
            introduction.key(&typed);
            assert_eq!(
                (introduction.is_open(), shown(&introduction)),
                (open, checked)
            );
        }
        introduction.open();
        introduction.key(&Key::Escape);
        assert!(!introduction.is_open());
        let saved = Preferences::read(&layout);
        assert!(saved.choices().first_run_hint_shown);
        assert_eq!(saved.problem(), None);
    }

    fn text(lines: &[Line<'_>]) -> Vec<String> {
        lines.iter().map(ToString::to_string).collect()
    }

    /// Help lists everything (owner decision on #113; #851): each command
    /// this interface offers with a key that acts everywhere, but the
    /// palette (#852), in the
    /// registry's order, its keys spelled for the key mode, then the
    /// take-control key, then the session list's and the links dialog's
    /// keys.
    #[test]
    fn help_lists_the_commands_keys_for_the_mode_then_the_take_control_key() {
        let shown = text(&introduction("Ctrl+T").lines(KeyMode::Direct));
        assert_eq!(
            shown[..12],
            [
                "Ctrl+5 then 1  Direct keys mode",
                "Ctrl+5 then 2  Prefixed keys mode",
                "Ctrl+S  Open sessions drawer",
                "Ctrl+G, Ctrl+5 then G  Open sessions list",
                "Alt+Down, Ctrl+5 then Down  Next session",
                "Alt+Up, Ctrl+5 then Up  Previous session",
                "Ctrl+5 then J  Jump to session needing attention",
                "Ctrl+Y  Copy session clipboard",
                "Ctrl+5 then K  Delete session",
                "Ctrl+5 then H  Hide all drawers",
                "Ctrl+5 then ?  Key bindings",
                "Ctrl+5 then L  Monitor links",
            ]
        );
        assert_eq!(shown[12], "Ctrl+5 then X  Exit the monitor");
        assert_eq!(shown[13], "Ctrl+T  Take control");
        assert_eq!(shown[14], "");
        let links = shown.iter().position(|line| line == "In the links dialog:");
        let at = links.unwrap();
        assert_eq!(shown[at + 1], "p Pair  d Disconnect  r Reconnect");
        assert!(shown[at + 2].starts_with("e Edit  Del"));
        assert!(shown[at + 2].ends_with("Forget  Esc Close"));
        let prefixed = text(&introduction("t").lines(KeyMode::Prefixed));
        assert_eq!(prefixed[7], "Ctrl+5 then Ctrl+Y  Copy session clipboard");
        assert_eq!(prefixed[13], "T  Take control");
    }

    /// The dialog keeps its last lines on a short terminal by dropping its
    /// blank separators, and only then.
    #[test]
    fn a_short_terminal_drops_the_blank_lines_and_a_tall_one_keeps_them() {
        let lines = introduction("t").lines(KeyMode::Direct);
        let rows = lines.len() + 2;
        let blanks = lines.iter().filter(|line| line.width() == 0).count();
        assert_eq!(fitted(lines.clone(), rows).len(), lines.len());
        assert_eq!(fitted(lines.clone(), rows - 1).len(), lines.len() - blanks);
        assert_eq!(fitted(lines.clone(), 0).len(), lines.len() - blanks);
    }

    /// Only blank lines go: a line one cell wide stays.
    #[test]
    fn a_short_terminal_keeps_a_line_one_cell_wide() {
        let lines = vec![Line::from("x"), Line::default()];
        assert_eq!(fitted(lines, 0), [Line::from("x")]);
    }
}
