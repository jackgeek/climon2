//! What the drawer beside the session is, as the user left it, and how it is
//! drawn (sessions-drawer.md, "The collapsed drawer" and "Small hosts"). The
//! two are kept apart: only [`Beside`] turns the one into the other, by the
//! host's size, which so never changes what is saved. Pure.
use super::{KEPT, limited, wanted};
use climon2_core::{config::tui::Width, protocol::TerminalSize};

/// The collapsed drawer's cells: a block of three, and the selected
/// session's mark at each side.
const COLLAPSED: u16 = 5;

/// The fewest columns a host leaves beside a small drawer, any session frame
/// and its padding among them; with fewer, the drawer shows collapsed
/// (sessions-drawer.md, "Small hosts").
const ROOM: u16 = 60;

/// The fewest rows of a host with three lines for each of the small
/// drawer's rows; with fewer, each has one (sessions-drawer.md, "Small
/// hosts").
const TALL: u16 = 14;

/// The small drawer's width, as it was set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Small {
    pub(super) width: Width,
    /// The least cells a percentage gives; a width in cells may be under it.
    pub(super) least: u16,
}

impl Small {
    /// Its cells on a host `cols` wide, within the drawer's limits.
    pub(super) fn cells(self, cols: u16) -> u16 {
        let asked = wanted(self.width, cols);
        let cells = match self.width {
            Width::Percent(_) => asked.max(self.least),
            Width::Cells(_) => asked,
        };
        limited(cells, cols)
    }
}

/// `cells`, as `+`, `-` or a drag asks for on a host `cols` wide: within the
/// drawer's limits, and never so wide that the drawer would show collapsed
/// (owner decision of 2026-12-23 on #1481).
pub(super) fn chosen(cells: u16, cols: u16) -> u16 {
    limited(cells, cols).min(cols.saturating_sub(ROOM))
}

/// The drawer beside the session, as the user left it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Beside {
    pub(super) small: Small,
    pub(super) collapsed: bool,
}

/// How the drawer beside the session shows its rows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Shape {
    /// Three lines a session: the small drawer.
    #[default]
    Lines,
    /// One line a session: the small drawer on a short host (#1481).
    OneLine,
    /// One block a session: the collapsed drawer.
    Blocks,
}

impl Beside {
    /// Whether a host `cols` wide shows it collapsed: as the user left it,
    /// or while the small drawer would leave the session too few columns.
    pub(super) fn collapses(self, cols: u16) -> bool {
        self.collapsed || cols - self.small.cells(cols) < ROOM
    }

    /// How a host of `size` shows it: collapsed, or small, with one line a
    /// session on a short host.
    pub(crate) fn shape(self, size: TerminalSize) -> Shape {
        if self.collapses(size.cols) {
            return Shape::Blocks;
        }
        Self::lines(size.rows)
    }

    /// How it is drawn `width` columns wide on a host of `size`: as
    /// [`Beside::shape`] says, but small while it is still wider than the
    /// collapsed drawer it shrinks to (DRW-11).
    pub(crate) fn drawn(self, size: TerminalSize, width: u16) -> Shape {
        if width > COLLAPSED {
            return Self::lines(size.rows);
        }
        self.shape(size)
    }

    /// How a host `rows` tall shows the small drawer.
    fn lines(rows: u16) -> Shape {
        [Shape::Lines, Shape::OneLine][usize::from(rows < TALL)]
    }

    /// Whether the user collapsed or restored it since it was `before`.
    pub(crate) fn folds(self, before: Self) -> bool {
        self.collapsed != before.collapsed
    }

    /// The columns it takes on a host `cols` wide: none where even the
    /// collapsed drawer leaves the session too few.
    pub(crate) fn cells(self, cols: u16) -> u16 {
        if self.collapses(cols) {
            return COLLAPSED * u16::from(cols >= COLLAPSED + KEPT);
        }
        self.small.cells(cols)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::host;
    use super::*;

    fn small(width: Width) -> Beside {
        let small = Small { width, least: 30 };
        Beside {
            small,
            collapsed: false,
        }
    }

    /// DRW-01 (pure supplement, #1478): the collapsed drawer takes five
    /// cells whatever the small width is, and none on a host that would
    /// leave the session under ten.
    #[test]
    fn drw_01_the_collapsed_drawer_takes_five_cells() {
        let collapsed = Beside {
            collapsed: true,
            ..small(Width::Cells(20))
        };
        let cells = |cols| collapsed.cells(cols);
        assert_eq!([0, 14, 15, 16, 200].map(cells), [0, 0, 5, 5, 5]);
        assert_eq!(collapsed.shape(host(200)), Shape::Blocks);
        let small = small(Width::Cells(20));
        assert_eq!(
            (small.cells(120), small.shape(host(120))),
            (20, Shape::Lines)
        );
    }

    /// DRW-09 (pure supplement, #1480): a percentage of the host gives at
    /// least the floor, a width in cells may be under it, and both stay
    /// within the drawer's limits.
    #[test]
    fn drw_09_the_floor_raises_only_a_percentage() {
        let cells = |width, least, cols| Small { width, least }.cells(cols);
        let default = |cols| cells(Width::Percent(15), 30, cols);
        assert_eq!([120, 200, 207, 300].map(default), [30, 30, 31, 45]);
        assert_eq!(cells(Width::Cells(9), 30, 120), 9);
        assert_eq!(cells(Width::Cells(7), 30, 120), 8);
        assert_eq!(cells(Width::Percent(15), 65535, 120), 110);
        assert_eq!(cells(Width::Percent(1), 8, 120), 8);
        assert_eq!(cells(Width::Percent(15), 30, 17), 0);
    }

    /// DRW-09 (pure supplement, #1480): with 60 columns left beside it the
    /// drawer shows small, and with 59 collapsed, under 15 not at all; a
    /// host changing width by a column at a time changes the form once.
    #[test]
    fn drw_09_a_narrow_host_collapses_the_small_drawer_at_one_width() {
        for (width, least) in [
            (Width::Percent(15), 90),
            (Width::Cells(20), 80),
            (Width::Percent(50), 119),
        ] {
            let small = small(width);
            let at = |cols| (small.shape(host(cols)), small.cells(cols) == COLLAPSED);
            assert_eq!(at(least - 1), (Shape::Blocks, true), "{width:?}");
            assert_eq!(at(least), (Shape::Lines, false), "{width:?}");
            let forms = (0..400).map(|cols| small.shape(host(cols)));
            let lines = forms.filter(|shape| *shape == Shape::Lines).count();
            assert_eq!(lines, usize::from(400 - least), "{width:?}");
        }
        let cells = |cols| small(Width::Percent(15)).cells(cols);
        assert_eq!([0, 14, 15, 89, 90].map(cells), [0, 0, 5, 5, 30]);
    }

    /// DRW-09 (pure supplement, #1481): a width the user sets leaves the
    /// session 60 columns, so on no host does it show the drawer collapsed;
    /// one from the settings or the saved file may.
    #[test]
    fn drw_09_a_width_the_user_sets_never_collapses_the_drawer() {
        assert_eq!(
            [39, 40, 41, 65535].map(|cells| chosen(cells, 100)),
            [39, 40, 40, 40]
        );
        assert_eq!((chosen(7, 100), chosen(9, 68), chosen(9, 59)), (8, 8, 0));
        for cols in 68..300 {
            let widest = small(Width::Cells(chosen(u16::MAX, cols)));
            assert!(!widest.collapses(cols), "{cols}");
            let wider = small(Width::Cells(widest.cells(cols) + 1));
            assert!(wider.collapses(cols), "{cols}");
        }
    }

    /// DRW-09 (pure supplement, #1481): a host under 14 rows shows the small
    /// drawer with one line a session, as wide as on a taller one; one that
    /// shows it collapsed does so at any height.
    #[test]
    fn drw_09_a_short_host_gives_the_small_drawer_one_line_a_row() {
        let shape = |beside: Beside, cols, rows| beside.shape(TerminalSize { cols, rows });
        let small = small(Width::Percent(15));
        let shapes = [0, 13, 14, 60].map(|rows| shape(small, 90, rows));
        let (one, three) = (Shape::OneLine, Shape::Lines);
        assert_eq!(shapes, [one, one, three, three]);
        let collapsed = Beside {
            collapsed: true,
            ..small
        };
        for rows in [13, 14] {
            assert_eq!(shape(small, 89, rows), Shape::Blocks);
            assert_eq!(shape(collapsed, 90, rows), Shape::Blocks);
        }
    }
}
