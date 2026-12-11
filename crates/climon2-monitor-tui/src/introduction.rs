//! The modal key introduction (selector document, "Key introduction and
//! help"): the configured prefix followed by each prefix action's key, the
//! selector's own keys (owner decision on #113), the **Don't show again**
//! checkbox showing the saved choice, and the Continue
//! action that Enter takes. It opens at startup or on prefix+?. Until the
//! first-run toast replaces it (#859), **Don't show again** is saved as
//! `first_run_hint_shown` in the preferences file, which it holds.
use crate::{
    keys::BINDINGS,
    links,
    preferences::{Choice, Preferences, Switch},
    router::Key,
    selector,
};
use climon2_core::keys::ControlKey;
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Rect},
    text::Line,
    widgets::{Block, Clear, Padding, Paragraph, Widget},
};

/// The key introduction, open or closed, and the choice it shows.
pub(crate) struct KeyIntroduction {
    prefix: ControlKey,
    take_control: Option<ControlKey>,
    preferences: Preferences,
    open: bool,
}

impl KeyIntroduction {
    /// At startup the key introduction opens only when key hints are on and
    /// **Don't show again** is not saved.
    pub(crate) fn new(
        prefix: ControlKey,
        take_control: Option<ControlKey>,
        preferences: Preferences,
        hints: bool,
    ) -> Self {
        let open = hints && !preferences.choices().first_run_hint_shown;
        Self {
            prefix,
            take_control,
            preferences,
            open,
        }
    }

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

    /// Draws the dialog centred in `area`, over whatever `buffer` holds there,
    /// while the key introduction is open.
    pub(crate) fn render(&self, area: Rect, buffer: &mut Buffer) {
        if !self.open {
            return;
        }
        let lines = fitted(self.lines(), usize::from(area.height));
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

    fn lines(&self) -> Vec<Line<'static>> {
        let prefix = self.prefix;
        let mut lines: Vec<_> = BINDINGS
            .iter()
            .map(|binding| {
                let key = char::from(binding.key);
                Line::from(format!("{prefix} then {key}  {}", binding.label))
            })
            .collect();
        lines.extend(
            self.take_control
                .map(|key| Line::from(format!("{key}  Take control of the session"))),
        );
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

    fn introduction(take_control: Option<ControlKey>) -> KeyIntroduction {
        let home = tempfile::tempdir().unwrap();
        let layout = climon2_core::layout::HomeLayout::at(home.path()).unwrap();
        let preferences = Preferences::read(&layout);
        KeyIntroduction::new(key("Ctrl+]"), take_control, preferences, true)
    }

    /// HLP-01: Enter and a bare Escape close the key introduction, Space
    /// reverses Don't show again and saves it, and any other key does
    /// nothing.
    #[test]
    fn enter_and_escape_close_and_space_reverses_the_saved_choice() {
        let home = tempfile::tempdir().unwrap();
        let layout = climon2_core::layout::HomeLayout::at(home.path()).unwrap();
        let mut introduction =
            KeyIntroduction::new(key("Ctrl+]"), None, Preferences::read(&layout), true);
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

    /// Help lists everything (owner decision on #113): the take-control
    /// key, when one is set, right after the prefix actions, and the links
    /// dialog's keys after the session list's.
    #[test]
    fn help_lists_the_take_control_key_and_the_links_dialogs_keys() {
        let shown = text(&introduction(Some(key("Ctrl+T"))).lines());
        assert_eq!(shown[5], "Ctrl+] then ?  Show this dialog");
        assert_eq!(shown[6], "Ctrl+T  Take control of the session");
        assert_eq!(shown[7], "");
        let links = shown.iter().position(|line| line == "In the links dialog:");
        let at = links.unwrap();
        assert_eq!(shown[at + 1], "p Pair  d Disconnect  r Reconnect");
        assert!(shown[at + 2].starts_with("e Edit  Del"));
        assert!(shown[at + 2].ends_with("Forget  Esc Close"));
        let without = text(&introduction(None).lines());
        assert_eq!(without[6], "");
        assert!(!without.iter().any(|line| line.contains("Take control")));
    }

    /// The dialog keeps its last lines on a short terminal by dropping its
    /// blank separators, and only then.
    #[test]
    fn a_short_terminal_drops_the_blank_lines_and_a_tall_one_keeps_them() {
        let lines = introduction(Some(key("Ctrl+T"))).lines();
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
