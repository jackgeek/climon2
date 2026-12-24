//! Mouse reports on the small sessions drawer (#857): a click on a row
//! switches to it, a drag of its right border changes its width, and the
//! wheel scrolls the list without moving the highlight. Pure.
use super::*;

impl SessionsDrawer {
    /// A mouse report on the drawer, or within a drag of its border, in
    /// `place` on a host `cols` wide: a click on a row switches to it, a
    /// press on the right border begins a drag that the drawer follows and
    /// that ends with a width, and the wheel scrolls the list.
    pub(crate) fn mouse(&mut self, mouse: Mouse, rows: &[View], place: Place, cols: u16) -> Asked {
        if self.dragging.is_some() {
            return self.drag(mouse, place, cols);
        }
        if mouse.gesture() == Gesture::Click {
            return self.click(mouse, rows, place);
        }
        let notch = mouse.notch();
        notch.map_or(Asked::Nothing, |by| self.scroll(rows, place, by))
    }

    /// A report within a drag of the border: the drawer follows the mouse,
    /// as far as a [`chosen`] width goes,
    /// and the release ends the drag with the width it came to. A host that
    /// narrowed until the drawer shows collapsed ends it with no change.
    fn drag(&mut self, mouse: Mouse, place: Place, cols: u16) -> Asked {
        if place.shape() == Shape::Blocks {
            self.dragging = None;
            return Asked::Nothing;
        }
        let wanted = chosen(mouse.column, cols);
        if !mouse.released {
            self.dragging = Some(wanted);
            return Asked::Nothing;
        }
        self.dragging = None;
        let was = self.small.cells(cols);
        self.resized(wanted, was)
    }

    /// A click on the small drawer's last column starts a drag of its
    /// border, which the collapsed one, of one width, does not have; a
    /// click on any line of a row switches to it, and one on the rule
    /// between two does nothing. The line `▼` takes from a row in sight is
    /// still that row's; one whose name and status it covers cannot be
    /// clicked.
    fn click(&mut self, mouse: Mouse, rows: &[View], place: Place) -> Asked {
        let (column, _) = mouse.host_cell();
        let border = place.shape() != Shape::Blocks;
        if border && column + 1 == place.area.right() {
            self.dragging = Some(place.area.width);
            return Asked::Nothing;
        }
        let row = self.row_at(mouse, rows, place);
        row.map_or(Asked::Nothing, |id| self.chosen(id))
    }

    /// The session whose row `mouse` is on in `place`, if any.
    pub(crate) fn row_at(&self, mouse: Mouse, rows: &[View], place: Place) -> Option<SessionAt> {
        let shown = &rows[self.first(rows, place)..];
        let shown = &shown[..place.in_sight(shown.len())];
        let slot = place.slot_at(mouse.host_cell().into())?;
        shown.get(slot).map(|row| row.id.clone())
    }

    /// The row of `id` was clicked: it is highlighted and switched to, and
    /// the drawer does not have the focus.
    pub(crate) fn chosen(&mut self, id: SessionAt) -> Asked {
        self.highlight = Some(id.clone());
        self.focused = false;
        Asked::Switch(id)
    }

    /// Scrolls the list a row `by`, as far as it goes, leaving the
    /// highlight where it is.
    fn scroll(&mut self, rows: &[View], place: Place, by: isize) -> Asked {
        let most = place.last_top(rows.len());
        self.top = self.first(rows, place).saturating_add_signed(by).min(most);
        Asked::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{PLACE, click, highlighted, host, id, letters, listing, report};
    use super::*;

    /// DRW-04 (pure supplement): a click on any line of a row switches to
    /// it, as Enter does, focused or not; one on the border or below the
    /// rows does nothing; the wheel scrolls the list without moving the
    /// highlight, as far as the rows go.
    #[test]
    fn a_click_switches_and_the_wheel_scrolls_without_moving_the_highlight() {
        let rows = letters(4);
        let mut drawer = SessionsDrawer::new(false, Width::Cells(20));
        drawer.step(&rows, None);
        assert!(drawer.is_focused());
        let mouse = |drawer: &mut SessionsDrawer, mouse| drawer.mouse(mouse, &rows, PLACE, 120);
        // Row b's three lines are host rows 6 to 8, between two rules.
        for line in 6..9 {
            assert_eq!(mouse(&mut drawer, click(3, line)), Asked::Switch(id(1)));
        }
        assert!(!drawer.is_focused(), "the focus goes to the session");
        for line in [5, 9] {
            assert_eq!(mouse(&mut drawer, click(3, line)), Asked::Nothing, "rule");
        }
        assert_eq!(highlighted(&drawer), Some(id(1)));
        assert_eq!(mouse(&mut drawer, click(3, 1)), Asked::Nothing, "the top");
        assert_eq!(
            mouse(&mut drawer, report(64 + 1, 3, 3, false)),
            Asked::Nothing
        );
        assert_eq!(
            mouse(&mut drawer, report(64 + 1, 3, 3, false)),
            Asked::Nothing
        );
        assert_eq!(
            mouse(&mut drawer, report(64 + 1, 3, 3, false)),
            Asked::Nothing
        );
        assert_eq!(
            mouse(&mut drawer, click(3, 2)),
            Asked::Switch(id(2)),
            "scrolled two"
        );
        assert_eq!(mouse(&mut drawer, report(64, 3, 3, false)), Asked::Nothing);
        assert_eq!(mouse(&mut drawer, click(3, 2)), Asked::Switch(id(1)));
        assert_eq!(mouse(&mut drawer, report(3, 3, 2, true)), Asked::Nothing);
        let mut few = SessionsDrawer::new(true, Width::Cells(20));
        assert_eq!(
            few.mouse(click(3, 6), &rows[..1], PLACE, 120),
            Asked::Nothing
        );
    }

    /// DRW-04 and DRW-13 (pure supplement, #1481): on a short host a click
    /// on a row's one line switches, its last column still being the border;
    /// a click on `▼` switches to the row whose name shows over it, and does
    /// nothing where the cue covers all that a row would show, nor on `▲`.
    #[test]
    fn drw_13_a_click_on_the_cue_is_one_on_the_row_it_shares() {
        let rows = letters(6);
        let click = |shape, list, line, top| {
            let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
            drawer.top = top;
            drawer.mouse(click(3, line), &rows, listing(shape, 20, list), 120)
        };
        let one = Shape::OneLine;
        assert_eq!(click(one, 6, 4, 0), Asked::Switch(id(1)));
        assert_eq!(click(one, 6, 7, 0), Asked::Nothing, "the cue on a rule");
        assert_eq!(click(one, 7, 8, 0), Asked::Nothing, "the cue on a row");
        assert_eq!(click(one, 7, 8, 2), Asked::Switch(id(5)), "no cue");
        // The second row's third line, then its first, is the last.
        assert_eq!(click(Shape::Lines, 7, 8, 0), Asked::Switch(id(1)));
        assert_eq!(click(Shape::Lines, 5, 6, 0), Asked::Nothing);
        assert_eq!(click(Shape::Lines, 7, 1, 2), Asked::Nothing, "above");
        let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
        drawer.mouse(report(0, 19, 4, false), &rows, listing(one, 20, 6), 120);
        assert!(drawer.is_dragging());
    }

    /// DRW-09 (pure supplement): a drag of the right border moves the
    /// drawer with the mouse within its limits, keeping the session's
    /// columns until the release, which asks once for the width it came
    /// to; a drag back to where it began asks nothing.
    #[test]
    fn a_dragged_border_asks_for_its_width_once_at_the_release() {
        let rows = letters(1);
        let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
        let mut mouse = |mouse| drawer.mouse(mouse, &rows, PLACE, 120);
        assert_eq!(mouse(click(19, 4)), Asked::Nothing);
        assert_eq!(mouse(report(32, 29, 4, false)), Asked::Nothing);
        assert_eq!(drawer.shown(120), 30);
        assert_eq!(drawer.cells(120), 20, "the session keeps its columns");
        let mut mouse = |mouse| drawer.mouse(mouse, &rows, PLACE, 120);
        assert_eq!(mouse(report(32, 2, 4, false)), Asked::Nothing);
        assert_eq!(drawer.shown(120), 8);
        let mut mouse = |mouse| drawer.mouse(mouse, &rows, PLACE, 120);
        assert_eq!(mouse(report(32, 119, 4, false)), Asked::Nothing);
        assert_eq!(drawer.shown(120), 60, "the session keeps 60 columns");
        assert_eq!(drawer.shown(110), 50, "on a host that narrowed too");
        let mut mouse = |mouse| drawer.mouse(mouse, &rows, PLACE, 120);
        assert_eq!(mouse(report(0, 24, 4, true)), Asked::Width(25));
        assert_eq!((drawer.shown(120), drawer.cells(120)), (25, 25));
        let place = Place {
            area: Rect::new(0, 1, 25, 8),
            ..PLACE
        };
        assert_eq!(
            drawer.mouse(click(24, 4), &rows, place, 120),
            Asked::Nothing
        );
        assert_eq!(
            drawer.mouse(report(0, 24, 4, true), &rows, place, 120),
            Asked::Nothing
        );
        assert!(!drawer.is_focused());
    }

    /// DRW-01 and KEY-14 (pure supplement, #1500): the focus coming into
    /// the drawer by a key, or `Ctrl+S` closing it, ends a drag.
    #[test]
    fn key_14_a_key_that_moves_the_focus_ends_a_drag() {
        let rows = letters(1);
        let dragged = || {
            let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
            drawer.mouse(click(19, 4), &rows, PLACE, 120);
            assert!(drawer.is_dragging());
            drawer
        };
        let mut drawer = dragged();
        drawer.arrive(&rows, None);
        assert!(drawer.is_focused() && !drawer.is_dragging());
        drawer.mouse(click(19, 4), &rows, PLACE, 120);
        assert!(drawer.is_dragging());
        assert_eq!(drawer.step(&rows, None), super::super::Stepped::Closed);
        assert!(!drawer.is_dragging());
    }

    /// DRW-09 (pure supplement, #1480): a host that narrows during a drag
    /// until the drawer shows collapsed draws the collapsed drawer, and the
    /// next report gives the drag up, the width as it was.
    #[test]
    fn drw_09_a_host_too_narrow_gives_a_drag_up() {
        let rows = letters(1);
        let mut drawer = SessionsDrawer::new(true, Width::Cells(20));
        drawer.mouse(click(19, 4), &rows, PLACE, 120);
        drawer.mouse(report(32, 29, 4, false), &rows, PLACE, 120);
        assert_eq!((drawer.shown(120), drawer.shown(79)), (30, 5));
        let blocks = Place {
            area: Rect::new(0, 1, 5, 9),
            edge: Edge::Ruled {
                framed: true,
                shape: drawer.shape(host(79)),
            },
        };
        let asked = drawer.mouse(report(32, 35, 4, false), &rows, blocks, 79);
        assert_eq!((asked, drawer.is_dragging()), (Asked::Nothing, false));
        assert_eq!((drawer.shown(120), drawer.cells(120)), (20, 20));
    }
}
