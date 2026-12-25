//! Drawing the key bindings screen (#853, #1501; keys.md, "Key bindings
//! screen"): the search, the columns' headings, every command it lists under
//! its group with its keys in Direct and Prefixed mode and their source, the
//! line below the list and the buttons, and a confirmation centred over the
//! screen. The box is as high as the whole list needs, so the search stays
//! put while it filters.
use super::*;
use crate::{
    annotations::wrap,
    dialog::{self, cells},
    field,
    highlight::lit,
    paint::HostCursor,
    scroll_bar::Scrolled,
    theme::Theme,
};

/// The most cells across: the screen, and a confirmation's question.
const WIDEST: u16 = 96;
const ASKING: usize = 56;
/// What the empty search shows after its cursor.
const PLACEHOLDER: &str = "Search commands";

/// What the screen is drawn with.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub(crate) theme: Theme,
    /// A group's heading ([`crate::theme::Colours::heading`]).
    pub(crate) heading: Style,
    /// How every dialog is drawn.
    pub(crate) dialog: dialog::Look,
}

/// What the drawn screen tells the frame: where it is, or the confirmation
/// over it, which a click outside closes; the capture prompt and any
/// confirmation, which a toast keeps clear of (#859); and the search's
/// cursor, while it has the keys.
#[derive(Debug, Default)]
pub(crate) struct Drawn {
    pub(crate) area: Option<Rect>,
    pub(crate) clear: Vec<Rect>,
    pub(crate) cursor: Option<HostCursor>,
}

/// The screen's parts, from the top; the list takes the rows the others
/// leave.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Part {
    Search,
    Rule,
    Headings,
    List,
    Reason,
    Buttons,
}

const PARTS: [Part; 6] = [
    Part::Search,
    Part::Rule,
    Part::Headings,
    Part::List,
    Part::Reason,
    Part::Buttons,
];

/// The parts in the order a host too short for them all keeps them, after
/// the one that has the keys.
const KEPT: [Part; 6] = [
    Part::List,
    Part::Search,
    Part::Reason,
    Part::Buttons,
    Part::Headings,
    Part::Rule,
];

/// Where each of [`PARTS`] is in `text`, `first` kept before any other; one
/// there is no row for has no height.
fn placed(text: Rect, first: Part) -> [Rect; 6] {
    let mut kept = KEPT.to_vec();
    kept.sort_by_key(|part| *part != first);
    kept.truncate(text.height.into());
    let spare = text.height.saturating_sub(cells(PARTS.len()));
    let mut y = text.y;
    PARTS.map(|part| {
        let row = u16::from(kept.contains(&part));
        let height = row + [0, spare][usize::from(part == Part::List)];
        let area = Rect { y, height, ..text };
        y = area.bottom();
        area
    })
}

/// A row of the list.
enum Row {
    Heading(Group),
    /// A command, and its place among those listed.
    Command(Ranked, usize),
}

impl KeyBindings {
    /// Draws the screen as every dialog is drawn, in `under`, the host
    /// below the band, while it is open: at most 80% of the host's height.
    pub(crate) fn render(&self, look: Look, under: Rect, buffer: &mut Buffer) -> Drawn {
        self.foot.hide();
        if !self.open {
            return Drawn::default();
        }
        let boxed = boxed(under, look.dialog.lined);
        let content = look.dialog.draw(boxed, &self.title(), buffer);
        let areas = placed(content.text, self.first());
        let [search, rule, headings, list, reason, buttons] = areas;
        let cursor = self.search_line(search, buffer);
        for row in rule.rows() {
            look.dialog.rule(boxed, row.y, buffer);
        }
        let inner = usize::from(content.text.width);
        let columns = COLUMNS.map(str::to_owned);
        let heading = Line::from(row(&columns, widths(inner))).style(Style::new().bold());
        line(&heading, headings, buffer);
        self.list(look, list, buffer);
        let said = truncate(&self.reason(inner), inner).into_owned();
        line(&Line::from(said), reason, buffer);
        self.buttons(look.theme, buttons, buffer);
        let prompt = Rect {
            x: content.across.x,
            width: content.across.width,
            ..reason
        };
        let prompt = Some(prompt).filter(|prompt| self.capturing() && !prompt.is_empty());
        let asked = self.confirmation(look, under, buffer);
        Drawn {
            area: asked.or(Some(boxed)),
            clear: prompt.into_iter().chain(asked).collect(),
            cursor,
        }
    }

    /// The screen's name, `Enhanced keys` or `Legacy keys`, and the prefix.
    fn title(&self) -> String {
        let keys = ["Legacy keys", "Enhanced keys"][usize::from(self.enhanced)];
        format!(
            "key bindings \u{b7} {keys} \u{b7} Prefix {}",
            self.keymap().prefix()
        )
    }

    /// The part that has the keys, which the shortest host shows.
    fn first(&self) -> Part {
        if self.capturing() {
            Part::Reason
        } else if self.foot.button().is_some() {
            Part::Buttons
        } else {
            Part::List
        }
    }

    /// Whether the list and its buttons have the keys: no capture and no
    /// confirmation has.
    fn browsing(&self) -> bool {
        matches!(self.state, State::Browsing)
    }

    /// Draws the search in `area`, if it has a row; returns its cursor while
    /// it has the keys.
    fn search_line(&self, area: Rect, buffer: &mut Buffer) -> Option<HostCursor> {
        let cursor = query::draw(&self.query, PLACEHOLDER, area, buffer);
        cursor.filter(|_| self.browsing() && self.foot.field().is_some())
    }

    /// Draws the buttons in `area`: none is focused, nor takes a click,
    /// while a capture or a confirmation has the keys.
    fn buttons(&self, theme: Theme, area: Rect, buffer: &mut Buffer) {
        let idle = on_the_list();
        let foot = [&idle, &self.foot][usize::from(self.browsing())];
        foot.draw(&BUTTONS.map(|(_, button)| button), theme, area, buffer);
    }

    /// The commands the query lists, each group's under its heading.
    fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut above = None;
        for (index, entry) in self.listed().into_iter().enumerate() {
            let group = entry.command.group();
            if above.replace(group) != Some(group) {
                rows.push(Row::Heading(group));
            }
            rows.push(Row::Command(entry, index));
        }
        rows
    }

    /// Draws the list in `area`, scrolled for the highlighted command to be
    /// in view, or that nothing matches.
    fn list(&self, look: Look, area: Rect, buffer: &mut Buffer) {
        let rows = self.rows();
        if rows.is_empty() {
            return field::said(query::NO_COMMAND, area, buffer);
        }
        let highlighted = |row: &Row| matches!(row, Row::Command(_, at) if *at == self.highlight);
        let at = rows.iter().position(highlighted).unwrap_or_default();
        let scrolled = Scrolled {
            total: rows.len(),
            shown: area.height.into(),
            above: (at + 1).saturating_sub(area.height.into()),
        };
        look.dialog.scroll_bar(area, scrolled, buffer);
        let mut commands = 0;
        for (row, area) in rows.iter().skip(scrolled.above).zip(area.rows()) {
            match row {
                Row::Heading(group) => heading(*group, look.heading, area, buffer),
                Row::Command(entry, index) => {
                    commands += 1;
                    self.command(entry, *index, (look.theme, area), buffer);
                }
            }
        }
        self.page.set(commands);
    }

    /// Draws the command of `entry`, the one at `index` listed, on the
    /// one-row `area`, the letters the query matched marked.
    fn command(
        &self,
        entry: &Ranked,
        index: usize,
        (theme, area): (Theme, Rect),
        buffer: &mut Buffer,
    ) {
        let width = usize::from(area.width);
        let text = row(&self.cells(entry.command), widths(width));
        let highlight = (index == self.highlight).then(|| theme.palette_highlight());
        lit(highlight, area, buffer, |buffer| {
            line(&Line::from(text), area, buffer);
            query::mark(&entry.letters, width, area, theme.palette_match(), buffer);
        });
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
        if let State::Capturing(command, refusal) = &self.state {
            return prompt(*command, refusal.as_deref());
        }
        let message = self.message.clone();
        message.unwrap_or_else(|| self.details(inner))
    }

    /// The highlighted command's keys in full when cut, why each marked
    /// key is marked, where take control's key is set, and whether the key is
    /// fixed; nothing while
    /// no command is listed.
    pub(super) fn details(&self, inner: usize) -> String {
        let Some(command) = self.highlighted() else {
            return String::new();
        };
        let mut parts: Vec<String> = self.cut(command, inner).into_iter().collect();
        let keys = self.keymap().keys(command);
        let only = keys.len() == 1;
        parts.extend(keys.iter().flat_map(|(key, _)| marked(*key, only)));
        if command == TAKE {
            parts.push("Set client.take_control_key instead".to_owned());
        }
        if command.fixed() {
            parts.push(Refusal::FIXED.to_string());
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

    /// The open confirmation, drawn as every one is: where.
    fn confirmation(&self, look: Look, under: Rect, buffer: &mut Buffer) -> Option<Rect> {
        let State::Asking(asked, foot) = &self.state else {
            return None;
        };
        let (title, question, confirm) = match asked {
            Asked::Replace(_, capture) => (
                "Replace key",
                capture.question().unwrap_or_default(),
                "Replace",
            ),
            Asked::ResetAll => (
                "Reset all",
                "Reset every command's keys to their defaults?".to_owned(),
                "Reset all",
            ),
        };
        let room = look.dialog.room(under).min(ASKING);
        let rows = wrap::rows(&question, room).into_iter();
        let lines = rows.map(|row| Line::from(question[row].trim_end().to_owned()));
        let buttons = [Button::new("Cancel"), Button::danger(confirm)];
        let asked = (title, lines.collect());
        let foot = (foot, &buttons[..], look.theme);
        Some(look.dialog.confirm(asked, foot, under, buffer))
    }
}

/// The box of the screen in `under`: as high as every command, its group
/// and the other parts need, and at most 80% of the host's height.
fn boxed(under: Rect, lined: bool) -> Rect {
    let width = dialog::across(under.width, WIDEST);
    let most = u32::from(under.bottom()) * 4 / 5;
    let tallest = dialog::tallest(under, u16::try_from(most).unwrap_or(u16::MAX));
    let list = Command::all().count() + Group::ALL.len();
    let rows = cells(list + PARTS.len() - 1) + dialog::frame_rows(true, lined);
    dialog::centred(under, (width, rows.min(tallest)))
}

/// Draws `text` on the first row of `area`, if it has one.
fn line(text: &Line<'_>, area: Rect, buffer: &mut Buffer) {
    for row in area.rows().take(1) {
        buffer.set_line(row.x, row.y, text, row.width);
    }
}

/// Draws `group`'s heading in `style` on the one-row `area`, across which
/// any band of it runs.
fn heading(group: Group, style: Style, area: Rect, buffer: &mut Buffer) {
    if style.bg.is_some() {
        buffer.set_style(area, style);
    }
    buffer.set_stringn(area.x, area.y, group.name(), area.width.into(), style);
}

/// The capture prompt for `command`, after the last key's refusal if it was
/// refused.
fn prompt(command: Command, refusal: Option<&str>) -> String {
    match refusal {
        Some(refusal) => format!("{refusal}; press another key"),
        None => format!("Press a key for {}; Escape cancels", command.name()),
    }
}

/// The columns' headings.
const COLUMNS: [&str; 4] = ["Command", "Direct", "Prefixed", "Source"];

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

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;
    use crate::dialog::tests::BARE;
    use ratatui::style::{Color, Modifier};

    /// The whole of `text` in the 92 cells inside a screen 100 wide, with
    /// its line.
    fn inside(text: &str) -> String {
        format!("{:2}│ {text:92} │", "")
    }

    /// KEY-08: on a legacy host the title says `Legacy keys` and the prefix
    /// as `Ctrl+5`; under it the empty search, a rule and the columns: each
    /// row shows a command's name, its keys in Direct and Prefixed mode, `*`
    /// on a marked key, and the source, the command as wide as the longest
    /// name, the source 9, the keys sharing the rest; groups under their
    /// headings; then the reason line and the buttons.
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
        let said = "key bindings · Legacy keys · Prefix Ctrl+5";
        assert_eq!(lines[3], format!("{:2}╭─ {said} {}╮", "", "─".repeat(49)));
        assert_eq!(lines[34], format!("{:2}╰{}╯", "", "─".repeat(94)));
        assert_eq!(lines[4], inside(&format!("[  {:88}]", "Search commands")));
        assert_eq!(lines[5], format!("{:2}├{}┤", "", "─".repeat(94)));
        // 92 cells inside: the longest name 33, the source 9, three gaps,
        // and Direct 23 and Prefixed 24 sharing the rest.
        let (name, direct, prefixed) = (33, 23, 24);
        let row = |cells: [&str; 4]| {
            inside(&format!(
                "{:name$} {:direct$} {:prefixed$} {}",
                cells[0], cells[1], cells[2], cells[3]
            ))
        };
        assert_eq!(lines[6], row(["Command", "Direct", "Prefixed", "Source"]));
        // The list's first rows, the scroll bar's thumb beside them.
        let beside = |line: String| format!("{}█│", line.strip_suffix(" │").unwrap());
        assert_eq!(lines[7], beside(inside("Monitor")));
        assert_eq!(
            lines[8],
            beside(row([
                "Command palette",
                "Ctrl+P",
                "Ctrl+5 then Ctrl+P",
                "default"
            ]))
        );
        let next = row([
            "Next session",
            "Alt+Down, Ctrl+5 then …",
            "Ctrl+5 then Alt+Down, C…",
            "default",
        ]);
        assert!(lines.contains(&beside(next)), "{lines:#?}");
        assert_eq!(lines[32], inside(""));
        let buttons = "[ Change ] [ Remove ] [ Reset ] [ Reset all ] [ Close ]";
        assert_eq!(lines[33], inside(buttons));

        // A higher host shows the whole list, and no more rows than it needs.
        let lines = drawn(&screen, 100, 60);
        let trimmed: Vec<String> = lines.iter().map(|line| line.trim().to_owned()).collect();
        let height = trimmed.iter().filter(|line| !line.is_empty()).count();
        assert_eq!(height, 47);
        let take = row_of(&trimmed, "Take control");
        assert!(take.contains(" T ") && take.contains("default"), "{take}");
        // Only take control's key comes from a setting.
        let mut set = taking(&home.layout, "Ctrl+T");
        set.open();
        let lines: Vec<String> = drawn(&set, 100, 60);
        let lines: Vec<String> = lines.iter().map(|line| line.trim().to_owned()).collect();
        let take = row_of(&lines, "Take control");
        assert!(
            take.contains("Ctrl+T") && take.contains("settings"),
            "{take}"
        );
        // The focus commands' keys are fixed, and the reason line says so.
        for (name, key) in [
            ("Focus next area", "Ctrl+5 then Tab"),
            ("Focus previous area", "Ctrl+5 then Shift+Tab"),
        ] {
            let cells = [name, key, key, "fixed"];
            assert!(drawn(&screen, 100, 60).contains(&row(cells)), "{name}");
        }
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
        // Each heading is above its group's first command.
        let named = |line: &String| line.trim_matches('│').trim().to_owned();
        let names: Vec<String> = trimmed.iter().map(named).collect();
        let mut above = 0;
        for (group, first) in [
            ("Monitor", "Command palette"),
            ("Sessions", "Open sessions drawer"),
            ("Session", "Copy session clipboard"),
            ("Screen", "Hide all drawers"),
            ("Links", "Monitor links"),
            ("Links dialog", "Pair relay"),
        ] {
            let at = names.iter().position(|name| name == group).unwrap();
            assert!(names[at + 1].starts_with(first), "{names:#?}");
            assert!(at > above);
            above = at;
        }
        screen.enhance(true);
        let title = &drawn(&screen, 100, 40)[3];
        assert!(
            title.contains(" key bindings · Enhanced keys · Prefix Ctrl+5 "),
            "{title}"
        );
    }

    /// KEY-14 (pure supplement, #1499): the highlighted focus command says
    /// its key is fixed; no key is captured for it and none removed.
    #[test]
    fn key_14_a_focus_commands_key_cannot_be_changed() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        highlight(&mut screen, "focus.next");
        assert_eq!(reason(&screen, 100, 40), "Its key is fixed");
        screen.input(&bytes(ENTER));
        assert!(!screen.input(&bytes(b"q")));
        let refused = "Its key is fixed; press another key";
        assert_eq!(reason(&screen, 100, 40), refused);
        screen.input(&ESCAPE);
        screen.input(&bytes(DELETE));
        let next = Command::by_id("focus.next").unwrap();
        assert_eq!(screen.keymap().keys(next).len(), 1);
        assert!(!home.layout.keybindings().exists());
    }

    /// KEY-08 (#1501): a query leaves only the headings with a command under
    /// them, the best match first, its letters bold yellow, and the box and
    /// its search stay put; when nothing matches the list says so in italic
    /// and the reason line nothing.
    #[test]
    fn key_08_the_search_filters_the_list_under_its_headings() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        for typed in b"key" {
            screen.input(&bytes(&[*typed]));
        }
        let lines = drawn(&screen, 100, 40);
        assert!(lines[3].contains("╭─ key bindings"), "{lines:#?}");
        assert_eq!(lines[4], inside(&format!("[ {:89}]", "key")));
        assert_eq!(lines[7], inside("Monitor"));
        let name = |line: &str| {
            let cells = line.trim_start().trim_start_matches("│ ").chars();
            cells.take(33).collect::<String>().trim().to_owned()
        };
        let listed: Vec<String> = lines[8..13].iter().map(|line| name(line)).collect();
        let wanted = [
            "Key bindings",
            "Direct keys mode",
            "Prefixed keys mode",
            "Session",
            "Send next key to session",
        ];
        assert_eq!(listed, wanted);
        assert!(lines[13..32].iter().all(|line| *line == inside("")));
        assert!(lines[33].contains("[ Change ]") && lines[34].contains('╰'));
        let area = Rect::new(0, 1, 100, 39);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
        screen.render(look(LINED), area, &mut buffer);
        let yellow = |y: u16| -> Vec<u16> {
            let cells = (0..100).filter(|x| buffer[(*x, y)].fg == Color::Yellow);
            cells.collect()
        };
        // The names start at cell 4, a row below the lines drawn above.
        assert_eq!([yellow(9), yellow(10)], [vec![4, 5, 6], vec![11, 12, 13]]);
        assert!(buffer[(11, 10)].modifier == Modifier::BOLD);

        for typed in b"zz" {
            screen.input(&bytes(&[*typed]));
        }
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
        screen.render(look(LINED), area, &mut buffer);
        let lines = within(&buffer, Rect::new(0, 1, 100, 39));
        assert_eq!(lines[7].trim_end(), inside("No command matches"));
        assert!(buffer[(4, 8)].modifier.contains(Modifier::ITALIC));
        assert!(
            lines[8..33]
                .iter()
                .all(|line| line.trim_end() == inside(""))
        );
        let at = |id: &str| Command::by_id(id).unwrap();
        assert_eq!(screen.highlighted(), None);
        screen.open();
        assert_eq!(screen.highlighted(), Some(at("palette")));
    }

    /// KEY-08 (pure supplement, #1501): a heading is bold and underlined
    /// along its name, or on its band across the list; the highlighted row
    /// takes the palette's highlight across the list, and no other does.
    #[test]
    fn key_08_a_heading_and_the_highlight_cross_the_list() {
        use crate::theme::tests::{BRIGHT, bright};
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        let rows = |look: Look| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
            screen.render(look, Rect::new(0, 1, 100, 39), &mut buffer);
            // The heading, the highlighted row and the next.
            [8, 9, 10].map(|y| [3, 4, 10, 11, 95, 96].map(|x: u16| buffer[(x, y)].style()))
        };
        let [heading, first, second] = rows(look(LINED));
        let modifier = |styles: [Style; 6]| styles.map(|style| style.add_modifier);
        let (none, reversed) = (Modifier::empty(), Modifier::REVERSED);
        let named = Modifier::BOLD | Modifier::UNDERLINED;
        assert_eq!(modifier(heading), [none, named, named, none, none, none]);
        let lit = [none, reversed, reversed, reversed, reversed, none];
        assert_eq!(modifier(first), lit);
        assert_eq!(modifier(second), [none; 6]);

        let band = Color::Rgb(30, 30, 30);
        let look = Look {
            theme: bright(),
            heading: Style::new().bold().fg(Color::White).bg(band),
            ..look(LINED)
        };
        let [heading, first, second] = rows(look);
        let behind = |styles: [Style; 6]| styles.map(|style| style.bg.unwrap());
        // The last cell is the scroll bar's, on its track.
        let across = |colour| {
            let mut cells = [colour; 6];
            (cells[0], cells[5]) = (Color::Reset, Color::DarkGray);
            cells
        };
        assert_eq!(behind(heading), across(band));
        assert_eq!(heading[1].fg, Some(Color::White));
        assert_eq!(behind(first), across(BRIGHT));
        assert_eq!(behind(second), across(Color::Reset));
    }

    /// KEY-08 (pure supplement, #1497; chrome.md, "Scroll bars"): the
    /// list's scroll bar is down the padding inside the line's right side,
    /// beside the list's 25 rows of its 40: 125 eighths of its 200. As the
    /// highlight goes down the list the thumb goes down with it, its ends
    /// at eighths of a cell, to the track's end.
    #[test]
    fn key_08_the_lists_scroll_bar_shows_which_rows_are_in_view() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        let bar = |screen: &KeyBindings| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
            screen.render(look(LINED), Rect::new(0, 1, 100, 39), &mut buffer);
            let track = |y: u16| buffer[(96, y)].bg == Color::DarkGray;
            let on_track: Vec<u16> = (0..40).filter(|y| track(*y)).collect();
            assert_eq!(on_track, (8..33).collect::<Vec<_>>());
            crate::scroll_bar::drawn(&buffer, 96, 8..33)
        };
        let mut bars = vec![bar(&screen)];
        for _ in Command::all() {
            screen.input(&DOWN);
            bars.push(bar(&screen));
        }
        let full = |cells| "█".repeat(cells);
        assert_eq!(bars[0], format!("{}▃~{:9}", full(15), ""));
        // Five rows down of the 15 out of view: 25 eighths of the 75.
        let part = format!("{:3}▇{}▂~{:6}", "", full(14), "");
        assert!(bars.contains(&part), "{bars:#?}");
        assert_eq!(bars.last(), Some(&format!("{:9}▅{}", "", full(15))));
    }

    /// KEY-08 (pure supplement, #1501): the cursor is in the search while
    /// that has the keys: not with a button focused, a key being captured or
    /// a confirmation open. Only while the buttons have the keys is one of
    /// them drawn focused.
    #[test]
    fn key_08_the_cursor_is_in_the_search_while_it_has_the_keys() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        let seen = |screen: &KeyBindings| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
            let area = Rect::new(0, 1, 100, 39);
            let drawn = screen.render(look(LINED), area, &mut buffer);
            let lit = |x: &u16| buffer[(*x, 34)].modifier.contains(Modifier::REVERSED);
            let lit = (0..100).filter(lit).map(|x| buffer[(x, 34)].symbol());
            let cursor = drawn.cursor.map(|cursor| (cursor.column, cursor.row));
            (cursor, lit.collect::<String>())
        };
        let nothing = String::new;
        assert_eq!(seen(&screen), (Some((6, 5)), nothing()));
        screen.input(&bytes(b"e"));
        assert_eq!(seen(&screen), (Some((7, 5)), nothing()));
        screen.input(&bytes(b"\t"));
        assert_eq!(seen(&screen), (None, "[ Change ]".to_owned()));
        screen.input(&bytes(ENTER));
        assert_eq!(seen(&screen), (None, nothing()), "capturing");
        screen.input(&Routed::Key(HostKey::Escape));
        assert_eq!(seen(&screen), (None, "[ Change ]".to_owned()));
        screen.input(&bytes(b"e"));
        assert_eq!(seen(&screen).0, Some((8, 5)));
        // The confirmation covers no button of the screen.
        screen.state = asking(Asked::ResetAll);
        assert_eq!(seen(&screen), (None, nothing()), "asking");
    }

    /// KEY-08 (pure supplement, #1501): a screen too short for all its parts
    /// keeps the list, then the search, the reason line, the buttons, the
    /// columns' headings and the rule, but first of all the part that has
    /// the keys.
    #[test]
    fn key_08_a_short_screen_keeps_the_part_that_has_the_keys() {
        let heights = |rows: u16, first: Part| {
            let areas = placed(Rect::new(3, 5, 20, rows), first);
            let mut y = 5;
            for area in areas {
                assert_eq!((area.x, area.y, area.width), (3, y, 20));
                y += area.height;
            }
            assert_eq!(y, 5 + rows, "all of it");
            areas.map(|area| area.height)
        };
        assert_eq!(heights(9, Part::List), [1, 1, 1, 4, 1, 1]);
        assert_eq!(heights(6, Part::Buttons), [1; 6]);
        assert_eq!(heights(5, Part::List), [1, 0, 1, 1, 1, 1]);
        assert_eq!(heights(4, Part::List), [1, 0, 0, 1, 1, 1]);
        assert_eq!(heights(3, Part::List), [1, 0, 0, 1, 1, 0]);
        assert_eq!(heights(2, Part::List), [1, 0, 0, 1, 0, 0]);
        assert_eq!(heights(1, Part::List), [0, 0, 0, 1, 0, 0]);
        assert_eq!(heights(2, Part::Buttons), [0, 0, 0, 1, 0, 1]);
        assert_eq!(heights(1, Part::Reason), [0, 0, 0, 0, 1, 0]);
        assert_eq!(heights(0, Part::List), [0; 6]);

        // A tall host has room for every command, with a heading's row in
        // place of the line's two when there is no line.
        let tall = Rect::new(0, 1, 100, 99);
        let content = cells(Command::all().count() + Group::ALL.len() + 5);
        assert_eq!(boxed(tall, true).height, content + 2);
        assert_eq!(boxed(tall, false).height, content + 1);

        // 5 rows, 2 of them the line: the list, the search and what has the
        // keys.
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        let shows = |screen: &KeyBindings, text: &str| {
            let lines = drawn(screen, 100, 6);
            lines.iter().any(|line| line.contains(text))
        };
        assert!(shows(&screen, "Command palette"));
        assert!(!shows(&screen, "[ Change ]"));
        screen.input(&bytes(b"\t"));
        assert!(shows(&screen, "Command palette") && shows(&screen, "[ Change ]"));
        screen.input(&bytes(ENTER));
        assert!(shows(&screen, "Press a key for Command palette"));
        // With no row for the prompt there is none for a toast to keep
        // clear of.
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
        let none = Rect::new(0, 1, 100, 2);
        assert_eq!(screen.render(look(LINED), none, &mut buffer).clear, []);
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
        assert_eq!(screen.highlighted(), Some(before(&screen, "exit")));
        let area = Rect::new(0, 1, 100, 4);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 10));
        screen.render(look(LINED), area, &mut buffer);
        let blank = |y| (0..100).all(|x| buffer[(x, y)].symbol() == " ");
        assert!(!blank(4), "the box's last row is the area's");
        assert!((5..10).all(blank), "nothing below the area");
    }

    /// The command before `id` in the screen's order.
    fn before(screen: &KeyBindings, id: &str) -> Command {
        let all = commands(screen);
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
        let drawn = screen.render(look(LINED), Rect::new(0, 1, 100, 39), &mut buffer);
        let [prompt] = drawn.clear[..] else {
            panic!("{drawn:?}")
        };
        assert_eq!(drawn.area, Some(Rect::new(2, 4, 96, 32)), "the screen");
        let rows = within(&buffer, prompt);
        assert_eq!(rows.len(), 1, "{rows:#?}");
        assert!(rows[0].contains("Press a key for Jump"), "{rows:#?}");
        screen.input(&bytes(b"\x19"));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
        let drawn = screen.render(look(LINED), Rect::new(0, 1, 100, 39), &mut buffer);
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
        button(&mut screen, "Reset all");
        let area = Rect::new(0, 1, 100, 39);
        let height = |dialog| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
            screen.render(look(dialog), area, &mut buffer).clear[0].height
        };
        assert_eq!((height(BARE), height(LINED)), (4, 5));
    }

    /// KEY-08: on a host too narrow for a confirmation's text, or for any,
    /// the dialog is still drawn, within the host.
    #[test]
    fn key_08_a_confirmation_on_a_narrow_host_still_draws() {
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        screen.input(&bytes(DELETE));
        button(&mut screen, "Reset all");
        for cols in [8, 4] {
            let area = Rect::new(0, 1, cols, 11);
            let mut buffer = Buffer::empty(Rect::new(0, 0, cols, 12));
            let drawn = screen.render(look(LINED), area, &mut buffer);
            let [dialog] = drawn.clear[..] else {
                panic!("{drawn:?}")
            };
            assert_eq!(dialog.intersection(area), dialog);
            let rows = within(&buffer, dialog);
            assert!(rows[0].starts_with('╭'), "{rows:#?}");
        }
    }

    /// KEY-08 and SET-01 (pure supplement, #2054): `palette.match` styles
    /// the matched letters here too, on the highlighted row the other way
    /// about where that is reversed and the letters are inverted.
    #[test]
    fn key_08_the_matched_letters_take_their_setting() {
        use crate::theme::tests::{Host, themed};
        let config = "[tui.theme.palette]\nmatch = { color = \"cyan\", inverted = true }\n";
        let home = home();
        let mut screen = closed(&home.layout);
        screen.open();
        for typed in b"key" {
            screen.input(&bytes(&[*typed]));
        }
        for (host, highlighted) in [(Host::Silent, false), (Host::Bright, true)] {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 40));
            let look = Look {
                theme: themed(config, host),
                ..look(LINED)
            };
            screen.render(look, Rect::new(0, 1, 100, 39), &mut buffer);
            let marked = |y: u16| -> Vec<(u16, bool)> {
                let cells = (0..100).map(|x| (x, &buffer[(x, y)]));
                let cells = cells.filter(|(_, cell)| cell.fg == Color::Cyan);
                cells
                    .map(|(x, cell)| (x, cell.modifier.contains(Modifier::REVERSED)))
                    .collect()
            };
            // "Key bindings", highlighted, and "Direct keys mode".
            assert_eq!(marked(9), [4, 5, 6].map(|x| (x, highlighted)), "{host:?}");
            assert_eq!(marked(10), [11, 12, 13].map(|x| (x, true)), "{host:?}");
        }
    }
}
