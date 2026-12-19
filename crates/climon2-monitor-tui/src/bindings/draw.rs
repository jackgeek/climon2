//! Drawing the key bindings screen (#853; keys.md, "Key bindings
//! screen"): the header, every command under its group with its keys in
//! Direct and Prefixed mode and their source in columns, the line below
//! the list, and a confirmation centred over the screen.
use super::*;

impl KeyBindings {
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

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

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
