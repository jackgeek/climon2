//! How the links dialog looks (links-dialog.md, "The look"; #863): a box
//! just below the status drawer or bar, centred, 80% of the host's width
//! and as tall as its content up to the host's height minus 4. With chrome
//! on it has a rounded bright black border with ` links ` set into its top;
//! with chrome off no frame, on the drawer tint. Inside: the table of
//! relays (name, state, release, address and when each last linked) under
//! bold headings, the highlighted row reversed but for its state; after a
//! separator the detail strip and any message; after another the key bar,
//! while key hints are on. With no relays, what a relay is and how to get a
//! PIN. A form replaces all but the border, its focused field showing the
//! terminal's cursor; the forget confirmation is a box of its own over the
//! dialog. Every text is cut with `…` to the room it has, and every
//! relay's text arrives from the monitor library already shown literally.
use super::{
    LinksDialog,
    field::Field,
    forms::{Editing, Forgetting, Form, Naming, Pairing},
};
use crate::{keys::select_key, paint::HostCursor, theme::Theme};
use climon2_core::keys::ControlKey;
use climon2_monitor::{RelayView, command::ConsumerCommand, truncate};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Margin, Rect},
    style::{Color, Style},
    symbols::border::ROUNDED,
    text::{Line, Span},
    widgets::{Block, Clear, Padding, Paragraph, Widget},
};
use unicode_width::UnicodeWidthStr;

/// The dialog's title, set into its top border with chrome on.
const TITLE: &str = " links ";

/// The table's headings.
const HEADINGS: [&str; 5] = ["NAME", "STATE", "VERSION", "ADDRESS", "LAST LINKED"];
/// The cells of the columns of a set width: STATE holds `Disconnected`
/// padded one space each side, LAST LINKED a date; VERSION is cut beyond
/// 14.
const STATE: usize = 14;
const VERSION: usize = 14;
const LAST: usize = 11;
/// The most cells NAME takes: the rest go to ADDRESS.
const NAME: usize = 20;
/// The cells between two columns.
const GAP: usize = 2;
/// The cells of a form's label column: `Address` and a space.
const LABEL: usize = 8;

/// What the dialog is drawn with.
#[derive(Clone, Copy)]
pub(crate) struct Look<'a> {
    pub(crate) relays: &'a [RelayView],
    pub(crate) theme: Theme,
    /// Chrome on draws its frame.
    pub(crate) chrome: bool,
    /// The drawers' background with chrome off, if it can be made.
    pub(crate) tint: Option<Color>,
    /// The selected session's colour, which the border takes; bright
    /// black without one (#861).
    pub(crate) border: Option<Color>,
}

/// What a drawn dialog tells the frame: where the forget confirmation is,
/// which a toast keeps clear of (#859), and where the terminal's cursor
/// shows, in a form's focused field.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Drawn {
    pub(crate) confirmation: Option<Rect>,
    pub(crate) cursor: Option<HostCursor>,
}

/// One line of the dialog's content.
enum Part {
    Text(Line<'static>),
    /// A `─` separator across the content.
    Separator,
    /// A table row, `highlighted` or not, its state label's cells drawn in
    /// its state's style alone, if it has one.
    Row {
        line: Line<'static>,
        highlighted: bool,
        state: Option<Style>,
    },
    /// A form's field: its label, what it shows and whether it has the
    /// focus.
    Field {
        label: &'static str,
        field: Field,
        focused: bool,
    },
}

impl LinksDialog {
    /// Draws the dialog over `area`, the host below the status drawer or
    /// bar, while it is open; then any forget confirmation over it.
    pub(crate) fn render(&self, look: Look<'_>, area: Rect, buffer: &mut Buffer) -> Drawn {
        self.table.set(None);
        if !self.open {
            return Drawn::default();
        }
        let frame = Frame::new(area, look.chrome);
        let parts = self.parts(look, frame);
        let content = frame.draw(parts.len(), look, buffer);
        let cursor = draw_parts(parts, &content, look.theme, buffer);
        let confirmation = self.forgetting().map(|asked| boxed(asked, area, buffer));
        Drawn {
            confirmation,
            cursor,
        }
    }

    /// What the dialog's box holds: the open form, or the table under no
    /// form or the forget confirmation, which draws its own box.
    fn parts(&self, look: Look<'_>, frame: Frame) -> Vec<Part> {
        let (title, form) = match &self.form {
            Some(Form::Pair(pairing)) => (pairing.title(), pairing.parts(self.prefix)),
            Some(Form::Naming(naming)) => ("Name the relay", naming.parts(self.prefix)),
            Some(Form::Edit(editing)) => ("Edit the relay", editing.parts(self.prefix)),
            _ => return self.table_parts(look, frame),
        };
        self.form_parts(title, form, frame.room())
    }

    /// The forget confirmation, while it is open.
    fn forgetting(&self) -> Option<&Forgetting> {
        match &self.form {
            Some(Form::Forget(forgetting)) => Some(forgetting),
            _ => None,
        }
    }

    /// The table, the detail strip, the message and the key bar, as many
    /// relays' rows as `frame` has room for, the highlighted one in view.
    fn table_parts(&self, look: Look<'_>, frame: Frame) -> Vec<Part> {
        let room = frame.room();
        let highlighted = self.highlighted(look.relays);
        let after = self.after(highlighted, room);
        let mut parts = Vec::new();
        if look.relays.is_empty() {
            let pair = self.key_of(ConsumerCommand::Pair).unwrap_or("P");
            parts.extend(
                empty(pair)
                    .iter()
                    .map(|line| Part::Text(clipped(line, room))),
            );
        } else {
            let widths = widths(room);
            let heading = Line::from(row(&HEADINGS.map(str::to_owned), widths));
            parts.push(Part::Text(fit(heading, room).style(Style::new().bold())));
            let visible = frame.lines().saturating_sub(after.len() + 1).max(1);
            let at = self.index(look.relays);
            let first = (at + 1).saturating_sub(visible);
            let shown = look.relays.iter().enumerate().skip(first).take(visible);
            parts.extend(
                shown.map(|(index, relay)| {
                    table_row(relay, (look.theme, widths, room), index == at)
                }),
            );
            self.table.set(Some((frame.rows(1, visible), first)));
        }
        parts.extend(after);
        parts
    }

    /// What follows the table: the detail strip and any message after a
    /// separator, then the key bar after another while key hints are on.
    fn after(&self, highlighted: Option<&RelayView>, room: usize) -> Vec<Part> {
        let mut after = Vec::new();
        let detail = highlighted.map_or_else(Vec::new, |relay| detail(relay, room));
        let messages = [self.said.as_deref(), self.notice.as_deref()];
        let messages = messages.into_iter().flatten();
        let messages: Vec<_> = messages
            .map(|said| Part::Text(clipped(said, room)))
            .collect();
        if !detail.is_empty() || !messages.is_empty() {
            after.push(Part::Separator);
        }
        after.extend(detail);
        after.extend(messages);
        if self.hints {
            after.push(Part::Separator);
            after.push(Part::Text(clipped(&self.key_bar(highlighted), room)));
        }
        after
    }

    /// The key bar: the relay commands that apply to the highlighted
    /// relay, each with its key in the dialog, then Escape's.
    fn key_bar(&self, highlighted: Option<&RelayView>) -> String {
        let offers = highlighted.map(|relay| relay.offers).unwrap_or_default();
        let relay = highlighted.is_some();
        let pair = ["Pair", "Pair again"][usize::from(offers.pair_again)];
        let listed = [
            (ConsumerCommand::Pair, true, pair),
            (ConsumerCommand::Disconnect, offers.disconnect, "Disconnect"),
            (ConsumerCommand::Reconnect, offers.reconnect, "Reconnect"),
            (ConsumerCommand::Edit, relay, "Edit"),
            (ConsumerCommand::Forget, relay, "Forget"),
        ];
        let shown = listed.into_iter().filter(|(_, applies, _)| *applies);
        let named = shown.filter_map(|(command, _, name)| {
            let key = self.key_of(command)?;
            Some(format!("{key} {name}"))
        });
        let close = format!("{} Close", cancel_key(self.prefix));
        named.chain([close]).collect::<Vec<_>>().join("  ")
    }

    /// The first key of the relay command `command`, if it has one.
    fn key_of(&self, command: ConsumerCommand) -> Option<&str> {
        let key = self.keys.iter().find(|(each, _)| *each == command);
        key.map(|(_, key)| key.as_str())
    }

    /// The open form, within `room` cells: its heading, then its lines and
    /// fields, then its keys while key hints are on.
    fn form_parts(&self, title: &'static str, (body, keys): Parts, room: usize) -> Vec<Part> {
        let heading = Line::from(title).style(Style::new().bold());
        let mut parts = vec![Part::Text(fit(heading, room))];
        parts.extend(body.into_iter().map(|part| match part {
            Part::Text(line) => Part::Text(fit(line, room)),
            part => part,
        }));
        if self.hints {
            parts.push(Part::Text(Line::default()));
            parts.push(Part::Text(clipped(&keys, room)));
        }
        parts
    }
}

/// Draws `parts`, one to a row of `content`, as many as it holds; returns
/// where the focused field's cursor is.
fn draw_parts(
    parts: Vec<Part>,
    content: &Content,
    theme: Theme,
    buffer: &mut Buffer,
) -> Option<HostCursor> {
    let rows = content.text.rows().zip(content.across.rows());
    let cursors = rows
        .zip(parts)
        .map(|(rows, part)| draw_part(part, rows, theme, buffer));
    cursors.fold(None, Option::or)
}

/// Draws `part` on `row`, `across` being its row across the box; returns
/// where the cursor is if it is the focused field.
fn draw_part(
    part: Part,
    (row, across): (Rect, Rect),
    theme: Theme,
    buffer: &mut Buffer,
) -> Option<HostCursor> {
    match part {
        Part::Text(line) => {
            buffer.set_line(row.x, row.y, &line, row.width);
        }
        Part::Separator => {
            let line = "─".repeat(row.width.into());
            buffer.set_string(row.x, row.y, line, theme.separator());
        }
        Part::Row {
            line,
            highlighted,
            state,
        } => draw_row((&line, highlighted, state), (row, across), buffer),
        Part::Field {
            label,
            field,
            focused,
        } => return draw_field((label, &field), row, buffer).filter(|_| focused),
    }
    None
}

/// Draws a table row: its line, reversed across the box while it is
/// `highlighted`, then its state label's cells in its state's style
/// alone.
fn draw_row(
    (line, highlighted, state): (&Line<'static>, bool, Option<Style>),
    (row, across): (Rect, Rect),
    buffer: &mut Buffer,
) {
    if highlighted {
        buffer.set_style(across, Style::new().reversed());
    }
    buffer.set_line(row.x, row.y, line, row.width);
    // A row with a state is a table row: its cells before the label, then
    // the label ([`table_row`]).
    let (Some(style), [before, label, ..]) = (state, line.spans.as_slice()) else {
        return;
    };
    let x = row.x.saturating_add(cells(before.width()));
    let area = Rect::new(x, row.y, cells(label.width()), 1).intersection(row);
    crate::theme::restyle(buffer, area, style);
}

/// Draws a field's label in its column, then what it shows; returns where
/// its cursor is, kept on the row.
fn draw_field(
    (label, field): (&str, &Field),
    row: Rect,
    buffer: &mut Buffer,
) -> Option<HostCursor> {
    if row.width == 0 {
        return None;
    }
    let width = usize::from(row.width);
    let line = format!("{label:LABEL$}{}", field.shown());
    buffer.set_stringn(row.x, row.y, truncate(&line, width), width, Style::new());
    let column = (LABEL + field.cursor()).min(width - 1);
    Some(HostCursor {
        column: row.x + cells(column),
        row: row.y,
        style: 0,
    })
}

/// Where the dialog sits in an area: its box at its tallest, and whether
/// it has a frame.
#[derive(Clone, Copy)]
struct Frame {
    tallest: Rect,
    chrome: bool,
}

/// Where a drawn dialog's lines go: `text`, inside the padding, and
/// `across`, the box's width inside any border, which a highlight spans.
struct Content {
    text: Rect,
    across: Rect,
}

impl Frame {
    /// The dialog's box in `area`, the host below the status drawer or
    /// bar: 80% of its width, centred, from its top down to the host's
    /// height minus 4 at most.
    fn new(area: Rect, chrome: bool) -> Self {
        let width = u16::try_from(u32::from(area.width) * 4 / 5).unwrap_or(area.width);
        let bottom = area.bottom().saturating_sub(4).max(area.y);
        let tallest = Rect {
            x: area.x + (area.width - width) / 2,
            width,
            height: bottom - area.y,
            ..area
        };
        Self { tallest, chrome }
    }

    /// The box's lines inside any border, at their most.
    fn lines(self) -> usize {
        usize::from(self.inside(self.tallest).height)
    }

    /// The cells each line has, inside any border and the padding.
    fn room(self) -> usize {
        usize::from(self.text(self.tallest).width)
    }

    fn inside(self, area: Rect) -> Rect {
        let border = u16::from(self.chrome);
        area.inner(Margin::new(border, border))
    }

    fn text(self, area: Rect) -> Rect {
        self.inside(area).inner(Margin::new(1, 0))
    }

    /// `count` lines from line `from` of the text, across the box.
    fn rows(self, from: usize, count: usize) -> Rect {
        let inside = self.inside(self.tallest);
        let rows = Rect {
            y: inside.y.saturating_add(cells(from)),
            height: cells(count),
            ..inside
        };
        rows.intersection(inside)
    }

    /// Draws the box as tall as `count` lines need, cleared, with its
    /// border and title with chrome on and on the tint without; returns
    /// where its lines go.
    fn draw(self, count: usize, look: Look<'_>, buffer: &mut Buffer) -> Content {
        let border = 2 * u16::from(self.chrome);
        let area = Rect {
            height: cells(count).saturating_add(border).min(self.tallest.height),
            ..self.tallest
        };
        Clear.render(area, buffer);
        if self.chrome {
            let line = Style::new().fg(look.theme.colour(look.border.unwrap_or(Color::DarkGray)));
            Block::bordered()
                .border_set(ROUNDED)
                .border_style(line)
                .render(area, buffer);
            let width = area.width.saturating_sub(4);
            buffer.set_stringn(area.x + 2, area.y, TITLE, width.into(), Style::new());
        } else if let Some(tint) = look.tint {
            buffer.set_style(area, Style::new().bg(tint));
        }
        Content {
            text: self.text(area),
            across: self.inside(area),
        }
    }
}

/// With no relays (#474, item 5), `pair` being Pair relay's key.
fn empty(pair: &str) -> [String; 4] {
    [
        "No relays are remembered.".to_owned(),
        "A relay serves another machine's sessions to this monitor.".to_owned(),
        "To pair with one, run c2 relay on that machine and press p there".to_owned(),
        format!("for a PIN, then press {pair} here and type the relay's address and PIN."),
    ]
}

/// The columns' widths in `room` cells: NAME half the rest, up to 20,
/// and ADDRESS what remains, beside the columns of a set width.
fn widths(room: usize) -> [usize; 5] {
    let rest = room.saturating_sub(STATE + VERSION + LAST + 4 * GAP);
    let name = (rest / 2).min(NAME);
    [name, STATE, VERSION, rest - name, LAST]
}

/// A relay's table row, `highlighted` or not, in `room` cells: its
/// state's cells styled alone and padded one space each side, as every
/// state label (#848, #1473); `Linked`, which has no state style, is plain.
fn table_row(
    relay: &RelayView,
    (theme, widths, room): (Theme, [usize; 5], usize),
    highlighted: bool,
) -> Part {
    let state = relay.value.map(|state| theme.status(state));
    let label = [relay.state.to_owned(), crate::theme::padded(relay.state)];
    let cells = [
        relay.name.clone(),
        label[usize::from(state.is_some())].clone(),
        relay.release.clone().unwrap_or_else(|| "-".to_owned()),
        relay.address.clone(),
        relay.last_linked.clone(),
    ];
    let whole = row(&cells, widths);
    let before = format!("{}{}", cell(&cells[0], widths[0]), " ".repeat(GAP));
    let label = truncate(&cells[1], widths[1]).into_owned();
    let after = whole.get(before.len() + label.len()..).unwrap_or_default();
    let line = Line::from(vec![
        Span::raw(before),
        Span::raw(label),
        Span::raw(after.to_owned()),
    ]);
    Part::Row {
        line: fit(line, room),
        highlighted,
        state,
    }
}

/// One row of the table: each cell cut and padded to its column.
fn row(cells: &[String; 5], widths: [usize; 5]) -> String {
    let padded = cells
        .iter()
        .zip(widths)
        .map(|(text, most)| cell(text, most));
    let gap = " ".repeat(GAP);
    padded.collect::<Vec<_>>().join(&gap).trim_end().to_owned()
}

/// `text` cut and padded to `most` cells.
fn cell(text: &str, most: usize) -> String {
    let text = truncate(text, most);
    let pad = most.saturating_sub(text.width());
    format!("{text}{}", " ".repeat(pad))
}

/// The detail strip for `relay`: its key fingerprint and pairing date,
/// and while its link is down, why and what happens next.
fn detail(relay: &RelayView, room: usize) -> Vec<Part> {
    let print = format!(
        "Fingerprint {} · paired {}",
        relay.fingerprint, relay.paired
    );
    let mut lines = vec![Part::Text(clipped(&print, room))];
    let down = relay.down.as_deref();
    lines.extend(down.map(|down| Part::Text(clipped(down, room))));
    lines
}

/// A form's lines and fields, and its keys.
type Parts = (Vec<Part>, String);

fn field(label: &'static str, field: &Field, focused: bool) -> Part {
    Part::Field {
        label,
        field: field.clone(),
        focused,
    }
}

fn text(text: impl Into<String>) -> Part {
    Part::Text(Line::from(text.into()))
}

impl Pairing {
    /// The heading the pairing form starts with.
    fn title(&self) -> &'static str {
        ["Pair with a relay", "Pair again"][usize::from(self.again.is_some())]
    }

    fn parts(&self, prefix: ControlKey) -> Parts {
        let mut parts = match &self.again {
            Some(name) => vec![text(format!(
                "Pair again with {name} at {}",
                self.address.text()
            ))],
            None => vec![field("Address", &self.address, !self.on_pin)],
        };
        parts.push(field("PIN", &self.pin, self.on_pin));
        let pairing = format!("Pairing with the relay at {}...", self.address.text());
        let said = self.error.clone().or(self.pairing.then_some(pairing));
        parts.extend(said.map(text));
        let tab = ["  Tab Next field", ""][usize::from(self.again.is_some())];
        let keys = format!(
            "{} Pair{tab}  {} Cancel",
            select_key(prefix),
            cancel_key(prefix)
        );
        (parts, keys)
    }
}

impl Naming {
    fn parts(&self, prefix: ControlKey) -> Parts {
        let paired = &self.paired;
        let mut parts = vec![
            text(format!("Paired. Suggested name: {}.", paired.suggested)),
            text(format!("Its key fingerprint is {}:", paired.fingerprint)),
            text("compare it with the relay's screen."),
            field("Name", &self.name, true),
        ];
        parts.extend(self.error.clone().map(text));
        let keys = format!(
            "{} Keep this name  {} Keep {}",
            select_key(prefix),
            cancel_key(prefix),
            paired.name
        );
        (parts, keys)
    }
}

impl Editing {
    fn parts(&self, prefix: ControlKey) -> Parts {
        let mut parts = vec![
            field("Name", &self.name, !self.on_address),
            field("Address", &self.address, self.on_address),
        ];
        parts.extend(self.error.clone().map(text));
        let keys = format!(
            "{} Save  Tab Next field  {} Cancel",
            select_key(prefix),
            cancel_key(prefix)
        );
        (parts, keys)
    }
}

impl Forgetting {
    fn lines(&self) -> Vec<Line<'static>> {
        let styles = [Style::new(), Style::new().reversed()];
        let focused = |focused: bool| styles[usize::from(focused)];
        vec![
            Line::from(format!("Forget {}?", self.name)),
            Line::from("Its link closes now if one is up, its sessions leave the list,"),
            Line::from("and linking with it again needs a new PIN."),
            Line::default(),
            Line::from(vec![
                Span::styled("[ Cancel ]", focused(!self.confirming)),
                Span::raw("  "),
                Span::styled("[ Forget ]", focused(self.confirming)),
            ]),
        ]
    }
}

/// The key that cancels: Escape, or with Escape as the prefix, the prefix
/// twice.
fn cancel_key(prefix: ControlKey) -> String {
    if prefix.byte() == 0x1b {
        format!("{prefix} then {prefix}")
    } else {
        "Esc".to_owned()
    }
}

/// `text` as a line within `room` cells.
fn clipped(text: &str, room: usize) -> Line<'static> {
    Line::from(truncate(text, room).into_owned())
}

/// `line` within `room` cells: its spans' text clipped in turn.
fn fit(line: Line<'static>, room: usize) -> Line<'static> {
    let mut left = room;
    let spans = line.spans.into_iter().map(|span| {
        let text = truncate(&span.content, left).into_owned();
        left = left.saturating_sub(text.width());
        Span::styled(text, span.style)
    });
    Line::from(spans.collect::<Vec<_>>()).style(line.style)
}

fn cells(count: usize) -> u16 {
    u16::try_from(count).unwrap_or(u16::MAX)
}

/// Draws the forget confirmation in a bordered box, centred in `area` over
/// whatever `buffer` holds there, as tall and wide as it needs and `area`
/// allows; returns where.
fn boxed(forgetting: &Forgetting, area: Rect, buffer: &mut Buffer) -> Rect {
    let title = " Forget the relay ";
    let room = usize::from(area.width.saturating_sub(4));
    let lines: Vec<_> = forgetting
        .lines()
        .into_iter()
        .map(|line| fit(line, room))
        .collect();
    // Each side has a border and a column of space.
    let width = lines.iter().map(Line::width).max().unwrap_or_default() + 4;
    let width = width.max(title.width() + 2);
    let dialog = area.centered(length(width), length(lines.len() + 2));
    Clear.render(dialog, buffer);
    Paragraph::new(lines)
        .block(
            Block::bordered()
                .title(title)
                .padding(Padding::horizontal(1)),
        )
        .render(dialog, buffer);
    dialog
}

fn length(cells: usize) -> Constraint {
    Constraint::Length(u16::try_from(cells).unwrap_or(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use ratatui::style::Color;
    use unicode_width::UnicodeWidthStr;

    /// LNK-02 (pure supplement): a dialog too short for any relay's row
    /// beside its heading, detail strip and key bar still shows the
    /// highlighted relay's row.
    #[test]
    fn lnk_02_a_dialog_too_short_for_the_table_shows_the_highlighted_row() {
        let (lines, reversed) = rendered(&opened(), &relays(), 100, 9);
        assert!(reversed.contains("buildbox"), "{lines:#?}");
        assert!(
            lines.iter().any(|line| line.contains("buildbox")),
            "{lines:#?}"
        );
    }

    /// STA-09 (pure supplement, #848): in a dialog whose NAME column is
    /// narrower than a state, the state is shown whole, every cell of it in
    /// its state's colour, `Pair again` white (#1473).
    #[test]
    fn sta_09_a_narrow_name_column_leaves_the_state_whole() {
        let listed = relays();
        let (buffer, _) = painted(&opened(), &listed, 70, 20);
        let (lines, _) = drawn(&buffer);
        let y = lines.iter().position(|line| line.contains("pi ")).unwrap();
        let x = lines[y]
            .find("Pair again")
            .unwrap_or_else(|| panic!("{lines:#?}"));
        let x = u16::try_from(lines[y][..x].width()).unwrap();
        let y = u16::try_from(y).unwrap();
        let colours: Vec<_> = (x..x + 10).map(|x| buffer[(x, y)].fg).collect();
        assert_eq!(colours, [Color::Gray; 10]);
    }

    /// LNK-04 (pure supplement): a form's field in a dialog with one cell
    /// of room still takes the terminal's cursor there, and one with none
    /// draws without it.
    #[test]
    fn lnk_04_a_field_one_cell_wide_still_takes_the_cursor() {
        let mut dialog = opened();
        dialog.pair(None);
        let (buffer, drawn) = painted(&dialog, &[], 7, 20);
        let cursor = drawn.cursor.unwrap_or_else(|| panic!("{buffer:?}"));
        assert_eq!(cursor.column, 3, "the one cell of room");
        let (_, drawn) = painted(&dialog, &[], 6, 20);
        assert!(drawn.cursor.is_none());
    }
}
