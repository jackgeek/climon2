//! The command palette (#852; docs/for-humans/behaviour/monitor/keys.md,
//! "Command palette"): a modal box just below the top row, centred, 60% of
//! the host's width, titled ` commands `: the query line, then up to 12
//! entries, scrolling beyond that. Each entry is a command's name, the
//! letters the query matched in `palette.match`, with its keys
//! right-aligned, spelled for the key mode; one that cannot run now is in
//! italic with its reason in place of its keys. The library's matcher
//! orders the entries ([`ranked`]); the commands run from the palette this
//! run, which it keeps in memory only, come first while the query is empty.
//!
//! Typing, Backspace, Left, Right, Home and End edit the query, and a paste
//! goes in as one line, as in the session search. Up, Down, PageUp and
//! PageDown move the reversed highlight without wrapping. Enter, or a click
//! on an entry, runs it and closes the palette, unless it cannot run now:
//! then nothing happens, as for a click outside. Escape closes. A command
//! runs on what the palette was opened over (KEY-05).
use crate::{
    mouse::{Gesture, Mouse},
    paint::HostCursor,
    router::{Begin, Key, Pasted, Routed},
    theme::Theme,
};
use climon2_monitor::{
    command::{Command, Context, Ranked, Unavailable, ranked},
    search::{Edit, Search},
    truncate,
};
use ratatui::{
    buffer::Buffer,
    layout::{Margin, Position, Rect},
    style::{Modifier, Style},
    widgets::{Block, Clear, Widget},
};
use unicode_width::UnicodeWidthStr;

/// The most entries in view at once.
const ENTRIES: u16 = 12;
const TITLE: &str = " commands ";

/// Whether a command can run now, over what the palette was opened over,
/// and if not, why.
pub(crate) type Available<'a> = &'a dyn Fn(Command, &Context) -> Result<(), Unavailable>;

/// A command the palette ran, and what it was opened over.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Run {
    pub(crate) command: Command,
    pub(crate) over: Context,
}

/// What the palette draws each entry with: whether it can run now, and its
/// keys spelled for the key mode.
pub(crate) struct Look<'a> {
    pub(crate) theme: Theme,
    pub(crate) available: Available<'a>,
    pub(crate) keys: &'a dyn Fn(Command) -> Vec<String>,
    /// Whether the bell is on, which "Toggle bell" names (TST-07).
    pub(crate) bell: bool,
    /// The selected session's colour, which the border takes; bright
    /// black without one (#861).
    pub(crate) border: Option<ratatui::style::Color>,
}

pub(crate) struct CommandPalette {
    opened: Option<Opened>,
    /// The commands this interface offers, in table order.
    offered: Vec<Command>,
    /// The commands run from the palette this run, the most recent first.
    recent: Vec<Command>,
    /// `ui.search_bytes`, which the query holds at most.
    limit: usize,
}

/// The open palette.
struct Opened {
    /// What it was opened over, which its commands act on.
    over: Context,
    query: Search,
    /// The highlighted entry's index.
    highlight: usize,
    /// The first entry in view.
    top: usize,
}

/// What a key leaves the palette to do.
#[derive(Debug, Eq, PartialEq)]
enum Outcome {
    Stay,
    Close,
    Run(Command),
}

/// What an entry list is acted on in: its entries, where the palette is
/// drawn and what can run.
struct Room<'a> {
    entries: &'a [Ranked],
    area: Rect,
    available: Available<'a>,
}

/// What a palette key does.
type Handler = fn(&mut Opened, &Room<'_>) -> Outcome;

/// The cursor keys the palette takes, by their final byte.
const CURSOR_KEYS: [(u8, Handler); 6] = [
    (b'A', Opened::up),
    (b'B', Opened::down),
    (b'C', |opened, _| opened.edit(Search::right)),
    (b'D', |opened, _| opened.edit(Search::left)),
    (b'H', |opened, _| opened.edit(Search::home)),
    (b'F', |opened, _| opened.edit(Search::end)),
];

/// The other keys it takes, by their bytes: Enter, Backspace (DEL or BS),
/// PageUp, PageDown, and Home and End in their `CSI ~` forms.
const KEYS: [(&[u8], Handler); 7] = [
    (b"\r", Opened::enter),
    (b"\x7f", |opened, _| opened.edit(Search::backspace)),
    (b"\x08", |opened, _| opened.edit(Search::backspace)),
    (b"\x1b[5~", Opened::page_up),
    (b"\x1b[6~", Opened::page_down),
    (b"\x1b[1~", |opened, _| opened.edit(Search::home)),
    (b"\x1b[4~", |opened, _| opened.edit(Search::end)),
];

impl CommandPalette {
    /// A closed palette listing `offered`, whose query holds at most
    /// `limit` bytes.
    pub(crate) fn new(offered: Vec<Command>, limit: usize) -> Self {
        Self {
            opened: None,
            offered,
            recent: Vec::new(),
            limit,
        }
    }

    /// Opens it, empty, over `over`.
    pub(crate) fn open(&mut self, over: Context) {
        self.opened = Some(Opened {
            over,
            query: Search::new(self.limit),
            highlight: 0,
            top: 0,
        });
    }

    pub(crate) fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    pub(crate) fn close(&mut self) {
        self.opened = None;
    }

    /// The entries for the open palette's query.
    fn entries(&self, opened: &Opened) -> Vec<Ranked> {
        ranked(opened.query.text(), &self.offered, &self.recent)
    }

    /// Acts on input for the palette drawn in `area`: the command it runs,
    /// if any, which closes it and becomes the most recent.
    pub(crate) fn input(
        &mut self,
        input: &Routed,
        area: Rect,
        available: Available<'_>,
    ) -> Option<Run> {
        let mut opened = self.opened.take()?;
        let entries = self.entries(&opened);
        let room = Room {
            entries: &entries,
            area,
            available,
        };
        let outcome = opened.input(input, &room);
        self.outcome(outcome, opened)
    }

    /// Keeps `opened` open, closes it, or runs a command over what it was
    /// opened over.
    fn outcome(&mut self, outcome: Outcome, opened: Opened) -> Option<Run> {
        let Outcome::Run(command) = outcome else {
            self.opened = (outcome == Outcome::Stay).then_some(opened);
            return None;
        };
        self.recent.retain(|each| *each != command);
        self.recent.insert(0, command);
        Some(Run {
            command,
            over: opened.over,
        })
    }

    /// Where the open palette's query line is in `area`, which a toast
    /// keeps clear of (#859).
    pub(crate) fn query_line(&self, area: Rect) -> Option<Rect> {
        let opened = self.opened.as_ref()?;
        Some(layout(area, self.entries(opened).len()).query)
    }

    /// Draws the open palette over `area`; returns the query's cursor.
    pub(crate) fn render(
        &self,
        look: &Look<'_>,
        area: Rect,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        let opened = self.opened.as_ref()?;
        let entries = self.entries(opened);
        let layout = layout(area, entries.len());
        Clear.render(layout.outer, buffer);
        let border = look.border.unwrap_or(ratatui::style::Color::DarkGray);
        let line = ratatui::style::Style::new().fg(look.theme.colour(border));
        Block::bordered()
            .border_style(line)
            .title(ratatui::text::Span::styled(
                TITLE,
                ratatui::style::Style::reset(),
            ))
            .render(layout.outer, buffer);
        let first = opened.first(entries.len(), layout.list.height);
        let shown = entries.iter().enumerate().skip(first);
        for (row, (index, entry)) in layout.list.rows().zip(shown) {
            let highlighted = index == opened.highlight;
            let unavailable = (look.available)(entry.command, &opened.over).err();
            let drawn = Drawn {
                entry,
                highlighted,
                unavailable,
            };
            drawn.render(look, row, buffer);
        }
        query_line(&opened.query, layout.query, buffer)
    }
}

impl Opened {
    /// Keys, pastes and mouse reports act; any other input does nothing.
    fn input(&mut self, input: &Routed, room: &Room<'_>) -> Outcome {
        match input {
            Routed::Key(key) => self.key(key, room),
            Routed::Paste(pasted) => self.paste(pasted),
            Routed::Mouse(mouse) => self.mouse(*mouse, room),
            _ => Outcome::Stay,
        }
    }

    fn key(&mut self, key: &Key, room: &Room<'_>) -> Outcome {
        match key {
            Key::Escape => Outcome::Close,
            Key::Cursor(last) => {
                found(&CURSOR_KEYS, last).map_or(Outcome::Stay, |run| run(self, room))
            }
            Key::Bytes(bytes) => self.bytes(bytes, room),
            Key::Keypad(_) => Outcome::Stay,
        }
    }

    /// A key sent as `bytes`: one the palette takes, or one typed byte.
    fn bytes(&mut self, bytes: &[u8], room: &Room<'_>) -> Outcome {
        if let Some(run) = found(&KEYS, &bytes) {
            return run(self, room);
        }
        match bytes {
            [byte] => {
                let edit = self.query.typed(*byte);
                self.edited(edit)
            }
            _ => Outcome::Stay,
        }
    }

    /// A bracketed paste fills the query as one line once it ends.
    fn paste(&mut self, pasted: &Pasted) -> Outcome {
        if pasted.begin != Begin::Continued {
            self.query.paste_start();
        }
        self.query.paste_data(&pasted.bytes);
        if !pasted.ends {
            return Outcome::Stay;
        }
        let edit = self.query.paste_end();
        self.edited(edit)
    }

    /// A click on an entry runs it, as Enter does; any other report,
    /// outside the box included, does nothing.
    fn mouse(&mut self, mouse: Mouse, room: &Room<'_>) -> Outcome {
        if mouse.gesture() != Gesture::Click {
            return Outcome::Stay;
        }
        let (column, row) = mouse.host_cell();
        let list = layout(room.area, room.entries.len()).list;
        if !list.contains(Position::new(column, row)) {
            return Outcome::Stay;
        }
        let first = self.first(room.entries.len(), list.height);
        self.highlight = first + usize::from(row - list.y);
        self.enter(room)
    }

    fn edit(&mut self, edit: fn(&mut Search) -> Edit) -> Outcome {
        let edit = edit(&mut self.query);
        self.edited(edit)
    }

    /// A changed query highlights its first entry, scrolled into view.
    fn edited(&mut self, edit: Edit) -> Outcome {
        if edit == Edit::Changed {
            self.highlight = 0;
            self.top = 0;
        }
        Outcome::Stay
    }

    /// Runs the highlighted entry, if it can run now.
    fn enter(&mut self, room: &Room<'_>) -> Outcome {
        let entry = room.entries.get(self.highlight);
        let runs = entry.filter(|entry| (room.available)(entry.command, &self.over).is_ok());
        runs.map_or(Outcome::Stay, |entry| Outcome::Run(entry.command))
    }

    fn up(&mut self, room: &Room<'_>) -> Outcome {
        self.navigate(room, back, 1)
    }

    fn down(&mut self, room: &Room<'_>) -> Outcome {
        self.navigate(room, forth, 1)
    }

    fn page_up(&mut self, room: &Room<'_>) -> Outcome {
        self.navigate(room, back, visible(room))
    }

    fn page_down(&mut self, room: &Room<'_>) -> Outcome {
        self.navigate(room, forth, visible(room))
    }

    /// Moves the highlight `by` entries with `step`, stopping at either
    /// end, and keeps it in view.
    fn navigate(&mut self, room: &Room<'_>, step: Step, by: usize) -> Outcome {
        if let Some(last) = room.entries.len().checked_sub(1) {
            self.highlight = step(self.highlight.min(last), by, last);
            let shown = visible(room);
            self.top = self
                .top
                .min(self.highlight)
                .max((self.highlight + 1).saturating_sub(shown));
        }
        Outcome::Stay
    }

    /// The first of `count` entries in view in a list `rows` high: never so
    /// far down that entries could show and do not.
    fn first(&self, count: usize, rows: u16) -> usize {
        self.top.min(count.saturating_sub(usize::from(rows)))
    }
}

/// Moves an index `by` entries, stopping at 0 or `last`.
type Step = fn(usize, usize, usize) -> usize;

fn back(index: usize, by: usize, _: usize) -> usize {
    index.saturating_sub(by)
}

fn forth(index: usize, by: usize, last: usize) -> usize {
    (index + by).min(last)
}

/// How many entries `room`'s list shows, counting at least one.
fn visible(room: &Room<'_>) -> usize {
    let rows = layout(room.area, room.entries.len()).list.height;
    usize::from(rows).max(1)
}

fn found<T: PartialEq>(keys: &[(T, Handler)], key: &T) -> Option<Handler> {
    keys.iter()
        .find(|(each, _)| each == key)
        .map(|(_, handler)| *handler)
}

/// Where the open palette's parts are.
struct Layout {
    /// The border.
    outer: Rect,
    query: Rect,
    list: Rect,
}

/// The palette in `area` with `count` entries: at the top of it, centred,
/// 60% of its width, as high as the query line and up to [`ENTRIES`]
/// entries, as far as `area` has room.
fn layout(area: Rect, count: usize) -> Layout {
    let width = u16::try_from(u32::from(area.width) * 3 / 5).unwrap_or(u16::MAX);
    let entries = u16::try_from(count).unwrap_or(u16::MAX).min(ENTRIES);
    let outer = Rect {
        x: area.x + (area.width - width) / 2,
        width,
        height: (entries + 3).min(area.height),
        ..area
    };
    let inner = outer.inner(Margin::new(1, 1));
    let query = Rect {
        height: inner.height.min(1),
        ..inner
    };
    let list = Rect {
        y: inner.y + query.height,
        height: inner.height - query.height,
        ..inner
    };
    Layout { outer, query, list }
}

/// The query, scrolled to keep its cursor in view; returns the cursor,
/// unless the line has no room.
fn query_line(query: &Search, area: Rect, buffer: &mut Buffer) -> Option<HostCursor> {
    if area.is_empty() {
        return None;
    }
    let (shown, cursor) = query.shown(usize::from(area.width));
    buffer.set_stringn(area.x, area.y, shown, usize::from(area.width), Style::new());
    Some(HostCursor {
        column: area.x + u16::try_from(cursor).unwrap_or(u16::MAX),
        row: area.y,
        style: 0,
    })
}

/// `command`'s name in the palette: "Toggle bell" with the bell's state,
/// `bell` on or off (toasts.md, "The bell"), every other one as it is.
fn named(command: Command, bell: bool) -> String {
    let name = command.name();
    if command == Command::Consumer(climon2_monitor::command::ConsumerCommand::Bell) {
        return format!("{name} ({})", ["off", "on"][usize::from(bell)]);
    }
    name.to_owned()
}

/// One entry as it is drawn.
struct Drawn<'a> {
    entry: &'a Ranked,
    highlighted: bool,
    /// Why it cannot run now, if it cannot.
    unavailable: Option<Unavailable>,
}

impl Drawn<'_> {
    /// The entry on the one-row `row`: its name, the matched letters in
    /// `palette.match`, and its keys or why it cannot run right-aligned in
    /// the room the name leaves, cut with `…`;
    /// reversed when highlighted, italic when it cannot run.
    fn render(&self, look: &Look<'_>, row: Rect, buffer: &mut Buffer) {
        let style = self.style();
        buffer.set_style(row, style);
        let cells = usize::from(row.width);
        let name = named(self.entry.command, look.bell);
        let name = truncate(&name, cells);
        buffer.set_stringn(row.x, row.y, &name, cells, style);
        let room = cells.saturating_sub(name.width() + 1);
        let right = self.right(look);
        let right = truncate(&right, room);
        let at = row.right() - u16::try_from(right.width()).unwrap_or(row.width);
        buffer.set_stringn(at, row.y, &right, room, style);
        let matched = style.patch(look.theme.palette_match());
        let letters = self
            .entry
            .letters
            .iter()
            .filter(|letter| **letter < name.width());
        for letter in letters.filter_map(|letter| u16::try_from(*letter).ok()) {
            buffer[(row.x + letter, row.y)].set_style(matched);
        }
    }

    fn style(&self) -> Style {
        let reversed = [Modifier::empty(), Modifier::REVERSED][usize::from(self.highlighted)];
        let italic = [Modifier::empty(), Modifier::ITALIC][usize::from(self.unavailable.is_some())];
        Style::new().add_modifier(reversed | italic)
    }

    /// Its keys, or why it cannot run now.
    fn right(&self, look: &Look<'_>) -> String {
        self.unavailable.map_or_else(
            || (look.keys)(self.entry.command).join(", "),
            |why| why.to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::Pasted;
    use climon2_monitor::command::{ConsumerCommand, LibraryCommand};
    use ratatui::style::Color;

    const TAKE: Command = Command::Library(LibraryCommand::TakeControl);
    const EXIT: Command = Command::Consumer(ConsumerCommand::Exit);
    const DIRECT: Command = Command::Consumer(ConsumerCommand::DirectMode);
    const PREFIXED: Command = Command::Consumer(ConsumerCommand::PrefixedMode);
    /// A host 80 cells wide; the palette 48 wide from column 16, below a
    /// one-row top row.
    const AREA: Rect = Rect::new(0, 1, 80, 20);
    /// The palette's left border and its inner width.
    const LEFT: u16 = 16;
    const INNER: usize = 46;

    fn opened() -> CommandPalette {
        let mut palette = CommandPalette::new(Command::all().collect(), 64);
        palette.open(Context::default());
        palette
    }

    /// Take control cannot run: the session is controlled here.
    fn available(command: Command, _: &Context) -> Result<(), Unavailable> {
        if command == TAKE {
            return Err(Unavailable::NoPlaceholder);
        }
        Ok(())
    }

    fn keys(command: Command) -> Vec<String> {
        match command {
            EXIT => vec!["Ctrl+5 then X".to_owned()],
            Command::Consumer(ConsumerCommand::Palette) => {
                vec!["Ctrl+P".to_owned(), "Ctrl+5 then P".to_owned()]
            }
            _ => Vec::new(),
        }
    }

    fn key(palette: &mut CommandPalette, key: Key) -> Option<Run> {
        palette.input(&Routed::Key(key), AREA, &available)
    }

    fn bytes(bytes: &[u8]) -> Key {
        Key::Bytes(bytes.to_vec())
    }

    fn typed(palette: &mut CommandPalette, text: &str) {
        for byte in text.bytes() {
            assert_eq!(key(palette, bytes(&[byte])), None);
        }
    }

    fn click(palette: &mut CommandPalette, column: u16, row: u16) -> Option<Run> {
        let mouse = Mouse {
            code: 0,
            column: column + 1,
            row: row + 1,
            released: false,
        };
        palette.input(&Routed::Mouse(mouse), AREA, &available)
    }

    fn drawn(palette: &CommandPalette) -> (Buffer, Option<HostCursor>) {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 80, 21));
        let look = Look {
            theme: Theme::new(None),
            available: &available,
            keys: &keys,
            bell: true,
            border: None,
        };
        let cursor = palette.render(&look, AREA, &mut buffer);
        (buffer, cursor)
    }

    fn lines(buffer: &Buffer) -> Vec<String> {
        let area = buffer.area;
        (area.y..area.bottom())
            .map(|y| {
                (area.x..area.right())
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    /// The entries in view, trimmed, and the highlighted one's row.
    fn entries(palette: &CommandPalette) -> (Vec<String>, Option<usize>) {
        let (buffer, _) = drawn(palette);
        let mut shown = Vec::new();
        let mut highlighted = None;
        for y in 3..buffer.area.height {
            if buffer[(LEFT, y)].symbol() != "│" {
                break;
            }
            let line: String = (LEFT + 1..LEFT + 47)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            if buffer[(LEFT + 1, y)].modifier.contains(Modifier::REVERSED) {
                highlighted = Some(shown.len());
            }
            shown.push(line.trim().to_owned());
        }
        (shown, highlighted)
    }

    fn names(commands: &[Command]) -> Vec<String> {
        commands.iter().map(|c| c.name().to_owned()).collect()
    }

    fn padded(name: &str, right: &str) -> String {
        format!(
            "{name}{}{right}",
            " ".repeat(INNER - name.len() - right.len())
        )
    }

    /// KEY-07 (pure supplement): a box at the top of the area, centred and
    /// 60% as wide, titled ` commands `: the query line with the cursor,
    /// then the first 12 entries in table order, keys right-aligned, the
    /// first highlighted.
    #[test]
    fn key_07_the_palette_is_a_titled_box_of_twelve_entries_below_the_top_row() {
        let palette = opened();
        let (buffer, cursor) = drawn(&palette);
        let lines = lines(&buffer);
        assert_eq!(lines[0].trim(), "");
        assert_eq!(&lines[1][..16], " ".repeat(16));
        assert!(lines[1][16..].starts_with("┌ commands ─"), "{}", lines[1]);
        assert!(lines[1].ends_with(&format!("┐{}", " ".repeat(16))));
        assert_eq!(
            lines[2],
            format!("{0}│{1}│{0}", " ".repeat(16), " ".repeat(46))
        );
        assert_eq!(
            cursor,
            Some(HostCursor {
                column: 17,
                row: 2,
                style: 0
            })
        );
        assert!(lines[15].starts_with(&format!("{}└", " ".repeat(16))));
        assert_eq!(lines[16].trim(), "");
        let (shown, highlighted) = entries(&palette);
        let all: Vec<Command> = Command::all().collect();
        let mut expected = names(&all[..12]);
        expected[0] = padded("Command palette", "Ctrl+P, Ctrl+5 then P");
        expected[9] = padded("Take control", "You already have control");
        assert_eq!(shown, expected);
        assert_eq!(highlighted, Some(0));
        let mut short = CommandPalette::new(vec![EXIT], 64);
        short.open(Context::default());
        let (shown, _) = entries(&short);
        assert_eq!(shown, [padded("Exit the monitor", "Ctrl+5 then X")]);
        assert!(lines_of(&short)[4].contains('└'));
    }

    fn lines_of(palette: &CommandPalette) -> Vec<String> {
        lines(&drawn(palette).0)
    }

    /// KEY-07 (pure supplement): typing, editing and pasting the query
    /// lists only the names it matches in order, best first, with the
    /// matched letters in `palette.match`; an edit highlights the first.
    #[test]
    fn key_07_the_query_matches_names_in_order_and_marks_the_letters() {
        let mut palette = opened();
        assert_eq!(key(&mut palette, Key::Cursor(b'B')), None);
        typed(&mut palette, "kys mod");
        let (shown, highlighted) = entries(&palette);
        assert_eq!(shown, names(&[DIRECT, PREFIXED]));
        assert_eq!(highlighted, Some(0));
        let (buffer, cursor) = drawn(&palette);
        assert_eq!(cursor.map(|cursor| cursor.column), Some(24));
        let yellow = |x: u16, y: u16| buffer[(x, y)].fg == Color::Yellow;
        let marked: Vec<u16> = (17..63).filter(|x| yellow(*x, 3)).collect();
        // "Direct keys mode": k, y, s, the space, m, o, d.
        assert_eq!(marked, [24, 26, 27, 28, 29, 30, 31]);
        assert!(
            buffer[(24, 3)]
                .modifier
                .contains(Modifier::BOLD | Modifier::REVERSED)
        );
        // "Prefixed keys mode", not highlighted, has its k at 9.
        assert_eq!(buffer[(26, 4)].modifier, Modifier::BOLD);
        for edit in [
            Key::Cursor(b'D'),
            Key::Cursor(b'D'),
            Key::Cursor(b'D'),
            bytes(b"\x7f"),
        ] {
            key(&mut palette, edit);
        }
        typed(&mut palette, " ");
        assert_eq!(drawn(&palette).1.map(|cursor| cursor.column), Some(21));
        assert_eq!(entries(&palette).0, names(&[DIRECT, PREFIXED]));
        for edit in [
            bytes(b"\x1b[1~"),
            bytes(b"q"),
            Key::Cursor(b'F'),
            bytes(b"\x08"),
        ] {
            key(&mut palette, edit);
        }
        assert_eq!(entries(&palette).0, Vec::<String>::new());
        assert_eq!(key(&mut palette, bytes(b"\r")), None, "no entry");
        let mut palette = opened();
        let paste = |bytes: &[u8], begin, ends| Pasted {
            begin,
            bytes: bytes.to_vec(),
            ends,
        };
        for part in [
            paste(b"ex", Begin::Started, false),
            paste(b"it\r\n", Begin::Continued, true),
        ] {
            assert_eq!(palette.input(&Routed::Paste(part), AREA, &available), None);
        }
        // "exit" and one space for the line break.
        assert_eq!(drawn(&palette).1.map(|cursor| cursor.column), Some(22));
        assert_eq!(
            entries(&palette).0[0],
            padded("Exit the monitor", "Ctrl+5 then X")
        );
    }

    /// KEY-07 (pure supplement): an entry that cannot run is italic with
    /// its reason in place of its keys, and Enter on it does nothing;
    /// Enter on one that can runs it over what the palette was opened
    /// over, closes the palette and lists it first next time; Escape
    /// closes.
    #[test]
    fn key_07_enter_runs_what_can_run_and_it_comes_first_next_time() {
        let mut palette = CommandPalette::new(Command::all().collect(), 64);
        let over = Context {
            drawer_focused: true,
            ..Context::default()
        };
        palette.open(over.clone());
        typed(&mut palette, "take");
        let (buffer, _) = drawn(&palette);
        assert_eq!(
            entries(&palette).0,
            [padded("Take control", "You already have control")]
        );
        assert!(buffer[(17, 3)].modifier.contains(Modifier::ITALIC));
        assert!(buffer[(62, 3)].modifier.contains(Modifier::ITALIC));
        assert_eq!(key(&mut palette, bytes(b"\r")), None);
        assert!(palette.is_open());
        for _ in 0..4 {
            key(&mut palette, bytes(b"\x7f"));
        }
        typed(&mut palette, "keys mode");
        key(&mut palette, Key::Cursor(b'B'));
        let ran = key(&mut palette, bytes(b"\r"));
        assert_eq!(
            ran,
            Some(Run {
                command: PREFIXED,
                over
            })
        );
        assert!(!palette.is_open());
        palette.open(Context::default());
        typed(&mut palette, "exit");
        let ran = key(&mut palette, bytes(b"\r")).map(|run| run.command);
        assert_eq!(ran, Some(EXIT));
        palette.open(Context::default());
        let (shown, _) = entries(&palette);
        assert!(shown[0].starts_with("Exit the monitor"), "{shown:?}");
        assert_eq!(shown[1], "Prefixed keys mode");
        assert!(shown[2].starts_with("Command palette"));
        assert_eq!(key(&mut palette, Key::Escape), None);
        assert!(!palette.is_open());
        assert_eq!(key(&mut palette, bytes(b"\r")), None, "closed");
    }

    /// KEY-07 (pure supplement): Up, Down, PageUp and PageDown move the
    /// highlight without wrapping, PageUp and PageDown by the 12 entries in
    /// view, scrolling to keep it in view.
    #[test]
    fn key_07_twelve_entries_show_and_the_list_scrolls_to_the_highlight() {
        let all: Vec<Command> = Command::all().collect();
        let mut palette = opened();
        let at = |palette: &CommandPalette| {
            let (shown, highlighted) = entries(palette);
            assert_eq!(shown.len(), 12);
            let first = all
                .iter()
                .position(|each| shown[0].starts_with(each.name()));
            (first.unwrap(), highlighted.unwrap())
        };
        key(&mut palette, Key::Cursor(b'A'));
        assert_eq!(at(&palette), (0, 0), "no wrap");
        key(&mut palette, bytes(b"\x1b[6~"));
        assert_eq!(at(&palette), (1, 11));
        key(&mut palette, Key::Cursor(b'B'));
        assert_eq!(at(&palette), (2, 11));
        for _ in 0..3 {
            key(&mut palette, bytes(b"\x1b[6~"));
        }
        assert_eq!(at(&palette), (17, 11), "no wrap");
        assert_eq!(
            entries(&palette).0[11],
            padded("Exit the monitor", "Ctrl+5 then X")
        );
        key(&mut palette, bytes(b"\x1b[5~"));
        assert_eq!(at(&palette), (16, 0));
        key(&mut palette, Key::Cursor(b'A'));
        assert_eq!(at(&palette), (15, 0));
        key(&mut palette, Key::Keypad(b'p'));
        palette.input(&Routed::Focus(true), AREA, &available);
        assert_eq!(at(&palette), (15, 0));
    }

    /// KEY-07 (pure supplement): a click on an entry runs it as Enter does;
    /// on one that cannot run, on the query line, the border, outside the
    /// box, or a release, it does nothing, and the palette stays open.
    #[test]
    fn key_07_a_click_on_an_entry_runs_it_and_elsewhere_does_nothing() {
        let mut palette = opened();
        let take = Command::all().position(|each| each == TAKE).unwrap();
        let row = 3 + u16::try_from(take).unwrap();
        assert!(entries(&palette).0[take].starts_with("Take control"));
        assert_eq!(click(&mut palette, 20, row), None);
        assert_eq!(click(&mut palette, 2, 5), None, "outside");
        assert_eq!(click(&mut palette, 20, 2), None, "the query line");
        assert_eq!(click(&mut palette, LEFT, 5), None, "the border");
        let release = Mouse {
            code: 0,
            column: 21,
            row: 5,
            released: true,
        };
        assert_eq!(
            palette.input(&Routed::Mouse(release), AREA, &available),
            None
        );
        assert!(palette.is_open());
        let ran = click(&mut palette, 20, 4).map(|run| run.command);
        assert_eq!(ran, Some(DIRECT));
        assert!(!palette.is_open());
    }

    /// The palette drawn on a host `cols` wide, whose box is 60% of it.
    fn narrow(palette: &CommandPalette, cols: u16) -> Buffer {
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, 21));
        let look = Look {
            theme: Theme::new(None),
            available: &available,
            keys: &keys,
            bell: true,
            border: None,
        };
        palette.render(&look, Rect::new(0, 1, cols, 20), &mut buffer);
        buffer
    }

    /// KEY-07 (pure supplement): on a narrow host an entry's keys are cut
    /// to leave a space after its name.
    #[test]
    fn key_07_keys_cut_on_a_narrow_host_stay_a_space_from_the_name() {
        let mut palette = CommandPalette::new(vec![EXIT], 64);
        palette.open(Context::default());
        // A box of 22 cells, 20 inside: the name's 16, a space and 3.
        let lines = lines(&narrow(&palette, 37));
        assert_eq!(lines[3].trim(), "│Exit the monitor Ct…│");
    }

    /// KEY-07 (pure supplement): the matched letters a cut name loses are
    /// marked nowhere, not on the box's border beside it.
    #[test]
    fn key_07_letters_cut_off_a_name_do_not_mark_the_border() {
        let mut palette = CommandPalette::new(vec![EXIT], 64);
        palette.open(Context::default());
        typed(&mut palette, "exit the mo");
        // A box of 12 cells, 10 inside: the name's eleventh letter, the
        // last one typed, would be on the border.
        let buffer = narrow(&palette, 20);
        let lines = lines(&buffer);
        assert_eq!(lines[3].trim(), "│Exit the …│");
        assert_eq!(buffer[(5, 3)].fg, Color::Yellow, "a letter in view");
        assert_eq!(buffer[(15, 3)].symbol(), "│");
        assert_eq!(buffer[(15, 3)].fg, Color::DarkGray, "the border's own");
    }

    /// KEY-07 (pure supplement): on a host too short to show any entry,
    /// PageDown still moves by one, and Enter runs the entry it reached.
    #[test]
    fn key_07_page_down_moves_by_one_when_no_entry_fits() {
        let mut palette = opened();
        let short = Rect::new(0, 1, 80, 3);
        let mut press = |bytes: &[u8]| {
            let key = Routed::Key(Key::Bytes(bytes.to_vec()));
            palette.input(&key, short, &available)
        };
        assert_eq!(press(b"\x1b[6~"), None);
        let ran = press(b"\r").map(|run| run.command);
        assert_eq!(ran, Command::all().nth(1));
    }

    /// TST-07 (pure supplement): the palette names the bell's state in
    /// "Toggle bell", and every other command as it is.
    #[test]
    fn tst_07_toggle_bell_names_the_bells_state() {
        use climon2_monitor::command::ConsumerCommand;
        let bell = Command::Consumer(ConsumerCommand::Bell);
        assert_eq!(named(bell, true), "Toggle bell (on)");
        assert_eq!(named(bell, false), "Toggle bell (off)");
        let exit = Command::Consumer(ConsumerCommand::Exit);
        assert_eq!(named(exit, false), exit.name());
    }
}
