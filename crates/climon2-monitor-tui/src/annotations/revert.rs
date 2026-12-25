//! What the focused field goes back to (annotations.md, "Layout" and
//! "Saving"; #1496): Revert field and its cue, another monitor's change,
//! which replaces the field's value at once, and the colour the picker
//! previews. Pure.
use super::{Annotations, Color, Draft, Editor, Fields, Part, Step, Text};

impl Editor {
    /// Revert field: the focused field's value from when it was focused,
    /// or the one another monitor gave it since, which for the colour is a
    /// choice like any other. A failed save's draft is pending no longer.
    /// Any message goes first, as for a key; once the keys are to leave it
    /// does nothing.
    pub(crate) fn revert(&mut self, values: &Annotations, writable: bool) -> Step {
        self.message = None;
        if !self.reverts(values, writable) {
            return Step::default();
        }
        self.failed = None;
        if self.focus == Part::Colour {
            return Step::saving(self.choose(self.revert.color, values));
        }
        self.draft = Some(Draft::of(self.focus, &self.revert));
        self.wheeled = false;
        Step::default()
    }

    /// Whether Revert field would change the focused field, which its cue
    /// says: it differs from the value it goes back to, and can be edited.
    pub(crate) fn reverts(&self, values: &Annotations, writable: bool) -> bool {
        writable && self.leaving.is_none() && self.changed(values)
    }

    /// Whether the focused field differs from the value Revert field
    /// restores.
    fn changed(&self, values: &Annotations) -> bool {
        let picked = self.choice(values) != self.revert.color;
        let before = Draft::of(self.focus, &self.revert);
        self.draft.as_ref().is_some_and(|draft| match draft {
            Draft::Colour => picked,
            text => !text.same(&before),
        })
    }

    /// The colour that previews on the session while the picker has the
    /// keys: the one it is on.
    pub(crate) fn preview(&self, values: &Annotations) -> Option<Option<Color>> {
        let picking = self.focused() == Some(Part::Colour);
        picking.then(|| self.choice(values))
    }

    /// Another monitor changed `fields`, now `values`: they show at once,
    /// also over a save of this editor's not yet answered, and a colour
    /// waiting for its turn is dropped. The focused field takes the new
    /// value, its draft dropped with no message.
    pub(crate) fn elsewhere(&mut self, fields: Fields, values: &Annotations) {
        let changed = |part: Part| part.among(fields);
        for saving in &mut self.saving {
            saving.overtaken |= changed(saving.part);
        }
        self.waiting.take_if(|_| fields.color);
        if changed(self.focus) {
            self.replaced(values);
            if self.failed.take().is_some() {
                self.message = None;
            }
        }
    }

    /// A save was stored: a focused field the user has not changed since
    /// shows what is stored now, which can be its own save over another
    /// monitor's change.
    pub(super) fn settled(&mut self, values: &Annotations) {
        if !self.changed(values) {
            self.replaced(values);
        }
    }

    /// The focused field is its value in `values`, which Revert field
    /// restores from now on, its cursor where it was.
    fn replaced(&mut self, values: &Annotations) {
        self.revert = self.shown(values);
        let new = Draft::of(self.focus, &self.revert);
        if let Some(draft) = &mut self.draft {
            draft.replace(new);
        }
    }
}

impl Draft {
    /// Becomes `new`, a draft of the same field, its cursor kept.
    fn replace(&mut self, new: Self) {
        if let (Self::Name(text) | Self::Note(text), Self::Name(new) | Self::Note(new)) =
            (self, new)
        {
            text.replace(new);
        }
    }
}

impl Text {
    /// Becomes `new`, its cursor after as many characters as before, or at
    /// the end of a text with fewer.
    fn replace(&mut self, new: Self) {
        let before = self.before();
        *self = new;
        self.go(before);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Change, Leave, Press,
        tests::{CLOSED, draft, id, key, rename, saves, typed, values},
    };
    use super::*;

    const NAME: Fields = Fields {
        name: true,
        color: false,
        note: false,
    };
    const COLOUR: Fields = Fields {
        name: false,
        color: true,
        note: false,
    };
    const NOTE: Fields = Fields {
        name: false,
        color: false,
        note: true,
    };

    fn paint(colour: Color) -> Change {
        Change::new(None, Some(Some(colour)), None).unwrap()
    }

    /// ANN-02 and ANN-04 (pure supplement, #1496): the Revert cue is for a
    /// focused field that differs from its value when focused: not at first,
    /// nor once reverted or typed back, nor read-only, nor without the keys,
    /// nor while they wait to leave, when Revert field does nothing either.
    #[test]
    fn ann_04_the_cue_shows_only_while_there_is_something_to_revert() {
        let stored = values("api", Some(Color::Red), "n");
        for (part, press, back) in [
            (Part::Name, Press::Typed(b"x"), Press::Back),
            (Part::Colour, Press::Right, Press::Left),
            (Part::Note, Press::Enter, Press::Back),
        ] {
            let mut editor = Editor::open(id(), part, &stored);
            assert!(!editor.reverts(&stored, true), "{part:?}");
            key(&mut editor, press, &stored);
            assert!(editor.reverts(&stored, true), "{part:?}");
            assert!(!editor.reverts(&stored, false), "read-only");
            key(&mut editor, back, &stored);
            assert!(!editor.reverts(&stored, true), "{part:?}");
            key(&mut editor, press, &stored);
            editor.revert(&stored, true);
            assert!(!editor.reverts(&stored, true), "{part:?}");
        }
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        assert_eq!(editor.revert(&stored, false), Step::default());
        assert_eq!(draft(&editor), "apix", "read-only");
        editor.release(Leave::Session, &stored, true);
        assert!(!editor.reverts(&stored, true), "the keys are to leave");
        editor.revert(&stored, true);
        assert_eq!(draft(&editor), "apix");
        editor.saved(&rename(Some("apix")), Ok(()), &stored);
        assert_eq!(editor.focused(), None);
        assert!(!editor.reverts(&stored, true), "without the keys");
        assert_eq!(editor.revert(&stored, true), Step::default());
        assert_eq!(editor.focused(), None, "it takes no keys");
    }

    /// ANN-04 and ANN-06 (pure supplement, #1496): Revert field after a
    /// failed save restores the value stored and ends its pending draft, so
    /// that one Escape closes the editor; it clears a message with nothing
    /// to revert too.
    #[test]
    fn ann_06_revert_ends_a_failed_saves_draft() {
        let stored = values("api", Some(Color::Red), "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        key(&mut editor, Press::Tab, &stored);
        let refused = || Err("refused".to_owned());
        editor.saved(&rename(Some("apix")), refused(), &stored);
        assert!(editor.failed() && editor.message().is_some());
        editor.revert(&stored, true);
        assert_eq!(draft(&editor), "api");
        assert_eq!((editor.failed(), editor.message()), (false, None));
        assert_eq!(key(&mut editor, Press::Escape, &stored), CLOSED);
        let mut editor = Editor::open(id(), Part::Colour, &stored);
        key(&mut editor, Press::Right, &stored);
        editor.saved(&paint(Color::Green), refused(), &stored);
        assert!(editor.message().is_some());
        assert_eq!(editor.revert(&stored, true), Step::default());
        assert_eq!(editor.message(), None);
    }

    /// ANN-07 (pure supplement, #1496): another monitor's change to the
    /// name or note being edited replaces the draft with no message, the
    /// cursor after as many characters as before, or at the end of a
    /// shorter value; leaving then sends nothing, a later change is saved,
    /// and Revert field restores the new value. A change to another field
    /// leaves the draft alone.
    #[test]
    fn ann_07_a_change_elsewhere_replaces_the_draft() {
        let stored = values("api", None, "note");
        for (part, fields, other) in [(Part::Name, NAME, NOTE), (Part::Note, NOTE, NAME)] {
            let with = |text: &str| match part {
                Part::Name => values(text, None, "note"),
                _ => values("api", None, text),
            };
            let mut editor = Editor::open(id(), part, &with("étés"));
            typed(&mut editor, "x", &stored);
            for _ in 0..3 {
                key(&mut editor, Press::Left, &stored);
            }
            editor.elsewhere(other, &stored);
            assert_eq!(draft(&editor), "étésx");
            let theirs = with("界界界界");
            editor.elsewhere(fields, &theirs);
            assert_eq!(draft(&editor), "界".repeat(4));
            assert_eq!(editor.message(), None);
            assert!(!editor.reverts(&theirs, true), "nothing to revert");
            typed(&mut editor, "|", &theirs);
            assert_eq!(draft(&editor), "界界|界界");
            assert!(editor.reverts(&theirs, true));
            editor.revert(&theirs, true);
            assert_eq!(draft(&editor), "界".repeat(4));
            let short = with("ab");
            editor.elsewhere(fields, &short);
            typed(&mut editor, "|", &short);
            assert_eq!(draft(&editor), "ab|");
            assert_eq!(key(&mut editor, Press::Tab, &short).saves.len(), 1);

            let mut editor = Editor::open(id(), part, &stored);
            typed(&mut editor, "x", &stored);
            editor.elsewhere(fields, &theirs);
            let step = editor.key(Press::Escape, &theirs, true);
            assert_eq!(step, CLOSED, "nothing to save");
        }
    }

    /// ANN-06 and ANN-07 (pure supplement, #1496): a failed save's draft is
    /// dropped too, with its message, and one Escape then closes the
    /// editor; a change to another field keeps both.
    #[test]
    fn ann_07_a_change_elsewhere_drops_a_failed_saves_draft() {
        let stored = values("api", None, "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        key(&mut editor, Press::Tab, &stored);
        editor.saved(&rename(Some("apix")), Err("refused".to_owned()), &stored);
        editor.elsewhere(NOTE, &values("api", None, "theirs"));
        assert_eq!(editor.message(), Some("Name not saved: refused"));
        assert!(editor.failed());
        let theirs = values("web", None, "theirs");
        editor.elsewhere(NAME, &theirs);
        assert_eq!((editor.failed(), editor.message()), (false, None));
        assert_eq!(draft(&editor), "web");
        assert_eq!(key(&mut editor, Press::Escape, &theirs), CLOSED);
    }

    /// ANN-07 (pure supplement, #1496): another monitor's change shows over
    /// this editor's own save not yet answered, on a field focused or not.
    /// Once that save is stored, over the change, an unchanged field shows
    /// it and leaving sends nothing, while text typed meanwhile stays and is
    /// saved.
    #[test]
    fn ann_07_a_change_elsewhere_shows_over_a_save_not_yet_answered() {
        let stored = values("api", None, "n");
        let ours = rename(Some("ours"));
        let theirs = values("theirs", None, "n");
        let then = values("ours", None, "n");
        let saving = |back: bool| {
            let mut editor = Editor::open(id(), Part::Name, &stored);
            for _ in 0..3 {
                key(&mut editor, Press::Back, &stored);
            }
            typed(&mut editor, "ours", &stored);
            key(&mut editor, Press::Tab, &stored);
            if back {
                key(&mut editor, Press::BackTab, &stored);
                assert_eq!(draft(&editor), "ours");
            }
            editor.elsewhere(NAME, &theirs);
            // A second change of theirs keeps it so.
            editor.elsewhere(NAME, &theirs);
            editor
        };
        // A change to another field leaves the save showing.
        let mut editor = saving(true);
        editor.saved(&ours, Ok(()), &then);
        typed(&mut editor, "x", &then);
        key(&mut editor, Press::Tab, &then);
        editor.elsewhere(NOTE, &values("ours", None, "theirs"));
        key(&mut editor, Press::BackTab, &then);
        assert_eq!(draft(&editor), "oursx");
        let mut editor = saving(false);
        key(&mut editor, Press::BackTab, &theirs);
        assert_eq!(draft(&editor), "theirs");
        for untouched in [saving(true), editor] {
            let mut editor = untouched;
            assert_eq!(draft(&editor), "theirs");
            assert!(!editor.edited(&then), "stored, its answer to come");
            assert_eq!(editor.saved(&ours, Ok(()), &then), Step::default());
            assert_eq!(draft(&editor), "ours");
            assert!(!editor.reverts(&then, true));
            assert_eq!(key(&mut editor, Press::Escape, &then), CLOSED);
        }
        let mut editor = saving(true);
        typed(&mut editor, "!", &theirs);
        editor.saved(&ours, Ok(()), &then);
        assert_eq!(draft(&editor), "thei!rs", "the cursor kept its place");
        let step = key(&mut editor, Press::Tab, &then);
        assert_eq!(step, saves(Some(rename(Some("thei!rs")))));
    }

    /// ANN-03 and ANN-07 (pure supplement, #1496): a colour changed
    /// elsewhere moves the picker at once, over a colour being saved, and
    /// drops the one waiting, so that the answer sends nothing more; it
    /// leaves a waiting colour alone when it is of another field.
    #[test]
    fn ann_03_a_colour_changed_elsewhere_drops_a_waiting_choice() {
        let stored = values("", None, "");
        let held = || {
            let mut editor = Editor::open(id(), Part::Colour, &stored);
            key(&mut editor, Press::Right, &stored);
            key(&mut editor, Press::Right, &stored);
            assert_eq!(editor.preview(&stored), Some(Some(Color::Red)));
            editor
        };
        let mut editor = held();
        let cyan = values("", Some(Color::Cyan), "");
        editor.elsewhere(COLOUR, &cyan);
        assert_eq!(editor.preview(&cyan), Some(Some(Color::Cyan)));
        assert_eq!(editor.message(), None);
        assert!(!editor.reverts(&cyan, true));
        let step = editor.saved(&paint(Color::Black), Ok(()), &cyan);
        assert_eq!(step, Step::default(), "red is dropped");
        let mut editor = held();
        editor.elsewhere(NAME, &values("web", None, ""));
        let black = values("web", Some(Color::Black), "");
        assert_eq!(editor.preview(&stored), Some(Some(Color::Red)));
        let step = editor.saved(&paint(Color::Black), Ok(()), &black);
        assert_eq!(step, saves(Some(paint(Color::Red))));
    }

    /// ANN-03 (pure supplement, #1496): the picker previews the colour it is
    /// on only while it has the keys, before any answer; a failed save
    /// takes the preview back to the colour stored.
    #[test]
    fn ann_03_the_colour_being_picked_previews_while_the_picker_has_the_keys() {
        let stored = values("api", Some(Color::Cyan), "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        assert_eq!(editor.preview(&stored), None);
        key(&mut editor, Press::Tab, &stored);
        assert_eq!(editor.preview(&stored), Some(Some(Color::Cyan)));
        key(&mut editor, Press::Right, &stored);
        assert_eq!(editor.preview(&stored), Some(Some(Color::White)));
        // Drawn with the preview for the stored colour, it is the same.
        let previewed = values("api", Some(Color::White), "n");
        assert_eq!(editor.preview(&previewed), Some(Some(Color::White)));
        key(&mut editor, Press::Right, &stored);
        assert_eq!(editor.preview(&stored), Some(None), "none is a choice");
        editor.saved(&paint(Color::White), Err("refused".to_owned()), &stored);
        assert_eq!(editor.preview(&stored), Some(Some(Color::Cyan)));
        key(&mut editor, Press::Right, &stored);
        key(&mut editor, Press::Tab, &stored);
        assert_eq!(editor.preview(&stored), None, "the note has the keys");
        key(&mut editor, Press::BackTab, &stored);
        editor.saved(&paint(Color::White), Ok(()), &previewed);
        editor.release(Leave::Session, &previewed, true);
        assert_eq!(editor.preview(&previewed), None, "without the keys");
    }
}
