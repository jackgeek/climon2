//! Drawing the key bindings screen (#853; keys.md, "Key bindings
//! screen"): the header, every command under its group with its keys in
//! Direct and Prefixed mode and their source in columns, the line below
//! the list, and a confirmation centred over the screen.
use super::*;
use crate::dialog::{self, Look, cells};

/// The most cells across: the screen, and a confirmation over it.
const WIDEST: u16 = 96;
const ASKING: u16 = 60;

/// What the drawn screen tells the frame: where it is, or the confirmation
/// over it, which a click outside closes; and the capture prompt and any
/// confirmation, which a toast keeps clear of (#859).
#[derive(Debug, Default)]
pub(crate) struct Drawn {
    pub(crate) area: Option<Rect>,
    pub(crate) clear: Vec<Rect>,
}

impl KeyBindings {
    /// Draws the screen as every dialog is drawn, in `under`, the host
    /// below the band, while it is open: at most 80% of the host's height.
    pub(crate) fn render(&self, under: Rect, look: Look, buffer: &mut Buffer) -> Drawn {
        if !self.open {
            return Drawn::default();
        }
        let width = dialog::across(under.width, WIDEST);
        let most = u32::from(under.bottom()) * 4 / 5;
        let tallest = dialog::tallest(under, u16::try_from(most).unwrap_or(u16::MAX));
        let framed = dialog::frame_rows(true, look.lined);
        let whole = Rect::new(0, 0, width, tallest);
        let inner = usize::from(dialog::inside(whole, true, look.lined).text.width);
        let mut lines = vec![self.header(), self.headings(inner)];
        let list = self.list(inner);
        // The rows less the line or heading, the header, the headings and
        // the reason line; the highlighted row at least.
        let visible = usize::from(tallest.saturating_sub(framed + 3)).max(1);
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
        let height = cells(lines.len()).saturating_add(framed).min(tallest);
        let boxed = dialog::centred(under, (width, height));
        let content = look.draw(boxed, "key bindings", buffer);
        Paragraph::new(lines).render(content.text, buffer);
        let capturing = matches!(self.state, State::Capturing(_));
        let prompt = capturing.then(|| last_row(content.across));
        let asked = self.confirmation(under, look, buffer);
        Drawn {
            area: asked.or(Some(boxed)),
            clear: prompt.into_iter().chain(asked).collect(),
        }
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
    pub(super) fn details(&self, inner: usize) -> String {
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
    fn confirmation(&self, under: Rect, look: Look, buffer: &mut Buffer) -> Option<Rect> {
        let (title, question, confirm, focused) = match &self.state {
            State::Replacing(capture, replace) => (
                "Replace key",
                capture.question().unwrap_or_default(),
                "[ Replace ]",
                *replace,
            ),
            State::ResettingAll(reset) => (
                "Reset all",
                "Reset every command's keys to their defaults?".to_owned(),
                "[ Reset all ]",
                *reset,
            ),
            _ => return None,
        };
        let width = dialog::across(under.width, ASKING);
        let whole = Rect::new(0, 0, width, under.height);
        let text = dialog::inside(whole, true, look.lined).text.width;
        // The question, wrapped, an empty line and the buttons.
        let rows = question.width().div_ceil(usize::from(text).max(1)) + 3;
        let styles = [Style::new(), Style::new().reversed()];
        let buttons = Line::from(vec![
            Span::styled("[ Cancel ]", styles[usize::from(!focused)]),
            Span::raw("  "),
            Span::styled(confirm, styles[usize::from(focused)]),
        ]);
        let height = cells(rows).saturating_add(dialog::frame_rows(true, look.lined));
        let boxed = dialog::centred(under, (width, height));
        let content = look.ask(boxed, title, buffer);
        let lines = vec![Line::from(question), Line::default(), buttons];
        // Wrap::default() does not trim a line's leading whitespace, and
        // none of these lines has any: trimming would change nothing.
        Paragraph::new(lines)
            .wrap(Wrap::default())
            .render(content.text, buffer);
        Some(boxed)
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

/// The last row of `area`, if it has one.
fn last_row(area: Rect) -> Rect {
    let height = area.height.min(1);
    Rect {
        y: area.bottom() - height,
        height,
        ..area
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use crate::dialog::tests::BARE;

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
        // 96 cells by 32 rows, 80% of 40, centred.
        assert!(lines[..3].iter().all(String::is_empty), "{lines:#?}");
        let title = format!("{:2}╭─ key bindings {}╮", "", "─".repeat(79));
        assert_eq!(lines[3], title);
        let edge = format!("{:2}╰{}╯", "", "─".repeat(94));
        assert_eq!(lines[34], edge);
        assert_eq!(
            lines[4],
            format!("{:2}│ Legacy keys  Prefix Ctrl+5{:67}│", "", "")
        );
        // 92 cells inside: the longest name 33, the source 9, three gaps,
        // and Direct 23 and Prefixed 24 sharing the rest.
        let (name, direct, prefixed) = (33, 23, 24);
        let row = |cells: [&str; 4]| {
            format!(
                "{:2}│ {:name$} {:direct$} {:prefixed$} {:9} │",
                "", cells[0], cells[1], cells[2], cells[3]
            )
        };
        assert_eq!(lines[5], row(["Command", "Direct", "Prefixed", "Source"]));
        assert_eq!(lines[6], format!("{:2}│ General{:86}│", "", ""));
        assert_eq!(
            lines[7],
            row(["Command palette", "Ctrl+P", "Ctrl+5 then Ctrl+P", "default"])
        );
        let next = row([
            "Next session",
            "Alt+Down, Ctrl+5 then …",
            "Ctrl+5 then Alt+Down, C…",
            "default",
        ]);
        assert!(lines.contains(&next), "{lines:#?}");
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
        screen.render(area, LINED, &mut buffer);
        let style = |x, y| buffer[(x, y)].style();
        assert!(
            style(4, 7)
                .add_modifier
                .contains(ratatui::style::Modifier::BOLD)
        );
        assert!(
            style(4, 8)
                .add_modifier
                .contains(ratatui::style::Modifier::REVERSED)
        );
        screen.enhance(true);
        assert!(drawn(&screen, 100, 40)[4].contains("Enhanced keys  Prefix Ctrl+5"));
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
            screen.details(200),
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
        let lines = drawn(&screen, 100, 7);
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
        screen.render(area, LINED, &mut buffer);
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
        highlight(&mut screen, "exit");
        // 77 columns: Direct and Prefixed are 13 cells each, as wide as
        // `Ctrl+5 then X`.
        assert_eq!(reason(&screen, 77, 40), "");
        // 76 columns: Direct is 12 cells, Prefixed still 13.
        assert_eq!(
            reason(&screen, 76, 40),
            "Direct: Ctrl+5 then X  Prefixed: Ctrl+5 then X"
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
        let drawn = screen.render(Rect::new(0, 1, 100, 39), LINED, &mut buffer);
        let [prompt] = drawn.clear[..] else {
            panic!("{drawn:?}")
        };
        assert_eq!(drawn.area, Some(Rect::new(2, 4, 96, 32)), "the screen");
        let rows = within(&buffer, prompt);
        assert_eq!(rows.len(), 1, "{rows:#?}");
        assert!(rows[0].contains("Press a key for Jump"), "{rows:#?}");
        screen.input(&bytes(b"\x19"));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
        let drawn = screen.render(Rect::new(0, 1, 100, 39), LINED, &mut buffer);
        let [dialog] = drawn.clear[..] else {
            panic!("{drawn:?}")
        };
        assert_eq!(drawn.area, Some(dialog));
        let rows = within(&buffer, dialog);
        assert!(rows[0].starts_with("╭─ Replace key "), "{rows:#?}");
        assert!(rows[rows.len() - 1].starts_with('╰'), "{rows:#?}");
    }

    /// KEY-08 and CHR-11 (pure supplement): a confirmation takes a heading's
    /// row with chrome off, where its line takes two with chrome on.
    #[test]
    fn key_08_a_confirmation_with_chrome_off_has_a_heading_row() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        screen.input(&bytes(b"R"));
        let area = Rect::new(0, 1, 100, 39);
        let height = |look| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
            screen.render(area, look, &mut buffer).clear[0].height
        };
        assert_eq!((height(BARE), height(LINED)), (5, 6));
    }

    /// KEY-08: on a host too narrow for a confirmation's text, or for any,
    /// the dialog is still drawn, within the host.
    #[test]
    fn key_08_a_confirmation_on_a_narrow_host_still_draws() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        screen.input(&bytes(DELETE));
        screen.input(&bytes(b"R"));
        for cols in [8, 4] {
            let area = Rect::new(0, 1, cols, 11);
            let mut buffer = Buffer::empty(Rect::new(0, 0, cols, 12));
            let drawn = screen.render(area, LINED, &mut buffer);
            let [dialog] = drawn.clear[..] else {
                panic!("{drawn:?}")
            };
            assert_eq!(dialog.intersection(area), dialog);
            let rows = within(&buffer, dialog);
            assert!(rows[0].starts_with('╭'), "{rows:#?}");
        }
    }
}
