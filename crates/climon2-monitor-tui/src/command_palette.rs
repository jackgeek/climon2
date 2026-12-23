//! The command palette (#852; docs/for-humans/behaviour/monitor/keys.md,
//! "Command palette"): an untitled [dialog](crate::dialog) at most 72
//! cells wide: the query in its `[ Type a command ]` field, a rule, then up
//! to 12 entries, scrolling beyond that. It is centred on the height that
//! shows 12, so the field stays put while the query filters the list. Each
//! entry is a command's name, the
//! letters the query matched in `palette.match`, with its keys
//! right-aligned, spelled for the key mode; one that cannot run now is in
//! italic with its reason in place of its keys. The library's matcher
//! orders the entries ([`ranked`]); the commands run from the palette this
//! run, which it keeps in memory only, come first while the query is empty.
//!
//! Typing, Backspace, Left, Right, Home and End edit the query, and a paste
//! goes in as one line, as in the session search. Up, Down, PageUp and
//! PageDown move the highlight without wrapping. Enter, or a click
//! on an entry, runs it and closes the palette, unless it cannot run now:
//! then nothing happens, as for a click outside. Escape closes. A command
//! runs on what the palette was opened over (KEY-05). A wheel notch over it
//! moves the highlight an entry, as Up and Down do.
use crate::{
    dialog::{self, cells},
    highlight::lit,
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
    layout::Rect,
    style::{Modifier, Style},
};
use unicode_width::UnicodeWidthStr;

mod mouse;

/// The most entries in view at once.
const ENTRIES: u16 = 12;
/// The palette's most cells across.
const WIDEST: u16 = 72;
/// The rows of the query's field and the rule under it.
const FIELD: u16 = 2;
/// What an empty field shows after its cursor.
const PLACEHOLDER: &str = "Type a command";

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

/// Where dialogs may be drawn: the host below the band, and whether chrome
/// draws their line.
pub(crate) type Under = (Rect, bool);

/// What an entry list is acted on in: its entries, where the palette may
/// be drawn and what can run.
struct Room<'a> {
    entries: &'a [Ranked],
    under: Under,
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

    /// Tells the open palette whether a text selection is held now, and
    /// whether Snapshot mode is on. What it was opened over stays
    /// (KEY-05), but a text selection or the mode can end while it is
    /// open, and Copy selection is offered only while there is something
    /// to copy (text-selection.md, "Copying").
    pub(crate) fn told(&mut self, text_selected: bool, snapshot: bool) {
        if let Some(opened) = &mut self.opened {
            opened.over.text_selected = text_selected;
            opened.over.snapshot = snapshot;
        }
    }

    pub(crate) fn close(&mut self) {
        self.opened = None;
    }

    /// The entries for the open palette's query.
    fn entries(&self, opened: &Opened) -> Vec<Ranked> {
        ranked(opened.query.text(), &self.offered, &self.recent)
    }

    /// Acts on input for the palette drawn in `under`: the command it runs,
    /// if any, which closes it and becomes the most recent.
    pub(crate) fn input(
        &mut self,
        input: &Routed,
        under: Under,
        available: Available<'_>,
    ) -> Option<Run> {
        let mut opened = self.opened.take()?;
        let entries = self.entries(&opened);
        let room = Room {
            entries: &entries,
            under,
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

    /// Where the open palette is in `under`, which a click outside closes,
    /// and its query line, which a toast keeps clear of (#859).
    pub(crate) fn places(&self, under: Under) -> Option<(Rect, Rect)> {
        let opened = self.opened.as_ref()?;
        let layout = layout(under, self.entries(opened).len());
        Some((layout.outer, layout.query))
    }

    /// Draws the open palette in `under`, the host below the band; returns
    /// the query's cursor.
    pub(crate) fn render(
        &self,
        look: &Look<'_>,
        (under, dialog): (Rect, dialog::Look),
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        let opened = self.opened.as_ref()?;
        let entries = self.entries(opened);
        let layout = layout((under, dialog.lined), entries.len());
        dialog.draw(layout.outer, "", buffer);
        if let Some(row) = layout.rule {
            dialog.rule(layout.outer, row, buffer);
        }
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
    let rows = layout(room.under, room.entries.len()).list.height;
    usize::from(rows).max(1)
}

fn found<T: PartialEq>(keys: &[(T, Handler)], key: &T) -> Option<Handler> {
    keys.iter()
        .find(|(each, _)| each == key)
        .map(|(_, handler)| *handler)
}

/// Where the open palette's parts are.
struct Layout {
    /// The whole dialog.
    outer: Rect,
    query: Rect,
    /// The host row of the rule under the query, with room for it.
    rule: Option<u16>,
    list: Rect,
}

/// The palette in `under` with `count` entries: as high as the query's
/// field, its rule and up to [`ENTRIES`] entries, its top where the height
/// that shows them all is centred, as far as there is room.
fn layout((under, lined): Under, count: usize) -> Layout {
    let tall = |entries: u16| entries + FIELD + dialog::frame_rows(false, lined);
    let full = (
        dialog::across(under.width, WIDEST),
        dialog::tallest(under, tall(ENTRIES)),
    );
    let full = dialog::centred(under, full);
    let outer = Rect {
        height: tall(cells(count).min(ENTRIES)).min(full.height),
        ..full
    };
    let inner = dialog::inside(outer, false, lined).text;
    let field = FIELD.min(inner.height);
    let query = Rect {
        height: inner.height.min(1),
        ..inner
    };
    let list = Rect {
        y: inner.y + field,
        height: inner.height - field,
        ..inner
    };
    Layout {
        outer,
        query,
        rule: (field == FIELD).then_some(inner.y + 1),
        list,
    }
}

/// The query between `[ ` and ` ]`, scrolled to keep its cursor in view,
/// or, while it is empty, the placeholder in italic after the cursor's
/// cell; returns the cursor, unless the line has no room.
fn query_line(query: &Search, area: Rect, buffer: &mut Buffer) -> Option<HostCursor> {
    let field = Rect {
        x: area.x + 2,
        width: area.width.saturating_sub(4),
        ..area
    };
    if field.is_empty() {
        return None;
    }
    let bracket = Style::new().bold();
    buffer.set_string(area.x, area.y, "[", bracket);
    buffer.set_string(area.right() - 1, area.y, "]", bracket);
    let room = usize::from(field.width);
    let (shown, cursor) = query.shown(room);
    buffer.set_stringn(field.x, field.y, shown, room, Style::new());
    if query.text().is_empty() {
        let shown = truncate(PLACEHOLDER, room - 1);
        buffer.set_string(field.x + 1, field.y, shown, Style::new().italic());
    }
    Some(HostCursor {
        column: field.x + cells(cursor),
        row: field.y,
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
    /// highlighted or not, italic when it cannot run.
    fn render(&self, look: &Look<'_>, row: Rect, buffer: &mut Buffer) {
        let highlight = self.highlighted.then(|| look.theme.palette_highlight());
        lit(highlight, row, buffer, |buffer| {
            self.text(look, row, buffer);
        });
    }

    /// The entry's text on `row`.
    fn text(&self, look: &Look<'_>, row: Rect, buffer: &mut Buffer) {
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
        let italic = [Modifier::empty(), Modifier::ITALIC][usize::from(self.unavailable.is_some())];
        Style::new().add_modifier(italic)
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
    use crate::{
        dialog::tests::{BARE, LINED},
        router::Pasted,
    };
    use climon2_monitor::command::{ConsumerCommand, LibraryCommand};
    use ratatui::style::Color;

    pub(super) const TAKE: Command = Command::Library(LibraryCommand::TakeControl);
    const EXIT: Command = Command::Consumer(ConsumerCommand::Exit);
    pub(super) const DIRECT: Command = Command::Consumer(ConsumerCommand::DirectMode);
    const PREFIXED: Command = Command::Consumer(ConsumerCommand::PrefixedMode);
    /// An 80x21 host below a one-row band, with chrome on; the palette is
    /// 72 cells wide from column 4 and, on its full height, 16 rows from
    /// row 2.
    pub(super) const AREA: Under = (Rect::new(0, 1, 80, 20), true);
    /// The palette's left line, the text's first column and its cells, and
    /// the first entry's row.
    pub(super) const LEFT: u16 = 4;
    const TEXT: u16 = 6;
    const INNER: usize = 68;
    pub(super) const FIRST: u16 = 5;

    pub(super) fn opened() -> CommandPalette {
        let mut palette = CommandPalette::new(Command::all().collect(), 64);
        palette.open(Context::default());
        palette
    }

    /// Take control cannot run: the session is controlled here.
    pub(super) fn available(command: Command, _: &Context) -> Result<(), Unavailable> {
        if command == TAKE {
            return Err(Unavailable::NoTakeControlScreen);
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

    pub(super) fn typed(palette: &mut CommandPalette, text: &str) {
        for byte in text.bytes() {
            assert_eq!(key(palette, bytes(&[byte])), None);
        }
    }

    fn drawn(palette: &CommandPalette) -> (Buffer, Option<HostCursor>) {
        drawn_in(palette, Theme::new(None))
    }

    fn drawn_in(palette: &CommandPalette, theme: Theme) -> (Buffer, Option<HostCursor>) {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 80, 21));
        let look = Look {
            theme,
            available: &available,
            keys: &keys,
            bell: true,
        };
        let cursor = palette.render(&look, (AREA.0, LINED), &mut buffer);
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
    pub(super) fn entries(palette: &CommandPalette) -> (Vec<String>, Option<usize>) {
        let (buffer, _) = drawn(palette);
        let mut shown = Vec::new();
        let mut highlighted = None;
        for y in FIRST..buffer.area.height {
            if buffer[(LEFT, y)].symbol() != "│" {
                break;
            }
            let line: String = (TEXT..TEXT + 68).map(|x| buffer[(x, y)].symbol()).collect();
            if buffer[(TEXT, y)].modifier.contains(Modifier::REVERSED) {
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

    /// KEY-07 and CHR-11 (pure supplement): an untitled dialog, centred and
    /// 72 cells wide: the query's field with the cursor and, while it is
    /// empty, its placeholder in italic; a rule; then the first 12 entries
    /// in table order, keys right-aligned, the first highlighted.
    #[test]
    fn key_07_the_palette_is_an_untitled_dialog_of_twelve_entries() {
        let palette = opened();
        let (buffer, cursor) = drawn(&palette);
        let lines = lines(&buffer);
        assert_eq!(lines[1].trim(), "");
        let edge = "─".repeat(70);
        assert_eq!(lines[2], format!("{0}╭{edge}╮{0}", " ".repeat(4)));
        assert_eq!(
            lines[3],
            format!("{0}│ [  {1:<63} ] │{0}", " ".repeat(4), "Type a command")
        );
        assert_eq!(lines[4], format!("{0}├{edge}┤{0}", " ".repeat(4)));
        let italic = |x| buffer[(x, 3)].modifier.contains(Modifier::ITALIC);
        assert!(!italic(8) && italic(9) && italic(22) && !italic(23));
        assert!(buffer[(6, 3)].modifier.contains(Modifier::BOLD));
        assert!(buffer[(73, 3)].modifier.contains(Modifier::BOLD));
        assert_eq!(
            cursor,
            Some(HostCursor {
                column: 8,
                row: 3,
                style: 0
            })
        );
        assert_eq!(lines[17], format!("{0}╰{edge}╯{0}", " ".repeat(4)));
        assert_eq!(lines[18].trim(), "");
        let (shown, highlighted) = entries(&palette);
        let all: Vec<Command> = Command::all().collect();
        let mut expected = names(&all[..12]);
        expected[0] = padded("Command palette", "Ctrl+P, Ctrl+5 then P");
        expected[11] = padded("Take control", "Only on the take control screen");
        assert_eq!(shown, expected);
        assert_eq!(highlighted, Some(0));
        let mut short = CommandPalette::new(vec![EXIT], 64);
        short.open(Context::default());
        let (shown, _) = entries(&short);
        assert_eq!(shown, [padded("Exit the monitor", "Ctrl+5 then X")]);
        let lines = lines_of(&short);
        assert!(
            lines[2].contains('╭') && lines[6].contains('╰'),
            "{lines:#?}"
        );
    }

    /// KEY-07 (pure supplement): the field stays put while the query
    /// filters the list, and shows no placeholder once it holds a
    /// character; with chrome off there is no line and no heading.
    #[test]
    fn key_07_the_field_stays_put_while_the_list_filters() {
        let mut palette = opened();
        typed(&mut palette, "keys mode");
        let lines = lines_of(&palette);
        assert_eq!(lines[3].trim(), format!("│ [ {:<64} ] │", "keys mode"));
        assert!(lines[7].contains('╰'), "two entries: {lines:#?}");
        let mut buffer = Buffer::empty(Rect::new(0, 0, 80, 21));
        let look = Look {
            theme: Theme::new(None),
            available: &available,
            keys: &keys,
            bell: true,
        };
        palette.render(&look, (AREA.0, BARE), &mut buffer);
        let bare = self::lines(&buffer);
        // 14 rows centred on 21.
        assert_eq!(
            bare[3],
            format!("{0} [ {1:<66} ] {0}", " ".repeat(4), "keys mode")
        );
        assert_eq!(bare[4].trim(), "─".repeat(70));
        assert!(bare[5].starts_with("     Direct keys mode"), "{bare:#?}");
        assert_eq!(
            palette.places((AREA.0, false)).map(|(_, query)| query),
            Some(Rect::new(5, 3, 70, 1))
        );
        let (outer, query) = palette.places(AREA).unwrap();
        assert_eq!(query, Rect::new(6, 3, 68, 1));
        assert_eq!(outer, Rect::new(4, 2, 72, 6), "the whole box");
    }

    /// KEY-07 and CHR-11 (pure supplement): on a host too short for its
    /// list the palette still shows its field, and with no room at all it
    /// draws nothing.
    #[test]
    fn key_07_a_short_host_keeps_the_field() {
        let palette = opened();
        let shown = |rows: u16| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 30, rows + 1));
            let look = Look {
                theme: Theme::new(None),
                available: &available,
                keys: &keys,
                bell: true,
            };
            let under = (Rect::new(0, 1, 30, rows), LINED);
            let cursor = palette.render(&look, under, &mut buffer);
            (
                lines(&buffer),
                cursor.map(|cursor| (cursor.column, cursor.row)),
            )
        };
        let (rows, cursor) = shown(3);
        assert_eq!(rows[2], "│ [  Type a command        ] │");
        assert!(rows[3].starts_with('╰') && rows[0].trim().is_empty());
        assert_eq!(cursor, Some((4, 2)));
        let (rows, _) = shown(4);
        assert!(
            rows[3].starts_with('├') && rows[4].starts_with('╰'),
            "{rows:#?}"
        );
        let (rows, _) = shown(5);
        assert!(rows[4].starts_with("│ Command palette"), "{rows:#?}");
        let mut buffer = Buffer::empty(Rect::new(0, 0, 30, 3));
        let look = Look {
            theme: Theme::new(None),
            available: &available,
            keys: &keys,
            bell: true,
        };
        assert_eq!(
            palette.render(&look, (Rect::ZERO, LINED), &mut buffer),
            None
        );
        assert_eq!(buffer, Buffer::empty(buffer.area));
    }

    /// CHR-11 (pure supplement): with chrome off the untitled palette has
    /// no row of its own round its field, rule and entries.
    #[test]
    fn chr_11_the_palette_with_chrome_off_has_no_frame_rows() {
        let bare = layout((AREA.0, false), 3);
        assert_eq!((bare.outer.height, bare.list.height), (3 + FIELD, 3));
        let lined = layout(AREA, 3);
        assert_eq!((lined.outer.height, lined.list.height), (5 + FIELD, 3));
    }

    /// KEY-07 (pure supplement): an entry's keys are cut to leave a blank
    /// cell after its name, and a cut name marks no letter past its row.
    #[test]
    fn key_07_a_narrow_entry_cuts_its_keys_and_marks_within_its_name() {
        let entry = Ranked {
            command: EXIT,
            letters: vec![0, 10, 12],
        };
        let drawn = |cells: u16| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 1));
            let look = Look {
                theme: Theme::new(None),
                available: &available,
                keys: &keys,
                bell: true,
            };
            let drawn = Drawn {
                entry: &entry,
                highlighted: false,
                unavailable: None,
            };
            drawn.render(&look, Rect::new(0, 0, cells, 1), &mut buffer);
            buffer
        };
        let narrow = drawn(29);
        assert_eq!(
            lines(&narrow)[0].trim_end(),
            "Exit the monitor Ctrl+5 then…"
        );
        let cut = drawn(10);
        assert_eq!(lines(&cut)[0].trim_end(), "Exit the …");
        let marked: Vec<u16> = (0..40)
            .filter(|x| cut[(*x, 0)].fg == Color::Yellow)
            .collect();
        assert_eq!(marked, [0]);
    }

    fn lines_of(palette: &CommandPalette) -> Vec<String> {
        lines(&drawn(palette).0)
    }

    /// KEY-07 (pure supplement, #1477): where the host allows, the
    /// highlighted entry is brightened across the list, its matched letters
    /// still yellow; no other entry changes.
    #[test]
    fn key_07_the_highlighted_entry_brightens() {
        use crate::theme::tests::{BRIGHT, bright};
        let mut palette = opened();
        typed(&mut palette, "kys mod");
        let (buffer, _) = drawn_in(&palette, bright());
        for x in TEXT..TEXT + 68 {
            assert_eq!(
                (buffer[(x, 5)].bg, buffer[(x, 6)].bg),
                (BRIGHT, Color::Reset)
            );
        }
        let letter = &buffer[(13, 5)];
        assert_eq!(
            (letter.fg, letter.modifier),
            (Color::Yellow, Modifier::BOLD)
        );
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
        assert_eq!(cursor.map(|cursor| cursor.column), Some(15));
        let yellow = |x: u16, y: u16| buffer[(x, y)].fg == Color::Yellow;
        let marked: Vec<u16> = (6..74).filter(|x| yellow(*x, 5)).collect();
        // "Direct keys mode": k, y, s, the space, m, o, d.
        assert_eq!(marked, [13, 15, 16, 17, 18, 19, 20]);
        assert!(
            buffer[(13, 5)]
                .modifier
                .contains(Modifier::BOLD | Modifier::REVERSED)
        );
        // "Prefixed keys mode", not highlighted, has its k at 9.
        assert_eq!(buffer[(15, 6)].modifier, Modifier::BOLD);
        for edit in [
            Key::Cursor(b'D'),
            Key::Cursor(b'D'),
            Key::Cursor(b'D'),
            bytes(b"\x7f"),
        ] {
            key(&mut palette, edit);
        }
        typed(&mut palette, " ");
        assert_eq!(drawn(&palette).1.map(|cursor| cursor.column), Some(12));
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
        assert_eq!(drawn(&palette).1.map(|cursor| cursor.column), Some(13));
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
            [padded("Take control", "Only on the take control screen")]
        );
        assert!(buffer[(6, 5)].modifier.contains(Modifier::ITALIC));
        assert!(buffer[(73, 5)].modifier.contains(Modifier::ITALIC));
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

    /// CLP-04 (pure supplement, #1508): the palette is told whether a text
    /// selection is held as that changes while it is open, so Copy
    /// selection is offered only while there is one to copy: once it has
    /// ended, the entry is unavailable and Enter on it runs nothing; the
    /// rest of what the palette was opened over stays. A closed palette
    /// is told nothing.
    #[test]
    fn clp_04_the_open_palette_learns_that_the_text_selection_ended() {
        let copy = Command::Consumer(ConsumerCommand::CopySelection);
        let held = |command, context: &Context| {
            if command == copy && !context.text_selected {
                return Err(Unavailable::NoTextSelected);
            }
            Ok(())
        };
        let enter =
            |palette: &mut CommandPalette| palette.input(&Routed::Key(bytes(b"\r")), AREA, &held);
        let over = Context {
            drawer_focused: true,
            text_selected: true,
            ..Context::default()
        };
        let mut palette = CommandPalette::new(vec![copy], 64);
        palette.told(false, false);
        assert!(!palette.is_open());
        palette.open(over.clone());
        palette.told(false, false);
        assert_eq!(enter(&mut palette), None);
        assert!(palette.is_open(), "nothing ran");
        palette.told(true, false);
        let ran = enter(&mut palette);
        assert_eq!(
            ran,
            Some(Run {
                command: copy,
                over
            })
        );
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
        assert_eq!(at(&palette), (19, 11), "no wrap");
        assert_eq!(
            entries(&palette).0[11],
            padded("Exit the monitor", "Ctrl+5 then X")
        );
        key(&mut palette, bytes(b"\x1b[5~"));
        assert_eq!(at(&palette), (18, 0));
        key(&mut palette, Key::Cursor(b'A'));
        assert_eq!(at(&palette), (17, 0));
        key(&mut palette, Key::Keypad(b'p'));
        palette.input(&Routed::Focus(true), AREA, &available);
        assert_eq!(at(&palette), (17, 0));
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
