//! What a click selects, and a drag after it extends by (#1506;
//! text-selection.md, "Gestures"): one click a cell, a double-click a word
//! and a triple-click the logical line. A word and a logical line carry on
//! across soft wraps. Pure.
use super::{Lines, Point, glyph};
use climon2_monitor::view as vt;

/// What one step of a text selection covers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Unit {
    Cell,
    Word,
    Line,
}

impl Unit {
    /// The unit the `clicks`th click in a row selects: the first a cell,
    /// the second a word, the third a line.
    pub(super) fn of(clicks: u8) -> Self {
        match clicks {
            1 => Self::Cell,
            2 => Self::Word,
            _ => Self::Line,
        }
    }

    /// The first and the last cell of the unit of `lines` that holds
    /// `point`.
    pub(super) fn ends(self, lines: &Lines<'_>, point: Point) -> (Point, Point) {
        match self {
            Self::Cell => (point, point),
            Self::Word => word(lines, point),
            Self::Line => line(lines, point.line),
        }
    }
}

/// The characters of a word besides letters and digits: with them paths
/// and addresses come whole.
const JOINING: &str = "-_./~:@%+=#?&";

/// Whether `character` is part of a word.
pub(super) fn wordy(character: char) -> bool {
    character.is_alphanumeric() || JOINING.contains(character)
}

/// The cell of `lines` at `point`.
fn cell<'a>(lines: &Lines<'a>, point: Point) -> Option<vt::Cell<'a>> {
    lines.line(point.line)?.cells().nth(point.column)
}

/// Whether the cell at `point` shows part of a word: a concealed cell
/// shows none, and the second column of a wide character is with its first.
fn in_word(lines: &Lines<'_>, point: Point) -> bool {
    let Some(cell) = cell(lines, point) else {
        return false;
    };
    match glyph(cell.content) {
        Some((glyph, _)) => !cell.rendition.hidden && wordy(glyph.character),
        None => back(lines, point).is_some_and(|first| in_word(lines, first)),
    }
}

/// The cell before `point` on its logical line: the one to its left, or
/// the last of the line above where that one wraps onto this.
fn back(lines: &Lines<'_>, point: Point) -> Option<Point> {
    if let Some(column) = point.column.checked_sub(1) {
        return Some(Point { column, ..point });
    }
    let line = point.line.checked_sub(1)?;
    let above = lines.line(line).filter(vt::Row::wraps)?;
    let column = above.cells().len().checked_sub(1)?;
    Some(Point { line, column })
}

/// The cell after `point` on its logical line: the one to its right, or
/// the first of the line below where this one wraps onto it.
fn on(lines: &Lines<'_>, point: Point) -> Option<Point> {
    let row = lines.line(point.line)?;
    if point.column + 1 < row.cells().len() {
        let column = point.column + 1;
        return Some(Point { column, ..point });
    }
    let below = Point {
        line: point.line + 1,
        column: 0,
    };
    row.wraps().then_some(below)
}

/// The furthest cell from `point` that `step` after `step` reaches through
/// cells of a word.
fn stretch(lines: &Lines<'_>, point: Point, step: fn(&Lines<'_>, Point) -> Option<Point>) -> Point {
    let mut end = point;
    while let Some(next) = step(lines, end).filter(|next| in_word(lines, *next)) {
        end = next;
    }
    end
}

/// The word at `point`, or the one cell there when it shows no part of a
/// word.
fn word(lines: &Lines<'_>, point: Point) -> (Point, Point) {
    if !in_word(lines, point) {
        return (point, point);
    }
    (stretch(lines, point, back), stretch(lines, point, on))
}

/// The logical line that holds `line`: from the first cell of the line
/// after the hard break above it to the last cell of the line that ends in
/// the next.
fn line(lines: &Lines<'_>, line: usize) -> (Point, Point) {
    let wraps = |line: &usize| lines.line(*line).is_some_and(|row| row.wraps());
    let above = (0..line).rev().take_while(wraps).last();
    let below = (line..lines.total() - 1).take_while(wraps).last();
    let first = Point {
        line: above.unwrap_or(line),
        column: 0,
    };
    let last = Point {
        line: below.map_or(line, |wrapped| wrapped + 1),
        column: usize::MAX,
    };
    (first, last)
}

#[cfg(test)]
mod tests {
    use super::super::tests::model;
    use super::*;

    fn at(line: usize, column: usize) -> Point {
        Point { line, column }
    }

    /// CLP-04 (pure supplement, #1506): a word's characters are letters,
    /// digits and `-_./~:@%+=#?&`, and no others.
    #[test]
    fn clp_04_a_words_characters_are_letters_digits_and_the_joining_ones() {
        for character in "azAZ09éß世-_./~:@%+=#?&".chars() {
            assert!(wordy(character), "{character:?}");
        }
        for character in " \t!\"$'()*,;<>[\\]^`{|}\u{a0}│".chars() {
            assert!(!wordy(character), "{character:?}");
        }
    }

    /// CLP-04 (pure supplement, #1506): the first click selects a cell, the
    /// second a word and the third a line.
    #[test]
    fn clp_04_the_click_count_names_the_unit() {
        assert_eq!(
            [1, 2, 3].map(Unit::of),
            [Unit::Cell, Unit::Word, Unit::Line]
        );
    }

    /// CLP-04 (pure supplement, #1506): a word is the whole run of word
    /// characters round the cell, to the row's ends and across a soft wrap,
    /// never across a hard break; a wide character is in it by either
    /// column; a concealed cell and any other cell is alone.
    #[test]
    fn clp_04_a_word_is_the_run_of_word_characters_round_a_cell() {
        // Rows: `ab ~/x.rs:` `12 (c)世界d` wrapped as 10 columns each;
        // then `end` hard-broken, then a concealed word.
        let bytes = "ab ~/x.rs:12 (c)世界d\r\nend\r\n\x1b[8mhid\x1b[0mden".as_bytes();
        let model = model(10, 6, bytes);
        let view = model.view();
        let lines = Lines::of(&view);
        let word = |line, column| Unit::Word.ends(&lines, at(line, column));
        assert_eq!(word(0, 0), (at(0, 0), at(0, 1)));
        assert_eq!(word(0, 1), (at(0, 0), at(0, 1)));
        assert_eq!(word(0, 2), (at(0, 2), at(0, 2)), "a space is alone");
        for column in 3..10 {
            assert_eq!(word(0, column), (at(0, 3), at(1, 1)), "{column}");
        }
        assert_eq!(word(1, 0), (at(0, 3), at(1, 1)), "across the soft wrap");
        assert_eq!(word(1, 3), (at(1, 3), at(1, 3)), "a bracket is alone");
        assert_eq!(word(1, 4), (at(1, 4), at(1, 4)));
        // 世 fills columns 6 and 7, 界 8 and 9: the word ends at 界's
        // second column, the row's last, and `d` wrapped onto the next row.
        assert_eq!(word(1, 6), (at(1, 6), at(2, 0)));
        assert_eq!(word(1, 7), (at(1, 6), at(2, 0)));
        assert_eq!(word(2, 0), (at(1, 6), at(2, 0)));
        // `end` stops at the hard break above and below it.
        assert_eq!(word(3, 1), (at(3, 0), at(3, 2)));
        assert_eq!(word(4, 1), (at(4, 1), at(4, 1)), "concealed");
        assert_eq!(word(4, 4), (at(4, 3), at(4, 5)));
        assert_eq!(word(9, 0), (at(9, 0), at(9, 0)), "no such line");
        assert_eq!(Unit::Cell.ends(&lines, at(0, 4)), (at(0, 4), at(0, 4)));
    }

    /// CLP-04 (pure supplement, #1506): a logical line is every row between
    /// two hard breaks, from history into the screen, and one row where
    /// nothing wraps.
    #[test]
    fn clp_04_a_logical_line_runs_between_two_hard_breaks() {
        let model = model(4, 3, b"one\r\nabcdefghijkl\r\ntwo\r\nxyzw12");
        let view = model.view();
        let lines = Lines::of(&view);
        // Lines: one | abcd efgh ijkl | two | xyzw 12; the last three rows
        // are the screen.
        assert_eq!(lines.total(), 7);
        let line = |line| Unit::Line.ends(&lines, at(line, 2));
        let whole = |first, last| (at(first, 0), at(last, usize::MAX));
        assert_eq!(line(0), whole(0, 0));
        for row in 1..=3 {
            assert_eq!(line(row), whole(1, 3), "{row}");
        }
        assert_eq!(line(4), whole(4, 4));
        assert_eq!(line(5), whole(5, 6));
        assert_eq!(line(6), whole(5, 6));
    }
}
