//! The links dialog's table (#863, links-dialog.md): its keys move the
//! highlight by rows and by pages without wrapping, keeping it in view, a
//! wheel notch moves it a row, Escape closes the dialog, and a click on a
//! relay's row highlights it. The buttons under it (#1487) take the keys
//! that move the focus and press, and the clicks on them, first.
use super::*;

/// How far each key on the table moves the highlight: by rows and by
/// pages of the rows shown, Home and End as far as the table goes.
const MOVES: [(Press<'static>, isize, isize); 6] = [
    (Press::Up, -1, 0),
    (Press::Down, 1, 0),
    (Press::PageUp, 0, -1),
    (Press::PageDown, 0, 1),
    (Press::Home, isize::MIN, 0),
    (Press::End, isize::MAX, 0),
];

impl LinksDialog {
    /// Input on the table and its buttons, with no form open. Returns what
    /// to ask the monitor for.
    pub(super) fn table_input(&mut self, input: &Routed, relays: &[RelayView]) -> Option<Linking> {
        let relay = self.highlighted(relays);
        let bar = self.bar.get_mut();
        bar.follow(relay);
        if let Some(act) = bar.input(input) {
            return self.act(act, relay);
        }
        if let Routed::Mouse(mouse) = input {
            self.mouse(*mouse, relays);
        } else if let Some(press) = press(input) {
            self.table_key(press, relays);
        }
        None
    }

    /// Does what a pressed button does, on `relay`, the highlighted one.
    fn act(&mut self, act: Act, relay: Option<&RelayView>) -> Option<Linking> {
        match act {
            Act::Run(command) => self.run(command, relay),
            Act::Close => {
                self.close();
                None
            }
        }
    }

    /// A key on the table: the highlight moves, and Escape closes.
    fn table_key(&mut self, press: Press<'_>, relays: &[RelayView]) {
        if press == Press::Cancel {
            self.open = false;
            return;
        }
        let Some(&(_, rows, pages)) = MOVES.iter().find(|(each, ..)| *each == press) else {
            return;
        };
        let page = self.table.get().map_or(1, |(rows, _)| rows.height.max(1));
        let by = rows.saturating_add(
            pages.saturating_mul(isize::from(i16::try_from(page).unwrap_or(i16::MAX))),
        );
        self.step(by, relays);
    }

    /// Moves the highlight `by` rows, stopping at either end.
    fn step(&mut self, by: isize, relays: &[RelayView]) {
        let to = self.index(relays).saturating_add_signed(by);
        self.highlight(relays, to.min(relays.len().saturating_sub(1)));
    }

    /// A click on a relay's row highlights it, and a wheel notch anywhere
    /// over the dialog moves the highlight a row; any other report does
    /// nothing.
    fn mouse(&mut self, mouse: Mouse, relays: &[RelayView]) {
        match mouse.notch() {
            Some(by) => self.step(by, relays),
            None => self.click(mouse, relays),
        }
    }

    fn click(&mut self, mouse: Mouse, relays: &[RelayView]) {
        let Some((rows, first)) = self.table.get() else {
            return;
        };
        let (column, row) = mouse.host_cell();
        let on_row = rows.contains(Position::new(column, row));
        if mouse.gesture() == Gesture::Click && on_row {
            self.highlight(relays, first + usize::from(row - rows.y));
        }
    }

    fn highlight(&mut self, relays: &[RelayView], index: usize) {
        if let Some(relay) = relays.get(index) {
            self.highlighted = Some(relay.relay);
            self.bar.get_mut().chosen(relay.relay);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    /// LNK-02 (pure supplement): more relays than fit scroll, the box no
    /// taller than the host less 4; Up, Down, PageUp, PageDown, Home and
    /// End move the highlight without wrapping, kept in view; names are
    /// cut with `…`. The table's scroll bar (#1497) shows which rows those
    /// are, its thumb's ends at eighths of a cell.
    #[test]
    fn lnk_02_the_table_scrolls_to_keep_the_highlight_in_view() {
        let mut dialog = opened();
        let listed: Vec<_> = (1..=20)
            .map(|byte| relay(byte, &format!("relay-{byte:02}-with-a-long-name"), DIALLED))
            .collect();
        let highlighted = |dialog: &LinksDialog| {
            let (lines, reversed) = rendered(dialog, &listed, 100, 20);
            let rows = inside(&lines)
                .iter()
                .filter(|line| line.starts_with("relay-"))
                .count();
            assert_eq!(lines.iter().filter(|line| !line.is_empty()).count(), 16);
            assert_eq!(rows, 9, "the rows that fit");
            // The row's cells, without the reversed end of the bar's thumb.
            let row = reversed.trim_matches(|end| " ▁▂▃▄▅▆▇".contains(end));
            row.split(' ').next().unwrap().to_owned()
        };
        // The bar is inside the line's right side, beside the nine rows.
        let bar = |dialog: &LinksDialog| {
            let buffer = painted(dialog, &listed, 100, 20).0;
            let beside = |y| crate::scroll_bar::drawn(&buffer, 94, y..y + 1);
            assert_eq!([beside(3), beside(13)], [" ", " "]);
            crate::scroll_bar::drawn(&buffer, 94, 4..13)
        };
        assert_eq!(highlighted(&dialog), "relay-01-with-a-lon…");
        assert_eq!(bar(&dialog), "████     ");
        let moves = [
            (vec![UP], "relay-01", "████     "),
            (vec![DOWN, DOWN], "relay-03", "████     "),
            (vec![key(b"\x1b[6~")], "relay-12", " ▅███▅~   "),
            (vec![END, DOWN], "relay-20", "     ████"),
            (vec![key(b"\x1b[5~")], "relay-11", "▁███▁~    "),
            (vec![HOME], "relay-01", "████     "),
        ];
        for (keys, wanted, thumb) in moves {
            inputs(&mut dialog, &keys, &listed);
            assert!(highlighted(&dialog).starts_with(wanted), "{wanted}");
            assert_eq!(bar(&dialog), thumb, "{wanted}");
        }
    }

    /// LNK-02 (pure supplement): a page is at least a row, before the first
    /// frame and on a host with no room for one.
    #[test]
    fn lnk_02_a_page_is_at_least_a_row() {
        let mut dialog = opened();
        let listed = relays();
        let page = key(b"\x1b[6~");
        dialog.input(&page, &listed);
        assert_eq!(dialog.highlighted, Some(listed[1].relay));
        rendered(&dialog, &listed, 100, 3);
        assert_eq!(dialog.table.get().unwrap().0.height, 0);
        dialog.input(&page, &listed);
        assert_eq!(dialog.relay(&listed).unwrap().relay, listed[2].relay);
    }

    /// LNK-06 (pure supplement): a click on a relay's row highlights it;
    /// a click elsewhere, a release, or a click with a form open does
    /// nothing.
    #[test]
    fn lnk_06_a_click_on_a_row_highlights_it() {
        let mut dialog = opened();
        let listed = relays();
        let click = |code: u8, column: u16, row: u16, released: bool| {
            Routed::Mouse(Mouse {
                code: code.into(),
                column: column + 1,
                row: row + 1,
                released,
            })
        };
        let relay = |dialog: &LinksDialog| dialog.relay(&listed).unwrap().relay;
        rendered(&dialog, &listed, 100, 20);
        for nothing in [
            click(0, 50, 6, false),
            click(0, 50, 10, false),
            click(0, 4, 8, false),
            click(0, 95, 8, false),
            click(0, 50, 8, true),
        ] {
            assert_eq!(dialog.input(&nothing, &listed), None);
            assert_eq!(relay(&dialog), listed[0].relay);
        }
        dialog.input(&click(0, 94, 8, false), &listed);
        assert_eq!(relay(&dialog), listed[1].relay);
        dialog.input(&click(0, 5, 9, false), &listed);
        assert_eq!(relay(&dialog), listed[2].relay);
        dialog.edit(&listed[2]);
        rendered(&dialog, &listed, 100, 20);
        dialog.input(&click(0, 50, 7, false), &listed);
        assert_eq!(relay(&dialog), listed[2].relay, "a form is open");
    }

    /// LNK-06 (pure supplement, #1488): each wheel notch over the dialog
    /// moves the highlight one relay, stopping at the ends and asking for
    /// nothing, and the buttons follow it; with a form open or over the
    /// Forget confirmation it does nothing, and with no relay there is
    /// nothing to move.
    #[test]
    fn lnk_06_the_wheel_moves_the_highlight_only_on_the_table() {
        let mut dialog = opened();
        let listed = relays();
        let wheel = |code: u16| {
            Routed::Mouse(Mouse {
                code,
                column: 51,
                row: 7,
                released: false,
            })
        };
        let (up, down) = (wheel(64), wheel(65));
        let turned = |dialog: &mut LinksDialog, notch: &Routed| {
            assert_eq!(dialog.input(notch, &listed), None);
            dialog.relay(&listed).unwrap().relay
        };
        rendered(&dialog, &listed, 100, 20);
        for (notch, wanted) in [(&up, 0), (&down, 1), (&down, 2), (&down, 2), (&up, 1)] {
            assert_eq!(turned(&mut dialog, notch), listed[wanted].relay);
        }
        let (lines, _) = rendered(&dialog, &listed, 100, 20);
        assert!(lines.join("\n").contains("R Reconnect"), "{lines:#?}");
        dialog.edit(&listed[1]);
        assert_eq!(turned(&mut dialog, &down), listed[1].relay, "a form");
        dialog.input(&ESCAPE, &listed);
        dialog.forget(&listed[1]);
        assert_eq!(turned(&mut dialog, &down), listed[1].relay, "asking");
        assert!(dialog.form.is_some());

        let mut dialog = opened();
        rendered(&dialog, &[], 100, 20);
        assert_eq!(dialog.input(&down, &[]), None);
        assert!(dialog.relay(&[]).is_none());
    }
}
