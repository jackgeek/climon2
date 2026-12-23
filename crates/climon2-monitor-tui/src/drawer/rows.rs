//! Where the small sessions drawer's rows go (sessions-drawer.md, "The small
//! drawer"): every row takes [`LINES`] lines, then a rule, whatever it holds,
//! so what is drawn, clicked and scrolled all count rows alike. Pure.
use super::Place;
use ratatui::layout::{Position, Rect};

/// A row's lines: its name and status, a blank line, its title and machine.
const LINES: u16 = 3;
/// From one row's first line to the next one's: its lines and its rule.
const PITCH: u16 = LINES + 1;

/// Where one row is drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Slot {
    /// The row's lines, from edge to edge: fewer than [`LINES`] where the
    /// list ends first.
    pub(super) lines: Rect,
    /// The rule after them, unless the list ends first.
    ruled: bool,
}

impl Slot {
    /// What the highlight fills: the row's lines but for a cell at each
    /// side, where the selected row's frame is.
    pub(super) fn inside(self) -> Rect {
        within(self.lines, 1)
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
        let list = self.list();
        let tops = (list.y..list.bottom()).step_by(PITCH.into());
        tops.map(move |y| {
            let height = LINES.min(list.bottom() - y);
            Slot {
                lines: Rect { y, height, ..list },
                ruled: y + LINES < list.bottom(),
            }
        })
    }

    /// Which place in the list, from 0, has a row's line at `at`: none for a
    /// rule or outside the list.
    pub(super) fn slot_at(self, at: Position) -> Option<usize> {
        self.slots().position(|slot| slot.lines.contains(at))
    }

    /// How many rows the list shows whole, at least one.
    pub(super) fn visible(self) -> usize {
        usize::from(self.list().height / PITCH).max(1)
    }

    /// The first of `count` rows in view with the list scrolled to its end.
    pub(super) fn last_top(self, count: usize) -> usize {
        count.saturating_sub(self.visible())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Edge;
    use super::*;

    fn place(framed: bool, height: u16) -> Place {
        Place {
            area: Rect::new(0, 1, 20, height),
            edge: Edge::Ruled { framed },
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
