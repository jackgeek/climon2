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
    field,
    highlight::lit,
    paint::HostCursor,
    press::{Press, press},
    query,
    router::{Key, Routed},
    scroll_bar::Scrolled,
    theme::{self, Theme},
};
use climon2_monitor::{
    command::{Command, Context, Ranked, Unavailable, ranked},
    search::{Edit, Search},
    truncate,
};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};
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
    /// A command's keys as the palette shows them over what it was opened
    /// over: a relay command's say `in the dialog` while that is closed.
    pub(crate) keys: &'a dyn Fn(Command, &Context) -> Vec<String>,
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

/// The keys that move the highlight or run its entry; the others edit the
/// query.
const KEYS: [(Press<'static>, Handler); 5] = [
    (Press::Up, Opened::up),
    (Press::Down, Opened::down),
    (Press::PageUp, Opened::page_up),
    (Press::PageDown, Opened::page_down),
    (Press::Enter, Opened::enter),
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
        if entries.is_empty() {
            field::said(query::NO_COMMAND, layout.list, buffer);
        }
        let scrolled = Scrolled {
            total: entries.len(),
            shown: layout.list.height.into(),
            above: opened.first(entries.len(), layout.list.height),
        };
        dialog.scroll_bar(layout.list, scrolled, buffer);
        let shown = entries.iter().enumerate().skip(scrolled.above);
        for (row, (index, entry)) in layout.list.rows().zip(shown) {
            let highlighted = index == opened.highlight;
            let unavailable = (look.available)(entry.command, &opened.over).err();
            let drawn = Drawn {
                entry,
                highlighted,
                unavailable,
                over: &opened.over,
            };
            drawn.render(look, row, buffer);
        }
        query::draw(&opened.query, PLACEHOLDER, layout.query, buffer)
    }
}

impl Opened {
    /// Keys, pastes and mouse reports act; any other input does nothing.
    fn input(&mut self, input: &Routed, room: &Room<'_>) -> Outcome {
        match input {
            Routed::Key(Key::Escape) => Outcome::Close,
            Routed::Mouse(mouse) => self.mouse(*mouse, room),
            _ => self.key(input, room),
        }
    }

    /// A key the palette takes, or one or a paste for the query.
    fn key(&mut self, input: &Routed, room: &Room<'_>) -> Outcome {
        let pressed = press(input);
        let key = KEYS.iter().find(|(each, _)| Some(*each) == pressed);
        if let Some((_, run)) = key {
            return run(self, room);
        }
        let edit = query::edit(&mut self.query, input);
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
/// field, its rule and up to [`ENTRIES`] entries, or with none the line
/// that says so, its top where the height
/// that shows them all is centred, as far as there is room.
fn layout((under, lined): Under, count: usize) -> Layout {
    let tall = |entries: u16| entries + FIELD + dialog::frame_rows(false, lined);
    let full = (
        dialog::across(under.width, WIDEST),
        dialog::tallest(under, tall(ENTRIES)),
    );
    let full = dialog::centred(under, full);
    let outer = Rect {
        height: tall(cells(count).clamp(1, ENTRIES)).min(full.height),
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
    /// What the palette was opened over.
    over: &'a Context,
}

impl Drawn<'_> {
    /// The entry on the one-row `row`: its name, the matched letters in
    /// `palette.match`, and its keys in `palette.keys`, or why it cannot
    /// run, right-aligned in the room the name leaves, cut with `…`;
    /// highlighted or not, all of it in `palette.unavailable` when it cannot
    /// run.
    fn render(&self, look: &Look<'_>, row: Rect, buffer: &mut Buffer) {
        let highlight = self.highlighted.then(|| look.theme.palette_highlight());
        lit(highlight, row, buffer, |buffer| {
            self.text(look, row, buffer);
        });
    }

    /// The entry's text on `row`.
    fn text(&self, look: &Look<'_>, row: Rect, buffer: &mut Buffer) {
        let can_run = self.unavailable.is_none();
        if !can_run {
            theme::lay(buffer, row, look.theme.palette_unavailable());
        }
        let cells = usize::from(row.width);
        let name = named(self.entry.command, look.bell);
        let name = truncate(&name, cells);
        buffer.set_stringn(row.x, row.y, &name, cells, Style::new());
        let room = cells.saturating_sub(name.width() + 1);
        let right = self.right(look);
        let right = truncate(&right, room);
        let width = u16::try_from(right.width()).unwrap_or(row.width);
        let at = row.right() - width;
        buffer.set_stringn(at, row.y, &right, room, Style::new());
        if can_run {
            let keys = Rect {
                x: at,
                width,
                ..row
            };
            theme::lay(buffer, keys, look.theme.palette_keys());
        }
        let matched = look.theme.palette_match();
        query::mark(&self.entry.letters, name.width(), row, matched, buffer);
    }

    /// Its keys, saying so if nothing can change them, or why it cannot
    /// run now.
    fn right(&self, look: &Look<'_>) -> String {
        self.unavailable.map_or_else(
            || {
                let fixed = ["", " (fixed)"][usize::from(self.entry.command.fixed())];
                (look.keys)(self.entry.command, self.over).join(", ") + fixed
            },
            |why| why.to_string(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        dialog::tests::{BARE, LINED},
        router::{Begin, Pasted},
        theme::tests::{BRIGHT, Host, themed},
    };
    use climon2_monitor::command::{ConsumerCommand, LibraryCommand};
    use ratatui::style::{Color, Modifier};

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

    const PAIR: Command = Command::Consumer(ConsumerCommand::Pair);

    /// Pair relay's key says where it acts while what the palette was
    /// opened over is not the links dialog.
    fn keys(command: Command, over: &Context) -> Vec<String> {
        match command {
            PAIR if over.modal.is_none() => vec!["P in the dialog".to_owned()],
            PAIR => vec!["P".to_owned()],
            EXIT => vec!["Ctrl+5 then X".to_owned()],
            Command::Consumer(ConsumerCommand::FocusNext) => vec!["Ctrl+5 then Tab".to_owned()],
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
    /// in table order, keys right-aligned, a focus command's as fixed, the
    /// first highlighted.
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
        assert_eq!(shown, expected);
        assert_eq!(highlighted, Some(0));
        let mut short = CommandPalette::new(vec![EXIT], 64);
        short.open(Context::default());
        let (shown, _) = entries(&short);
        assert_eq!(shown, [padded("Exit the monitor", "Ctrl+5 then X")]);
        let mut taken = CommandPalette::new(vec![TAKE], 64);
        taken.open(Context::default());
        let reason = "Only on the take control screen";
        assert_eq!(entries(&taken).0, [padded("Take control", reason)]);
        let next = Command::Consumer(ConsumerCommand::FocusNext);
        let mut fixed = CommandPalette::new(vec![next], 64);
        fixed.open(Context::default());
        let shown_key = "Ctrl+5 then Tab (fixed)";
        assert_eq!(entries(&fixed).0, [padded("Focus next area", shown_key)]);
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
                over: &Context::default(),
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

    /// KEY-07 and LNK-03 (pure supplement, #1502): a relay command's entry
    /// shows its keys for what the palette was opened over, `P in the
    /// dialog` while the links dialog is closed, and is not in italic.
    #[test]
    fn key_07_a_relay_commands_entry_shows_its_key_in_the_dialog() {
        use climon2_monitor::command::Modal;
        let entry = |over: Context| {
            let mut palette = CommandPalette::new(Command::all().collect(), 64);
            palette.open(over);
            typed(&mut palette, "pair relay");
            let (buffer, _) = drawn(&palette);
            let italic = buffer[(TEXT, FIRST)].modifier.contains(Modifier::ITALIC);
            (entries(&palette).0[0].clone(), italic)
        };
        let closed = (padded("Pair relay", "P in the dialog"), false);
        assert_eq!(entry(Context::default()), closed);
        let dialog = Context {
            modal: Some(Modal::LinksDialog),
            ..Context::default()
        };
        assert_eq!(entry(dialog), (padded("Pair relay", "P"), false));
        // Beside the scroll bar's thumb (#1497) the key still ends in the
        // entry's last cell, the one before the bar.
        let mut palette = opened();
        for page in [b"\x1b[6~"; 4] {
            key(&mut palette, bytes(page));
        }
        key(&mut palette, bytes(b"\x1b[5~"));
        key(&mut palette, Key::Cursor(b'A'));
        let shown = entries(&palette).0;
        assert_eq!(shown[8], closed.0);
        let (buffer, _) = drawn(&palette);
        let cell = |x: u16| buffer[(x, FIRST + 8)].symbol().to_owned();
        assert_eq!((cell(73), cell(74)), ("g".to_owned(), "█".to_owned()));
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
        assert_eq!(entries(&palette).0, ["No command matches"]);
        assert_eq!(entries(&palette).1, None);
        let (buffer, _) = drawn(&palette);
        let italic = |x| buffer[(x, FIRST)].modifier == Modifier::ITALIC;
        assert!(italic(TEXT) && italic(TEXT + 17) && !italic(TEXT + 18));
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
    /// view, scrolling to keep it in view. The scroll bar (#1497) shows
    /// which entries those are, its thumb's ends at eighths of a cell.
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
        // The scroll bar, in the padding inside the line's right side
        // beside the 12 entries: 34 eighths of its 96 for 12 of 34.
        let bar = |palette: &CommandPalette| {
            let buffer = drawn(palette).0;
            let track = |y: u16| buffer[(74, y)].bg == Color::DarkGray;
            let on_track: Vec<u16> = (0..21).filter(|y| track(*y)).collect();
            assert_eq!(on_track, (FIRST..FIRST + 12).collect::<Vec<_>>());
            crate::scroll_bar::drawn(&buffer, 74, FIRST..FIRST + 12)
        };
        key(&mut palette, Key::Cursor(b'A'));
        assert_eq!(at(&palette), (0, 0), "no wrap");
        assert_eq!(bar(&palette), format!("████▆~{:7}", ""));
        key(&mut palette, bytes(b"\x1b[6~"));
        assert_eq!(at(&palette), (1, 11));
        assert_eq!(bar(&palette), format!("▅███▃~{:7}", ""));
        key(&mut palette, Key::Cursor(b'B'));
        assert_eq!(at(&palette), (2, 11));
        for _ in 0..3 {
            key(&mut palette, bytes(b"\x1b[6~"));
        }
        assert_eq!(at(&palette), (22, 11), "no wrap");
        assert_eq!(bar(&palette), format!("{:7}▂████", ""));
        assert_eq!(
            entries(&palette).0[11],
            padded("Exit the monitor", "Ctrl+5 then X")
        );
        key(&mut palette, bytes(b"\x1b[5~"));
        assert_eq!(at(&palette), (21, 0));
        key(&mut palette, Key::Cursor(b'A'));
        assert_eq!(at(&palette), (20, 0));
        assert_eq!(bar(&palette), format!("{:7}████▆~", ""));
        key(&mut palette, Key::Keypad(b'p'));
        palette.input(&Routed::Focus(true), AREA, &available);
        assert_eq!(at(&palette), (20, 0));
    }

    /// KEY-07 (pure supplement, #1497; chrome.md, "Scroll bars"): with
    /// every matching entry in view the scroll bar shows only its track,
    /// beside those entries or the line that says none matches.
    #[test]
    fn key_07_a_list_that_fits_shows_only_the_scroll_bars_track() {
        let mut palette = opened();
        for (query, least) in [("exit", 1), ("zzzz", 0)] {
            typed(&mut palette, query);
            let (buffer, listed) = (drawn(&palette).0, entries(&palette).0.len());
            assert!(listed >= least && listed < 12, "{query}: {listed}");
            let track = |y: u16| buffer[(74, y)].bg == Color::DarkGray;
            let on_track: Vec<u16> = (0..21).filter(|y| track(*y)).collect();
            let rows = FIRST + u16::try_from(listed.max(1)).unwrap();
            assert_eq!(on_track, (FIRST..rows).collect::<Vec<_>>(), "{query}");
            let bar = crate::scroll_bar::drawn(&buffer, 74, FIRST..rows);
            assert_eq!(bar.trim(), "", "{query}");
        }
    }

    /// KEY-07 (pure supplement): on a host too short to show any entry,
    /// PageDown still moves by one, and Enter runs the entry it reached.
    #[test]
    fn key_07_page_down_moves_by_one_when_no_entry_fits() {
        let mut palette = opened();
        let short = Rect::new(0, 1, 80, 3);
        let mut press = |bytes: &[u8]| {
            let key = Routed::Key(Key::Bytes(bytes.to_vec()));
            palette.input(&key, (short, true), &available)
        };
        assert_eq!(press(b"\x1b[6~"), None);
        let ran = press(b"\r").map(|run| run.command);
        assert_eq!(ran, Command::all().nth(1));
    }

    /// The palette drawn on a host `cols` wide, which its box fills.
    fn narrow(palette: &CommandPalette, cols: u16) -> Buffer {
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, 21));
        let look = Look {
            theme: Theme::new(None),
            available: &available,
            keys: &keys,
            bell: true,
        };
        palette.render(&look, (Rect::new(0, 1, cols, 20), LINED), &mut buffer);
        buffer
    }

    /// KEY-07 (pure supplement): on a narrow host an entry's keys are cut
    /// to leave a space after its name.
    #[test]
    fn key_07_keys_cut_on_a_narrow_host_stay_a_space_from_the_name() {
        let mut palette = CommandPalette::new(vec![EXIT], 64);
        palette.open(Context::default());
        // A box of 24 cells, 20 inside its padding: the name's 16, a space
        // and 3.
        let lines = lines(&narrow(&palette, 24));
        assert_eq!(lines[5], "│ Exit the monitor Ct… │");
    }

    /// KEY-07 (pure supplement): the matched letters a cut name loses are
    /// marked nowhere, not on the box's border beside it.
    #[test]
    fn key_07_letters_cut_off_a_name_do_not_mark_the_border() {
        let mut palette = CommandPalette::new(vec![EXIT], 64);
        palette.open(Context::default());
        typed(&mut palette, "exit the mo");
        // A box of 13 cells, 9 inside its padding: the name's tenth and
        // eleventh letters, the last two typed, would be on the padding and
        // the border.
        let buffer = narrow(&palette, 13);
        let lines = lines(&buffer);
        assert_eq!(lines[5], "│ Exit the… │");
        assert_eq!(buffer[(2, 5)].fg, Color::Yellow, "a letter in view");
        assert_eq!([11, 12].map(|x| buffer[(x, 5)].symbol()), [" ", "│"]);
        let marked = [11, 12].map(|x| buffer[(x, 5)].fg == Color::Yellow);
        assert_eq!(marked, [false; 2]);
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

    /// KEY-07 and SET-01 (pure supplement, #2054): `palette.match` styles
    /// the matched letters alone, on an unavailable command too,
    /// `palette.keys` an entry's keys alone, and `palette.unavailable` the
    /// whole entry of a command that cannot run, its reason included. On a
    /// highlighted row each keeps its colour, and an inverted one is the
    /// other way about where that row is reversed.
    #[test]
    fn key_07_the_settings_style_the_letters_the_keys_and_what_cannot_run() {
        let config = "[tui.theme.palette]\n\
             match = { color = \"cyan\", bold = false, inverted = true }\n\
             keys = { color = \"magenta\", inverted = true }\n\
             unavailable = { color = \"red\", italic = false }\n";
        let mut palette = CommandPalette::new(vec![EXIT, TAKE], 64);
        palette.open(Context::default());
        typed(&mut palette, "t");
        let lines = lines_of(&palette);
        // Each entry's row, in the order the search lists them.
        let at = |name: &str| lines.iter().position(|line| line.contains(name)).unwrap() as u16;
        let (exit, take) = (at("Exit the monitor"), at("Take control"));
        for (host, reverses) in [(Host::Silent, true), (Host::Bright, false)] {
            for _ in 0..2 {
                key(&mut palette, Key::Cursor(b'B'));
                let first = entries(&palette).1 == Some(0);
                let (buffer, _) = drawn_in(&palette, themed(config, host));
                let shown = |x: u16, y: u16| {
                    let cell = &buffer[(x, y)];
                    let reversed = cell.modifier.contains(Modifier::REVERSED);
                    let rest = cell.modifier - Modifier::REVERSED;
                    assert_eq!(rest, Modifier::empty(), "{x},{y}");
                    (cell.fg, reversed)
                };
                for y in [exit, take] {
                    let row = reverses && first == (y == FIRST);
                    let entry = [Color::Reset, Color::Red][usize::from(y == take)];
                    // The t of "the", and "Take control"'s first.
                    let letter = TEXT + [5, 0][usize::from(y == take)];
                    let brightened = !reverses && first == (y == FIRST);
                    let behind = [Color::Reset, BRIGHT][usize::from(brightened)];
                    assert_eq!(buffer[(TEXT + 1, y)].bg, behind);
                    assert_eq!(shown(TEXT + 1, y), (entry, row), "{host:?} {y}");
                    // An inverted letter's fill is its colour, brightened
                    // with its row where the host said what it is.
                    assert_eq!(shown(letter, y), (Color::Cyan, !row), "{host:?} {y}");
                    let right = [(Color::Magenta, !row), (entry, row)];
                    let right = right[usize::from(y == take)];
                    let end = TEXT + INNER as u16 - 1;
                    assert_eq!(shown(end, y), right, "{host:?} {y}");
                    // Between the name and its keys or reason.
                    assert_eq!(shown(TEXT + 20, y), (entry, row), "{host:?} {y}");
                }
                let keys = magenta(&buffer, exit);
                assert_eq!(keys, "Ctrl+5 then X");
            }
        }
    }

    /// The cells of host row `y` drawn in magenta, as text.
    fn magenta(buffer: &Buffer, y: u16) -> String {
        let cells = (0..80).map(|x| &buffer[(x, y)]);
        let cells = cells.filter(|cell| cell.fg == Color::Magenta);
        cells.map(|cell| cell.symbol()).collect()
    }
}
