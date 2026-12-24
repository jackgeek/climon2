//! How the annotations editor is drawn (annotations.md, "Layout") in the
//! rows [`Layout`] gives it: the heading, the captions, the bracketed
//! fields, the colour picker and the message. Pure.
use super::{
    Draft, Editor, Layout, Part,
    layout::COLUMN,
    picker::{COLOURS, colour, index, place},
    text::Text,
    wrap,
};
use crate::{
    field::{BRACKET, bracket, bracketed},
    paint::{ANSI, HostCursor},
    scroll_bar::{self, Scrolled},
    theme::Theme,
};
use climon2_monitor::{
    annotations::{Annotations, Color as Colour},
    truncate,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use unicode_width::UnicodeWidthStr;

/// Bright black, palette index 8 (SGR 90).
const BRIGHT_BLACK: Color = Color::DarkGray;
/// The heading, and its cells with the space before the label.
const HEADING: &str = "Annotations";
const LABEL_AT: u16 = 13;
/// The cells between the label and the Revert cue, at the least.
const CUE_GAP: u16 = 2;

/// What the editor draws with besides itself.
pub(crate) struct Look<'a> {
    /// The session's stored annotations.
    pub(crate) values: &'a Annotations,
    /// The session's label, for the heading.
    pub(crate) label: &'a str,
    /// The message row's text, if any.
    pub(crate) message: Option<&'a str>,
    /// The Revert cue's text, where the layout gives it a place.
    pub(crate) cue: &'a str,
    pub(crate) theme: Theme,
    /// The drawers' tint without the session frame, if it can be made.
    pub(crate) tint: Option<Color>,
    /// The track of the note's scroll bar
    /// ([`crate::theme::Colours::track`]).
    pub(crate) track: Color,
}

/// Bold when `on`.
fn bold(on: bool) -> Style {
    let bold = [Modifier::empty(), Modifier::BOLD][usize::from(on)];
    Style::new().add_modifier(bold)
}

/// A session colour as the terminal draws it: its ANSI colour. Text in it
/// is drawn as [`Theme::text`] says.
pub(crate) fn drawn(colour: Colour) -> Color {
    ANSI[colour.number() as usize - 1]
}

/// What a session's `colour` is called: `none`, or its token with spaces.
pub(crate) fn named(colour: Option<Colour>) -> String {
    colour.map_or_else(
        || "none".to_owned(),
        |colour| colour.token().replace('-', " "),
    )
}

/// Puts `text` on the first row of `area`, cut to it.
fn line(text: &str, area: Rect, style: Style, buffer: &mut Buffer) {
    let cells = usize::from(area.width);
    buffer.set_stringn(area.x, area.y, truncate(text, cells), cells, style);
}

/// `area` from `cells` in.
fn past(area: Rect, cells: u16) -> Rect {
    let cells = cells.min(area.width);
    Rect {
        x: area.x + cells,
        width: area.width - cells,
        ..area
    }
}

impl Editor {
    /// The message of its own the editor has to show, if any.
    pub(crate) fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Draws the editor in the rows `layout` places it on, over whatever
    /// they hold; returns the focused field's cursor, none while the editor
    /// does not hold the keys.
    pub(crate) fn render(
        &self,
        look: &Look<'_>,
        layout: &Layout,
        buffer: &mut Buffer,
    ) -> Option<HostCursor> {
        clear(look, layout, buffer);
        headed(look, layout, buffer);
        if let (Some(row), Some(message)) = (layout.message, look.message) {
            line(message, row, Style::new(), buffer);
        }
        for part in Part::ALL {
            if let Some((x, y)) = layout.caption(part) {
                buffer.set_string(x, y, part.label(), bold(self.focused() == Some(part)));
            }
        }
        self.colours(look, layout, buffer);
        let name = self.name(look, layout, buffer);
        let note = self.note(look, layout, buffer);
        name.or(note)
    }

    /// The name, the draft's from where its cursor shows while it has the
    /// focus.
    fn name(&self, look: &Look<'_>, layout: &Layout, buffer: &mut Buffer) -> Option<HostCursor> {
        let area = layout.field(Part::Name)?;
        let style = bracket(look.theme, self.focused() == Some(Part::Name));
        let inside = bracketed(area, style, buffer);
        match &self.draft {
            Some(Draft::Name(name)) => Some(cursor(shown(name, inside.width), inside, buffer)),
            _ => {
                let name = look.values.name.as_ref().map_or("", |name| name.as_str());
                line(name, inside, Style::new(), buffer);
                None
            }
        }
    }

    /// The picker's two rows, the choice bracketed, and the choice's name.
    fn colours(&self, look: &Look<'_>, layout: &Layout, buffer: &mut Buffer) {
        let Some(area) = layout.field(Part::Colour) else {
            return;
        };
        let choice = self.choice(look.values);
        let chosen = index(choice);
        let mark = bold(self.focused() == Some(Part::Colour));
        for index in 0..COLOURS {
            let bracket = (index == chosen).then_some(mark);
            swatch(index, bracket, (look.theme, area), buffer);
        }
        let name = named(choice);
        if let Some((x, y)) = choice_name(layout, &name) {
            buffer.set_string(x, y, name, Style::new());
        }
    }

    /// The note's text, and its draft while it has the focus.
    pub(super) fn note_text<'a>(&'a self, values: &'a Annotations) -> (&'a str, Option<&'a Text>) {
        match &self.draft {
            Some(Draft::Note(note)) => (note.as_str(), Some(note)),
            _ => (values.note.as_ref().map_or("", |note| note.as_str()), None),
        }
    }

    /// The note, wrapped to its field: its rows from the first in view
    /// ([`Editor::scrolled`]), and its scroll bar down the column after the
    /// field. The cursor past a full row's last cell is in the space before
    /// the bracket; out of view it does not show.
    fn note(&self, look: &Look<'_>, layout: &Layout, buffer: &mut Buffer) -> Option<HostCursor> {
        let area = layout.field(Part::Note)?;
        let style = bracket(look.theme, self.focused() == Some(Part::Note));
        let inside = bracketed(area, style, buffer);
        let width = usize::from(inside.width);
        self.note_rows.set(usize::from(inside.height));
        self.note_width.set(width);
        let (text, focused) = self.note_text(look.values);
        let rows = wrap::rows(text, width);
        let at = focused.map(|note| note.place(&rows));
        let row = at.map(|(row, _)| row);
        let top = self.scrolled(row, rows.len());
        let scrolled = Scrolled {
            total: rows.len(),
            shown: inside.height.into(),
            above: top,
        };
        let bar = Rect {
            x: area.right(),
            width: 1,
            ..area
        };
        scroll_bar::draw(bar, scrolled, look.track, buffer);
        for (shown, y) in rows[top..].iter().zip(inside.top()..inside.bottom()) {
            let shown = wrap::drawn(&text[shown.clone()]);
            buffer.set_stringn(inside.x, y, shown, width, Style::new());
        }
        at.and_then(|at| in_view(at, top, inside))
    }
}

/// The cursor at row `row` and cell `cells` of the note, whose rows show in
/// `inside` from `top`; none out of view.
fn in_view((row, cells): (usize, usize), top: usize, inside: Rect) -> Option<HostCursor> {
    let shown = row.checked_sub(top)?;
    let y = (inside.top()..inside.bottom()).nth(shown)?;
    let cells = u16::try_from(cells).unwrap_or(u16::MAX);
    Some(HostCursor {
        column: inside.x + cells.min(inside.width),
        row: y,
        style: 0,
    })
}

/// Draws the heading row, if there is one: the label, cut short of the
/// Revert cue while that shows.
fn headed(look: &Look<'_>, layout: &Layout, buffer: &mut Buffer) {
    let Some(heading) = layout.heading else {
        return;
    };
    let colour = look.values.color.map(drawn);
    let coloured = colour.map_or(Style::new(), |colour| look.theme.text(colour));
    let mut label = past(heading, LABEL_AT);
    if let Some(cue) = layout.cue {
        label.width = cue.x.saturating_sub(label.x + CUE_GAP);
        line(look.cue, cue, Style::new(), buffer);
    }
    line(HEADING, heading, bold(true), buffer);
    line(look.label, label, coloured.patch(bold(true)), buffer);
}

/// Draws the picker's choice `index` in its cells `area`: `█` in its colour,
/// or `∅` for none, between brackets in the style `bracket` while it is
/// the one chosen.
fn swatch(index: usize, bracket: Option<Style>, (theme, area): (Theme, Rect), buffer: &mut Buffer) {
    let (column, row) = place(index);
    let (symbol, style) = colour(index).map_or(("∅", Style::new()), |colour| {
        ("█", Style::new().fg(theme.colour(drawn(colour))))
    });
    let at = 2 * column as u16;
    let marks = bracket.map(|style| [(at, "[", style), (at + 2, "]", style)]);
    // Those past the host's right edge are not drawn.
    let cells = marks.into_iter().flatten().chain([(at + 1, symbol, style)]);
    for (x, symbol, style) in cells {
        buffer.set_string(area.x + x, area.y + row, symbol, style);
    }
}

/// Where the name `named` of the picker's choice goes: at the right of its
/// column on the caption's row in the full form, otherwise after the name
/// field, where all of it fits.
fn choice_name(layout: &Layout, named: &str) -> Option<(u16, u16)> {
    let cells = named.width() as u16;
    let (x, y) = match layout.heading {
        Some(_) => {
            let (x, y) = layout.caption(Part::Colour)?;
            (x + COLUMN - cells, y)
        }
        None => {
            let name = layout.field(Part::Name)?;
            (name.right() + BRACKET, name.y)
        }
    };
    (x + cells <= layout.area.right()).then_some((x, y))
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

/// Draws `(text, before)` in the field's cells `inside` its brackets, and
/// returns the cursor `before` cells in, which [`shown`] keeps inside.
fn cursor((text, before): (String, u16), inside: Rect, buffer: &mut Buffer) -> HostCursor {
    line(&text, inside, Style::new(), buffer);
    HostCursor {
        column: inside.x + before,
        row: inside.y,
        style: 0,
    }
}

/// Clears the editor's rows, on the tint where there is no session frame,
/// and draws any `─` edge along their top.
fn clear(look: &Look<'_>, layout: &Layout, buffer: &mut Buffer) {
    let base = look
        .tint
        .map_or(Style::reset(), |tint| Style::reset().bg(tint));
    for position in layout.area.positions() {
        buffer[position].set_symbol(" ").set_style(base);
    }
    if layout.edge {
        let cells = usize::from(layout.area.width);
        let style = Style::new().fg(look.theme.colour(BRIGHT_BLACK));
        buffer.set_stringn(
            layout.area.x,
            layout.area.y,
            "─".repeat(cells),
            cells,
            style,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Press, Shown};
    use super::*;
    use climon2_monitor::annotations::{Name, Note};

    fn values(name: &str, note: &str, color: Option<Colour>) -> Annotations {
        Annotations {
            name: Name::new(name.to_owned()),
            color,
            note: Note::new(note.to_owned()),
        }
    }

    fn opened(focus: Part, values: &Annotations) -> Editor {
        let id = "00000000-0000-4000-8000-0000000000e1".parse().unwrap();
        Editor::open(climon2_monitor::SessionAt::local(id), focus, values)
    }

    /// `editor` drawn over a host `cols` by `rows` full of `X`, a drawer
    /// taking its first 4 columns, under the session frame or `untinted`.
    fn drawn_on(
        (cols, rows): (u16, u16),
        editor: &Editor,
        (values, message): (&Annotations, Option<&str>),
        framed: bool,
    ) -> (Layout, Buffer, Option<HostCursor>) {
        let shown = Shown {
            message: message.is_some(),
            focus: editor.focus(),
            tint: false,
        };
        let look = Look {
            values,
            label: "api • vim",
            message,
            cue: "",
            theme: Theme::new(None),
            tint: None,
            track: Color::DarkGray,
        };
        let layout = Layout::new((cols, rows), 4, framed, shown);
        let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));
        for cell in &mut buffer.content {
            cell.set_symbol("X");
        }
        let cursor = editor.render(&look, &layout, &mut buffer);
        (layout, buffer, cursor)
    }

    /// The rows of `buffer` from row `top` down.
    fn rows(buffer: &Buffer, top: u16) -> Vec<String> {
        let row = |y| (0..buffer.area.width).map(move |x| buffer[(x, y)].symbol());
        (top..buffer.area.height)
            .map(|y| row(y).collect::<String>().trim_end().to_owned())
            .collect()
    }

    fn at(column: u16, row: u16) -> Option<HostCursor> {
        Some(HostCursor {
            column,
            row,
            style: 0,
        })
    }

    /// ANN-02 (pure supplement, #1493): the full form as the page draws it,
    /// on rows of its own beside the drawer: the heading, the captions
    /// above their fields, the colour's name at the right of the column,
    /// the picker's choice bracketed, the note wrapped, and the message.
    #[test]
    fn ann_02_the_full_form_is_drawn_as_specified() {
        let values = values(
            "api",
            "Deploys from main. Ask Sam before killing it.\n\nLast",
            Some(Colour::Cyan),
        );
        let editor = opened(Part::Name, &values);
        let (_, buffer, cursor) = drawn_on((70, 20), &editor, (&values, Some("Why")), true);
        assert_eq!(
            rows(&buffer, 12),
            [
                "X".repeat(70).as_str(),
                "XXXX  Annotations  api • vim",
                "XXXX  Name                      Note",
                "XXXX  [ api                  ]  [ Deploys from main. Ask Sam before ]",
                "XXXX  Colour              cyan  [ killing it.                       ]",
                "XXXX   ∅ █ █ █ █ █ █[█]█        [                                   ]",
                "XXXX     █ █ █ █ █ █ █ █        [ Last                              ]",
                "XXXX  Why",
            ]
        );
        assert_eq!(cursor, at(11, 15));
    }

    /// ANN-02 (pure supplement, #1493): the heading and the focused
    /// field's caption and brackets are bold, the label too, in the
    /// session's colour, a black session's in bright black to be read;
    /// the other brackets are bright black.
    #[test]
    fn ann_02_the_heading_and_the_focused_caption_are_bold() {
        let look = |values: &Annotations, focus| {
            let editor = opened(focus, values);
            let (_, buffer, _) = drawn_on((70, 20), &editor, (values, None), true);
            move |x, y| (buffer[(x, y)].fg, buffer[(x, y)].modifier)
        };
        let (plain, bold) = (Modifier::empty(), Modifier::BOLD);
        let red = values("n", "", Some(Colour::Red));
        for (focus, bolds) in [
            (Part::Name, [bold, plain, plain]),
            (Part::Colour, [plain, bold, plain]),
            (Part::Note, [plain, plain, bold]),
        ] {
            let cell = look(&red, focus);
            assert_eq!(cell(6, 14), (Color::Reset, bold), "the heading");
            assert_eq!(cell(19, 14), (Color::Red, bold), "the label");
            let captions = [cell(6, 15), cell(6, 17), cell(32, 15)];
            assert_eq!(captions, bolds.map(|bold| (Color::Reset, bold)));
            let bracket = |on| [(BRIGHT_BLACK, plain), (Color::Reset, bold)][usize::from(on)];
            assert_eq!(cell(6, 16), bracket(focus == Part::Name));
            assert_eq!(cell(68, 19), bracket(focus == Part::Note));
            assert_eq!(cell(10, 18), (Color::Reset, bolds[1]), "the picker's");
        }
        let black = look(&values("n", "", Some(Colour::Black)), Part::Name);
        assert_eq!(black(19, 14), (Color::DarkGray, bold));
        let none = look(&values("n", "", None), Part::Name);
        assert_eq!(none(19, 14), (Color::Reset, bold));
    }

    /// ANN-02 (pure supplement, #1496): the Revert cue ends the heading row,
    /// plain, over the note's last bracket, and a long label is cut two
    /// cells short of it, or at the row's end without one; the compact form
    /// draws none.
    #[test]
    fn ann_02_the_revert_cue_ends_the_heading_row() {
        let values = values("api", "", Some(Colour::Red));
        let editor = opened(Part::Name, &values);
        let heading = |cols, label: &str, cued: bool| {
            let shown = Shown {
                message: false,
                focus: Part::Name,
                tint: false,
            };
            let look = Look {
                values: &values,
                label,
                message: None,
                cue: "Ctrl+R: Revert field",
                theme: Theme::new(None),
                tint: None,
                track: Color::DarkGray,
            };
            let layout = Layout::new((cols, 20), 4, true, shown);
            let layout = [layout, layout.cued(20)][usize::from(cued)];
            let mut buffer = Buffer::empty(Rect::new(0, 0, cols, 20));
            editor.render(&look, &layout, &mut buffer);
            (rows(&buffer, 14).swap_remove(0), buffer[(50, 14)].clone())
        };
        let (row, cell) = heading(70, "api • vim", true);
        let gap = " ".repeat(21);
        assert_eq!(
            row,
            format!("      Annotations  api • vim{gap}Ctrl+R: Revert field")
        );
        assert_eq!((cell.fg, cell.modifier), (Color::Reset, Modifier::empty()));
        let long = "n".repeat(64);
        let cut = format!("{}…", "n".repeat(27));
        let (row, _) = heading(70, &long, true);
        assert_eq!(
            row,
            format!("      Annotations  {cut}  Ctrl+R: Revert field")
        );
        let (row, _) = heading(70, &long, false);
        assert!(row.ends_with(&format!("{}…", "n".repeat(50))), "{row}");
        assert!(!heading(60, "api", true).0.contains("Revert"));
    }

    /// ANN-04 (pure supplement, #1496): the note the wheel moved away from
    /// its cursor, above it or below, shows no cursor, and one at the edge
    /// of the rows in view still does.
    #[test]
    fn ann_04_a_cursor_the_wheel_left_out_of_view_does_not_show() {
        let values = values("", "1\n2\n3\n4\n5\n6", None);
        let mut editor = opened(Part::Note, &values);
        let shown = |editor: &Editor| {
            let (_, buffer, cursor) = drawn_on((70, 20), editor, (&values, None), true);
            (buffer[(34, 16)].symbol().to_owned(), cursor)
        };
        assert_eq!(shown(&editor), ("3".to_owned(), at(35, 19)));
        editor.wheel(-1, &values);
        assert_eq!(shown(&editor), ("2".to_owned(), None));
        editor.key(Press::Up, &values, true);
        assert_eq!(shown(&editor), ("2".to_owned(), at(35, 19)));
        for _ in 0..3 {
            editor.key(Press::Up, &values, true);
        }
        assert_eq!(shown(&editor), ("2".to_owned(), at(35, 16)));
        editor.wheel(1, &values);
        assert_eq!(shown(&editor), ("3".to_owned(), None));
    }

    /// ANN-02 (pure supplement, #1496): however many cells of spaces its row
    /// ends in, the note's cursor goes no further than the cell after them.
    #[test]
    fn ann_02_the_notes_cursor_stays_before_the_bracket() {
        let inside = Rect::new(30, 16, 9, 4);
        for (cells, column) in [(8, 38), (9, 39), (12, 39)] {
            assert_eq!(in_view((2, cells), 1, inside), at(column, 17));
        }
    }

    /// ANN-02 (pure supplement, #1493): where the full form does not fit
    /// each field is beside its label, the colour's name after the name
    /// field while all of it fits; under no session frame the rows are on
    /// the tint, or below a bright black `─` edge.
    #[test]
    fn ann_02_other_hosts_show_a_row_a_field() {
        let values = values("api", "a long note", Some(Colour::BrightMagenta));
        let editor = opened(Part::Note, &values);
        let (_, buffer, cursor) = drawn_on((53, 12), &editor, (&values, None), false);
        assert_eq!(
            rows(&buffer, 7),
            [
                format!("XXXX{}", "─".repeat(49)).as_str(),
                "XXXX  Name   [ api                ]  bright magenta",
                "XXXX  Colour ∅ █ █ █ █ █ █ █ █",
                "XXXX           █ █ █ █ █[█]█ █",
                "XXXX  Note   [ a long note                         ]",
            ]
        );
        assert_eq!(buffer[(4, 7)].fg, Color::DarkGray);
        assert_eq!(cursor, at(26, 11));
        let named = |cols| {
            let (_, buffer, _) = drawn_on((cols, 12), &editor, (&values, None), false);
            rows(&buffer, 8)[0].contains("bright")
        };
        assert_eq!([named(51), named(50)], [true, false]);
        // The one row of a note without the focus is its first.
        let two = Annotations {
            note: Note::new("one\ntwo".to_owned()),
            ..values.clone()
        };
        let unfocused = opened(Part::Name, &two);
        let (_, buffer, _) = drawn_on((53, 12), &unfocused, (&two, None), false);
        assert!(rows(&buffer, 11)[0].starts_with("XXXX  Note   [ one  "));
        let bar = scroll_bar::drawn(&buffer, 52, 11..12);
        assert_eq!(bar, "█", "two rows' bar on the one row");
        let (area, cut) = (Rect::new(2, 1, 10, 1), Rect::new(12, 1, 0, 1));
        assert_eq!(past(area, 3), Rect::new(5, 1, 7, 1));
        assert_eq!(past(area, 11), cut);
        let look = Look {
            values: &values,
            label: "",
            message: None,
            cue: "",
            theme: Theme::new(None),
            tint: Some(Color::Blue),
            track: Color::DarkGray,
        };
        let shown = Shown {
            message: false,
            focus: Part::Note,
            tint: true,
        };
        let layout = Layout::new((44, 12), 4, false, shown);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 44, 12));
        editor.render(&look, &layout, &mut buffer);
        let tinted = |x, y| buffer[(x, y)].bg == Color::Blue;
        // All but the note's scroll bar, on its track.
        let bar = |x, y| (x, y) == (43, 11);
        assert!((4..44).all(|x| (8..12).all(|y| tinted(x, y) != bar(x, y))));
        assert_eq!(buffer[(43, 11)].bg, Color::DarkGray);
        assert!(!tinted(3, 8) && !tinted(4, 7));
    }

    /// ANN-10 (pure supplement): on a 4-row host the picker shows alone,
    /// with no room for its choice's name; and on a host too narrow the
    /// swatches stop at its edge.
    #[test]
    fn ann_10_a_picker_alone_or_cut_stays_in_its_rows() {
        let values = values("api", "", None);
        let editor = opened(Part::Colour, &values);
        let (_, buffer, cursor) = drawn_on((44, 4), &editor, (&values, Some("No")), false);
        assert_eq!(
            rows(&buffer, 1),
            [
                "XXXX  Colour[∅]█ █ █ █ █ █ █ █",
                "XXXX           █ █ █ █ █ █ █ █",
                "XXXX  No",
            ]
        );
        assert_eq!(cursor, None);
        let (_, buffer, _) = drawn_on((14, 12), &editor, (&values, None), true);
        assert_eq!(rows(&buffer, 9)[0], "  Colour[∅]█ █");
        assert_eq!(buffer[(13, 9)].fg, Color::Red);
    }

    /// ANN-04 (pure supplement): a name longer than its field shows from
    /// where its cursor is the last cell, and unfocused from its start.
    #[test]
    fn ann_04_a_long_name_shows_its_cursor() {
        let values = values("abcdefghijklmnopqrstuvwxyz", "", None);
        let name = |focus| {
            let editor = opened(focus, &values);
            let (_, buffer, cursor) = drawn_on((70, 20), &editor, (&values, None), true);
            (rows(&buffer, 16)[0][4..30].to_owned(), cursor)
        };
        let scrolled = "  [ hijklmnopqrstuvwxyz  ]".to_owned();
        assert_eq!(name(Part::Name), (scrolled, at(27, 16)));
        assert!(name(Part::Colour).0.starts_with("  [ abcdefghijklmnopqrs"));
        let name = Text::holding("abcdefgh");
        assert_eq!(shown(&name, 5), ("efgh".to_owned(), 4));
        assert_eq!(shown(&name, 9), ("abcdefgh".to_owned(), 8));
    }

    /// ANN-02 (pure supplement, #1493): the note is four rows tall however
    /// long it is: focused, it scrolls to keep the cursor's row in view, a
    /// row a key once the cursor is at its edge, and unfocused it shows
    /// from its first row. The cursor after a full row is in the space
    /// before the bracket, and the keys that move by row go by those shown.
    /// Its scroll bar, down the editor's last column, shows which of its
    /// six rows those are; a note that fits has only the track.
    #[test]
    fn ann_02_a_long_note_wraps_and_scrolls_in_its_four_rows() {
        let full = "x".repeat(33);
        let long = values("", &format!("1\n2\n3\n4\n5 {full}"), None);
        let mut editor = opened(Part::Note, &long);
        let shown = |editor: &Editor| {
            let (_, buffer, cursor) = drawn_on((70, 20), editor, (&long, None), true);
            let first = |y: u16| buffer[(34, y)].symbol().to_owned();
            ([16, 17, 18, 19].map(first).concat(), cursor)
        };
        let bar = |editor: &Editor, values: &Annotations| {
            let (_, buffer, _) = drawn_on((70, 20), editor, (values, None), true);
            let track = (16..20).all(|y| buffer[(69, y)].bg == Color::DarkGray);
            assert!(track && buffer[(69, 15)].bg == Color::Reset);
            scroll_bar::drawn(&buffer, 69, 16..20)
        };
        assert_eq!(shown(&editor), ("345x".to_owned(), at(67, 19)));
        assert_eq!(bar(&editor, &long), " ▅██");
        for (view, row) in [("345x", 18), ("345x", 17), ("345x", 16), ("2345", 16)] {
            editor.key(Press::Up, &long, true);
            let (seen, cursor) = shown(&editor);
            assert_eq!((seen.as_str(), cursor.unwrap().row), (view, row));
        }
        assert_eq!(bar(&editor, &long), "▂██▅~");
        editor.key(Press::PageDown, &long, true);
        assert_eq!(shown(&editor).0, "345x", "a page is the four rows");
        let unfocused = opened(Part::Name, &long);
        assert_eq!(shown(&unfocused).0, "1234");
        assert_eq!(bar(&unfocused, &long), "██▃~ ");
        let short = values("", "1\n2\n3\n4", None);
        assert_eq!(bar(&opened(Part::Note, &short), &short), "    ");
    }

    /// ANN-03 (pure supplement): each session colour is drawn as its ANSI
    /// colour, white as palette 7 and bright white as 15, each bright form
    /// under its own; the picker names its choice, `none` for none.
    #[test]
    fn ann_03_colours_are_drawn_and_named() {
        let values = values("", "", None);
        let editor = opened(Part::Name, &values);
        let (_, buffer, _) = drawn_on((70, 20), &editor, (&values, None), true);
        let swatches = |y, first: u16| [0, 3, 6].map(|at| buffer[(first + 2 * at, y)].fg);
        let plain = [Color::Black, Color::Yellow, Color::Cyan];
        let bright = [Color::DarkGray, Color::LightYellow, Color::LightCyan];
        assert_eq!((swatches(18, 9), swatches(19, 9)), (plain, bright));
        assert_eq!(drawn(Colour::White), Color::Gray);
        assert_eq!(drawn(Colour::BrightWhite), Color::White);
        let choices = [None, Some(Colour::Cyan), Some(Colour::BrightBlack)];
        assert_eq!(choices.map(named), ["none", "cyan", "bright black"]);
    }

    /// ANN-04 (pure supplement, #1495): without the keys the editor shows
    /// the stored values with no cursor, no caption or bracket of a focused
    /// field, and the note from its first row.
    #[test]
    fn ann_04_without_the_keys_no_field_is_focused() {
        let values = values("api", "1\n2\n3\n4\n5", Some(Colour::Red));
        for part in Part::ALL {
            let mut editor = opened(part, &values);
            let release = super::super::Leave::Session;
            editor.release(release, &values, true);
            let (_, buffer, cursor) = drawn_on((70, 20), &editor, (&values, None), true);
            assert_eq!(cursor, None);
            assert!(rows(&buffer, 16)[0].contains("[ api "));
            assert!(rows(&buffer, 16)[0].contains("[ 1 "));
            let bold = |x, y| buffer[(x, y)].modifier.contains(Modifier::BOLD);
            assert!(bold(6, 14), "the heading");
            let captions = [(6, 15), (6, 17), (32, 15)];
            let brackets = [(6, 16), (32, 16), (12, 18)];
            for (x, y) in captions.into_iter().chain(brackets) {
                assert!(!bold(x, y), "{part:?} {x} {y}");
            }
            assert_eq!(buffer[(12, 18)].symbol(), "]", "red is chosen");
        }
    }
}
