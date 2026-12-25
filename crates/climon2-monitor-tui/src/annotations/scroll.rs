//! Which of the wrapped note's rows are in view (annotations.md, "The
//! mouse"; #1496): those round the cursor while the note is edited, or those
//! the wheel brought there, which moves neither the cursor nor the keys.
//! Pure.
use super::{Editor, wrap};
use climon2_monitor::annotations::Annotations;

impl Editor {
    /// The wheel over the note moves it `rows` down, or up for a negative
    /// count, as far as its last row at the field's end or its first at the
    /// top. It stays there until a key acts on it.
    pub(crate) fn wheel(&mut self, rows: isize, values: &Annotations) {
        let total = wrap::rows(self.note_text(values).0, self.note_width.get()).len();
        self.wheeled = true;
        let top = self.note_top.get().saturating_add_signed(rows);
        self.note_top.set(self.within(top, total));
    }

    /// The first row in view of the note's `total`: it follows the cursor's
    /// `row`, if any, unless the wheel moved it since the last key.
    pub(super) fn scrolled(&self, row: Option<usize>, total: usize) -> usize {
        let top = self.note_top.get();
        let kept = |row: usize| {
            top.min(row)
                .max((row + 1).saturating_sub(self.note_rows.get()))
        };
        let top = row.filter(|_| !self.wheeled).map_or(top, kept);
        self.note_top.set(self.within(top, total));
        self.note_top.get()
    }

    /// `top`, or the last first row that leaves the field no empty rows
    /// under the note's `total`.
    fn within(&self, top: usize, total: usize) -> usize {
        top.min(total.saturating_sub(self.note_rows.get()))
    }

    /// The note is in view from its first row, or round its cursor.
    pub(super) fn unscroll(&mut self) {
        self.note_top.set(0);
        self.wheeled = false;
    }
}

#[cfg(test)]
impl Editor {
    /// The first of the note's rows as last drawn.
    pub(crate) fn top(&self) -> usize {
        self.note_top.get()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Leave, Part, Press, Step,
        tests::{draft, id, key, typed, values},
    };
    use super::*;
    use climon2_monitor::SessionAt;

    /// Six lines in a field that shows four.
    fn six() -> Annotations {
        values("api", None, "1\n2\n3\n4\n5\n6")
    }

    /// `editor` as last drawn on four rows, and its first row in view.
    fn drawn(editor: &Editor, values: &Annotations) -> usize {
        editor.note_rows.set(4);
        editor.note_width.set(9);
        let (text, focused) = editor.note_text(values);
        let rows = wrap::rows(text, 9);
        editor.scrolled(focused.map(|note| note.place(&rows).0), rows.len())
    }

    /// ANN-04 (pure supplement, #1496): the wheel moves the note a row a
    /// notch, no further than its first and last rows however many notches
    /// come at once, with and without the keys, which it neither takes nor
    /// gives; the cursor stays where it is, and the next key in the note
    /// brings it back into view. Focused again, or on another session, the
    /// note starts afresh.
    #[test]
    fn ann_04_the_wheel_scrolls_the_note_and_moves_no_cursor() {
        let stored = six();
        let mut editor = Editor::open(id(), Part::Note, &stored);
        assert_eq!(drawn(&editor, &stored), 2, "round the cursor");
        for (rows, top) in [(-1, 1), (-1, 0), (-1, 0), (1, 1), (1, 2), (1, 2)] {
            editor.wheel(rows, &stored);
            assert_eq!(drawn(&editor, &stored), top);
        }
        for _ in 0..9 {
            editor.wheel(1, &stored);
        }
        editor.wheel(-1, &stored);
        assert_eq!(drawn(&editor, &stored), 1, "none is owed past the end");
        editor.wheel(-1, &stored);
        assert_eq!(editor.focused(), Some(Part::Note));
        typed(&mut editor, "!", &stored);
        assert_eq!(draft(&editor), "1\n2\n3\n4\n5\n6!");
        assert_eq!(drawn(&editor, &stored), 2, "the cursor again");
        editor.wheel(-2, &stored);
        editor.revert(&stored, true);
        assert_eq!(drawn(&editor, &stored), 2);

        let mut editor = Editor::open(id(), Part::Name, &stored);
        assert_eq!(drawn(&editor, &stored), 0);
        editor.wheel(1, &stored);
        assert_eq!(drawn(&editor, &stored), 1);
        assert_eq!(editor.focused(), Some(Part::Name));
        assert_eq!(key(&mut editor, Press::Tab, &stored), Step::default());
        assert_eq!(drawn(&editor, &stored), 0);
        editor.wheel(1, &stored);
        key(&mut editor, Press::Tab, &stored);
        assert_eq!(drawn(&editor, &stored), 2, "the note's cursor");
        key(&mut editor, Press::BackTab, &stored);
        editor.wheel(1, &stored);
        editor.release(Leave::Session, &stored, true);
        assert_eq!(drawn(&editor, &stored), 0);
        editor.wheel(1, &stored);
        assert_eq!((editor.focused(), drawn(&editor, &stored)), (None, 1));
        editor.follow(&id());
        assert_eq!(drawn(&editor, &stored), 1, "the same session");
        let short = values("api", None, "1\n2\n3\n4");
        assert_eq!(drawn(&editor, &short), 0, "no empty rows under it");
        drawn(&editor, &stored);
        editor.wheel(1, &stored);
        let other = "00000000-0000-4000-8000-0000000000e2".parse().unwrap();
        editor.follow(&SessionAt::local(other));
        assert_eq!(drawn(&editor, &stored), 0);
    }

    /// ANN-04 (pure supplement, #1496): the wheel changes neither the
    /// message nor that the keys wait to leave.
    #[test]
    fn ann_04_the_wheel_keeps_the_message_and_the_keys_leaving() {
        let stored = six();
        let mut editor = Editor::open(id(), Part::Note, &stored);
        drawn(&editor, &stored);
        typed(&mut editor, "!", &stored);
        let step = editor.release(Leave::Session, &stored, true);
        editor.wheel(-1, &stored);
        let change = &step.saves[0];
        let failing = Err("refused".to_owned());
        assert_eq!(editor.saved(change, failing, &stored), Step::default());
        editor.wheel(-1, &stored);
        assert_eq!(editor.message(), Some("Note not saved: refused"));
        let again = editor.release(Leave::Session, &stored, true).saves;
        editor.wheel(-1, &stored);
        let step = editor.saved(&again[0], Ok(()), &values("api", None, "1!"));
        assert_eq!(step.leave, Some(Leave::Session));
    }
}
