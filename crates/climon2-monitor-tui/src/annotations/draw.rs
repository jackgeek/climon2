//! Where the annotations editor's rows go and how they are drawn
//! (annotations.md, "Layout"): below the status drawer's own row inside
//! its border with chrome on, or below the status bar on the drawer tint
//! with chrome off and on a host under 8 rows; the note grows the editor
//! up to half the host's height and then scrolls; a 5-row host's message
//! takes the note line's place, and a 4-row host with a failed save's
//! draft shows only the field being edited and the message. Pure.
use super::{COLOURS, Draft, Editor, Part, colour, text::Text};
use crate::{paint::HostCursor, theme::Theme};
use climon2_monitor::annotations::{Annotations, Color as Colour};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};

/// Bright black, palette index 8 (SGR 90).
const BRIGHT_BLACK: Color = Color::DarkGray;
/// The labels' column.
const LABELS: u16 = 7;
/// Each swatch's cells: the choice with a cell either side, bracketed
/// while chosen.
const SWATCH: u16 = 3;
/// The note's lines while the cap leaves room for them.
const NOTE_LINES: u16 = 3;
/// The least host that shows the status drawer with chrome on.
const DRAWER_HOST_ROWS: u16 = 8;

/// Where each of the editor's rows is, in host rows, for one frame.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Layout {
    /// The fields' columns.
    pub(crate) x: u16,
    pub(crate) width: u16,
    pub(crate) name: Option<u16>,
    pub(crate) colour: Option<u16>,
    pub(crate) separator: Option<u16>,
    /// The note's first row and how many it shows.
    pub(crate) note: Option<(u16, u16)>,
    pub(crate) message: Option<u16>,
    /// The bright black `─` edge under the fields, with chrome off and no
    /// tint.
    pub(crate) edge: Option<u16>,
    /// The rows the editor takes from the top of the host, the status
    /// drawer's or bar's own included.
    pub(crate) rows: u16,
    /// Inside the status drawer's border: its bottom is the last row.
    pub(crate) bordered: bool,
}

impl Layout {
    /// The layout on a host `cols` by `rows`, with chrome `on`, a drawer
    /// `tint`, a message to show or not, a note of `lines` lines, and
    /// `focus` the field shown alone on a 4-row host.
    pub(crate) fn new(
        (cols, rows): (u16, u16),
        on: bool,
        tint: bool,
        (message, lines, focus): (bool, usize, Part),
    ) -> Self {
        if rows == 4 {
            return Self::cramped(cols, message, focus);
        }
        let (bordered, below) = framed(rows, on, tint);
        let (top, x) = [(1, 1), (2, 2)][usize::from(bordered)];
        let fixed = top + 3 + u16::from(message) + below;
        let note = note_rows(rows, lines, fixed);
        let note = [note, 0][usize::from(replaced(message, top, rows))];
        let end = top + 3 + note + u16::from(message);
        let edge = edge(below == 1 && !bordered, end, room(rows));
        Self {
            x,
            width: cols.saturating_sub(2 * x),
            name: Some(top),
            colour: Some(top + 1),
            separator: Some(top + 2),
            note: Some((top + 3, note)).filter(|(_, note)| *note > 0),
            message: message.then_some(top + 3 + note),
            edge,
            rows: (end + u16::from(edge.is_some() || bordered)).min(rows),
            bordered,
        }
    }

    /// A 4-row host, while a failed save's draft keeps the editor open:
    /// the status bar, the field being edited, and the message line.
    fn cramped(cols: u16, message: bool, focus: Part) -> Self {
        let mut layout = Self {
            x: 1,
            width: cols.saturating_sub(2),
            message: message.then_some(2),
            rows: 2 + u16::from(message),
            ..Self::default()
        };
        match focus {
            Part::Name => layout.name = Some(1),
            Part::Colour => layout.colour = Some(1),
            Part::Note => layout.note = Some((1, 1)),
        }
        layout
    }

    /// The field drawn at host cell `(column, row)`, if any, and for the
    /// picker the swatch there.
    pub(crate) fn at(&self, (column, row): (u16, u16)) -> Option<(Part, Option<usize>)> {
        let inside = column >= self.x && column < self.x + self.width;
        let note = self
            .note
            .filter(|(top, lines)| (*top..top + lines).contains(&row));
        if !inside {
            return None;
        }
        if self.name == Some(row) {
            return Some((Part::Name, None));
        }
        if self.colour == Some(row) {
            return Some((Part::Colour, swatch(column - self.x)));
        }
        note.map(|_| (Part::Note, None))
    }

    /// The focused field's rows, which a toast keeps clear of.
    pub(crate) fn focused(&self, focus: Part) -> Option<Rect> {
        let row = |row: Option<u16>| row.map(|row| (row, 1));
        let (y, height) = match focus {
            Part::Name => row(self.name),
            Part::Colour => row(self.colour),
            Part::Note => self.note,
        }?;
        Some(Rect::new(self.x, y, self.width, height))
    }
}

/// Whether the editor is inside the status drawer's border, with chrome
/// `on` on a host of 8 rows or more, and the rows below its fields: the
/// border's or the `─` edge's, but none on the `tint`.
fn framed(rows: u16, on: bool, tint: bool) -> (bool, u16) {
    let bordered = on && rows >= DRAWER_HOST_ROWS;
    (bordered, u16::from(bordered || !tint))
}

/// Whether a `message` takes the note line's place: on a host of `rows`
/// with no room for both below the fields starting at `top`.
fn replaced(message: bool, top: u16, rows: u16) -> bool {
    message && top + 3 + 1 + 1 > rows
}

/// The rows the cap leaves the editor on a host of `rows`: half of it, and
/// under 8 rows all of it but one row, but on a 5-row host all of it.
fn room(rows: u16) -> u16 {
    if rows >= DRAWER_HOST_ROWS {
        rows / 2
    } else {
        (rows - 1).max(5)
    }
}

/// The note's lines on a host of `rows`, for a note of `lines` lines, the
/// editor's other rows `fixed`: at least 3 on a host of 8 rows or more, and
/// as many as the note has up to the cap; one under 8 rows; never none.
fn note_rows(rows: u16, lines: usize, fixed: u16) -> u16 {
    let wanted = match rows {
        ..DRAWER_HOST_ROWS => return 1,
        _ => u16::try_from(lines).unwrap_or(u16::MAX).max(NOTE_LINES),
    };
    wanted.min(room(rows).saturating_sub(fixed)).max(1)
}

/// The `─` edge's row, `end`, when the editor is `edged` and the cap
/// leaves `room` for it.
fn edge(edged: bool, end: u16, room: u16) -> Option<u16> {
    (edged && end < room).then_some(end)
}

/// Swatch `index`'s three cells: the choice in its colour, or `∅` for
/// none, bracketed while it is `chosen`.
fn swatched(theme: Theme, index: usize, chosen: usize) -> [(&'static str, Style); 3] {
    let [open, close] = [[" ", " "], ["[", "]"]][usize::from(index == chosen)];
    let (symbol, style) = colour(index).map_or(("∅", Style::new()), |colour| {
        ("▌", Style::new().fg(theme.colour(drawn(colour))))
    });
    [(open, Style::new()), (symbol, style), (close, Style::new())]
}

/// Puts `cells` one a cell from `x` on row `y`, those left of `right`.
fn put(buffer: &mut Buffer, (x, y, right): (u16, u16, u16), cells: &[(&str, Style)]) {
    for (offset, (text, style)) in cells.iter().enumerate() {
        let x = x + offset as u16;
        if x < right {
            buffer.set_string(x, y, text, *style);
        }
    }
}

/// The swatch at `cell` cells into the colour row, past the labels.
fn swatch(cell: u16) -> Option<usize> {
    let index = usize::from(cell.checked_sub(LABELS)? / SWATCH);
    (index < COLOURS).then_some(index)
}

/// What the editor draws with besides itself.
pub(crate) struct Look<'a> {
    /// The session's stored annotations.
    pub(crate) values: &'a Annotations,
    /// The message line's text, if any.
    pub(crate) message: Option<&'a str>,
    pub(crate) theme: Theme,
    /// The drawers' tint with chrome off, if it can be made.
    pub(crate) tint: Option<Color>,
    /// The border's colour: the colour being chosen, else the session's.
    pub(crate) border: Color,
}

/// A session colour as the terminal draws it: the eight ANSI colours but
/// black, then their bright forms.
pub(crate) fn drawn(colour: Colour) -> Color {
    const DRAWN: [Color; 14] = [
        Color::Red,
        Color::Green,
        Color::Yellow,
        Color::Blue,
        Color::Magenta,
        Color::Cyan,
        Color::Gray,
        Color::LightRed,
        Color::LightGreen,
        Color::LightYellow,
        Color::LightBlue,
        Color::LightMagenta,
        Color::LightCyan,
        Color::White,
    ];
    DRAWN[colour.number() as usize - 1]
}

/// The colour picker's name for its choice `index`: `none`, or the
/// colour's token with spaces.
fn named(index: usize) -> String {
    colour(index).map_or_else(
        || "none".to_owned(),
        |colour| colour.token().replace('-', " "),
    )
}

impl Editor {
    /// The colour the border shows: the picker's choice while it has the
    /// focus, otherwise the session's.
    pub(crate) fn border(&self, values: &Annotations) -> Option<Colour> {
        match self.draft {
            Draft::Colour(chosen) => colour(chosen),
            _ => values.color,
        }
    }

    /// Whether the editor has a message of its own to show.
    pub(crate) fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// The note's lines, the focused draft's while it has the focus; none
    /// for no note, which the layout still gives its least rows.
    pub(crate) fn note_lines(&self, values: &Annotations) -> usize {
        match &self.draft {
            Draft::Note(note) => note.count(),
            _ => self.note_text(values).0.lines().count(),
        }
    }

    /// Draws the fields, the message and any edge `layout` places, over
    /// the host's rows, and the border's sides and bottom with chrome on;
    /// returns the focused field's cursor.
    pub(crate) fn render(
        &self,
        look: &Look<'_>,
        layout: &Layout,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        let width = buffer.area.width;
        clear(look, layout, width, buffer);
        let line = Style::new().fg(look.theme.colour(BRIGHT_BLACK));
        if let Some(y) = layout.separator {
            rule(layout, y, line, buffer);
        }
        if let Some(y) = layout.edge {
            let cells = usize::from(width);
            buffer.set_stringn(0, y, "─".repeat(cells), cells, line);
        }
        if let (Some(y), Some(message)) = (layout.message, look.message) {
            let width = usize::from(layout.width);
            buffer.set_stringn(
                layout.x,
                y,
                climon2_monitor::truncate(message, width),
                width,
                Style::new(),
            );
        }
        self.colours(look, layout, buffer);
        let name = self.name(look.values, layout, buffer);
        let note = self.note(look.values, layout, buffer);
        name.or(note)
    }

    /// The name row: its label, then its text, the draft's from where its
    /// cursor shows while it has the focus.
    fn name(
        &self,
        values: &Annotations,
        layout: &Layout,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        let y = layout.name?;
        buffer.set_string(layout.x, y, Part::Name.label(), Style::new());
        let room = layout.width.saturating_sub(LABELS);
        let at = (layout.x + LABELS, y);
        match &self.draft {
            Draft::Name(name) => cursor(shown(name, room), at, room, buffer),
            _ => {
                let name = values.name.as_ref().map_or("", |name| name.as_str());
                buffer.set_stringn(
                    at.0,
                    y,
                    climon2_monitor::truncate(name, room.into()),
                    room.into(),
                    Style::new(),
                );
                None
            }
        }
    }

    /// The colour row: its label, the swatches with the choice bracketed,
    /// and the choice's name.
    fn colours(&self, look: &Look<'_>, layout: &Layout, buffer: &mut Buffer) {
        let Some(y) = layout.colour else { return };
        buffer.set_string(layout.x, y, Part::Colour.label(), Style::new());
        let chosen = self.chosen(look.values);
        let right = layout.x + layout.width;
        for index in 0..COLOURS {
            let x = layout.x + LABELS + SWATCH * index as u16;
            put(buffer, (x, y, right), &swatched(look.theme, index, chosen));
        }
        let x = layout.x + LABELS + SWATCH * COLOURS as u16 + 1;
        let room = usize::from(right.saturating_sub(x));
        buffer.set_stringn(x, y, named(chosen), room, Style::new());
    }

    /// The picker's choice: the draft's while it has the focus, otherwise
    /// the session's colour.
    fn chosen(&self, values: &Annotations) -> usize {
        match self.draft {
            Draft::Colour(chosen) => chosen,
            _ => super::index(values.color),
        }
    }

    /// The note's text, and its draft while it has the focus.
    fn note_text<'a>(&'a self, values: &'a Annotations) -> (&'a str, Option<&'a Text>) {
        match &self.draft {
            Draft::Note(note) => (note.as_str(), Some(note)),
            _ => (values.note.as_ref().map_or("", |note| note.as_str()), None),
        }
    }

    /// The first note line in view of `rows`, which follows the cursor's
    /// `line`.
    fn scrolled(&self, line: usize, rows: usize) -> usize {
        let top = self
            .note_top
            .get()
            .min(line)
            .max((line + 1).saturating_sub(rows));
        self.note_top.set(top);
        top
    }

    /// The note's rows: its lines from the first in view, which follows
    /// the cursor while it has the focus.
    fn note(
        &self,
        values: &Annotations,
        layout: &Layout,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        let (y, rows) = layout.note?;
        self.note_rows.set(usize::from(rows));
        let (text, focused) = self.note_text(values);
        let line = focused.map_or(0, |note| note.position().0);
        let top = self.scrolled(line, usize::from(rows));
        let width = usize::from(layout.width);
        let shown = text.split('\n').skip(top).take(usize::from(rows));
        for (offset, text) in shown.enumerate() {
            let shown = climon2_monitor::truncate(text, width);
            buffer.set_stringn(layout.x, y + offset as u16, shown, width, Style::new());
        }
        let column = u16::try_from(focused?.column()).unwrap_or(u16::MAX);
        Some(HostCursor {
            column: layout.x + column.min(layout.width.saturating_sub(1)),
            row: y + (line - top) as u16,
            style: 0,
        })
    }
}

/// The name's text as shown in `room` cells: from its start while the
/// cursor fits, otherwise from where the cursor is the last cell; and the
/// cells before the cursor.
fn shown(name: &Text, room: u16) -> (String, u16) {
    let room = usize::from(room.saturating_sub(1));
    let before: Vec<char> = name.as_str().chars().collect();
    let column = name.column();
    let mut skipped = 0;
    let mut width = column;
    let mut chars = before.iter();
    while width > room {
        let character = chars.next().copied().unwrap_or_default();
        let cells = unicode_width::UnicodeWidthChar::width(character).unwrap_or_default();
        width -= cells;
        skipped += character.len_utf8();
    }
    (
        name.as_str()[skipped..].to_owned(),
        u16::try_from(width).unwrap_or(u16::MAX),
    )
}

/// Draws `(text, before)` at `at`, `room` cells wide, and returns the
/// cursor `before` cells in, which [`shown`] keeps inside the room.
fn cursor(
    (text, before): (String, u16),
    at: (u16, u16),
    room: u16,
    buffer: &mut Buffer,
) -> Option<HostCursor> {
    let shown = climon2_monitor::truncate(&text, room.into());
    buffer.set_stringn(at.0, at.1, &shown, room.into(), Style::new());
    Some(HostCursor {
        column: at.0 + before,
        row: at.1,
        style: 0,
    })
}

/// Clears the editor's rows, `width` cells wide, below the status
/// drawer's or bar's own, on the tint with chrome off, and with chrome on
/// draws the border's sides down them and its bottom on the last.
fn clear(look: &Look<'_>, layout: &Layout, width: u16, buffer: &mut Buffer) {
    let first = [1, 2][usize::from(layout.bordered)];
    let base = look
        .tint
        .filter(|_| !layout.bordered)
        .map_or(Style::reset(), |tint| Style::reset().bg(tint));
    let cells = usize::from(width);
    for y in first..layout.rows {
        buffer.set_stringn(0, y, " ".repeat(cells), cells, base);
    }
    if !layout.bordered {
        return;
    }
    let line = Style::new().fg(look.theme.colour(look.border));
    let border = ratatui::symbols::border::ROUNDED;
    let inner = usize::from(width.saturating_sub(2));
    for y in 1..layout.rows {
        buffer.set_string(0, y, border.vertical_left, line);
        buffer.set_string(width - 1, y, border.vertical_right, line);
    }
    let bottom = format!(
        "{}{}{}",
        border.bottom_left,
        border.horizontal_bottom.repeat(inner),
        border.bottom_right
    );
    buffer.set_stringn(0, layout.rows - 1, bottom, cells, line);
}

/// The separator across the fields' columns.
fn rule(layout: &Layout, y: u16, line: Style, buffer: &mut Buffer) {
    let width = usize::from(layout.width);
    buffer.set_stringn(layout.x, y, "─".repeat(width), width, line);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(rows: u16, on: bool, message: bool, lines: usize) -> Layout {
        Layout::new((80, rows), on, true, (message, lines, Part::Name))
    }

    /// ANN-02 (pure supplement): with chrome on the status drawer's own
    /// row stays at the top inside its border, then the name, the colour,
    /// the separator and 3 note lines, and the message line only while
    /// there is a message; the note grows with its lines until the editor
    /// reaches half the host, never fewer than one line.
    #[test]
    fn ann_02_inside_the_drawer_the_note_grows_to_half_the_host() {
        let tall = layout(40, true, false, 1);
        assert_eq!(
            (
                tall.name,
                tall.colour,
                tall.separator,
                tall.note,
                tall.message
            ),
            (Some(2), Some(3), Some(4), Some((5, 3)), None)
        );
        assert_eq!(
            (tall.rows, tall.x, tall.width, tall.bordered),
            (9, 2, 76, true)
        );
        let grown = layout(40, true, true, 30);
        assert_eq!(
            (grown.note, grown.message, grown.rows),
            (Some((5, 13)), Some(18), 20)
        );
        let capped = layout(12, true, false, 3);
        assert_eq!((capped.note, capped.rows), (Some((5, 1)), 7));
        let least = layout(8, true, true, 9);
        assert_eq!(
            (least.note, least.message, least.rows),
            (Some((5, 1)), Some(6), 8)
        );
    }

    /// ANN-02 (pure supplement): with chrome off the fields sit below the
    /// status bar, above a `─` edge without the tint; under 8 rows the
    /// editor takes at most the host less a row and the note is one line;
    /// on a 5-row host the message takes the note line's place, and from
    /// 6 rows both show; at 8 rows the cap of half the host leaves the
    /// note one line and no room for the edge.
    #[test]
    fn ann_02_below_the_bar_and_on_small_hosts() {
        let off = Layout::new((80, 30), false, false, (false, 1, Part::Name));
        assert_eq!(
            (off.name, off.note, off.edge, off.rows, off.bordered),
            (Some(1), Some((4, 3)), Some(7), 8, false)
        );
        let tinted = layout(30, false, false, 1);
        assert_eq!((tinted.edge, tinted.rows), (None, 7));
        let small = layout(7, true, true, 5);
        assert_eq!(
            (small.note, small.message, small.rows),
            (Some((4, 1)), Some(5), 6)
        );
        let five = layout(5, true, false, 3);
        assert_eq!(
            (five.note, five.message, five.rows),
            (Some((4, 1)), None, 5)
        );
        let said = layout(5, true, true, 3);
        assert_eq!((said.note, said.message, said.rows), (None, Some(4), 5));
        let both = layout(6, true, true, 3);
        assert_eq!((both.note, both.message), (Some((4, 1)), Some(5)));
        let eight = Layout::new((80, 8), false, false, (false, 3, Part::Name));
        assert_eq!(
            (eight.note, eight.edge, eight.rows),
            (Some((4, 1)), None, 5)
        );
        let edged = Layout::new((80, 7), true, false, (false, 1, Part::Name));
        assert_eq!((edged.edge, edged.rows), (Some(5), 6));
        let unedged = Layout::new((80, 6), true, false, (false, 1, Part::Name));
        assert_eq!((unedged.edge, unedged.rows), (None, 5));
    }

    /// ANN-02 (pure supplement): where the message takes the note line's
    /// place, a focused note has no rows for a toast to keep clear, while
    /// the name and colour keep theirs.
    #[test]
    fn ann_02_a_note_the_message_replaces_has_no_focused_rows() {
        let said = layout(5, true, true, 3);
        assert_eq!(said.focused(Part::Note), None);
        assert_eq!(said.focused(Part::Name), Some(Rect::new(1, 1, 78, 1)));
        assert_eq!(said.focused(Part::Colour), Some(Rect::new(1, 2, 78, 1)));
    }

    /// ANN-10 (pure supplement): a 4-row host shows the status bar, only
    /// the field being edited, and the message line.
    #[test]
    fn ann_10_a_four_row_host_shows_the_field_being_edited() {
        for (focus, rows) in [
            (Part::Name, (Some(1), None, None)),
            (Part::Colour, (None, Some(1), None)),
            (Part::Note, (None, None, Some((1, 1)))),
        ] {
            let cramped = Layout::new((80, 4), true, true, (true, 1, focus));
            assert_eq!((cramped.name, cramped.colour, cramped.note), rows);
            assert_eq!((cramped.message, cramped.rows), (Some(2), 3));
            assert_eq!((cramped.x, cramped.width), (1, 78));
            assert!(cramped.focused(focus).is_some());
        }
    }

    /// ANN-04 (pure supplement): a click lands on the field drawn there,
    /// and on the picker's swatch under it; anywhere else on nothing.
    #[test]
    fn ann_04_a_click_finds_its_field_and_swatch() {
        let tall = layout(40, true, false, 1);
        assert_eq!(tall.at((10, 2)), Some((Part::Name, None)));
        assert_eq!(tall.at((2 + 7, 3)), Some((Part::Colour, Some(0))));
        assert_eq!(
            tall.at((2 + 7 + 3 * 14 + 2, 3)),
            Some((Part::Colour, Some(14)))
        );
        assert_eq!(tall.at((2 + 7 + 3 * 15, 3)), Some((Part::Colour, None)));
        assert_eq!(tall.at((3, 3)), Some((Part::Colour, None)));
        assert_eq!(tall.at((10, 6)), Some((Part::Note, None)));
        assert_eq!(tall.at((10, 4)), None, "the separator");
        assert_eq!(tall.at((0, 2)), None, "the border");
        assert_eq!(tall.at((10, 9)), None, "below the editor");
        assert_eq!(tall.focused(Part::Note), Some(Rect::new(2, 5, 76, 3)));
    }

    /// The editor on `focus` drawn over a host `cols` wide full of `X`,
    /// with chrome `on`, the drawer tint blue, and the session named `nm`.
    fn over_x(cols: u16, on: bool, focus: Part) -> (Layout, Buffer) {
        let values = Annotations {
            name: climon2_monitor::annotations::Name::new("nm".to_owned()),
            ..Annotations::default()
        };
        let id = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-0000000000e1".parse().unwrap(),
        );
        let editor = Editor::open(id, focus, &values);
        let look = Look {
            values: &values,
            message: None,
            theme: Theme::new(None),
            tint: Some(Color::Blue),
            border: Color::Reset,
        };
        let layout = Layout::new((cols, 30), on, true, (false, 1, focus));
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, layout.rows));
        for cell in buffer.content.iter_mut() {
            cell.set_symbol("X");
        }
        editor.render(&look, &layout, &mut buffer);
        (layout, buffer)
    }

    fn row(buffer: &Buffer, y: u16) -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect()
    }

    /// ANN-02 (pure supplement): with chrome off the editor clears its
    /// rows below the status bar, which it leaves alone, on the drawer
    /// tint, from the host's first column; the name shows after its
    /// label.
    #[test]
    fn ann_02_below_the_bar_the_rows_are_cleared_on_the_tint() {
        let (layout, buffer) = over_x(20, false, Part::Colour);
        assert_eq!(layout.rows, 7);
        assert_eq!(row(&buffer, 0), "X".repeat(20), "the status bar");
        assert_eq!(row(&buffer, 1), format!(" Name   nm{:10}", ""));
        for y in 1..7 {
            assert_eq!(buffer[(0, y)].symbol(), " ", "row {y}");
            assert_eq!(buffer[(0, y)].bg, Color::Blue, "row {y}");
            assert_eq!(buffer[(19, y)].bg, Color::Blue, "row {y}");
        }
    }

    /// ANN-02 (pure supplement): with chrome on the editor clears its rows
    /// below the status drawer's own, with no tint, and draws the
    /// border's sides from that row down and its bottom on the last.
    #[test]
    fn ann_02_inside_the_drawer_the_border_comes_down() {
        let (layout, buffer) = over_x(20, true, Part::Colour);
        assert_eq!(layout.rows, 9);
        assert_eq!(row(&buffer, 0), "X".repeat(20), "the drawer's top");
        assert_eq!(row(&buffer, 1), format!("│{}│", "X".repeat(18)));
        assert_eq!(row(&buffer, 8), format!("╰{}╯", "─".repeat(18)));
        for y in 2..8 {
            assert_eq!(
                (buffer[(0, y)].symbol(), buffer[(19, y)].symbol()),
                ("│", "│")
            );
            assert_eq!(buffer[(1, y)].symbol(), " ", "row {y}");
            assert_eq!(buffer[(1, y)].bg, Color::Reset, "row {y}");
        }
    }

    /// The editor on `focus` for a session noted `note`, drawn with chrome
    /// off and no tint on a host 20 cells wide and `rows` tall: its
    /// layout, cells and cursor.
    fn noted(rows: u16, note: &str, focus: Part) -> (Layout, Buffer, Option<HostCursor>) {
        let values = Annotations {
            note: climon2_monitor::annotations::Note::new(note.to_owned()),
            ..Annotations::default()
        };
        let id = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-0000000000e1".parse().unwrap(),
        );
        let editor = Editor::open(id, focus, &values);
        let look = Look {
            values: &values,
            message: None,
            theme: Theme::new(None),
            tint: None,
            border: Color::Reset,
        };
        let lines = editor.note_lines(&values);
        let layout = Layout::new((20, rows), false, false, (false, lines, focus));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, layout.rows));
        let cursor = editor.render(&look, &layout, &mut buffer);
        (layout, buffer, cursor)
    }

    /// ANN-05 (pure supplement): a note the cursor is not in shows from
    /// its first line, and with chrome off and no tint the `─` edge under
    /// the editor spans the host from its first column.
    #[test]
    fn ann_05_an_unfocused_note_shows_from_its_first_line() {
        let (layout, buffer, cursor) = noted(6, "first\nsecond", Part::Name);
        assert_eq!(layout.note, Some((4, 1)));
        assert_eq!(row(&buffer, 4), format!(" first{:14}", ""));
        assert_eq!(cursor.map(|cursor| cursor.row), Some(1), "on the name");
        let (layout, buffer, _) = noted(30, "first", Part::Name);
        let edge = layout.edge.unwrap();
        assert_eq!(row(&buffer, edge), "─".repeat(20));
    }

    /// ANN-05 (pure supplement): in a focused note longer than its rows
    /// the view follows the cursor, which sits on its line and column,
    /// at most the last cell of the row.
    #[test]
    fn ann_05_a_focused_note_follows_its_cursor() {
        let note = "a\nb\nc\nabcdefghijklmnopqrstuvwxyz";
        let (layout, buffer, cursor) = noted(14, note, Part::Note);
        assert_eq!(layout.note, Some((4, 2)));
        assert_eq!(row(&buffer, 4), format!(" c{:18}", ""));
        assert_eq!(row(&buffer, 5), " abcdefghijklmnopq… ");
        assert_eq!(
            cursor,
            Some(HostCursor {
                column: 18,
                row: 5,
                style: 0
            })
        );
    }

    /// ANN-04 (pure supplement): the focused name shows its draft from
    /// where its cursor is the last cell of the room after its label, and
    /// the cursor sits there.
    #[test]
    fn ann_04_the_name_cursor_is_the_last_cell_of_a_long_draft() {
        let values = Annotations {
            name: climon2_monitor::annotations::Name::new("abcdefghijklmnopqrstuvwxyz".to_owned()),
            ..Annotations::default()
        };
        let id = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-0000000000e1".parse().unwrap(),
        );
        let editor = Editor::open(id, Part::Name, &values);
        let look = Look {
            values: &values,
            message: None,
            theme: Theme::new(None),
            tint: None,
            border: Color::Reset,
        };
        let layout = Layout::new((20, 30), false, false, (false, 1, Part::Name));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, layout.rows));
        let cursor = editor.render(&look, &layout, &mut buffer);
        assert_eq!(row(&buffer, 1), " Name   qrstuvwxyz  ");
        assert_eq!(
            cursor,
            Some(HostCursor {
                column: 18,
                row: 1,
                style: 0
            })
        );
    }

    /// ANN-04 (pure supplement): a name draft longer than its room shows
    /// from where its cursor is the last cell.
    #[test]
    fn ann_04_a_long_name_scrolls_to_its_cursor() {
        let name = Text::holding("abcdefgh");
        assert_eq!(shown(&name, 5), ("efgh".to_owned(), 4));
        assert_eq!(shown(&name, 9), ("abcdefgh".to_owned(), 8));
    }

    /// ANN-03 (pure supplement): on a narrow host the picker's swatches
    /// stop at the fields' right edge, never drawn past it.
    #[test]
    fn ann_03_swatches_stop_at_the_right_edge() {
        let values = Annotations::default();
        let id = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-0000000000e1".parse().unwrap(),
        );
        let editor = Editor::open(id, Part::Name, &values);
        let look = Look {
            values: &values,
            message: None,
            theme: Theme::new(None),
            tint: None,
            border: Color::Reset,
        };
        let layout = Layout::new((16, 30), false, true, (false, 1, Part::Name));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 16, layout.rows));
        editor.render(&look, &layout, &mut buffer);
        let row: String = (0..16).map(|x| buffer[(x, 2)].symbol()).collect();
        assert_eq!(row, " Colour [∅] ▌   ");
    }

    /// ANN-03 (pure supplement): each session colour is drawn as its ANSI
    /// colour, white as palette 7 and bright white as 15; the picker names
    /// its choice, `none` for none.
    #[test]
    fn ann_03_colours_are_drawn_and_named() {
        assert_eq!(drawn(Colour::Red), Color::Red);
        assert_eq!(drawn(Colour::White), Color::Gray);
        assert_eq!(drawn(Colour::BrightWhite), Color::White);
        assert_eq!(named(0), "none");
        assert_eq!(named(6), "cyan");
        assert_eq!(named(8), "bright red");
    }
}
