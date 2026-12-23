//! Where the small sessions drawer's rows go (sessions-drawer.md, "The small
//! drawer"): every row takes [`LINES`] lines, then a rule, whatever it holds,
//! so what is drawn, clicked and scrolled all count rows alike. On a short
//! host a row is one line, then a rule (#1481), and in the collapsed drawer
//! one line, then a blank one (#1478). Pure.
use super::{Place, Shape};
use ratatui::layout::{Position, Rect};

/// The small drawer's row: its name and status, a blank line, its title and
/// machine.
const LINES: u16 = 3;

impl Shape {
    /// A row's lines.
    fn lines(self) -> u16 {
        match self {
            Self::Lines => LINES,
            Self::OneLine | Self::Blocks => 1,
        }
    }

    /// From one row's first line to the next one's: its lines, and its rule
    /// or the blank line between two blocks.
    fn pitch(self) -> u16 {
        self.lines() + 1
    }

    /// The lines a list must have for its last row to show whole: a rule
    /// is part of its row, as the selected row's frame lies over it, and the
    /// blank line after a block is not.
    fn whole(self) -> u16 {
        match self {
            Self::Lines | Self::OneLine => self.pitch(),
            Self::Blocks => self.lines(),
        }
    }
}

/// Where one row is drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Slot {
    /// The row's lines, from edge to edge: fewer than its shape's where the
    /// list ends first.
    pub(super) lines: Rect,
    pub(super) shape: Shape,
    /// The rule after them, unless the list ends first.
    ruled: bool,
}

impl Slot {
    /// What the highlight fills: the row's lines but for a cell at each
    /// side, where the selected row's frame is; a block's whole line.
    pub(super) fn inside(self) -> Rect {
        within(self.lines, u16::from(self.shape != Shape::Blocks))
    }

    /// Where the row's line `line`, from 0, holds text, while the list shows
    /// that line: a blank cell from each edge, or from the frame of a row
    /// drawn `framed`.
    pub(super) fn text(self, line: u16, framed: bool) -> Option<Rect> {
        let row = Rect {
            y: self.lines.y + line,
            height: 1,
            ..self.lines
        };
        let shown = line < self.lines.height;
        shown.then(|| within(row, 1 + u16::from(framed)))
    }

    /// The rule after the row, while the list shows it.
    pub(super) fn rule(self) -> Option<Rect> {
        self.ruled.then_some(Rect {
            y: self.lines.bottom(),
            height: 1,
            ..self.lines
        })
    }
}

/// `area` less `margin` cells at each side.
fn within(area: Rect, margin: u16) -> Rect {
    let margin = margin.min(area.width / 2);
    Rect {
        x: area.x + margin,
        width: area.width - 2 * margin,
        ..area
    }
}

/// `line` shared by a text at its left and one `cells` wide at its right,
/// with a blank cell between them: the areas of both. A right text of no
/// cells leaves the whole line to the left one.
pub(super) fn ends(line: Rect, cells: usize) -> (Rect, Rect) {
    let width = u16::try_from(cells).map_or(line.width, |cells| cells.min(line.width));
    let gap = u16::from(width > 0);
    let left = Rect {
        width: line.width.saturating_sub(width + gap),
        ..line
    };
    let right = Rect {
        x: line.right() - width,
        width,
        ..line
    };
    (left, right)
}

impl Place {
    /// Each place in the list a row can go, from its top, the last one cut
    /// where the list ends.
    pub(super) fn slots(self) -> impl Iterator<Item = Slot> {
        let (list, shape) = (self.list(), self.shape());
        let tops = (list.y..list.bottom()).step_by(shape.pitch().into());
        tops.map(move |y| {
            let height = shape.lines().min(list.bottom() - y);
            Slot {
                lines: Rect { y, height, ..list },
                shape,
                ruled: y + shape.lines() < list.bottom(),
            }
        })
    }

    /// Which place in the list, from 0, has a row's line at `at`: none for a
    /// rule or outside the list.
    pub(super) fn slot_at(self, at: Position) -> Option<usize> {
        self.slots().position(|slot| slot.lines.contains(at))
    }

    /// The rule over the first row, which `▲` is drawn on.
    pub(super) fn first_line(self) -> Rect {
        Rect {
            y: self.area.y,
            height: 1,
            ..self.list()
        }
    }

    /// The list's last line, which `▼` is drawn on: a list of one line
    /// keeps that for its row and leaves `▼` the rule over it.
    pub(super) fn last_line(self) -> Rect {
        let list = self.list();
        let past_first = [list.height, 0][usize::from(list.height == 1)];
        Rect {
            y: self.area.y + past_first,
            ..self.first_line()
        }
    }

    /// Where rows are drawn, `count` of them left from the first in view:
    /// the whole place, but without the list's last line while more are left
    /// than it shows, as that line is then `▼`'s. A rule there, or the blank
    /// line after a block, stays, the cue drawn over it.
    pub(super) fn clear(self, count: usize) -> Place {
        let height = self.list().height;
        let over_row = height > 1 && !height.is_multiple_of(self.shape().pitch());
        let taken = over_row && count > self.slots().count();
        let area = Rect {
            height: self.area.height - u16::from(taken),
            ..self.area
        };
        Place { area, ..self }
    }

    /// How many of `count` rows, from the first in view, are in sight: those
    /// whose first line shows, with their name and status.
    pub(super) fn in_sight(self, count: usize) -> usize {
        self.clear(count).slots().count().min(count)
    }

    /// How many rows the list shows whole, at least one, with no session
    /// below them.
    pub(super) fn visible(self) -> usize {
        self.fitting(self.shape().whole())
    }

    /// How many rows the list shows whole, at least one, clear of a `▼`
    /// under them: a page.
    pub(super) fn page(self) -> usize {
        self.fitting(self.shape().pitch())
    }

    /// How many rows the list shows, at least one, the last of them in
    /// `last` lines.
    fn fitting(self, last: u16) -> usize {
        let past_first = self.list().height.saturating_sub(last);
        usize::from(past_first / self.shape().pitch()) + 1
    }

    /// The first of `count` rows in view with the list scrolled to its end.
    pub(super) fn last_top(self, count: usize) -> usize {
        count.saturating_sub(self.visible())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Edge, tests::listing};
    use super::*;

    fn place(framed: bool, height: u16) -> Place {
        Place {
            area: Rect::new(0, 1, 20, height),
            edge: Edge::Ruled {
                framed,
                shape: Shape::Lines,
            },
        }
    }

    /// DRW-02 (pure supplement, #1476): rows go three lines and a rule
    /// apart, the last one cut where the list ends; a row's text keeps a
    /// blank cell from each edge, and from the selected row's frame.
    #[test]
    fn drw_02_every_row_takes_three_lines_and_a_rule() {
        let slots: Vec<_> = place(true, 11).slots().collect();
        let lines: Vec<_> = slots.iter().map(|slot| slot.lines).collect();
        assert_eq!(
            lines,
            [
                Rect::new(0, 2, 20, 3),
                Rect::new(0, 6, 20, 3),
                Rect::new(0, 10, 20, 2)
            ]
        );
        let rules: Vec<_> = slots.iter().map(|slot| slot.rule()).collect();
        let rule = |y| Some(Rect::new(0, y, 20, 1));
        assert_eq!(rules, [rule(5), rule(9), None]);
        assert_eq!(slots[1].inside(), Rect::new(1, 6, 18, 3));
        assert_eq!(slots[1].text(2, false), Some(Rect::new(1, 8, 18, 1)));
        assert_eq!(slots[1].text(2, true), Some(Rect::new(2, 8, 16, 1)));
        assert_eq!(slots[2].text(1, false), Some(Rect::new(1, 11, 18, 1)));
        assert_eq!(slots[2].text(2, false), None, "the list ends first");
        let whole = place(true, 4).slots().last().unwrap();
        assert_eq!((whole.lines.height, whole.rule()), (3, None));
        assert_eq!(place(false, 5).slots().next().unwrap().lines.width, 19);
        assert_eq!(place(true, 1).slots().count(), 0);
        assert_eq!(within(Rect::new(3, 0, 3, 1), 2), Rect::new(4, 0, 1, 1));
    }

    /// DRW-04 (pure supplement): a row's three lines are its own, and the
    /// rule after it, the drawer's edge and what lies outside are no row's.
    #[test]
    fn drw_04_a_rows_lines_are_its_own_and_a_rule_is_none() {
        let place = place(false, 9);
        let at = |x, y| place.slot_at(Position::new(x, y));
        let column: Vec<_> = (1..11).map(|y| at(3, y)).collect();
        let (first, second) = (Some(0), Some(1));
        assert_eq!(
            column,
            [
                None, first, first, first, None, second, second, second, None, None
            ]
        );
        assert_eq!((at(18, 2), at(19, 2)), (first, None));
    }

    /// DRW-02 (pure supplement): the list scrolls by whole rows; one too
    /// short for any still shows one, and one of no rows rests at its start.
    #[test]
    fn drw_02_the_list_shows_whole_rows_and_at_least_one() {
        for (height, visible, last) in [(9, 2, 1), (8, 1, 2), (13, 3, 0), (3, 1, 2)] {
            let place = place(true, height);
            assert_eq!(place.visible(), visible, "{height}");
            assert_eq!(place.last_top(3), last, "{height}");
        }
        assert_eq!(place(true, 9).last_top(0), 0);
    }

    /// DRW-12 (pure supplement, #1478): blocks go one line and a blank one
    /// apart, each filling its own line from edge to edge; the last needs no
    /// blank line to show whole, and a list too short still shows one.
    #[test]
    fn drw_12_every_block_takes_a_line_and_a_blank_one() {
        let place = |height| Place {
            area: Rect::new(0, 1, 5, height),
            edge: Edge::Ruled {
                framed: false,
                shape: Shape::Blocks,
            },
        };
        let slots: Vec<_> = place(6).slots().collect();
        let lines: Vec<_> = slots.iter().map(|slot| slot.lines).collect();
        assert_eq!(lines, [2, 4, 6].map(|y| Rect::new(0, y, 5, 1)));
        assert_eq!(slots[0].inside(), slots[0].lines);
        assert_eq!(slots[0].text(0, false), Some(Rect::new(1, 2, 3, 1)));
        for (height, visible) in [(1, 1), (2, 1), (3, 1), (4, 2), (5, 2), (6, 3)] {
            assert_eq!(place(height).visible(), visible, "{height}");
        }
        assert_eq!(place(6).last_top(5), 2);
    }

    /// DRW-09 (pure supplement, #1481): on a short host rows go one line and
    /// a rule apart, their text and highlight inside the same margins as on
    /// a taller one, and one shows whole with its rule.
    #[test]
    fn drw_09_a_one_line_row_takes_a_line_and_a_rule() {
        let place = |list| listing(Shape::OneLine, 20, list);
        let slots: Vec<_> = place(5).slots().collect();
        let lines: Vec<_> = slots.iter().map(|slot| slot.lines).collect();
        assert_eq!(lines, [2, 4, 6].map(|y| Rect::new(0, y, 20, 1)));
        assert_eq!(slots[0].rule(), Some(Rect::new(0, 3, 20, 1)));
        assert_eq!(slots[2].rule(), None);
        assert_eq!(slots[1].inside(), Rect::new(1, 4, 18, 1));
        assert_eq!(slots[1].text(0, true), Some(Rect::new(2, 4, 16, 1)));
        for (list, whole) in [(1, 1), (2, 1), (3, 1), (4, 2), (5, 2), (6, 3)] {
            let place = place(list);
            assert_eq!((place.visible(), place.page()), (whole, whole), "{list}");
        }
    }

    /// DRW-13 (pure supplement, #1481): rows in sight are those whose first
    /// line shows. While more are left than that, the list's last line is
    /// the cue's, over a rule or in a row's place, and a list of one line
    /// keeps it for its row.
    #[test]
    fn drw_13_rows_are_in_sight_down_to_the_cue() {
        use Shape::{Blocks, Lines, OneLine};
        for (shape, list, count, sight, height) in [
            (Lines, 8, 2, 2, 8),
            (Lines, 8, 3, 2, 8),
            (Lines, 9, 3, 3, 9),
            (Lines, 9, 4, 2, 8),
            (Lines, 10, 4, 3, 9),
            (Lines, 11, 4, 3, 10),
            (OneLine, 6, 9, 3, 6),
            (OneLine, 7, 4, 4, 7),
            (OneLine, 7, 5, 3, 6),
            (Blocks, 5, 3, 3, 5),
            (Blocks, 5, 4, 2, 4),
            (Lines, 2, 9, 1, 1),
            (OneLine, 1, 9, 1, 1),
            (OneLine, 1, 0, 0, 1),
            (OneLine, 0, 9, 0, 0),
        ] {
            let place = listing(shape, 20, list);
            let case = format!("{shape:?} {list} {count}");
            assert_eq!(place.in_sight(count), sight, "{case}");
            assert_eq!(place.clear(count).list().height, height, "{case}");
            assert_eq!(place.first_line(), Rect::new(0, 1, 20, 1));
            let last = 1 + [list, 0][usize::from(list < 2)];
            assert_eq!(place.last_line(), Rect::new(0, last, 20, 1), "{case}");
        }
        let pages = [4, 5, 6, 7].map(|list| listing(Blocks, 5, list).page());
        assert_eq!(pages, [2, 2, 3, 3], "clear of a cue");
    }

    /// DRW-02 (pure supplement): two texts share a line with a blank cell
    /// between them; the left one gives way first.
    #[test]
    fn drw_02_two_texts_share_a_line() {
        let line = Rect::new(2, 5, 10, 1);
        let shared = |cells| {
            let (left, right) = ends(line, cells);
            assert_eq!(right.right(), line.right());
            assert_eq!((left.x, left.y, right.y), (2, 5, 5));
            (left.width, right.width)
        };
        assert_eq!(shared(4), (5, 4));
        assert_eq!(shared(9), (0, 9));
        assert_eq!(shared(10), (0, 10));
        assert_eq!(shared(70_000), (0, 10));
        assert_eq!(shared(1), (8, 1));
        assert_eq!(shared(0), (10, 0));
    }
}
