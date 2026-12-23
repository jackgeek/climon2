//! Mouse reports on the large sessions drawer (#858; sessions-drawer.md,
//! "Mouse"): a click on a row switches to it, a click elsewhere does
//! nothing, and the wheel moves the highlight as Up and Down do. Pure.
use super::{keys::Pressed, *};

impl Large {
    /// A click on a row switches to it, and a wheel notch anywhere over
    /// the drawer moves the highlight a row; anything else does nothing.
    pub(super) fn mouse(&mut self, mouse: Mouse, rows: &[View], place: Place) -> Said {
        let (column, line) = mouse.host_cell();
        let at = Position::new(column, line);
        if !place.area.contains(at) {
            return Said::Nothing;
        }
        if mouse.gesture() == Gesture::Click {
            return self.click(at, rows, place);
        }
        let notch = mouse.notch();
        notch.map_or(Said::Nothing, |by| {
            self.navigate(Pressed { rows, place }, by)
        })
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
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    /// DRW-04 (pure supplement, large layout): a click on a row switches
    /// to it; a click on the search line or outside the drawer does nothing.
    #[test]
    fn a_click_on_a_row_switches_to_it() {
        let rows = letters(6);
        let mut large = opened(&rows, Some(0));
        assert_eq!(large.input(&click(3, 2, 0), &rows, PLACE), Said::Nothing);
        assert_eq!(large.input(&click(30, 5, 0), &rows, PLACE), Said::Nothing);
        assert_eq!(large.input(&click(3, 8, 0), &rows, PLACE), Said::Nothing);
        assert_eq!(
            large.input(&click(3, 5, 0), &rows, PLACE),
            Said::Switch(id(1))
        );
    }

    /// DRW-04 (pure supplement, #1488): each wheel notch anywhere over the
    /// list moves the highlight one row among those that match, never
    /// wrapping and never switching, and the list scrolls only to keep it
    /// in view; outside the list it does nothing.
    #[test]
    fn the_wheel_moves_the_highlight_and_never_switches() {
        let rows = letters(6);
        let mut large = opened(&rows, Some(0));
        let turned = |large: &mut Large, (column, line, code): (u16, u16, u16)| {
            let said = large.input(&click(column, line, code), &rows, PLACE);
            assert_eq!(said, Said::Nothing);
            (large.highlighted(&rows).unwrap(), large.first(6, PLACE))
        };
        const UP: (u16, u16, u16) = (3, 5, 64);
        const DOWN: (u16, u16, u16) = (3, 5, 65);
        assert_eq!(turned(&mut large, UP), (id(0), 0), "no wrap");
        assert_eq!(turned(&mut large, DOWN), (id(1), 0));
        assert_eq!(turned(&mut large, (3, 2, 65)), (id(2), 0), "the search");
        assert_eq!(turned(&mut large, DOWN), (id(3), 1), "kept in view");
        assert_eq!(turned(&mut large, UP), (id(2), 1), "no more scrolling");
        assert_eq!(turned(&mut large, (30, 5, 65)), (id(2), 1), "outside");
        for _ in 0..5 {
            turned(&mut large, DOWN);
        }
        assert_eq!(turned(&mut large, DOWN), (id(5), 3), "no wrap");
        typed(&mut large, "b", &rows);
        assert_eq!(turned(&mut large, DOWN).0, id(1), "the one match");
    }
}
