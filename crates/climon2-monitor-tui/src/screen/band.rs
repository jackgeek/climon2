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
/// The heading's mark that folds the drawer: Toggle collapsed sessions
/// drawer, which the collapsed drawer brings (#1478).
const COLLAPSE: &str = "≪";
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
    let margin = u16::from(form.framed);
    let rest = area.width - left;
    let header = Rect {
        x: area.x + left + margin.min(rest),
        width: rest.saturating_sub(2 * margin),
        ..area
    };
    let mut spots = if form.framed {
        status.header(buffer, header, form.theme)
    } else {
        buffer.set_style(area, super::status::base(form.tint));
        status.bar(buffer, header, (form.theme, form.tint))
    };
    spots.extend(heading(
        buffer,
        Rect {
            width: left,
            ..area
        },
    ));
    spots
}

/// The drawer's heading in `area`: `c2` at its left and, while there is
/// room, `⌕` and `≪` at its right. Returns where `⌕` was drawn.
fn heading(buffer: &mut Buffer, area: Rect) -> Option<(Spot, Rect)> {
    if area.is_empty() {
        return None;
    }
    buffer.set_stringn(area.x, area.y, NAME, area.width.into(), Style::new());
    if area.width < MARKED {
        return None;
    }
    let search = area.right() - 4;
    buffer.set_string(search, area.y, SEARCH, Style::new());
    buffer.set_string(search + 2, area.y, COLLAPSE, Style::new());
    Some((Spot::Search, Rect::new(search, area.y, 1, 1)))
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
/// them cleared, and its bottom edge on the last row, from column `left`
/// to the right edge, in `line`: drawn over whatever the canvas painted
/// there.
pub(super) fn below(buffer: &mut Buffer, (top, left): (u16, u16), line: Style) {
    let area = buffer.area;
    if area.width.saturating_sub(left) < 2 * FRAME || top >= area.bottom() {
        return;
    }
    let (first, last) = (left, area.right() - 1);
    let bottom = area.bottom() - 1;
    for y in top..bottom {
        sides(buffer, (first, last), y, line);
    }
    if let Some(padding) = bottom.checked_sub(1).filter(|row| *row >= top) {
        blank(buffer, Rect::new(first + 1, padding, last - first - 1, 1));
    }
    let width = usize::from(last - first + 1);
    buffer.set_stringn(first, bottom, BOTTOM.repeat(width), width, line);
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

#[cfg(test)]
mod tests {
    use super::super::status::tests::running;
    use super::*;

    /// The text of `buffer`'s row `y`.
    fn row(buffer: &Buffer, y: u16) -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect()
    }

    /// `status`'s band `width` wide over a small drawer `left` wide, as
    /// `form` draws it, and where its parts were drawn.
    fn drawn(
        width: u16,
        left: u16,
        (framed, tint): (bool, Option<Color>),
    ) -> (Buffer, Vec<(Spot, Rect)>) {
        let area = Rect::new(0, 0, width, 1);
        let mut buffer = Buffer::empty(area);
        let form = Form {
            framed,
            theme: Theme::new(None),
            tint,
        };
        let spots = band(&running(), &mut buffer, (area, left), form);
        (buffer, spots)
    }

    /// CHR-02, CHR-06 and CHR-13 (pure supplement; chrome.md, "The band"):
    /// with chrome on the band holds the drawer's heading, `c2` at its left
    /// and `⌕` and `≪` at its right, then the header one cell in, the
    /// label, the slots and the hint against the right edge, one cell
    /// from it; nothing is filled. `⌕` opens the sessions list; `≪` waits
    /// for the collapsed drawer.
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
        assert!(
            !spots.iter().any(|(_, area)| area.x == 28),
            "≪ does nothing yet"
        );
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
        assert_eq!(heading(7), (format!("{:10}", " c2"), None));
        assert_eq!(heading(2), (format!("{:10}", " c"), None));
        assert_eq!(heading(0), (format!("{:10}", ""), None));
        let marked = (
            format!(" c2 ⌕ ≪ {:2}", ""),
            Some((Spot::Search, Rect::new(4, 0, 1, 1))),
        );
        assert_eq!(heading(8), marked);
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
        below(&mut buffer, (3, 3), line);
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
        below(&mut narrow, (2, 3), line);
        below(&mut narrow, (4, 0), line);
        top(&mut narrow, 6, line);
        assert_eq!(narrow, Buffer::empty(Rect::new(0, 0, 6, 4)));
    }
}
