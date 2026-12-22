//! The links dialog's table (#863, links-dialog.md): its keys move the
//! highlight by rows and by pages without wrapping, keeping it in view,
//! Escape closes the dialog, and a click on a relay's row highlights it.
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
    /// A key on the table: the highlight moves, and Escape closes.
    pub(super) fn table_key(&mut self, press: Press<'_>, relays: &[RelayView]) {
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
        let to = self.index(relays).saturating_add_signed(by);
        self.highlight(relays, to.min(relays.len().saturating_sub(1)));
    }

    /// A click on a relay's row highlights it; any other report does
    /// nothing.
    pub(super) fn click(&mut self, mouse: Mouse, relays: &[RelayView]) {
        let Some((rows, first)) = self.table.get().filter(|_| self.form.is_none()) else {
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
    /// cut with `…`.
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
            reversed.trim().split(' ').next().unwrap().to_owned()
        };
        assert_eq!(highlighted(&dialog), "relay-01-with-a-lon…");
        let moves = [
            (vec![UP], "relay-01"),
            (vec![DOWN, DOWN], "relay-03"),
            (vec![key(b"\x1b[6~")], "relay-12"),
            (vec![END, DOWN], "relay-20"),
            (vec![key(b"\x1b[5~")], "relay-11"),
            (vec![HOME], "relay-01"),
        ];
        for (keys, wanted) in moves {
            inputs(&mut dialog, &keys, &listed);
            assert!(highlighted(&dialog).starts_with(wanted), "{wanted}");
        }
    }

    /// LNK-06 (pure supplement): a click on a relay's row highlights it;
    /// a click elsewhere, a release, the wheel, or a click with a form
    /// open does nothing.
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
            click(64, 50, 8, false),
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
}
