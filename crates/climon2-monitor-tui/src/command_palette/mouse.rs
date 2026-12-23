//! Mouse reports on the command palette (keys.md, "Command palette"): a
//! click on an entry runs it, and a wheel notch moves the highlight. Pure.
use super::*;
use crate::mouse::{Gesture, Mouse};
use ratatui::layout::Position;

impl Opened {
    /// A click acts on the entry it is on, and a wheel notch moves the
    /// highlight an entry, running nothing; any other report does nothing.
    /// One outside the box never comes here: a click there closes the
    /// palette.
    pub(super) fn mouse(&mut self, mouse: Mouse, room: &Room<'_>) -> Outcome {
        match mouse.gesture() {
            Gesture::Click => self.click(mouse, room),
            Gesture::WheelUp => self.up(room),
            Gesture::WheelDown => self.down(room),
            Gesture::Other => Outcome::Stay,
        }
    }

    /// A click on an entry runs it, as Enter does; one elsewhere does
    /// nothing.
    fn click(&mut self, mouse: Mouse, room: &Room<'_>) -> Outcome {
        let (column, row) = mouse.host_cell();
        let list = layout(room.under, room.entries.len()).list;
        if !list.contains(Position::new(column, row)) {
            return Outcome::Stay;
        }
        let first = self.first(room.entries.len(), list.height);
        self.highlight = first + usize::from(row - list.y);
        self.enter(room)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    fn click(palette: &mut CommandPalette, column: u16, row: u16) -> Option<Run> {
        let mouse = Mouse {
            code: 0,
            column: column + 1,
            row: row + 1,
            released: false,
        };
        palette.input(&Routed::Mouse(mouse), AREA, &available)
    }

    /// KEY-07 (pure supplement): a click on an entry runs it as Enter does;
    /// on one that cannot run, on the query line, the border, or a
    /// release, it does nothing, and the palette stays open.
    #[test]
    fn key_07_a_click_on_an_entry_runs_it_and_elsewhere_does_nothing() {
        let mut palette = opened();
        let take = Command::all().position(|each| each == TAKE).unwrap();
        let row = FIRST + u16::try_from(take).unwrap();
        assert!(entries(&palette).0[take].starts_with("Take control"));
        assert_eq!(click(&mut palette, 20, row), None);
        assert_eq!(click(&mut palette, 20, 3), None, "the query line");
        assert_eq!(click(&mut palette, LEFT, 6), None, "the line");
        let release = Mouse {
            code: 0,
            column: 21,
            row: 7,
            released: true,
        };
        assert_eq!(
            palette.input(&Routed::Mouse(release), AREA, &available),
            None
        );
        assert!(palette.is_open());
        let ran = click(&mut palette, 20, 6).map(|run| run.command);
        assert_eq!(ran, Some(DIRECT));
        assert!(!palette.is_open());
    }

    /// KEY-07 (pure supplement, #1488): each wheel notch over the palette,
    /// its field and line included, moves the highlight one entry, never
    /// wrapping, and the list scrolls only to keep it in view; it runs
    /// nothing, leaves the query, and with no match does nothing.
    #[test]
    fn key_07_the_wheel_moves_the_highlight_and_runs_nothing() {
        let all: Vec<Command> = Command::all().collect();
        let mut palette = opened();
        let mut wheel = |code: u16, (column, row): (u16, u16), notches: usize| {
            for _ in 0..notches {
                let mouse = Mouse {
                    code,
                    column: column + 1,
                    row: row + 1,
                    released: false,
                };
                let ran = palette.input(&Routed::Mouse(mouse), AREA, &available);
                assert_eq!(ran, None);
            }
            let (shown, highlighted) = entries(&palette);
            let first = all
                .iter()
                .position(|each| shown[0].starts_with(each.name()));
            (first.unwrap(), highlighted.unwrap())
        };
        const LIST: (u16, u16) = (20, 6);
        assert_eq!(wheel(64, LIST, 1), (0, 0), "no wrap");
        assert_eq!(wheel(65, LIST, 1), (0, 1), "not to the pointer's row");
        assert_eq!(wheel(65, (20, 3), 1), (0, 2), "over the query");
        assert_eq!(wheel(65, (LEFT, 6), 9), (0, 11), "over the line");
        assert_eq!(wheel(65, LIST, 1), (1, 11), "in view");
        assert_eq!(wheel(65, LIST, all.len()), (all.len() - 12, 11), "no wrap");
        assert_eq!(wheel(64, LIST, 1), (all.len() - 12, 10), "no scroll");
        typed(&mut palette, "zzzz");
        let down = Mouse {
            code: 65,
            column: 21,
            row: 7,
            released: false,
        };
        palette.input(&Routed::Mouse(down), AREA, &available);
        assert_eq!(entries(&palette).1, None);
        assert_eq!(palette.opened.as_ref().unwrap().query.text(), "zzzz");
    }
}
