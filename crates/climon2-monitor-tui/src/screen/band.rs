//! The band and the session frame (chrome.md, "The band" and "The session
//! frame"): the sessions drawer's heading and the header on the top row,
//! and with chrome on half blocks round the session in its colour, one
//! cell of padding inside them. Pure.
use super::status::{Spot, Status};
use super::*;

/// The drawer's heading's name, at its left after one blank cell.
const NAME: &str = " c2";
/// The heading's mark that opens the sessions list.
const SEARCH: &str = "⌕";
/// The heading's marks that collapse the drawer and restore it (#1478).
const COLLAPSE: &str = "≪";
const RESTORE: &str = "≫";
/// The collapsed drawer's heading: its mark, over the blocks' letters.
const RESTORE_AT: u16 = 2;
/// The least heading that holds its name and both marks, each one cell
/// apart, with a blank cell after the last.
const MARKED: u16 = 8;
/// The session frame's top edge, bottom edge and sides.
const TOP: &str = "▄";
const BOTTOM: &str = "▀";
const SIDE: &str = "█";

/// How the band is drawn: with the session frame (chrome on), or as the
/// status bar on the `tint`, reversed without one.
#[derive(Clone, Copy, Debug)]
pub(super) struct Form {
    pub(super) framed: bool,
    pub(super) theme: Theme,
    pub(super) tint: Option<Color>,
    /// Whether the user collapsed the drawer under the heading.
    pub(super) folded: bool,
}

/// The band on the row `area`: the drawer's heading over its first `left`
/// columns, while the small drawer shows, and the header beside it. With
/// the frame the header keeps one blank cell from each end and nothing is
/// filled; as the status bar the whole row is. Returns where the parts a
/// click acts on were drawn.
pub(super) fn band(
    status: &Status<'_>,
    buffer: &mut Buffer,
    (area, left): (Rect, u16),
    form: Form,
) -> Vec<(Spot, Rect)> {
    let left = left.min(area.width);
    let header = beside(area, left, form.framed);
    let mut spots = if form.framed {
        status.header(buffer, header, form.theme)
    } else {
        buffer.set_style(area, super::status::base(form.tint));
        status.bar(buffer, header, (form.theme, form.tint))
    };
    let over = Rect {
        width: left,
        ..area
    };
    let heading = [heading, restore][usize::from(form.folded)];
    spots.extend(heading(buffer, over));
    spots
}

/// The header's cells on the row `area`, beside a heading of `left`
/// columns: with the frame it keeps one blank cell from each end.
fn beside(area: Rect, left: u16, framed: bool) -> Rect {
    let left = left.min(area.width);
    let margin = u16::from(framed);
    let rest = area.width - left;
    Rect {
        x: area.x + left + margin.min(rest),
        width: rest.saturating_sub(2 * margin),
        ..area
    }
}

/// Whether [`band`] on the row `area` shows the control slot's word whole
/// in its header.
pub(super) fn says(status: &Status<'_>, (area, left): (Rect, u16), form: Form) -> bool {
    status.says(beside(area, left, form.framed).width, form.theme)
}

/// The collapsed drawer's heading in `area`: `≫` alone, over the letters,
/// while there is room. Returns where it was drawn.
fn restore(buffer: &mut Buffer, area: Rect) -> Vec<(Spot, Rect)> {
    if area.width <= RESTORE_AT {
        return Vec::new();
    }
    let at = Rect::new(area.x + RESTORE_AT, area.y, 1, 1);
    buffer.set_string(at.x, at.y, RESTORE, Style::new());
    vec![(Spot::Fold, at)]
}

/// The small drawer's heading in `area`: `c2` at its left and, while there
/// is room, `⌕` and `≪` at its right. A drawer that only a narrow host
/// collapsed has room for the name alone, and nothing to restore (#1480). Returns where those were drawn.
fn heading(buffer: &mut Buffer, area: Rect) -> Vec<(Spot, Rect)> {
    buffer.set_stringn(area.x, area.y, NAME, area.width.into(), Style::new());
    if area.width < MARKED {
        return Vec::new();
    }
    let marks = [(Spot::Search, SEARCH, 4), (Spot::Fold, COLLAPSE, 2)];
    let drawn = marks.map(|(spot, mark, from_right)| {
        let at = Rect::new(area.right() - from_right, area.y, 1, 1);
        buffer.set_string(at.x, at.y, mark, Style::new());
        (spot, at)
    });
    drawn.into()
}

/// The session frame's top edge and the padding row under it, on rows 1
/// and 2 of `buffer`, from column `left` to the right edge, in `line`.
pub(super) fn top(buffer: &mut Buffer, left: u16, line: Style) {
    let area = buffer.area;
    let Some(width) = area.width.checked_sub(left).filter(|width| *width > 0) else {
        return;
    };
    buffer.set_stringn(left, 1, TOP.repeat(width.into()), width.into(), line);
    blank(buffer, Rect::new(left, 2, width, 1));
    sides(buffer, (left, area.right() - 1), 2, line);
}

/// The session frame's sides from host row `top` down, its padding inside
/// them cleared, and its bottom edge on the row before `end`, from column
/// `left` to the right edge, in `line`: drawn over whatever the canvas
/// painted there.
pub(super) fn below(buffer: &mut Buffer, (top, left): (u16, u16), end: u16, line: Style) {
    let area = buffer.area;
    if area.width.saturating_sub(left) < 2 * FRAME || top >= end {
        return;
    }
    let (first, last) = (left, area.right() - 1);
    let bottom = end - 1;
    for y in top..bottom {
        sides(buffer, (first, last), y, line);
    }
    if let Some(padding) = bottom.checked_sub(1).filter(|row| *row >= top) {
        blank(buffer, Rect::new(first + 1, padding, last - first - 1, 1));
    }
    // Clipped at the host's right edge.
    let edge = BOTTOM.repeat(area.width.into());
    buffer.set_stringn(first, bottom, edge, usize::MAX, line);
}

/// Row `y`'s two sides at columns `first` and `last`, and the padding
/// cell inside each cleared.
fn sides(buffer: &mut Buffer, (first, last): (u16, u16), y: u16, line: Style) {
    buffer.set_string(first, y, SIDE, line);
    buffer.set_string(last, y, SIDE, line);
    let inside = |x: &u16| *x > first && *x < last;
    for x in [first + 1, last.saturating_sub(1)]
        .into_iter()
        .filter(inside)
    {
        blank(buffer, Rect::new(x, y, 1, 1));
    }
}

/// Every cell of `area` blank, in no style.
fn blank(buffer: &mut Buffer, area: Rect) {
    for position in area.positions() {
        buffer[position].reset();
    }
}

/// The session frame's line: the selected session's colour, or that of
/// `tui.theme.drawer.selected` without one (chrome.md, "The session frame").
pub(super) fn line(status: &Status<'_>, theme: Theme) -> Style {
    theme.frame(status.colour)
}

#[cfg(test)]
mod tests {
    use super::super::{
        Chrome,
        frame::tests::{chromed, drawered, text},
        status::tests::running,
        tests::model,
    };
    use super::*;
    use climon2_core::config::tui::Width;
    use climon2_test_net::look;

    /// `buffer`'s screen text, as a reader of the host gets it.
    fn shown(buffer: &Buffer) -> String {
        let rows = (0..buffer.area.height).map(|y| text(buffer, y));
        rows.collect::<Vec<_>>().join("\n")
    }

    /// The text of `buffer`'s row `y`.
    fn row(buffer: &Buffer, y: u16) -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect()
    }

    /// `status`'s band `width` wide over a small drawer `left` wide, as
    /// `form` draws it, and where its parts were drawn.
    fn drawn(width: u16, left: u16, form: (bool, Option<Color>)) -> (Buffer, Vec<(Spot, Rect)>) {
        over(false, (width, left), form)
    }

    /// [`drawn`] over a drawer the user collapsed, if `folded`.
    fn over(
        folded: bool,
        (width, left): (u16, u16),
        (framed, tint): (bool, Option<Color>),
    ) -> (Buffer, Vec<(Spot, Rect)>) {
        let area = Rect::new(0, 0, width, 1);
        let mut buffer = Buffer::empty(area);
        let form = Form {
            framed,
            theme: Theme::new(None),
            tint,
            folded,
        };
        let spots = band(&running(), &mut buffer, (area, left), form);
        (buffer, spots)
    }

    /// CLP-05 (pure supplement, #2030): the band says whether its header
    /// shows the control slot's word whole, at every width, beside a
    /// heading of any width, with the frame's margins or as the status
    /// bar: it does exactly where the word is drawn.
    #[test]
    fn clp_05_the_band_says_whether_its_header_shows_the_control_slots_word() {
        let mut shown = Vec::new();
        for framed in [true, false] {
            for (width, left) in (0..=90).flat_map(|width| [0, 12, 200].map(|left| (width, left))) {
                let (buffer, _) = drawn(width, left, (framed, None));
                let area = buffer.area;
                let form = Form {
                    framed,
                    theme: Theme::new(None),
                    tint: None,
                    folded: false,
                };
                let whole = row(&buffer, 0).contains("Controlling");
                assert_eq!(
                    says(&running(), (area, left), form),
                    whole,
                    "{width} {left}"
                );
                shown.extend((whole && left == 12).then_some((framed, width)));
            }
        }
        // The frame's two margins cost the header two cells.
        let least = |framed| shown.iter().find(|(with, _)| *with == framed).unwrap().1;
        assert_eq!(least(true), least(false) + 2);
    }

    /// CHR-02, CHR-06 and CHR-13 (pure supplement; chrome.md, "The band"):
    /// with chrome on the band holds the drawer's heading, `c2` at its left
    /// and `⌕` and `≪` at its right, then the header one cell in, the
    /// label, the slots and the hint against the right edge, one cell
    /// from it; nothing is filled. `⌕` opens the sessions list; `≪`
    /// collapses the drawer.
    #[test]
    fn chr_02_the_band_holds_the_drawers_heading_and_the_header() {
        let (buffer, spots) = drawn(130, 30, (true, None));
        let slots = format!(
            "{:<18}   {:<15}   {:<8}",
            " Running ", "Controlling", "Direct"
        );
        let header = format!(
            "{:<82}Ctrl+P: Commands",
            format!("api • vim notes.txt   {slots}")
        );
        let expected = format!(" c2{:23}⌕ ≪  {header} ", "");
        assert_eq!(row(&buffer, 0), expected);
        assert!(spots.contains(&(Spot::Search, Rect::new(26, 0, 1, 1))));
        assert!(spots.contains(&(Spot::Label, Rect::new(31, 0, 19, 1))));
        assert!(spots.contains(&(Spot::Hint, Rect::new(113, 0, 16, 1))));
        assert!(spots.contains(&(Spot::Fold, Rect::new(28, 0, 1, 1))));
        for x in [0, 1, 26, 31, 129] {
            let cell = &buffer[(x, 0)];
            assert_eq!(
                (cell.bg, cell.modifier),
                (Color::Reset, Modifier::empty()),
                "{x}"
            );
        }
        let (alone, _) = drawn(130, 0, (true, None));
        assert!(row(&alone, 0).starts_with(" api • vim notes.txt"));
    }

    /// CHR-03 and CHR-08 (pure supplement; chrome.md, "The status bar"):
    /// with chrome off the band is the status bar: the heading and the
    /// header on the tint, or reversed without one, the header from the
    /// drawer's edge with no blank cell before it.
    #[test]
    fn chr_08_the_status_bar_is_the_band_on_the_tint_or_reversed() {
        let tint = Color::Rgb(20, 20, 20);
        let (tinted, _) = drawn(100, 30, (false, Some(tint)));
        assert!(row(&tinted, 0).starts_with(&format!(" c2{:23}⌕ ≪ api", "")));
        for x in [0, 26, 29, 30, 99] {
            assert_eq!(tinted[(x, 0)].bg, tint, "{x}");
        }
        let (reversed, _) = drawn(100, 30, (false, None));
        for x in [0, 26, 29, 30, 99] {
            assert_eq!(reversed[(x, 0)].modifier, Modifier::REVERSED, "{x}");
        }
    }

    /// CHR-02 (pure supplement): a heading too narrow for its marks shows
    /// `c2` alone, cut where it ends, with nothing a click acts on; a
    /// drawer of no width has no heading.
    #[test]
    fn a_narrow_heading_shows_c2_alone() {
        let heading = |width| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, 10, 1));
            let spot = super::heading(&mut buffer, Rect::new(0, 0, width, 1));
            (row(&buffer, 0), spot)
        };
        assert_eq!(heading(7), (format!("{:10}", " c2"), vec![]));
        assert_eq!(heading(2), (format!("{:10}", " c"), vec![]));
        assert_eq!(heading(0), (format!("{:10}", ""), vec![]));
        let marked = (
            format!(" c2 ⌕ ≪ {:2}", ""),
            vec![
                (Spot::Search, Rect::new(4, 0, 1, 1)),
                (Spot::Fold, Rect::new(6, 0, 1, 1)),
            ],
        );
        assert_eq!(heading(8), marked);
    }

    /// CHR-02 and CHR-06 (pure supplement, #1478; chrome.md, "The band"):
    /// over the collapsed drawer the heading is `≫` alone, above the blocks'
    /// letters, and a click finds it there, with chrome on and off; as the
    /// drawer slides out it goes once its cell does.
    #[test]
    fn chr_06_the_collapsed_drawers_heading_is_its_mark_alone() {
        for framed in [true, false] {
            let shown = |left| {
                let (buffer, spots) = over(true, (60, left), (framed, None));
                let mark = |(spot, at): &(Spot, Rect)| (*spot == Spot::Fold).then_some(*at);
                let heading: String = row(&buffer, 0).chars().take(5).collect();
                (heading, spots.iter().find_map(mark), spots.len())
            };
            let at = Some(Rect::new(2, 0, 1, 1));
            let (heading, mark, spots) = shown(5);
            assert_eq!((heading.as_str(), mark), ("  ≫  ", at));
            assert_eq!(shown(3).1, at);
            let (_, gone, rest) = shown(2);
            assert_eq!((gone, rest), (None, spots - 1));
        }
        let mut offset = Buffer::empty(Rect::new(0, 0, 10, 2));
        let spots = restore(&mut offset, Rect::new(4, 1, 5, 1));
        assert_eq!(spots, [(Spot::Fold, Rect::new(6, 1, 1, 1))]);
        assert_eq!(offset[(6, 1)].symbol(), "≫");
    }

    /// CHR-02 and DRW-09 (pure supplement, #1480): over a drawer only a
    /// narrow host collapsed the heading is `c2`, with nothing to click.
    #[test]
    fn drw_09_a_narrow_hosts_heading_is_the_name_alone() {
        for framed in [true, false] {
            let (buffer, spots) = over(false, (60, 5), (framed, None));
            assert!(row(&buffer, 0).starts_with(" c2  "), "{}", row(&buffer, 0));
            let marks = [Spot::Search, Spot::Fold];
            assert!(spots.iter().all(|(spot, _)| !marks.contains(spot)));
        }
    }

    /// CHR-03 and TRM-01 (pure supplement; chrome.md, "The session
    /// frame"): half blocks frame the session in its line, `▄` along the
    /// top, `▀` along the bottom and `█` at each side, from the drawer's
    /// edge to the host's, and the cell of padding inside them is blank,
    /// whatever the canvas painted there; an area too narrow for a frame
    /// gets none.
    #[test]
    fn chr_03_half_blocks_frame_the_session_with_one_cell_of_padding() {
        let line = Style::new().fg(Color::Green);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 10, 7));
        for y in 0..7 {
            buffer.set_string(0, y, "x".repeat(10), Style::new().fg(Color::Red));
        }
        top(&mut buffer, 3, line);
        below(&mut buffer, (3, 3), 7, line);
        let rows: Vec<String> = (1..7).map(|y| row(&buffer, y)).collect();
        assert_eq!(
            rows,
            [
                "xxx▄▄▄▄▄▄▄",
                "xxx█     █",
                "xxx█ xxx █",
                "xxx█ xxx █",
                "xxx█     █",
                "xxx▀▀▀▀▀▀▀",
            ]
        );
        for (x, y) in [(3, 1), (3, 3), (9, 3), (5, 6)] {
            assert_eq!(buffer[(x, y)].fg, Color::Green, "{x}, {y}");
        }
        assert_eq!(buffer[(4, 3)].fg, Color::Reset, "the padding");
        let mut narrow = Buffer::empty(Rect::new(0, 0, 6, 4));
        below(&mut narrow, (2, 3), 4, line);
        below(&mut narrow, (4, 0), 4, line);
        top(&mut narrow, 6, line);
        assert_eq!(narrow, Buffer::empty(Rect::new(0, 0, 6, 4)));
    }

    /// CHR-03 (pure supplement, #1475): the frame at its edge cases: a top
    /// one or two cells wide keeps its sides, a frame exactly four cells
    /// wide is drawn, and one with a single row above its bottom edge has
    /// that row as padding, cleared.
    #[test]
    fn the_frame_is_drawn_at_its_narrowest_and_shortest() {
        let line = Style::new();
        let filled = |cols: u16, rows: u16| {
            let mut buffer = Buffer::empty(Rect::new(0, 0, cols, rows));
            for y in 0..rows {
                buffer.set_string(0, y, "x".repeat(cols.into()), line);
            }
            buffer
        };
        let mut one = filled(5, 3);
        top(&mut one, 4, line);
        assert_eq!([row(&one, 1), row(&one, 2)], ["xxxx▄", "xxxx█"]);
        let mut two = filled(5, 3);
        top(&mut two, 3, line);
        assert_eq!([row(&two, 1), row(&two, 2)], ["xxx▄▄", "xxx██"]);
        let mut four = filled(6, 4);
        below(&mut four, (1, 2), 4, line);
        let rows: Vec<String> = (1..4).map(|y| row(&four, y)).collect();
        assert_eq!(rows, ["xx█  █", "xx█  █", "xx▀▀▀▀"]);
        let mut short = filled(6, 3);
        below(&mut short, (1, 0), 3, line);
        assert_eq!([row(&short, 1), row(&short, 2)], ["█    █", "▀▀▀▀▀▀"]);
        // Above the annotations editor's rows, which it leaves alone.
        let mut above = filled(6, 5);
        below(&mut above, (1, 0), 3, line);
        let rows: Vec<String> = (1..5).map(|y| row(&above, y)).collect();
        assert_eq!(rows, ["█    █", "▀▀▀▀▀▀", "xxxxxx", "xxxxxx"]);
        let untouched = filled(6, 5);
        let mut none = untouched.clone();
        below(&mut none, (3, 0), 3, line);
        assert_eq!(none, untouched);
    }

    /// CHR-01, CHR-03, CHR-06, LNK-09 and TRM-03 (pure supplement;
    /// chrome.md, "The band" and "The session frame"): with chrome on the
    /// band takes the top row, the remote session's label without its
    /// machine, and half blocks frame the session below it in bright black,
    /// as it has no colour, one cell of padding inside them, so the canvas
    /// and its cursor start two rows and two columns in; under 8 rows, or
    /// with chrome off, the status bar takes one row and there is no frame;
    /// hidden, the canvas starts at the top. A click finds the label where
    /// it was drawn, and any other cell of the band or the frame is
    /// chrome's.
    #[test]
    fn the_canvas_starts_inside_the_session_frame_below_the_band() {
        let on = Chrome {
            on: true,
            hidden: false,
        };
        let session = model(60, 7, b"top\r\nnext");
        let (screen, frame) = chromed(10, on, &session);
        let row = |y| text(&frame.buffer, y);
        assert_eq!(
            row(0).trim_end(),
            " Paint    Idle                Controlling       Direct"
        );
        assert_eq!(row(1), "▄".repeat(60));
        assert_eq!(row(2), format!("█{:58}█", ""));
        assert_eq!(row(3), format!("█ {:56} █", "top"));
        assert_eq!(row(8), format!("█{:58}█", ""), "the padding");
        assert_eq!(row(9), "▀".repeat(60));
        for (x, y) in [(0, 1), (0, 5), (59, 5), (30, 9)] {
            assert_eq!(frame.buffer[(x, y)].fg, Color::DarkGray, "{x}, {y}");
        }
        assert_eq!(frame.buffer[(2, 3)].fg, Color::Reset);
        let cursor = frame.cursor.map(|cursor| (cursor.column, cursor.row));
        assert_eq!(cursor, Some((6, 4)));
        assert_eq!(screen.on_status((3, 0)), Some(Some(Spot::Label)));
        assert_eq!(screen.on_status((50, 0)), Some(None));
        for chrome in [
            (20, 1),
            (20, 2),
            (0, 5),
            (1, 5),
            (58, 5),
            (59, 5),
            (30, 8),
            (30, 9),
        ] {
            assert_eq!(screen.on_status(chrome), Some(None), "{chrome:?}");
        }
        for session in [(2, 3), (57, 7)] {
            assert_eq!(screen.on_status(session), None, "{session:?}");
        }
        let short = model(60, 6, b"top");
        let (screen, frame) = chromed(7, on, &short);
        assert!(text(&frame.buffer, 0).starts_with("Paint"));
        assert_eq!(text(&frame.buffer, 1).trim_end(), "top");
        assert_eq!(screen.on_status((3, 1)), None);
        let off = Chrome { on: false, ..on };
        let (_, frame) = chromed(10, off, &session);
        assert_eq!(text(&frame.buffer, 1).trim_end(), "top");
        let hidden = Chrome { hidden: true, ..on };
        let (screen, frame) = chromed(10, hidden, &session);
        assert_eq!(text(&frame.buffer, 0).trim_end(), "top");
        assert_eq!(frame.cursor.map(|cursor| cursor.row), Some(1));
        assert_eq!(screen.on_status((3, 0)), None);
    }

    /// CHR-02 and CHR-10 (pure supplement; chrome.md, "Colour"): the
    /// session frame takes the session's colour, black too, and bright
    /// black without one; in monochrome it has no colour.
    #[test]
    fn chr_02_the_session_frame_takes_the_sessions_colour() {
        let line = |colour, theme| {
            let status = Status {
                colour,
                ..Status::default()
            };
            line(&status, theme).fg
        };
        let plain = Theme::new(None);
        assert_eq!(line(Some(Color::Green), plain), Some(Color::Green));
        assert_eq!(line(Some(Color::Black), plain), Some(Color::Black));
        assert_eq!(line(None, plain), Some(Color::DarkGray));
        let mono = Theme::new(Some(std::ffi::OsStr::new("1")));
        assert_eq!(line(Some(Color::Green), mono), Some(Color::Reset));
    }

    /// TRM-01 (pure supplement): a canvas wider and taller than the
    /// session's area, as before a resize reaches it, is drawn inside the
    /// frame's padding, and a cursor outside the area is not shown.
    #[test]
    fn trm_01_the_canvas_and_its_cursor_stay_inside_the_frame() {
        let on = Chrome {
            on: true,
            hidden: false,
        };
        let wide = format!("{}\r\n{}", "x".repeat(60), "y".repeat(59));
        let session = model(60, 7, wide.as_bytes());
        let (_, frame) = chromed(10, on, &session);
        assert_eq!(text(&frame.buffer, 3), format!("█ {} █", "x".repeat(56)));
        assert_eq!(frame.cursor, None);
    }

    /// DRW-01, CHR-02 and TRM-03 (pure supplement, #857): the open small
    /// sessions drawer runs from below the band to the bottom, its heading
    /// on the band and its bright black rule under it, beside the session
    /// frame with chrome on and edged with it off, and the canvas and its
    /// cursor start inside the frame right of it. A click on `⌕` opens the
    /// sessions list.
    #[test]
    fn the_canvas_starts_right_of_the_small_sessions_drawer() {
        let on = Chrome {
            on: true,
            hidden: false,
        };
        let drawer = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        let session = model(56, 7, b"top\r\nnext");
        let (screen, frame) = drawered((72, 10), on, &session, &drawer);
        assert_eq!(screen.desire().map(|size| size.cols), Some(56));
        let row = |y| text(&frame.buffer, y);
        assert!(row(0).starts_with(" c2     ⌕ ≪  Paint"), "{}", row(0));
        assert_eq!(row(1), format!("{}{}", "─".repeat(12), "▄".repeat(60)));
        assert_eq!(frame.buffer[(5, 1)].fg, Color::DarkGray, "the rule");
        assert_eq!(row(3), format!("{:12}█ {:56} █", "", "top"));
        // The suites and the measurement harness find both by these (#1920).
        let seen = shown(&frame.buffer);
        assert_eq!(look::small_drawer(&seen), Some(12));
        assert!(look::names(&seen, "Paint"), "{seen}");
        assert!(!look::names(&seen, "Pain"), "{seen}");
        let cursor = frame.cursor.map(|cursor| (cursor.column, cursor.row));
        assert_eq!(cursor, Some((18, 4)));
        assert_eq!(screen.on_status((8, 0)), Some(Some(Spot::Search)));
        assert_eq!(screen.on_status((10, 0)), Some(Some(Spot::Fold)));
        assert_eq!(screen.on_status((9, 0)), Some(None));
        let off = Chrome { on: false, ..on };
        let (_, frame) = drawered((72, 10), off, &session, &drawer);
        assert_eq!(text(&frame.buffer, 1).trim_end(), "────────────top");
        assert!(look::names(&shown(&frame.buffer), "Paint"), "chrome off");
        assert_eq!(text(&frame.buffer, 2).trim_end(), "           │next");
        let hidden = Chrome { hidden: true, ..on };
        let (screen, frame) = drawered((72, 10), hidden, &session, &drawer);
        assert_eq!(screen.desire().map(|size| size.cols), Some(72));
        assert_eq!(text(&frame.buffer, 0).trim_end(), "top");
        // DRW-04: the session's mouse tracking and cursor reach the host
        // only while the drawer does not have the focus.
        let clicks = model(60, 7, b"\x1b[?1000h");
        let (_, frame) = drawered((72, 10), on, &clicks, &drawer);
        assert_eq!(frame.tracking, Some(1000));
        let mut focused = crate::drawer::SessionsDrawer::new(true, Width::Cells(12));
        focused.arrive(&[], None);
        let (_, frame) = drawered((72, 10), on, &clicks, &focused);
        assert_eq!((frame.tracking, frame.cursor), (None, None));
    }
}
