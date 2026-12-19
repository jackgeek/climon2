//! Mouse reports on the large sessions drawer (#858; sessions-drawer.md,
//! "Mouse"): a click on a row switches to it, a click elsewhere does
//! nothing, and the wheel scrolls the list. Pure.
use super::*;

impl Large {
    /// A click on a row switches to it, and the wheel over the drawer
    /// scrolls the list a row; anything else does nothing.
    pub(super) fn mouse(&mut self, mouse: Mouse, rows: &[View], place: Place) -> Said {
        let (column, line) = mouse.host_cell();
        let at = Position::new(column, line);
        if !place.area.contains(at) {
            return Said::Nothing;
        }
        if mouse.gesture() == Gesture::Click {
            return self.click(at, rows, place);
        }
        notch(mouse.gesture()).map_or(Said::Nothing, |by| self.scroll(rows, place, by))
    }

    /// A click on a listed row switches to it.
    fn click(&mut self, at: Position, rows: &[View], place: Place) -> Said {
        let list = self.parts(place).list;
        if !list.contains(at) {
            return Said::Nothing;
        }
        let matching = self.matching(rows);
        let index = self.first(matching.len(), place) + usize::from(at.y - list.y);
        let Some(row) = matching.get(index) else {
            return Said::Nothing;
        };
        self.highlight = Some(row.id.clone());
        Said::Switch(row.id.clone())
    }

    /// Scrolls the list a row `by`, as far as it goes, leaving the
    /// highlight where it is.
    fn scroll(&mut self, rows: &[View], place: Place, by: isize) -> Said {
        let count = self.matching(rows).len();
        let most = count.saturating_sub(self.visible(place));
        self.top = self.first(count, place).saturating_add_signed(by).min(most);
        Said::Nothing
    }
}

/// The rows a wheel notch scrolls: up one, down one, or none for any
/// other gesture.
fn notch(gesture: Gesture) -> Option<isize> {
    match gesture {
        Gesture::WheelUp => Some(-1),
        Gesture::WheelDown => Some(1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    /// DRW-04 (pure supplement, large layout): a click on a row switches
    /// to it; a click on the search line or outside the drawer does
    /// nothing; the wheel over it scrolls the list without moving the
    /// highlight.
    #[test]
    fn a_click_switches_and_the_wheel_scrolls() {
        let rows = letters(6);
        let mut large = opened(&rows, Some(0));
        assert_eq!(large.input(&click(3, 2, 0), &rows, PLACE), Said::Nothing);
        assert_eq!(large.input(&click(30, 5, 0), &rows, PLACE), Said::Nothing);
        assert_eq!(large.input(&click(3, 8, 0), &rows, PLACE), Said::Nothing);
        assert_eq!(
            large.input(&click(3, 5, 0), &rows, PLACE),
            Said::Switch(id(1))
        );
        for _ in 0..5 {
            large.input(&click(3, 5, 65), &rows, PLACE);
        }
        assert_eq!(large.first(6, PLACE), 3, "as far as it goes");
        assert_eq!(large.highlighted(&rows), Some(id(1)));
        large.input(&click(3, 5, 64), &rows, PLACE);
        assert_eq!(large.first(6, PLACE), 2);
        assert_eq!(large.input(&click(30, 5, 65), &rows, PLACE), Said::Nothing);
        assert_eq!(large.first(6, PLACE), 2, "not outside it");
    }
}
