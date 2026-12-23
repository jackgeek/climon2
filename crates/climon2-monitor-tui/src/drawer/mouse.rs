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
            return self.drag(mouse, cols);
        }
        if mouse.gesture() == Gesture::Click {
            return self.click(mouse, rows, place);
        }
        self.wheeled(mouse.gesture(), rows, place)
    }

    /// A wheel notch scrolls the list a row; any other gesture does
    /// nothing.
    fn wheeled(&mut self, gesture: Gesture, rows: &[View], place: Place) -> Asked {
        match gesture {
            Gesture::WheelUp => self.scroll(rows, place, -1),
            Gesture::WheelDown => self.scroll(rows, place, 1),
            _ => Asked::Nothing,
        }
    }

    /// A report within a drag of the border: the drawer follows the mouse,
    /// and the release ends the drag with the width it came to.
    fn drag(&mut self, mouse: Mouse, cols: u16) -> Asked {
        let wanted = clamped(Width::Cells(mouse.column), cols);
        if !mouse.released {
            self.dragging = Some(wanted);
            return Asked::Nothing;
        }
        self.dragging = None;
        let was = clamped(self.width, cols);
        self.resized(wanted, was)
    }

    /// A click on the drawer's last column starts a drag of its border; a
    /// click on any line of a row switches to it, and one on the rule
    /// between two does nothing.
    fn click(&mut self, mouse: Mouse, rows: &[View], place: Place) -> Asked {
        let (column, line) = mouse.host_cell();
        if column + 1 == place.area.right() {
            self.dragging = Some(place.area.width);
            return Asked::Nothing;
        }
        let first = self.first(rows, place);
        let slot = place.slot_at(Position::new(column, line));
        let Some(row) = slot.and_then(|slot| rows.get(first + slot)) else {
            return Asked::Nothing;
        };
        self.highlight = Some(row.id.clone());
        self.focused = false;
        Asked::Switch(row.id.clone())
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
    use super::super::tests::{PLACE, click, highlighted, id, letters, report};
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
        assert_eq!(drawer.shown(120), 110);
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
}
