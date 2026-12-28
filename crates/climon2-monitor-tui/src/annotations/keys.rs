//! The annotations editor's hold on the keys (#1495; annotations.md,
//! "Focus"): how a click gives it them, and how they leave it, once every
//! save is answered.
use super::{Editor, Part, Press, Spot, Step};
use climon2_monitor::{SessionAt, annotations::Annotations};

/// Where the keys go when they leave the editor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Leave {
    /// Where they were before it opened: the editor closes.
    Closed,
    /// To the selected session, the editor staying open.
    Session,
    /// To this session, which is switched to, the editor staying open.
    Row(SessionAt),
    /// To the small sessions drawer beside it, the editor staying open.
    Drawer,
}

impl Editor {
    /// The field that has the keys, while the editor holds them.
    pub(crate) fn focused(&self) -> Option<Part> {
        self.draft.as_ref().map(|_| self.focus)
    }

    /// Without the keys, the editor is on the `selected` session.
    pub(crate) fn follow(&mut self, selected: &SessionAt) {
        if self.focused().is_none() && self.id != *selected {
            self.id = selected.clone();
            self.unscroll();
        }
    }

    /// A click on the editor, `at` a spot of it if any: it focuses the
    /// field, chooses the swatch or, on the Revert cue, is Revert field. Off
    /// them it is a click on the field that has the keys, or last had them.
    pub(crate) fn pressed(
        &mut self,
        at: Option<Spot>,
        values: &Annotations,
        writable: bool,
    ) -> Step {
        match at {
            Some(Spot::Revert) => self.revert(values, writable),
            Some(Spot::Swatch(swatch)) => self.swatch(swatch, values, writable),
            Some(Spot::Field(part)) => self.clicked(part, values, writable),
            None => self.clicked(self.focus, values, writable),
        }
    }

    /// Where the keys go now that every save is answered, if they are to
    /// leave: the editor has no draft from then on.
    pub(super) fn left(&mut self) -> Option<Leave> {
        let leave = self.leaving.take_if(|_| self.saving.is_empty())?;
        self.draft = None;
        self.failed = None;
        self.unscroll();
        Some(leave)
    }

    /// Whether the focused field's draft cannot be saved, and so keeps the
    /// keys.
    pub(super) fn stuck(&self, values: &Annotations, writable: bool) -> bool {
        !writable && self.edited(values)
    }

    /// Whether `press` goes past the editor's own stops: `Tab` from its last
    /// field, or `Shift+Tab` from its first.
    pub(crate) fn ends(&self, press: Press<'_>) -> bool {
        let ends = [(Press::Tab, Part::Note), (Press::BackTab, Part::Name)];
        ends.contains(&(press, self.focus))
    }

    /// A key has the keys go to `leave` ([`Editor::release`]); once they are
    /// to leave it does nothing, as any key.
    pub(crate) fn moves_on(&mut self, leave: Leave, values: &Annotations, writable: bool) -> Step {
        if self.leaving.is_some() {
            return Step::default();
        }
        self.release(leave, values, writable)
    }

    /// The keys are to go to `leave`: the focused field is saved, and they
    /// go once every save is answered. A draft that cannot be saved keeps
    /// them, and [`Editor::edited`] has the message row say why.
    pub(crate) fn release(&mut self, leave: Leave, values: &Annotations, writable: bool) -> Step {
        self.message = None;
        if self.stuck(values, writable) {
            return Step::default();
        }
        let saves = Vec::from_iter(self.leave(values, writable));
        self.leaving = Some(leave);
        let leave = self.left();
        Step { saves, leave }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Fields,
        tests::{draft, id, key, rename, saves, typed, values},
    };
    use super::*;
    use climon2_monitor::annotations::{Change, Color};

    /// Whether the note's, the name's or the colour's field has the keys,
    /// and where they go now, after `step`.
    fn after(editor: &Editor, step: &Step) -> (Option<Part>, Option<Leave>) {
        (editor.focused(), step.leave.clone())
    }

    fn other() -> SessionAt {
        SessionAt::local("00000000-0000-4000-8000-0000000000e2".parse().unwrap())
    }

    /// ANN-04 (pure supplement, #1495): with nothing to save the keys leave
    /// at once, and the editor has no focused field and no draft; without
    /// the keys, and only then, it is on the session selected. A click off
    /// the fields gives them back on the field that last had them, and does
    /// nothing while one has them; a click on a field or a swatch gives them
    /// back there, the swatch chosen.
    #[test]
    fn ann_04_the_keys_leave_the_editor_and_come_back() {
        let stored = values("api", None, "n");
        let mut editor = Editor::open(id(), Part::Note, &stored);
        assert_eq!(editor.focused(), Some(Part::Note));
        editor.follow(&other());
        assert_eq!(editor.id(), &id(), "it holds the keys");
        let step = editor.release(Leave::Session, &stored, true);
        assert!(step.saves.is_empty());
        assert_eq!(after(&editor, &step), (None, Some(Leave::Session)));
        assert!(!editor.edited(&values("web", None, "m")), "no draft");
        assert_eq!(typed(&mut editor, "x", &stored), Step::default());
        assert_eq!(editor.finish(&stored, true), []);
        editor.follow(&other());
        assert_eq!(editor.id(), &other());
        let theirs = values("web", None, "theirs");
        assert_eq!(editor.pressed(None, &theirs, true), Step::default());
        assert_eq!(editor.focused(), Some(Part::Note));
        assert_eq!(draft(&editor), "theirs");
        typed(&mut editor, "!", &theirs);
        assert_eq!(editor.pressed(None, &theirs, true), Step::default());
        assert_eq!(draft(&editor), "theirs!", "the note has the keys");

        for (at, part, saves) in [
            (Spot::Field(Part::Name), Part::Name, None),
            (Spot::Field(Part::Colour), Part::Colour, None),
            (Spot::Swatch(2), Part::Colour, Some(Color::Red)),
        ] {
            let mut editor = Editor::open(id(), Part::Note, &stored);
            editor.release(Leave::Session, &stored, true);
            let step = editor.pressed(Some(at), &stored, true);
            assert_eq!(editor.focused(), Some(part));
            let red = saves.map(|red| Change::new(None, Some(Some(red)), None).unwrap());
            assert_eq!(step, Step::saving(red));
        }
    }

    /// ANN-04 (pure supplement, #1496): a click on the Revert cue reverts
    /// the focused field and moves no keys; one that comes once they are to
    /// leave changes nothing and does not keep them.
    #[test]
    fn ann_04_a_click_on_the_cue_reverts_the_field() {
        let stored = values("api", None, "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        let cue = Some(Spot::Revert);
        assert_eq!(editor.pressed(cue, &stored, true), Step::default());
        assert_eq!(draft(&editor), "api");
        assert_eq!(editor.focused(), Some(Part::Name));
        typed(&mut editor, "x", &stored);
        editor.release(Leave::Session, &stored, true);
        assert_eq!(editor.pressed(cue, &stored, true), Step::default());
        assert_eq!(draft(&editor), "apix");
        let step = editor.saved(&rename(Some("apix")), Ok(()), &stored);
        assert_eq!(step.leave, Some(Leave::Session));
    }

    /// ANN-04 and ANN-06 (pure supplement, #1495): the keys leave once the
    /// field's save is answered, for where the last click sent them; until
    /// then no key acts and nothing is sent again. A save that fails keeps
    /// them on the field with its message; so does a click on the editor.
    #[test]
    fn ann_04_the_keys_wait_for_the_save_and_a_failure_keeps_them() {
        let stored = values("api", None, "n");
        let renamed = rename(Some("apix"));
        let leaving = || {
            let mut editor = Editor::open(id(), Part::Name, &stored);
            typed(&mut editor, "x", &stored);
            let step = editor.release(Leave::Session, &stored, true);
            assert_eq!(step, saves(Some(renamed.clone())));
            editor
        };
        let mut editor = leaving();
        for press in [Press::Typed(b"ls"), Press::Enter, Press::Escape] {
            assert_eq!(key(&mut editor, press, &stored), Step::default());
        }
        assert_eq!(editor.revert(&stored, true), Step::default());
        assert_eq!(
            (editor.focus(), draft(&editor).as_str()),
            (Part::Name, "apix")
        );
        let row = Leave::Row(other());
        let again = editor.release(row.clone(), &stored, true);
        assert_eq!(again, Step::default(), "saved once");
        let step = editor.saved(&renamed, Ok(()), &values("apix", None, "n"));
        assert_eq!(after(&editor, &step), (None, Some(row)));

        let mut editor = leaving();
        let step = editor.saved(&renamed, Err("refused".to_owned()), &stored);
        assert_eq!(after(&editor, &step), (Some(Part::Name), None));
        assert_eq!(draft(&editor), "apix");
        assert_eq!(editor.message(), Some("Name not saved: refused"));
        typed(&mut editor, "y", &stored);
        assert_eq!(draft(&editor), "apixy", "keys act again");
        // The draft back at the stored name, there is nothing left to fail.
        for _ in 0..2 {
            key(&mut editor, Press::Back, &stored);
        }
        let step = editor.release(Leave::Session, &stored, true);
        assert_eq!(after(&editor, &step), (None, Some(Leave::Session)));
        assert!(!editor.failed());

        let mut editor = leaving();
        assert_eq!(editor.clicked(Part::Name, &stored, true), Step::default());
        let step = editor.saved(&renamed, Ok(()), &values("apix", None, "n"));
        assert_eq!(after(&editor, &step), (Some(Part::Name), None));
    }

    /// ANN-04 (pure supplement, #1500): `Tab` ends the editor's stops in the
    /// note and `Shift+Tab` in the name, and no other key does.
    #[test]
    fn ann_04_tab_from_the_note_and_shift_tab_from_the_name_end_the_stops() {
        let stored = values("api", None, "n");
        let ends = |press| {
            Part::ALL.map(|part| {
                let editor = Editor::open(id(), part, &stored);
                editor.ends(press)
            })
        };
        assert_eq!(ends(Press::Tab), [false, false, true]);
        assert_eq!(ends(Press::BackTab), [true, false, false]);
        assert_eq!(ends(Press::Enter), [false; 3]);
    }

    /// ANN-04 and KEY-14 (pure supplement, #1500): a key that moves the keys
    /// on to the drawer saves the field, and they go once that is answered;
    /// pressed again meanwhile, or after Escape, it changes nothing. A
    /// failure keeps them.
    #[test]
    fn ann_04_the_keys_go_on_to_the_drawer_once_the_field_is_saved() {
        let stored = values("api", None, "n");
        let renamed = rename(Some("apix"));
        let now = values("apix", None, "n");
        let edited = || {
            let mut editor = Editor::open(id(), Part::Name, &stored);
            typed(&mut editor, "x", &stored);
            editor
        };
        let mut editor = edited();
        let step = editor.moves_on(Leave::Drawer, &stored, true);
        assert_eq!(step, saves(Some(renamed.clone())));
        let again = editor.moves_on(Leave::Session, &stored, true);
        assert_eq!(again, Step::default());
        let step = editor.saved(&renamed, Ok(()), &now);
        assert_eq!(after(&editor, &step), (None, Some(Leave::Drawer)));

        let mut editor = edited();
        key(&mut editor, Press::Escape, &stored);
        editor.moves_on(Leave::Drawer, &stored, true);
        let step = editor.saved(&renamed, Ok(()), &now);
        assert_eq!(step.leave, Some(Leave::Closed), "as Escape asked");

        let mut editor = edited();
        editor.moves_on(Leave::Drawer, &stored, true);
        let step = editor.saved(&renamed, Err("refused".to_owned()), &stored);
        assert_eq!(after(&editor, &step), (Some(Part::Name), None));
        assert_eq!(draft(&editor), "apix");
    }

    /// ANN-04 and ANN-08 (pure supplement, #1500): where nothing can be
    /// saved, Enter, `Tab` and `Shift+Tab` leave a field without a draft,
    /// and keep the keys on one with a draft, which stays.
    #[test]
    fn ann_08_tab_and_enter_keep_a_draft_that_cannot_be_saved() {
        let stored = values("api", None, "n");
        for (press, next) in [
            (Press::Tab, Part::Colour),
            (Press::Enter, Part::Colour),
            (Press::BackTab, Part::Note),
        ] {
            let mut editor = Editor::open(id(), Part::Name, &stored);
            editor.key(press, &stored, false);
            assert_eq!(editor.focused(), Some(next), "{press:?}");
            let mut editor = Editor::open(id(), Part::Name, &stored);
            typed(&mut editor, "x", &stored);
            assert_eq!(editor.key(press, &stored, false), Step::default());
            assert_eq!(editor.focused(), Some(Part::Name), "{press:?}");
            assert_eq!(draft(&editor), "apix");
        }
    }

    /// ANN-03 and ANN-04 (pure supplement, #1495): the keys leave the
    /// picker once the colour waiting for its turn is saved too, and stay
    /// when a colour's save fails.
    #[test]
    fn ann_03_the_keys_leave_the_picker_once_its_colours_are_saved() {
        let stored = Annotations::default();
        let paint = |colour| Change::new(None, Some(Some(colour)), None).unwrap();
        for failing in [false, true] {
            let mut editor = Editor::open(id(), Part::Colour, &stored);
            key(&mut editor, Press::Right, &stored);
            key(&mut editor, Press::Right, &stored);
            let step = editor.release(Leave::Session, &stored, true);
            assert_eq!(step, Step::default());
            let black = values("", Some(Color::Black), "");
            let step = editor.saved(&paint(Color::Black), Ok(()), &black);
            assert_eq!(step, saves(Some(paint(Color::Red))));
            assert_eq!(editor.focused(), Some(Part::Colour));
            let result = [Ok(()), Err("refused".to_owned())][usize::from(failing)].clone();
            let step = editor.saved(&paint(Color::Red), result, &black);
            let kept = (Some(Part::Colour), None);
            let left = (None, Some(Leave::Session));
            assert_eq!(
                after(&editor, &step),
                [left, kept][usize::from(failing)].clone()
            );
        }
    }

    /// ANN-08 (pure supplement, #1495): where nothing can be saved, a field
    /// without a draft gives the keys back, and one with a draft keeps them
    /// and the draft, its own message giving way to the reason.
    #[test]
    fn ann_08_a_draft_that_cannot_be_saved_keeps_the_keys() {
        let stored = values("api", None, "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        let step = editor.release(Leave::Session, &stored, false);
        assert_eq!(after(&editor, &step), (None, Some(Leave::Session)));
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        let change = editor
            .release(Leave::Session, &stored, true)
            .saves
            .remove(0);
        editor.saved(&change, Err("refused".to_owned()), &stored);
        assert!(editor.message().is_some());
        let step = editor.release(Leave::Session, &stored, false);
        assert_eq!((step, editor.message()), (Step::default(), None));
        assert_eq!(
            (editor.focused(), draft(&editor).as_str()),
            (Some(Part::Name), "apix")
        );
        typed(&mut editor, "y", &stored);
        assert_eq!(draft(&editor), "apixy", "nothing waits to leave");
    }

    /// ANN-07 (pure supplement, #1495): a change from another monitor says
    /// nothing while no field has the keys.
    #[test]
    fn ann_07_a_change_elsewhere_says_nothing_without_the_keys() {
        let stored = values("api", None, "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        editor.release(Leave::Session, &stored, true);
        let name = Fields {
            name: true,
            ..Fields::default()
        };
        editor.elsewhere(name, &values("web", None, "n"));
        assert_eq!(editor.message(), None);
    }
}
