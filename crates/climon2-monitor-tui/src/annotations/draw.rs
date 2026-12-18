//! Where the annotations editor's rows go and how they are drawn
//! (annotations.md, "Layout"): below the status drawer's own row inside
//! its border with chrome on, or below the status bar on the drawer tint
//! with chrome off and on a host under 8 rows; the note grows the editor
//! up to half the host's height and then scrolls; where rows run short the
//! separator goes first, then a message takes the note line's place (#1210);
//! and a 4-row host with a failed save's draft shows only the field being
//! edited and the message. Pure.
use super::{
    Draft, Editor, Part,
    picker::{COLOURS, PLAIN, ROWS, chosen_at, colour, index, place},
    text::Text,
};
use crate::{
    paint::{ANSI, HostCursor},
    theme::Theme,
};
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
    /// The first of the picker's two rows.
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
        let after = top + 1 + ROWS;
        let spare = rows.saturating_sub(after + u16::from(bordered));
        let (separated, noted) = kept(spare, message);
        let first = after + u16::from(separated);
        let fixed = first + u16::from(message) + below;
        let note = [0, note_rows(rows, lines, fixed)][usize::from(noted)];
        let end = first + note + u16::from(message);
        let edge = edge(below == 1 && !bordered, end, room(rows));
        Self {
            x,
            width: cols.saturating_sub(2 * x),
            name: Some(top),
            colour: Some(top + 1),
            separator: separated.then_some(after),
            note: noted.then_some((first, note)),
            message: message.then_some(first + note),
            edge,
            rows: end + u16::from(edge.is_some() || bordered),
            bordered,
        }
    }

    /// A 4-row host, while a failed save's draft keeps the editor open:
    /// the status bar, the field being edited, and the message line.
    fn cramped(cols: u16, message: bool, focus: Part) -> Self {
        let end = 1 + [1, ROWS][usize::from(focus == Part::Colour)];
        let mut layout = Self {
            x: 1,
            width: cols.saturating_sub(2),
            message: message.then_some(end),
            rows: end + u16::from(message),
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
        let drawn = |part: &Part| {
            let area = self.focused(*part);
            area.is_some_and(|area| area.contains((column, row).into()))
        };
        let part = Part::ALL.into_iter().find(drawn)?;
        let picker = self.colour.filter(|_| part == Part::Colour);
        let chosen = picker.and_then(|top| swatch((column - self.x, row - top)));
        Some((part, chosen))
    }

    /// The focused field's rows, which a toast keeps clear of.
    pub(crate) fn focused(&self, focus: Part) -> Option<Rect> {
        let row = |row: Option<u16>| row.map(|row| (row, 1));
        let (y, height) = match focus {
            Part::Name => row(self.name),
            Part::Colour => self.colour.map(|row| (row, ROWS)),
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

/// Whether the separator and the note show, with `spare` rows under the
/// picker: the separator only where there is room for it, a note line and
/// any `message`; the note wherever the message leaves it a row (#1210).
fn kept(spare: u16, message: bool) -> (bool, bool) {
    let message = u16::from(message);
    (spare >= 2 + message, spare > message)
}

/// The rows the cap leaves the editor on a host of `rows`: half of it, and
/// under 8 rows all of it but one row. The fields take more where they must.
fn room(rows: u16) -> u16 {
    if rows >= DRAWER_HOST_ROWS {
        rows / 2
    } else {
        rows - 1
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

/// The swatch `cell` cells into the picker's row `row`, past the labels.
fn swatch((cell, row): (u16, u16)) -> Option<usize> {
    let column = cell.checked_sub(LABELS)? / SWATCH;
    chosen_at((column.into(), row))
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
    /// The border's colour: the session's, or bright black without one.
    pub(crate) border: Color,
}

/// A session colour as the terminal draws it: its ANSI colour. Text in it
/// is drawn as [`Theme::text`] says.
pub(crate) fn drawn(colour: Colour) -> Color {
    ANSI[colour.number() as usize - 1]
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

    /// The picker's two rows: its label, the swatches with the choice
    /// bracketed, and the choice's name after the first row's.
    fn colours(&self, look: &Look<'_>, layout: &Layout, buffer: &mut Buffer) {
        let Some(y) = layout.colour else { return };
        buffer.set_string(layout.x, y, Part::Colour.label(), Style::new());
        let chosen = index(self.choice(look.values));
        let right = layout.x + layout.width;
        for index in 0..COLOURS {
            let (column, row) = place(index);
            let x = layout.x + LABELS + SWATCH * column as u16;
            let at = (x, y + row, right);
            put(buffer, at, &swatched(look.theme, index, chosen));
        }
        let x = layout.x + LABELS + SWATCH * PLAIN as u16 + 1;
        let room = usize::from(right.saturating_sub(x));
        buffer.set_stringn(x, y, named(chosen), room, Style::new());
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
            (Some(2), Some(3), Some(5), Some((6, 3)), None)
        );
        assert_eq!(
            (tall.rows, tall.x, tall.width, tall.bordered),
            (10, 2, 76, true)
        );
        let grown = layout(40, true, true, 30);
        assert_eq!(
            (grown.note, grown.message, grown.rows),
            (Some((6, 12)), Some(18), 20)
        );
        let capped = layout(12, true, false, 3);
        assert_eq!((capped.note, capped.rows), (Some((6, 1)), 8));
    }

    /// ANN-02 (pure supplement, #1210): what shows where rows run short,
    /// with and without a message: the name and both rows of the picker
    /// always, the separator only where everything fits, and the note line
    /// unless a message needs its row even then. The editor covers the whole
    /// host at 5 and 6 rows, at 7 with a message, and at 8 with chrome on.
    #[test]
    fn ann_02_the_separator_then_the_note_give_way_to_the_message() {
        // Each host's rows, chrome on and message, then the rows of the
        // separator, the note and the message, and the rows covered.
        let shown = [
            ((5, true, false), (None, Some((4, 1)), None, 5)),
            ((5, true, true), (None, None, Some(4), 5)),
            ((6, true, false), (Some(4), Some((5, 1)), None, 6)),
            ((6, true, true), (None, Some((4, 1)), Some(5), 6)),
            ((7, true, false), (Some(4), Some((5, 1)), None, 6)),
            ((7, true, true), (Some(4), Some((5, 1)), Some(6), 7)),
            ((8, true, false), (Some(5), Some((6, 1)), None, 8)),
            ((8, true, true), (None, Some((5, 1)), Some(6), 8)),
            ((9, true, false), (Some(5), Some((6, 1)), None, 8)),
            ((9, true, true), (Some(5), Some((6, 1)), Some(7), 9)),
            ((8, false, false), (Some(4), Some((5, 1)), None, 6)),
            ((8, false, true), (Some(4), Some((5, 1)), Some(6), 7)),
        ];
        for ((rows, on, message), wanted) in shown {
            let short = layout(rows, on, message, 9);
            let top = [1, 2][usize::from(short.bordered)];
            let host = format!("{rows} rows, chrome {on}, message {message}");
            assert_eq!(short.bordered, on && rows >= 8, "{host}");
            assert_eq!(
                (short.name, short.focused(Part::Colour)),
                (Some(top), Some(Rect::new(short.x, top + 1, short.width, 2))),
                "{host}"
            );
            assert_eq!(
                (short.separator, short.note, short.message, short.rows),
                wanted,
                "{host}"
            );
        }
    }

    /// ANN-02 (pure supplement): with chrome off the fields sit below the
    /// status bar, above a `─` edge without the tint, which shows only where
    /// the editor's height limit leaves it a row: not under 8 rows, nor at 8,
    /// where half the host is less than the fields.
    #[test]
    fn ann_02_the_edge_is_under_the_fields_below_the_bar() {
        let off = Layout::new((80, 30), false, false, (false, 1, Part::Name));
        assert_eq!(
            (off.name, off.note, off.edge, off.rows, off.bordered),
            (Some(1), Some((5, 3)), Some(8), 9, false)
        );
        let tinted = layout(30, false, false, 1);
        assert_eq!((tinted.edge, tinted.rows), (None, 8));
        let fourteen = Layout::new((80, 14), false, false, (false, 1, Part::Name));
        assert_eq!(
            (fourteen.note, fourteen.edge, fourteen.rows),
            (Some((5, 1)), Some(6), 7)
        );
        for (rows, covered) in [(8, 6), (7, 6), (6, 6), (5, 5)] {
            let unedged = Layout::new((80, rows), false, false, (false, 1, Part::Name));
            assert_eq!((unedged.edge, unedged.rows), (None, covered), "{rows} rows");
        }
    }

    /// ANN-02 (pure supplement): where the message takes the note line's
    /// place, a focused note has no rows for a toast to keep clear, while
    /// the name and colour keep theirs.
    #[test]
    fn ann_02_a_note_the_message_replaces_has_no_focused_rows() {
        let said = layout(5, true, true, 3);
        assert_eq!(said.focused(Part::Note), None);
        assert_eq!(said.focused(Part::Name), Some(Rect::new(1, 1, 78, 1)));
        assert_eq!(said.focused(Part::Colour), Some(Rect::new(1, 2, 78, 2)));
    }

    /// ANN-10 (pure supplement): a 4-row host shows the status bar, only
    /// the field being edited, both rows of it for the picker, and the
    /// message line.
    #[test]
    fn ann_10_a_four_row_host_shows_the_field_being_edited() {
        for (focus, rows, message) in [
            (Part::Name, (Some(1), None, None), 2),
            (Part::Colour, (None, Some(1), None), 3),
            (Part::Note, (None, None, Some((1, 1))), 2),
        ] {
            let cramped = Layout::new((80, 4), true, true, (true, 1, focus));
            assert_eq!((cramped.name, cramped.colour, cramped.note), rows);
            assert_eq!(
                (cramped.message, cramped.rows),
                (Some(message), message + 1)
            );
            let quiet = Layout::new((80, 4), true, true, (false, 1, focus));
            assert_eq!((quiet.message, quiet.rows), (None, message));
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
        // None and the eight colours, then each bright form under its own.
        for choice in 0..17_u16 {
            let (column, row) =
                [(choice, 3), (choice.saturating_sub(8), 4)][usize::from(choice > 8)];
            for cell in 0..3 {
                let found = tall.at((2 + 7 + 3 * column + cell, row));
                let wanted = Some((Part::Colour, Some(usize::from(choice))));
                assert_eq!(found, wanted, "choice {choice}, cell {cell}");
            }
        }
        for (cell, row) in [(3, 3), (2 + 7 + 3 * 9, 3), (2 + 7 + 3 * 9, 4), (2 + 7, 4)] {
            let found = tall.at((cell, row));
            assert_eq!(
                found,
                Some((Part::Colour, None)),
                "no swatch at {cell}, {row}"
            );
        }
        assert_eq!(tall.at((10, 7)), Some((Part::Note, None)));
        assert_eq!(tall.at((10, 5)), None, "the separator");
        assert_eq!(tall.at((0, 2)), None, "the border");
        let (first, past) = (tall.x, tall.x + tall.width);
        for (column, found) in [
            (first - 1, None),
            (first, Some((Part::Name, None))),
            (past - 1, Some((Part::Name, None))),
            (past, None),
        ] {
            assert_eq!(tall.at((column, 2)), found, "column {column}");
        }
        assert_eq!(tall.at((10, 10)), None, "below the editor");
        assert_eq!(tall.focused(Part::Note), Some(Rect::new(2, 6, 76, 3)));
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
        assert_eq!(layout.rows, 8);
        assert_eq!(row(&buffer, 0), "X".repeat(20), "the status bar");
        assert_eq!(row(&buffer, 1), format!(" Name   nm{:10}", ""));
        for y in 1..8 {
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
        assert_eq!(layout.rows, 10);
        assert_eq!(row(&buffer, 0), "X".repeat(20), "the drawer's top");
        assert_eq!(row(&buffer, 1), format!("│{}│", "X".repeat(18)));
        assert_eq!(row(&buffer, 9), format!("╰{}╯", "─".repeat(18)));
        for y in 2..9 {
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
        assert_eq!(layout.note, Some((5, 1)));
        assert_eq!(row(&buffer, 5), format!(" first{:14}", ""));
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
        let (layout, buffer, cursor) = noted(16, note, Part::Note);
        assert_eq!(layout.note, Some((5, 2)));
        assert_eq!(row(&buffer, 5), format!(" c{:18}", ""));
        assert_eq!(row(&buffer, 6), " abcdefghijklmnopq… ");
        assert_eq!(
            cursor,
            Some(HostCursor {
                column: 18,
                row: 6,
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
        assert_eq!(row(&buffer, 2), " Colour [∅] ▌   ");
        assert_eq!(row(&buffer, 3), "            ▌   ");
    }

    /// ANN-03 (pure supplement, #1210): the seventeen choices in two rows:
    /// none and the eight colours, then each bright form under its own with
    /// nothing under none; the choice is bracketed in whichever row it is,
    /// and its name follows the first row's swatches.
    #[test]
    fn ann_03_the_picker_shows_each_bright_form_under_its_colour() {
        let stored = Annotations {
            color: Some(Colour::BrightBlack),
            ..Annotations::default()
        };
        let id = climon2_monitor::SessionAt::local(
            "00000000-0000-4000-8000-0000000000e1".parse().unwrap(),
        );
        let editor = Editor::open(id, Part::Colour, &stored);
        let look = Look {
            values: &stored,
            message: None,
            theme: Theme::new(None),
            tint: None,
            border: Color::Reset,
        };
        let layout = Layout::new((60, 30), false, true, (false, 1, Part::Colour));
        let mut buffer = Buffer::empty(Rect::new(0, 0, 60, layout.rows));
        editor.render(&look, &layout, &mut buffer);
        assert_eq!(
            [2, 3, 4].map(|y| row(&buffer, y).trim_end().to_owned()),
            [
                " Colour  ∅  ▌  ▌  ▌  ▌  ▌  ▌  ▌  ▌  bright black".to_owned(),
                "           [▌] ▌  ▌  ▌  ▌  ▌  ▌  ▌".to_owned(),
                format!(" {}", "─".repeat(58)),
            ]
        );
        let swatches = |y| [1, 2, 3, 4, 5, 6, 7, 8].map(|at| buffer[(9 + 3 * at, y)].fg);
        assert_eq!(
            swatches(2),
            [
                Color::Black,
                Color::Red,
                Color::Green,
                Color::Yellow,
                Color::Blue,
                Color::Magenta,
                Color::Cyan,
                Color::Gray,
            ]
        );
        assert_eq!(
            swatches(3),
            [
                Color::DarkGray,
                Color::LightRed,
                Color::LightGreen,
                Color::LightYellow,
                Color::LightBlue,
                Color::LightMagenta,
                Color::LightCyan,
                Color::White,
            ]
        );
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
        assert_eq!(named(7), "cyan");
        assert_eq!(named(9), "bright black");
        assert_eq!(named(10), "bright red");
    }
}
