//! What the drawer beside the session is, as the user left it, and how it is
//! drawn (sessions-drawer.md, "The collapsed drawer" and "Small hosts"). The
//! two are kept apart: only [`Beside`] turns the one into the other, by the
//! host's width, which so never changes what is saved. Pure.
use super::{KEPT, limited, wanted};
use climon2_core::config::tui::Width;

/// The collapsed drawer's cells: a block of three, and the selected
/// session's mark at each side.
const COLLAPSED: u16 = 5;

/// The fewest columns a host leaves beside a small drawer, any session frame
/// and its padding among them; with fewer, the drawer shows collapsed
/// (sessions-drawer.md, "Small hosts").
const ROOM: u16 = 60;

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
        let floor = match self.width {
            Width::Percent(_) => self.least,
            Width::Cells(_) => 0,
        };
        limited(wanted(self.width, cols).max(floor), cols)
    }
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
    /// One block a session: the collapsed drawer.
    Blocks,
}

impl Beside {
    /// How a host `cols` wide shows it: as the user left it, but collapsed
    /// while the small drawer would leave the session too few columns.
    pub(crate) fn shape(self, cols: u16) -> Shape {
        let narrow = cols - self.small.cells(cols) < ROOM;
        [Shape::Lines, Shape::Blocks][usize::from(self.collapsed || narrow)]
    }

    /// The columns it takes on a host `cols` wide: none where even the
    /// collapsed drawer leaves the session too few.
    pub(crate) fn cells(self, cols: u16) -> u16 {
        match self.shape(cols) {
            Shape::Lines => self.small.cells(cols),
            Shape::Blocks => COLLAPSED * u16::from(cols >= COLLAPSED + KEPT),
        }
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(collapsed.shape(200), Shape::Blocks);
        let small = small(Width::Cells(20));
        assert_eq!((small.cells(120), small.shape(120)), (20, Shape::Lines));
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
            let at = |cols| (small.shape(cols), small.cells(cols) == COLLAPSED);
            assert_eq!(at(least - 1), (Shape::Blocks, true), "{width:?}");
            assert_eq!(at(least), (Shape::Lines, false), "{width:?}");
            let forms = (0..400).map(|cols| small.shape(cols));
            let lines = forms.filter(|shape| *shape == Shape::Lines).count();
            assert_eq!(lines, usize::from(400 - least), "{width:?}");
        }
        let cells = |cols| small(Width::Percent(15)).cells(cols);
        assert_eq!([0, 14, 15, 89, 90].map(cells), [0, 0, 5, 5, 30]);
    }
}
