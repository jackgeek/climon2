//! The annotations editor's colour picker (annotations.md, "The colour
//! picker"; #1203): each choice is saved at once, one save at a time, so
//! the colour has no draft. Pure.
use super::{Annotations, Change, Color, Editor, Part, Press, Step};

/// The colour picker's choices, in order: none, the seven colours, then
/// the bright form of each.
pub(super) const COLOURS: usize = 15;

/// The colour picker's choice `index`, 0 for none.
pub(super) fn colour(index: usize) -> Option<Color> {
    u32::try_from(index).ok().and_then(Color::from_number)
}

/// The picker's index of `colour`.
pub(super) fn index(colour: Option<Color>) -> usize {
    colour.map_or(0, |colour| colour.number() as usize)
}

/// The change that saves `colour`.
pub(super) fn coloured(colour: Option<Color>) -> Option<Change> {
    Change::new(None, Some(colour), None)
}

impl Editor {
    /// A click on the picker's swatch `chosen` chooses it, focusing the
    /// picker first.
    pub(crate) fn swatch(&mut self, chosen: usize, values: &Annotations, writable: bool) -> Step {
        let mut step = self.clicked(Part::Colour, values, writable);
        if writable {
            step.saves.extend(self.choose(colour(chosen), values));
        }
        step
    }

    /// A key in the picker chooses the colour it moves to.
    pub(super) fn cycle(&mut self, press: Press<'_>, values: &Annotations) -> Option<Change> {
        let chosen = cycled(index(self.choice(values)), press);
        self.choose(colour(chosen), values)
    }

    /// The save of `part` is done: after a colour's, the one waiting has
    /// its turn, unless it is the colour stored by now.
    pub(super) fn turn(&mut self, part: Part, values: &Annotations) -> Option<Change> {
        let waiting = self.waiting.take_if(|_| part == Part::Colour)?;
        self.choose(waiting, values)
    }

    /// The picker moves to `chosen`: it is saved at once, or waits while
    /// another colour's save is unanswered, so that holding a key sends
    /// only the latest. The colour the picker is on sends nothing.
    pub(super) fn choose(&mut self, chosen: Option<Color>, values: &Annotations) -> Option<Change> {
        if chosen == self.choice(values) {
            return None;
        }
        if self.saving.iter().any(|(part, _)| *part == Part::Colour) {
            self.waiting = Some(chosen);
            return None;
        }
        let change = coloured(chosen)?;
        self.saving.push((Part::Colour, change.clone()));
        Some(change)
    }

    /// The colour the picker is on: the latest chosen and not yet stored,
    /// else the session's.
    pub(super) fn choice(&self, values: &Annotations) -> Option<Color> {
        self.shown(values).color
    }
}

/// Left and Up go back through the picker's choices from `chosen`, Right
/// and Down forward, wrapping at both ends; any other key stays.
fn cycled(chosen: usize, press: Press<'_>) -> usize {
    let step = match press {
        Press::Left | Press::Up => COLOURS - 1,
        Press::Right | Press::Down => 1,
        _ => 0,
    };
    (chosen + step) % COLOURS
}

#[cfg(test)]
mod tests {
    use super::super::tests::{CLOSED, draft, id, key, rename, saves, typed, values};
    use super::super::{Fields, Note};
    use super::*;

    fn paints(colour: Option<Color>) -> Step {
        saves(coloured(colour))
    }

    /// `colour`'s save answered, the session's values now `values`.
    fn answered(
        editor: &mut Editor,
        colour: Option<Color>,
        result: Result<(), &str>,
        values: &Annotations,
    ) -> Step {
        let change = coloured(colour).unwrap();
        editor.saved(&change, result.map_err(str::to_owned), values)
    }

    /// ANN-03 (pure supplement, #1203): the picker cycles through the
    /// fifteen choices both ways, wrapping at both ends, and each choice is
    /// one save of that colour, its mark moving at once; any other key
    /// chooses nothing. Enter, Tab, Shift+Tab and Escape send nothing.
    #[test]
    fn ann_03_each_choice_is_saved_as_the_picker_cycles_and_wraps() {
        let mut stored = Annotations::default();
        let mut editor = Editor::open(id(), Part::Colour, &stored);
        let mut presses = vec![(Press::Left, 14), (Press::Down, 0)];
        presses.extend((1..COLOURS).map(|chosen| (Press::Right, chosen)));
        presses.extend([(Press::Right, 0), (Press::Up, 14)]);
        for (press, chosen) in presses {
            let chosen = colour(chosen);
            assert_eq!(key(&mut editor, press, &stored), paints(chosen));
            assert_eq!(editor.choice(&stored), chosen, "before its answer");
            stored.color = chosen;
            let step = answered(&mut editor, chosen, Ok(()), &stored);
            assert_eq!(step, Step::default());
        }
        assert_eq!(typed(&mut editor, "x", &stored), Step::default());
        assert_eq!(editor.choice(&stored), Some(Color::BrightWhite));
        for (press, focus) in [
            (Press::Enter, Part::Note),
            (Press::BackTab, Part::Colour),
            (Press::Tab, Part::Note),
            (Press::BackTab, Part::Colour),
            (Press::BackTab, Part::Name),
            (Press::Tab, Part::Colour),
        ] {
            assert_eq!(key(&mut editor, press, &stored), Step::default());
            assert_eq!(editor.focus(), focus);
        }
        assert_eq!(key(&mut editor, Press::Escape, &stored), CLOSED);
    }

    /// ANN-03 (pure supplement, #1203): a click on a swatch saves its
    /// colour, after the field it leaves; on the colour stored it sends
    /// nothing; read-only, neither it nor a key nor Revert field chooses.
    #[test]
    fn ann_03_a_swatch_clicked_is_saved() {
        let stored = values("api", Some(Color::Red), "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        let step = editor.swatch(6, &stored, true);
        let both = [Some(rename(Some("apix"))), coloured(Some(Color::Cyan))];
        assert_eq!(step, Step::saving(both.into_iter().flatten()));
        assert_eq!(editor.focus(), Part::Colour);
        assert_eq!(editor.choice(&stored), Some(Color::Cyan));
        let mut editor = Editor::open(id(), Part::Colour, &stored);
        assert_eq!(editor.swatch(1, &stored, true), Step::default());
        assert_eq!(editor.swatch(6, &stored, false), Step::default());
        let step = editor.key(Press::Right, &stored, false);
        assert_eq!(step, Step::default());
        let blue = values("api", Some(Color::Blue), "n");
        assert_eq!(editor.revert(&blue, false), Step::default());
        assert_eq!(editor.choice(&stored), Some(Color::Red));
    }

    /// ANN-03 (pure supplement, #1203): while a colour's save is
    /// unanswered no other is sent, however many are chosen, and its answer
    /// sends only the latest, or nothing when that is stored by then; the
    /// name's answer sends none.
    #[test]
    fn ann_03_a_held_key_sends_one_colour_at_a_time() {
        let stored = values("", None, "");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        key(&mut editor, Press::Tab, &stored);
        let step = key(&mut editor, Press::Right, &stored);
        assert_eq!(step, paints(Some(Color::Red)));
        for _ in 0..3 {
            let step = key(&mut editor, Press::Right, &stored);
            assert_eq!(step, Step::default());
        }
        assert_eq!(editor.choice(&stored), Some(Color::Blue));
        let named = rename(Some("x"));
        assert_eq!(editor.saved(&named, Ok(()), &stored), Step::default());
        let red = values("x", Some(Color::Red), "");
        let step = answered(&mut editor, Some(Color::Red), Ok(()), &red);
        assert_eq!(step, paints(Some(Color::Blue)));
        key(&mut editor, Press::Right, &red);
        key(&mut editor, Press::Left, &red);
        let blue = values("x", Some(Color::Blue), "");
        let step = answered(&mut editor, Some(Color::Blue), Ok(()), &blue);
        assert_eq!(step, Step::default(), "blue is stored by now");
        assert_eq!(editor.choice(&blue), Some(Color::Blue));
    }

    /// ANN-03 (pure supplement, #1203): Escape sends nothing, and the
    /// editor closes once the colour still waiting is saved too; exit, the
    /// jump and a small host close at once, so they send it first.
    #[test]
    fn ann_03_a_colour_still_waiting_is_saved_before_the_editor_closes() {
        let stored = Annotations::default();
        let red = values("", Some(Color::Red), "");
        let held = || {
            let mut editor = Editor::open(id(), Part::Colour, &stored);
            key(&mut editor, Press::Right, &stored);
            key(&mut editor, Press::Right, &stored);
            editor
        };
        let mut editor = held();
        let step = key(&mut editor, Press::Escape, &stored);
        assert_eq!(step, Step::default());
        let step = answered(&mut editor, Some(Color::Red), Ok(()), &red);
        assert_eq!(step, paints(Some(Color::Green)));
        let green = values("", Some(Color::Green), "");
        let step = answered(&mut editor, Some(Color::Green), Ok(()), &green);
        assert_eq!(step, CLOSED);
        let mut editor = held();
        key(&mut editor, Press::Enter, &stored);
        typed(&mut editor, "n", &stored);
        let note = Change::new(None, None, Some(Note::new("n".to_owned())));
        let both = [note, coloured(Some(Color::Green))].map(Option::unwrap);
        assert_eq!(editor.finish(&stored, true), both);
        assert_eq!(held().finish(&stored, false), []);
    }

    /// ANN-03 and ANN-06 (pure supplement, #1203): a failed colour save
    /// puts the picker back on the colour stored, dropping one still
    /// waiting, and names the field; one Escape then closes the editor. It
    /// leaves the note being typed by then alone, and keeps open an editor
    /// Escape was closing.
    #[test]
    fn ann_03_a_failed_colour_save_returns_to_the_colour_stored() {
        let stored = values("", Some(Color::Cyan), "");
        let mut editor = Editor::open(id(), Part::Colour, &stored);
        key(&mut editor, Press::Right, &stored);
        key(&mut editor, Press::Right, &stored);
        let step = answered(&mut editor, Some(Color::White), Err("refused"), &stored);
        assert_eq!(step, Step::default());
        assert_eq!(editor.choice(&stored), Some(Color::Cyan));
        assert_eq!(editor.message(), Some("Colour not saved: refused"));
        assert!(!editor.failed());
        assert_eq!(key(&mut editor, Press::Escape, &stored), CLOSED);
        let mut editor = Editor::open(id(), Part::Colour, &stored);
        key(&mut editor, Press::Left, &stored);
        key(&mut editor, Press::Enter, &stored);
        typed(&mut editor, "n", &stored);
        answered(&mut editor, Some(Color::Magenta), Err("refused"), &stored);
        assert_eq!(
            (editor.focus(), draft(&editor)),
            (Part::Note, "n".to_owned())
        );
        let mut editor = Editor::open(id(), Part::Colour, &stored);
        key(&mut editor, Press::Left, &stored);
        key(&mut editor, Press::Escape, &stored);
        let step = answered(&mut editor, Some(Color::Magenta), Err("refused"), &stored);
        assert_eq!(step, Step::default());
        key(&mut editor, Press::Left, &stored);
        let magenta = values("", Some(Color::Magenta), "");
        let step = answered(&mut editor, Some(Color::Magenta), Ok(()), &magenta);
        assert_eq!(step, Step::default(), "no longer closing");
    }

    /// ANN-03 and ANN-07 (pure supplement, #1203): a colour changed on
    /// another monitor moves the focused picker in place and says nothing;
    /// Revert field then still saves the colour from when the picker got
    /// the focus, which a click on the picker itself does not change.
    #[test]
    fn ann_03_a_colour_changed_elsewhere_shows_in_place_and_revert_saves() {
        let stored = values("api", Some(Color::Red), "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        key(&mut editor, Press::Tab, &stored);
        let changed = values("api", Some(Color::Cyan), "n");
        let fields = Fields {
            color: true,
            ..Fields::default()
        };
        editor.elsewhere(fields, &changed);
        assert_eq!(editor.message(), None);
        assert_eq!(editor.choice(&changed), Some(Color::Cyan));
        assert!(!editor.edited(&changed));
        editor.clicked(Part::Colour, &changed, true);
        assert_eq!(editor.revert(&changed, true), paints(Some(Color::Red)));
        assert_eq!(editor.choice(&changed), Some(Color::Red));
        // Left and focused again before its colours are answered, the
        // picker reverts to the latest it showed.
        key(&mut editor, Press::Right, &changed);
        key(&mut editor, Press::Tab, &changed);
        key(&mut editor, Press::BackTab, &changed);
        key(&mut editor, Press::Right, &changed);
        editor.revert(&changed, true);
        assert_eq!(editor.choice(&changed), Some(Color::Green));
    }
}
