//! A scroll bar (#1497; chrome.md, "Scroll bars"): one column of cells
//! beside what scrolls, a thumb on a quiet track. The thumb is drawn with
//! the eighth blocks `▁▂▃▄▅▆▇█`, so each of its ends stops at an eighth of
//! a cell; it is at least a cell long and never leaves the track, and with
//! nothing to scroll only the track shows. Every bar the monitor draws is
//! this one. Pure.
use ratatui::{
    buffer::{Buffer, CellDiffOption, CellWidth},
    layout::{Position, Rect},
    style::{Color, Modifier, Style},
};

/// The eighth blocks, each filling its cell from the bottom: one eighth of
/// it up to all of it.
const BLOCKS: [&str; 8] = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
/// The eighths of a cell.
const EIGHTHS: u128 = 8;

/// What a scrolling element shows of its lines.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Scrolled {
    /// How many lines it has in all.
    pub total: usize,
    /// How many of them are in view.
    pub shown: usize,
    /// How many are above the first in view.
    pub above: usize,
}

/// One cell of a bar: the block it draws, and whether its colours are
/// swapped. An eighth block fills its cell from the bottom, so the thumb's
/// top end is a block in the thumb's colour on the track, and its bottom
/// end is the block of the track under it with the two colours swapped.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Cell {
    pub(crate) block: &'static str,
    pub(crate) swapped: bool,
}

/// A cell the thumb is not on.
const TRACK: Cell = Cell {
    block: " ",
    swapped: false,
};

/// `count` over `of`, rounded to the nearest whole, a half up.
fn rounded(count: u128, of: u128) -> u128 {
    (count + of / 2) / of
}

/// The thumb's two ends on a track `track` cells long, in eighths of a
/// cell from the track's top; none with nothing to scroll.
fn thumb(track: u16, scrolled: Scrolled) -> Option<(u128, u128)> {
    let hidden = scrolled.total.checked_sub(scrolled.shown)?;
    let hidden = Some(hidden as u128).filter(|hidden| *hidden > 0)?;
    let length = u128::from(track) * EIGHTHS;
    let size = rounded(length * scrolled.shown as u128, scrolled.total as u128);
    let size = size.max(EIGHTHS).min(length);
    let above = (scrolled.above as u128).min(hidden);
    let start = rounded((length - size) * above, hidden);
    Some((start, start + size))
}

/// The cell whose top is `top` eighths down a track the thumb is on from
/// `start` to `end`.
fn cell(top: u128, (start, end): (u128, u128)) -> Cell {
    let bottom = top + EIGHTHS;
    let (from, to) = (start.max(top), end.min(bottom));
    if from >= to {
        return TRACK;
    }
    // A thumb is at least a cell long, so at most one of its ends is
    // inside this cell.
    let under = bottom - to;
    let (eighths, swapped) = [(to - from, false), (under, true)][usize::from(under > 0)];
    Cell {
        block: BLOCKS[eighths as usize - 1],
        swapped,
    }
}

/// The cells of a bar `track` cells long beside what is `scrolled`, from
/// the top.
pub(crate) fn cells(track: u16, scrolled: Scrolled) -> Vec<Cell> {
    let thumb = thumb(track, scrolled);
    let tops = (0..u128::from(track)).map(|at| at * EIGHTHS);
    tops.map(|top| thumb.map_or(TRACK, |thumb| cell(top, thumb)))
        .collect()
}

/// Draws the bar of what is `scrolled` down `column`, over whatever is
/// there: the thumb in the default foreground on `track`, the track's
/// colour. Nothing drawn before it shows in its cells.
pub fn draw(column: Rect, scrolled: Scrolled, track: Color, buffer: &mut Buffer) {
    let column = Rect {
        width: column.width.min(1),
        ..column
    };
    let column = column.intersection(buffer.area);
    for (position, cell) in column.positions().zip(cells(column.height, scrolled)) {
        uncover(position, buffer);
        let swapped = [Modifier::empty(), Modifier::REVERSED][usize::from(cell.swapped)];
        let style = Style::reset().bg(track).add_modifier(swapped);
        let drawn = &mut buffer[position];
        drawn.reset();
        drawn.set_symbol(cell.block).set_style(style);
    }
}

/// Blanks a wide character that starts in the cell before `position` and
/// would cover it: a cell so covered is never painted.
fn uncover(position: Position, buffer: &mut Buffer) {
    let x = position.x.checked_sub(1);
    let before = x.and_then(|x| buffer.cell_mut((x, position.y)));
    if let Some(before) = before.filter(|before| before.cell_width() > 1) {
        before.set_symbol(" ").set_diff_option(CellDiffOption::None);
    }
}

/// A bar's cells as text for a test, top first: each block, with `~` after
/// one whose colours are swapped.
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) fn text(cells: &[Cell]) -> String {
    let marks = cells
        .iter()
        .map(|cell| format!("{}{}", cell.block, ["", "~"][usize::from(cell.swapped)]));
    marks.collect::<Vec<_>>().join("")
}

/// The bar drawn in column `x` of `buffer` on the `rows`, as [`text`].
#[cfg(any(test, feature = "test-fixtures"))]
pub fn drawn(buffer: &Buffer, x: u16, rows: std::ops::Range<u16>) -> String {
    let cells: Vec<Cell> = rows
        .map(|y| {
            let cell = &buffer[(x, y)];
            let block = BLOCKS.iter().find(|block| **block == cell.symbol());
            Cell {
                block: block.copied().unwrap_or(" "),
                swapped: cell.modifier.contains(Modifier::REVERSED),
            }
        })
        .collect();
    text(&cells)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU16;

    fn bar(track: u16, total: usize, shown: usize, above: usize) -> String {
        let scrolled = Scrolled {
            total,
            shown,
            above,
        };
        text(&cells(track, scrolled))
    }

    /// #1497 (pure; chrome.md, "Scroll bars"): the thumb is as long as the
    /// share of the lines in view and as far down as the share of the
    /// hidden lines above; each end stops at an eighth of a cell, the top
    /// one as a block on the track and the bottom one as the track's block
    /// with the colours swapped. It reaches the track's ends exactly, and a
    /// place past the last line is the last.
    #[test]
    fn the_thumb_ends_at_eighths_of_a_cell() {
        assert_eq!(bar(4, 8, 4, 0), "██  ");
        assert_eq!(bar(4, 8, 4, 1), "▄█▄~ ");
        assert_eq!(bar(4, 8, 4, 2), " ██ ");
        assert_eq!(bar(4, 8, 4, 3), " ▄█▄~");
        assert_eq!(bar(4, 8, 4, 4), "  ██");
        assert_eq!(bar(4, 8, 4, 9), "  ██");
        // 24 eighths, a thumb of 12, 12 to move over 4 hidden lines.
        assert_eq!(bar(3, 8, 4, 1), "▅▁~ ");
        assert_eq!(bar(3, 8, 4, 3), " ▇▃~");
        // Seven eighths down, rounded up from 48/7, and one cell long.
        assert_eq!(bar(3, 10, 3, 3), "▁▁~ ");
        // 16 eighths of 9 lines over 4: 7.1, then 14.2, rounded down.
        assert_eq!(bar(3, 12, 3, 4), "▁▁~ ");
        assert_eq!(bar(3, 12, 3, 8), " ▂▂~");
        // Every swapped block: the track under the thumb's bottom end.
        let ends: Vec<_> = (0..=8).map(|above| bar(2, 9, 1, above)).collect();
        let wanted = ["█ ", "▇▇~", "▆▆~", "▅▅~", "▄▄~", "▃▃~", "▂▂~", "▁▁~", " █"];
        assert_eq!(ends, wanted);
    }

    /// #1497 (pure): the thumb is at least a cell long however long the
    /// history, on a track of any length; it never leaves the track, and
    /// nothing overflows or divides by nothing.
    #[test]
    fn the_thumb_is_at_least_a_cell_and_stays_on_the_track() {
        let lines = 100_000;
        let top = format!("█{}", " ".repeat(39));
        assert_eq!(bar(40, lines, 40, 0), top);
        assert_eq!(
            bar(40, lines, 40, lines - 40),
            format!("{}█", " ".repeat(39))
        );
        assert_eq!(bar(40, lines, 40, lines), format!("{}█", " ".repeat(39)));
        let middle = format!("{}▄▄~{}", " ".repeat(19), " ".repeat(19));
        assert_eq!(bar(40, lines, 40, 50_000), middle);
        for above in [0, 1, 50_000, lines] {
            assert_eq!(bar(1, lines, 40, above), "█", "{above}");
            assert_eq!(bar(0, lines, 40, above), "", "{above}");
        }
        assert_eq!(bar(2, 3, 0, 1), "▅▅~", "none in view");
        let most = usize::MAX;
        let long = cells(
            u16::MAX,
            Scrolled {
                total: most,
                shown: 1,
                above: most / 2,
            },
        );
        assert_eq!(long.len(), usize::from(u16::MAX));
        let thumb: Vec<_> = long.iter().filter(|cell| **cell != TRACK).collect();
        assert_eq!(thumb.len(), 1);
        assert_eq!(long[32_767].block, "█", "halfway down");
        assert_eq!(bar(3, most, most / 2, most), " ▄█");
        assert_eq!(bar(3, most, most / 2, 0), "█▄~ ");
    }

    /// #1497 (pure; chrome.md, "Scroll bars"): with nothing to scroll only
    /// the track shows.
    #[test]
    fn with_nothing_to_scroll_only_the_track_shows() {
        assert_eq!(bar(3, 3, 3, 0), "   ");
        assert_eq!(bar(3, 2, 3, 0), "   ");
        assert_eq!(bar(3, 2, 3, 5), "   ");
        assert_eq!(bar(3, 0, 0, 0), "   ");
        assert_eq!(bar(3, 4, 3, 0), "██▆~", "one line more than fits");
    }

    /// #1497 (pure): the bar is drawn one cell wide down its column, the
    /// thumb in the default foreground on the track's colour and its bottom
    /// end reversed; whatever its cells held is gone, a wide character
    /// that would cover one included, and no other cell changes. A column
    /// off the buffer draws what is on it.
    #[test]
    fn the_bar_replaces_what_its_cells_held() {
        let area = Rect::new(0, 0, 4, 5);
        let mut buffer = Buffer::empty(area);
        let loud = Style::new().fg(Color::Red).bg(Color::Blue).bold();
        for y in 0..5 {
            buffer.set_string(0, y, "ab▅x", loud);
        }
        let wide = CellDiffOption::ForcedWidth(NonZeroU16::new(2).unwrap());
        buffer[(1, 2)].set_symbol("界").set_diff_option(wide);
        buffer[(0, 3)].set_symbol("界").set_diff_option(wide);
        buffer[(2, 4)].set_diff_option(wide);
        let before = buffer.clone();
        let scrolled = Scrolled {
            total: 8,
            shown: 4,
            above: 1,
        };
        let track = Color::Rgb(1, 2, 3);
        draw(Rect::new(2, 1, 3, 4), scrolled, track, &mut buffer);
        assert_eq!(drawn(&buffer, 2, 1..5), "▄█▄~ ");
        for y in 1..5 {
            let cell = &buffer[(2, y)];
            assert_eq!((cell.fg, cell.bg), (Color::Reset, track), "{y}");
            let reversed = [Modifier::empty(), Modifier::REVERSED][usize::from(y == 3)];
            assert_eq!(cell.modifier, reversed, "{y}");
            assert_eq!(cell.cell_width(), 1, "{y}");
        }
        assert_eq!(buffer[(1, 2)].symbol(), " ", "the wide character is gone");
        assert_eq!(buffer[(1, 2)].cell_width(), 1);
        assert_eq!(buffer[(1, 2)].bg, Color::Blue, "its cell keeps its style");
        buffer[(1, 2)] = before[(1, 2)].clone();
        for position in area.positions() {
            let bar = position.x == 2 && position.y > 0;
            assert!(bar || buffer[position] == before[position], "{position:?}");
        }
        // The bar's first column, with no cell before it; a column whose
        // lower rows are off the buffer; and one wholly off it.
        let mut edge = Buffer::empty(area);
        draw(Rect::new(0, 3, 1, 4), scrolled, track, &mut edge);
        assert_eq!(drawn(&edge, 0, 0..5), "   ▆▆~", "the two rows on it");
        draw(Rect::new(9, 0, 1, 4), scrolled, track, &mut edge);
        draw(Rect::new(1, 0, 0, 4), scrolled, track, &mut edge);
        assert_eq!(drawn(&edge, 1, 0..5), "     ", "a column of no width");
        // A buffer that starts past the host's first column.
        let mut apart = Buffer::empty(Rect::new(5, 0, 2, 2));
        draw(Rect::new(5, 0, 1, 2), scrolled, track, &mut apart);
        assert_eq!(drawn(&apart, 5, 0..2), "▆▆~");
    }
}
