//! A session's canvas painted cell by cell, with its cursor.
use super::*;

/// A row the canvas shows.
enum Shown<'a> {
    Row(vt::Row<'a>),
    /// The truncation notice, above the oldest history row kept, within
    /// the session's columns.
    Notice(usize),
}

/// The rows the canvas shows, top first, as many as the active screen
/// has: the alternate screen's own, or the normal screen's scrolled back
/// [`vt::View::scrolled`] rows into its history, with the truncation notice
/// one row past the oldest kept row.
fn shown<'a>(view: &vt::View<'a>) -> Vec<Shown<'a>> {
    let (rows, history) = match view.screen() {
        vt::Screen::Normal { rows, history } => (rows, Some(history.rows)),
        vt::Screen::Alternate { rows } => (rows, None),
    };
    let history = history.map_or_else(Vec::new, |history| history.iter().collect());
    let scrolled = view.scrolled();
    let first = rows.iter().next().expect("every screen has a row");
    let cols = first.cells().len();
    let notice = (scrolled > history.len()).then_some(Shown::Notice(cols));
    let back = history.len().saturating_sub(scrolled);
    notice
        .into_iter()
        .chain(history.into_iter().skip(back).map(Shown::Row))
        .chain(rows.iter().map(Shown::Row))
        .take(rows.len())
        .collect()
}

/// The session's screen from host cell `(left, top)`, directly below the
/// status drawer or bar and right of the small sessions drawer, at the
/// model's geometry, clipped to the host; the cells it leaves stay blank
/// margins. Returns its cursor if the host shows it.
pub(super) fn painted(
    view: &vt::View<'_>,
    (buffer, (left, top)): (&mut Buffer, (u16, u16)),
    underlines: &mut Underlines,
) -> Option<HostCursor> {
    let rows = shown(view);
    let height = buffer.area.height;
    for (y, shown) in (top..height).zip(&rows) {
        match shown {
            Shown::Row(row) => paint_row(buffer, (left, y), row, underlines),
            Shown::Notice(cols) => {
                buffer.set_stringn(left, y, NOTICE, *cols, Style::new());
            }
        }
    }
    cursor(view, (rows.len(), (left, top)), buffer.area)
}

/// One row of session cells on host row `y`, from column `left`.
fn paint_row(
    buffer: &mut Buffer,
    (left, y): (u16, u16),
    row: &vt::Row<'_>,
    underlines: &mut Underlines,
) {
    let width = buffer.area.width;
    for (x, cell) in (left..width).zip(row.cells()) {
        paint_cell(&mut buffer[(x, y)], &cell, x + 1 < width);
        if let Some(style) = underline(&cell) {
            underlines.insert((x, y), style);
        }
    }
}

/// SGR 4's subparameter for `cell`'s underline style, unless it has none
/// or a single one.
fn underline(cell: &vt::Cell<'_>) -> Option<u8> {
    UNDERLINES
        .iter()
        .find(|(style, _)| cell.rendition.underline == Some(*style))
        .map(|(_, code)| *code)
}

/// One session cell: its glyph and combining marks, colours and rendition,
/// with the width the engine gave it, never a re-measured one. A wide
/// character's second column has nothing of its own; one that the host's
/// right edge would cut is left blank.
fn paint_cell(target: &mut ratatui::buffer::Cell, cell: &vt::Cell<'_>, wide_fits: bool) {
    let (symbol, width) = match cell.content {
        Content::Narrow(glyph) => (symbol(glyph), NARROW),
        Content::Wide(glyph) if wide_fits => (symbol(glyph), WIDE),
        Content::Wide(_) | Content::Spacer => (" ".to_owned(), NARROW),
    };
    target
        .set_symbol(&symbol)
        .set_diff_option(CellDiffOption::ForcedWidth(width))
        .set_style(style(cell));
}

const NARROW: NonZeroU16 = NonZeroU16::MIN;
const WIDE: NonZeroU16 = NonZeroU16::new(2).expect("two is not zero");

fn symbol(glyph: vt::Glyph<'_>) -> String {
    std::iter::once(glyph.character)
        .chain(glyph.combining.iter().copied())
        .collect()
}

fn style(cell: &vt::Cell<'_>) -> Style {
    let rendition = cell.rendition;
    let flags = [
        (rendition.bold, Modifier::BOLD),
        (rendition.dim, Modifier::DIM),
        (rendition.italic, Modifier::ITALIC),
        (rendition.underline.is_some(), Modifier::UNDERLINED),
        (rendition.inverse, Modifier::REVERSED),
        (rendition.hidden, Modifier::HIDDEN),
        (rendition.strikeout, Modifier::CROSSED_OUT),
    ];
    let modifier: Modifier = flags
        .into_iter()
        .filter_map(|(on, modifier)| on.then_some(modifier))
        .collect();
    Style::new()
        .fg(colour(cell.foreground))
        .bg(colour(cell.background))
        .underline_color(colour(cell.underline))
        .add_modifier(modifier)
}

fn colour(colour: vt::Colour) -> Color {
    match colour {
        vt::Colour::Default => Color::Reset,
        vt::Colour::Ansi(ansi) => ANSI[ansi as usize],
        vt::Colour::Indexed(index) => Color::Indexed(index),
        vt::Colour::Rgb(red, green, blue) => Color::Rgb(red, green, blue),
    }
}

/// The session's cursor on the host, from the canvas's `origin`, when the
/// application shows it, the canvas's `rows` show its row (scrolling back
/// moves it down, and out of view) and the host has the cell; never above
/// the canvas.
fn cursor(
    view: &vt::View<'_>,
    (rows, (left, top)): (usize, (u16, u16)),
    area: Rect,
) -> Option<HostCursor> {
    let cursor = view.cursor();
    let below = usize::from(cursor.row) + view.scrolled();
    let row = u16::try_from(below).ok().filter(|_| below < rows)? + top;
    let column = cursor.column.saturating_add(left);
    let shown = cursor.visible && row < area.height && column < area.width;
    shown.then(|| HostCursor {
        column,
        row,
        style: decscusr(cursor.shape, cursor.blinking),
    })
}

/// DECSCUSR's `Ps` for a shape: 0 for the host's own, otherwise odd when
/// blinking.
fn decscusr(shape: CursorShape, blinking: bool) -> u8 {
    let steady = match shape {
        CursorShape::Default => return 0,
        CursorShape::Block => 2,
        CursorShape::Underline => 4,
        CursorShape::Bar => 6,
    };
    steady - u8::from(blinking)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{below, drawn, model, painted};
    use super::*;
    use climon2_vt::{Geometry, Limits, Model, Parser};

    /// TRM-01 (pure supplement): the cursor shows on the host only where
    /// the host has its cell, below the top row: its last column and row
    /// are in, one past either is out, and a hidden cursor never shows.
    #[test]
    fn the_cursor_shows_only_inside_the_host() {
        let corner = model(10, 3, b"\x1b[3;10H\x1b[6 q");
        let at = |column, row| HostCursor {
            column,
            row,
            style: 6,
        };
        assert_eq!(painted(&corner, 10, 4).1, Some(at(9, 3)));
        assert_eq!(painted(&corner, 9, 4).1, None);
        assert_eq!(painted(&corner, 10, 3).1, None);
        let hidden = model(10, 3, b"\x1b[?25l");
        assert_eq!(painted(&hidden, 10, 4).1, None);
    }

    /// TRM-01 (pure supplement): a wide character in the host's last
    /// column is left blank rather than cut; one with room keeps the
    /// engine's width of two, and its second column is a blank narrow
    /// cell the painter skips.
    #[test]
    fn a_wide_character_the_host_edge_would_cut_is_left_blank() {
        let wide = model(4, 1, "ab界".as_bytes());
        let width = |cell: &ratatui::buffer::Cell| match cell.diff_option {
            CellDiffOption::ForcedWidth(width) => width.get(),
            _ => 0,
        };
        let (fits, _) = painted(&wide, 4, 2);
        let row: Vec<_> = fits.content()[4..]
            .iter()
            .map(|cell| (cell.symbol(), width(cell)))
            .collect();
        assert_eq!(row, [("a", 1), ("b", 1), ("界", 2), (" ", 1)]);
        let (cut, _) = painted(&wide, 3, 2);
        let row: Vec<_> = cut.content()[3..]
            .iter()
            .map(|cell| (cell.symbol(), width(cell)))
            .collect();
        assert_eq!(row, [("a", 1), ("b", 1), (" ", 1)]);
    }

    /// TRM-01 (pure supplement): each rendition the engine reports, and
    /// only those, reaches the cell.
    #[test]
    fn each_rendition_reaches_its_cell() {
        let styled = model(4, 1, b"\x1b[1;3mA\x1b[0;1;2;3;4;7;8;9mB\x1b[0mC");
        let (buffer, _) = painted(&styled, 4, 2);
        let modifiers: Vec<_> = buffer.content()[4..7]
            .iter()
            .map(|cell| cell.modifier)
            .collect();
        let every = Modifier::BOLD
            | Modifier::DIM
            | Modifier::ITALIC
            | Modifier::UNDERLINED
            | Modifier::REVERSED
            | Modifier::HIDDEN
            | Modifier::CROSSED_OUT;
        assert_eq!(
            modifiers,
            [Modifier::BOLD | Modifier::ITALIC, every, Modifier::empty()]
        );
    }

    /// TRM-01 (pure supplement): each colour the engine reports reaches its
    /// cell as the same kind of colour: the 16 ANSI colours (normal and
    /// bright) as themselves, palette entries as indexes, direct colours as
    /// RGB, and the default as the host's own, for the foreground, the
    /// background and the underline alike.
    #[test]
    fn each_colour_reaches_its_cell_as_the_same_kind() {
        let coloured = model(
            4,
            1,
            b"\x1b[31;44mA\x1b[0;38;5;200;48;2;1;2;3mB\x1b[0;4;95;58;2;9;8;7mC\x1b[0mD",
        );
        let (buffer, _) = painted(&coloured, 4, 2);
        let colours: Vec<_> = buffer.content()[4..8]
            .iter()
            .map(|cell| (cell.fg, cell.bg, cell.underline_color))
            .collect();
        assert_eq!(
            colours,
            [
                (Color::Red, Color::Blue, Color::Reset),
                (Color::Indexed(200), Color::Rgb(1, 2, 3), Color::Reset),
                (Color::LightMagenta, Color::Reset, Color::Rgb(9, 8, 7)),
                (Color::Reset, Color::Reset, Color::Reset),
            ]
        );
    }

    /// TRM-01 (pure supplement): DECSCUSR's `Ps` for every shape, steady
    /// and blinking; the host's own shape is 0 either way.
    #[test]
    fn each_cursor_shape_has_its_decscusr() {
        let shapes = [
            (CursorShape::Default, 0, 0),
            (CursorShape::Block, 1, 2),
            (CursorShape::Underline, 3, 4),
            (CursorShape::Bar, 5, 6),
        ];
        for (shape, blinking, steady) in shapes {
            assert_eq!(
                (decscusr(shape, true), decscusr(shape, false)),
                (blinking, steady)
            );
        }
    }

    /// TRM-05, TRM-01 (pure supplement; owner decision on #112): a canvas
    /// scrolled back shows that many history rows above the screen's top
    /// rows, as many rows as the screen has; the cursor moves down with the
    /// screen and is hidden once scrolled out of view, at the canvas's last
    /// row and one past it. The alternate screen shows its own rows.
    #[test]
    fn a_scrolled_canvas_shows_history_and_hides_the_cursor_out_of_view() {
        let mut model = model(6, 3, b"h0\r\nh1\r\nh2\r\ns0\r\ns1\r\ns2");
        let (buffer, cursor) = painted(&model, 6, 4);
        assert_eq!(below(&buffer), ["s0", "s1", "s2"]);
        assert_eq!(cursor.map(|cursor| cursor.row), Some(3));
        model.scroll(1);
        let (buffer, cursor) = painted(&model, 6, 4);
        assert_eq!(below(&buffer), ["h2", "s0", "s1"]);
        assert_eq!(cursor, None, "one row past the canvas");
        let (buffer, cursor) = painted(&model, 6, 6);
        assert_eq!(below(&buffer), ["h2", "s0", "s1", "", ""], "blank margins");
        assert_eq!(cursor, None, "one row past the canvas, above the margin");
        model.feed(&mut Parser::new(), b"\x1b[2;1H").unwrap();
        let (_, cursor) = painted(&model, 6, 4);
        assert_eq!(cursor.map(|cursor| cursor.row), Some(3), "its last row");
        model.scroll(2);
        let (buffer, cursor) = painted(&model, 6, 4);
        assert_eq!(below(&buffer), ["h0", "h1", "h2"]);
        assert_eq!(cursor, None);
        model.feed(&mut Parser::new(), b"\x1b[?1049halt").unwrap();
        let (buffer, cursor) = painted(&model, 6, 4);
        assert_eq!(below(&buffer), ["", "alt", ""]);
        assert_eq!(cursor.map(|cursor| cursor.row), Some(2));
    }

    /// TRM-05 (pure supplement; owner decision on #112): once the rows a
    /// scrolled canvas showed are evicted, it shows the glossary's
    /// truncation notice, clipped to the session's columns, above the
    /// oldest row kept.
    #[test]
    fn an_evicted_view_shows_the_notice_above_the_oldest_kept_row() {
        let limits = Limits {
            bytes: 64 << 20,
            history_rows: 2,
            history_bytes: usize::MAX,
        };
        let geometry = Geometry::for_host(60, 2).unwrap();
        let mut model = Model::new(geometry, limits).unwrap();
        let mut parser = Parser::new();
        model.feed(&mut parser, b"h0\r\nh1\r\ns0\r\ns1").unwrap();
        model.scroll(2);
        model.feed(&mut parser, b"\r\ns2").unwrap();
        let (buffer, _) = painted(&model, 70, 3);
        assert_eq!(below(&buffer), [NOTICE, "h1"]);
        let (buffer, _) = painted(&model, 30, 3);
        assert_eq!(below(&buffer), ["[climon2: older session scroll", "h1"]);
        let narrow = Geometry::for_host(9, 2).unwrap();
        let mut model = Model::new(narrow, limits).unwrap();
        model
            .feed(&mut parser, b"h0\r\nh1\r\nh2\r\ns0\r\ns1")
            .unwrap();
        model.scroll(3);
        let (buffer, _) = painted(&model, 70, 3);
        assert_eq!(below(&buffer), ["[climon2:", "h1"]);
    }

    /// TRM-01 (pure supplement; note from #108 on #112): each underline
    /// style reaches its cell: underlined, with SGR 4's subparameter for
    /// double, curly, dotted and dashed, and none for single or none.
    #[test]
    fn each_underline_style_reaches_its_cell() {
        let styled = model(
            6,
            1,
            b"\x1b[4mA\x1b[4:2mB\x1b[4:3mC\x1b[4:4mD\x1b[4:5mE\x1b[0mF",
        );
        let (buffer, underlines, _) = drawn(&styled, 6, 2);
        let underlined: Vec<_> = buffer.content()[6..]
            .iter()
            .map(|cell| cell.modifier.contains(Modifier::UNDERLINED))
            .collect();
        assert_eq!(underlined, [true, true, true, true, true, false]);
        let expected: Underlines = [((1, 1), 2), ((2, 1), 3), ((3, 1), 4), ((4, 1), 5)]
            .into_iter()
            .collect();
        assert_eq!(underlines, expected);
    }
}
