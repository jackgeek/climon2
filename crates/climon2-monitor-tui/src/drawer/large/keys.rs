//! The large sessions drawer's keys and pastes (#858; sessions-drawer.md,
//! "Keys" and "Search"): typing, pastes, Backspace, Left, Right, Home and
//! End edit the search; Up, Down, PageUp and PageDown move the highlight
//! among the rows it matches without wrapping; Enter switches, Escape
//! closes and Delete asks for the confirmation. Pure.
use super::*;

impl Large {
    pub(super) fn key(&mut self, key: &Key, rows: &[View], place: Place) -> Said {
        self.refused = false;
        let pressed = Pressed { rows, place };
        match key {
            Key::Escape => Said::Closed,
            Key::Cursor(last) => {
                found(&CURSORS, last).map_or(Said::Nothing, |run| run(self, pressed))
            }
            Key::Bytes(bytes) => self.bytes(bytes, pressed),
            Key::Keypad(_) => Said::Nothing,
        }
    }

    /// A key sent as `bytes`: one the table names, or one typed byte for
    /// the search.
    fn bytes(&mut self, bytes: &[u8], pressed: Pressed) -> Said {
        if let Some(run) = found(&BYTES, &bytes) {
            return run(self, pressed);
        }
        if let [byte] = bytes {
            let edit = self.search.typed(*byte);
            self.edited(edit, pressed.rows, pressed.place);
        }
        Said::Nothing
    }

    /// A bracketed paste fills the search as one line once it ends.
    pub(super) fn paste(&mut self, pasted: &Pasted, rows: &[View], place: Place) -> Said {
        if pasted.begin != Begin::Continued {
            self.search.paste_start();
        }
        self.search.paste_data(&pasted.bytes);
        if pasted.ends {
            self.refused = false;
            let edit = self.search.paste_end();
            self.edited(edit, rows, place);
        }
        Said::Nothing
    }

    /// Enter switches to the highlighted row; with none, nothing happens.
    fn enter(&mut self, rows: &[View]) -> Said {
        self.highlighted(rows).map_or(Said::Nothing, Said::Switch)
    }

    /// Edits the search with `edit`.
    fn edit(&mut self, edit: fn(&mut Search) -> Edit, pressed: Pressed) -> Said {
        let edit = edit(&mut self.search);
        self.edited(edit, pressed.rows, pressed.place);
        Said::Nothing
    }

    /// A changed search keeps a highlight that still matches, otherwise
    /// highlights the first match, and scrolls back to the start; a
    /// refused edit shows why.
    fn edited(&mut self, edit: Edit, rows: &[View], place: Place) {
        match edit {
            Edit::Changed => {
                let matching = self.matching(rows);
                let index = self.index(&matching).unwrap_or(0);
                self.highlight = matching.get(index).map(|row| row.id.clone());
                self.cleared = false;
                self.top = 0;
                self.reveal(rows, place);
            }
            Edit::Refused => self.refused = true,
            Edit::Unchanged => {}
        }
    }

    /// Moves the highlight `by` rows among the matching ones, stopping at
    /// either end, and keeps it in view; with nothing highlighted,
    /// highlights the first match.
    pub(super) fn navigate(&mut self, pressed: Pressed, by: isize) -> Said {
        let matching = self.matching(pressed.rows);
        let Some(last) = matching.len().checked_sub(1) else {
            return Said::Nothing;
        };
        let target = self
            .index(&matching)
            .map_or(0, |index| index.saturating_add_signed(by).min(last));
        self.highlight = Some(matching[target].id.clone());
        self.reveal(pressed.rows, pressed.place);
        Said::Nothing
    }

    /// PageUp and PageDown move `pages` pages.
    fn page(&mut self, pressed: Pressed, pages: isize) -> Said {
        let page = isize::try_from(self.visible(pressed.place)).unwrap_or(isize::MAX);
        self.navigate(pressed, pages.saturating_mul(page))
    }
}

/// What a key, or a wheel notch, acts on.
#[derive(Clone, Copy)]
pub(super) struct Pressed<'a> {
    pub(super) rows: &'a [View],
    pub(super) place: Place,
}

/// What a key does to the large drawer.
type Action = fn(&mut Large, Pressed) -> Said;

/// The arrows, Home and End as cursor keys, by their final byte.
const CURSORS: [(u8, Action); 6] = [
    (b'A', |large, pressed| large.navigate(pressed, -1)),
    (b'B', |large, pressed| large.navigate(pressed, 1)),
    (b'C', |large, pressed| large.edit(Search::right, pressed)),
    (b'D', |large, pressed| large.edit(Search::left, pressed)),
    (b'H', |large, pressed| large.edit(Search::home, pressed)),
    (b'F', |large, pressed| large.edit(Search::end, pressed)),
];

/// The other keys it acts on, by their bytes: Enter, Backspace (DEL or
/// BS), PageUp, PageDown, Home and End in their `CSI ~` forms, and Delete.
const BYTES: [(&[u8], Action); 8] = [
    (b"\r", |large, pressed| large.enter(pressed.rows)),
    (b"\x7f", |large, pressed| {
        large.edit(Search::backspace, pressed)
    }),
    (b"\x08", |large, pressed| {
        large.edit(Search::backspace, pressed)
    }),
    (b"\x1b[5~", |large, pressed| large.page(pressed, -1)),
    (b"\x1b[6~", |large, pressed| large.page(pressed, 1)),
    (b"\x1b[1~", |large, pressed| {
        large.edit(Search::home, pressed)
    }),
    (b"\x1b[4~", |large, pressed| {
        large.edit(Search::end, pressed)
    }),
    (b"\x1b[3~", |_, _| Said::Delete),
];

/// The action `table` gives `key`, if any.
fn found<K: PartialEq>(table: &[(K, Action)], key: &K) -> Option<Action> {
    table
        .iter()
        .find(|(listed, _)| listed == key)
        .map(|&(_, action)| action)
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    /// DRW-03 (pure supplement, large layout): it opens on the selected
    /// session's row, or the first; Up, Down, PageUp and PageDown move the
    /// highlight without wrapping and never switch; Tab and a keypad key
    /// do nothing; Delete asks for the confirmation; Enter switches to the
    /// highlighted row and Escape closes.
    #[test]
    fn keys_move_the_highlight_and_enter_switches_and_escape_closes() {
        let rows = letters(7);
        let mut large = opened(&rows, Some(2));
        assert_eq!(large.highlighted(&rows), Some(id(2)));
        assert_eq!(opened(&rows, None).highlighted(&rows), Some(id(0)));
        let moves = [
            (cursor(b'A'), 1),
            (cursor(b'A'), 0),
            (cursor(b'A'), 0),
            (bytes(b"\x1b[6~"), 3),
            (bytes(b"\x1b[6~"), 6),
            (cursor(b'B'), 6),
            (bytes(b"\x1b[5~"), 3),
            (bytes(b"\t"), 3),
            (Routed::Key(Key::Keypad(b'p')), 3),
        ];
        for (pressed, at) in moves {
            assert_eq!(large.input(&pressed, &rows, PLACE), Said::Nothing);
            assert_eq!(large.highlighted(&rows), Some(id(at)), "{pressed:?}");
        }
        assert_eq!(large.input(&bytes(b"\x1b[3~"), &rows, PLACE), Said::Delete);
        assert_eq!(
            large.input(&bytes(b"\r"), &rows, PLACE),
            Said::Switch(id(3))
        );
        let focus = Routed::Focus(true);
        assert_eq!(large.input(&focus, &rows, PLACE), Said::Nothing);
        let escape = Routed::Key(Key::Escape);
        assert_eq!(large.input(&escape, &rows, PLACE), Said::Closed);
    }

    /// DRW-03 and DRW-06 (pure supplement, large layout): typed text and
    /// a paste edit the search, which keeps the rows it matches in row
    /// order against `status machine: title`, the highlight staying on a
    /// row that still matches and otherwise taking the first match;
    /// Backspace, Left, Right, Home and End edit it; with no match, Enter
    /// does nothing.
    #[test]
    fn the_search_filters_the_rows_in_order() {
        let rows = rows(&[
            ("Running", Some("laptop"), "Build Replica"),
            ("Idle", Some("local"), "Build"),
            ("Running", Some("laptop"), "notes"),
        ]);
        let mut large = opened(&rows, Some(1));
        typed(&mut large, "laptop", &rows);
        let shown = |large: &Large| -> Vec<_> {
            large
                .matching(&rows)
                .iter()
                .map(|row| row.id.clone())
                .collect()
        };
        assert_eq!(shown(&large), [id(0), id(2)]);
        assert_eq!(large.highlighted(&rows), Some(id(0)), "the first match");
        typed(&mut large, ": n", &rows);
        assert_eq!(shown(&large), [id(2)]);
        assert_eq!(large.search.text(), "laptop: n");
        large.input(&bytes(b"\x7f"), &rows, PLACE);
        large.input(&cursor(b'H'), &rows, PLACE);
        typed(&mut large, "x", &rows);
        assert_eq!(large.search.text(), "xlaptop: ");
        assert!(shown(&large).is_empty());
        assert_eq!(large.highlighted(&rows), None);
        assert_eq!(large.input(&bytes(b"\r"), &rows, PLACE), Said::Nothing);
        for key in [cursor(b'C'), bytes(b"\x08")] {
            large.input(&key, &rows, PLACE);
        }
        large.input(&bytes(b"\x1b[4~"), &rows, PLACE);
        large.input(&cursor(b'D'), &rows, PLACE);
        large.input(&bytes(b"\x1b[1~"), &rows, PLACE);
        large.input(&cursor(b'F'), &rows, PLACE);
        assert_eq!(large.search.text(), "xaptop: ");
        let mut large = opened(&rows, Some(1));
        let paste = Routed::Paste(Pasted {
            begin: Begin::Started,
            bytes: b"idle b".to_vec(),
            ends: true,
        });
        assert_eq!(large.input(&paste, &rows, PLACE), Said::Nothing);
        assert_eq!(shown(&large), [id(1)]);
        assert_eq!(large.highlighted(&rows), Some(id(1)), "kept");
    }

    /// A pasted search ending clears a refusal shown for an earlier edit,
    /// even when the paste itself changes nothing.
    #[test]
    fn an_ended_paste_clears_a_refusal() {
        let rows = letters(1);
        let mut large = Large::new((1, false), &rows, None);
        typed(&mut large, "ab", &rows);
        assert!(large.refused, "past the limit");
        let paste = Routed::Paste(Pasted {
            begin: Begin::Started,
            bytes: Vec::new(),
            ends: true,
        });
        large.input(&paste, &rows, PLACE);
        assert!(!large.refused);
    }
}
