//! What the drawer beside the session is, as the user left it, and how it is
//! drawn (sessions-drawer.md, "The collapsed drawer"). The two are kept
//! apart: only [`Beside`] turns the one into the other. Pure.
use super::{KEPT, clamped};
use climon2_core::config::tui::Width;

/// The collapsed drawer's cells: a block of three, and the selected
/// session's mark at each side.
const COLLAPSED: u16 = 5;

/// The drawer beside the session, as the user chose it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Beside {
    /// Small, at this width.
    Small(Width),
    Collapsed,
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
    /// How it is drawn.
    pub(crate) fn shape(self) -> Shape {
        match self {
            Self::Small(_) => Shape::Lines,
            Self::Collapsed => Shape::Blocks,
        }
    }

    /// The columns it takes on a host `cols` wide: none where that leaves
    /// the session too few.
    pub(crate) fn cells(self, cols: u16) -> u16 {
        match self {
            Self::Small(width) => clamped(width, cols),
            Self::Collapsed => COLLAPSED * u16::from(cols >= COLLAPSED + KEPT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DRW-01 (pure supplement, #1478): the collapsed drawer takes five
    /// cells whatever the small width is, and none on a host that would
    /// leave the session under ten.
    #[test]
    fn drw_01_the_collapsed_drawer_takes_five_cells() {
        let cells = |cols| Beside::Collapsed.cells(cols);
        assert_eq!([14, 15, 16, 200].map(cells), [0, 5, 5, 5]);
        assert_eq!(Beside::Collapsed.shape(), Shape::Blocks);
        let small = Beside::Small(Width::Cells(20));
        assert_eq!((small.cells(120), small.shape()), (20, Shape::Lines));
    }
}
