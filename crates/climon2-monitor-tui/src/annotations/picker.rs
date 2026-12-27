//! The annotations editor's colour picker (annotations.md, "The colour
//! picker"; #1203): each choice is saved at once, one save at a time, so
//! the colour has no draft. Pure.
use super::{Annotations, Change, Color, Editor, Part, Press, Step};

/// The choices of the picker's first row: none, then the eight ANSI
/// colours.
pub(super) const PLAIN: usize = 9;
/// The choices of its second row: the bright form of each colour, under it.
const BRIGHT: usize = PLAIN - 1;
/// The colour picker's choices, the first row's then the second's.
pub(super) const COLOURS: usize = PLAIN + BRIGHT;
/// The picker's rows.
pub(super) const ROWS: u16 = 2;

/// The column and row of the picker's choice `index`.
pub(super) fn place(index: usize) -> (usize, u16) {
    if index < PLAIN {
        (index, 0)
    } else {
        (index - BRIGHT, 1)
    }
}

/// The picker's choice at `place`, if any: the second row has none under
/// the first's `∅`.
pub(super) fn chosen_at(place: (usize, u16)) -> Option<usize> {
    (0..COLOURS).find(|index| self::place(*index) == place)
}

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
        if self.saving.iter().any(|saving| saving.part == Part::Colour) {
            self.waiting = Some(chosen);
            return None;
        }
        let change = coloured(chosen)?;
        self.awaits(Part::Colour, change.clone());
        Some(change)
    }

    /// The colour the picker is on: the latest chosen and not yet stored,
    /// else the session's.
    pub(super) fn choice(&self, values: &Annotations) -> Option<Color> {
        self.shown(values).color
    }
}

/// The choice a key moves to from `chosen`: Left and Right along its row,
/// Up and Down to its other form; any other key stays.
fn cycled(chosen: usize, press: Press<'_>) -> usize {
    match press {
        Press::Left => along(chosen, false),
        Press::Right => along(chosen, true),
        Press::Up | Press::Down => across(chosen),
        _ => chosen,
    }
}

/// The choice after `chosen` in its row, or before it, wrapping within the
/// row.
fn along(chosen: usize, forward: bool) -> usize {
    let (first, choices) = [(0, PLAIN), (PLAIN, BRIGHT)][usize::from(chosen >= PLAIN)];
    let step = [choices - 1, 1][usize::from(forward)];
    first + (chosen - first + step) % choices
}

/// The bright form of a colour, or the colour of a bright form; none has
/// no other form.
fn across(chosen: usize) -> usize {
    match chosen {
        0 => 0,
        // Typed: a lower bound of 0 is equivalent, as the arm above takes 0.
        1usize..PLAIN => chosen + BRIGHT,
        _ => chosen - BRIGHT,
    }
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

    /// ANN-03 (pure supplement, #1203, #1210): Left and Right choose each
    /// of the seventeen choices along their two rows, wrapping within each:
    /// white and none, bright white and bright black. Up and Down both move
    /// between each colour and its bright form, and do nothing on none. Each
    /// choice is one save of that colour, its mark moving at once; any other
    /// key chooses nothing. Enter, Tab, Shift+Tab and Escape send nothing.
    #[test]
    fn ann_03_each_choice_is_saved_along_both_rows_and_across() {
        let mut stored = Annotations::default();
        let mut editor = Editor::open(id(), Part::Colour, &stored);
        for press in [Press::Up, Press::Down] {
            assert_eq!(key(&mut editor, press, &stored), Step::default());
            assert_eq!(editor.choice(&stored), None, "none has no bright form");
        }
        let mut presses = vec![(Press::Left, 8), (Press::Right, 0)];
        for plain in 1..=8 {
            let bright = plain + 8;
            presses.extend([
                (Press::Right, plain),
                (Press::Down, bright),
                (Press::Up, plain),
                (Press::Up, bright),
                (Press::Down, plain),
            ]);
        }
        presses.extend([(Press::Right, 0), (Press::Right, 1), (Press::Down, 9)]);
        presses.extend([(Press::Left, 16), (Press::Right, 9)]);
        presses.extend((10..=16).map(|chosen| (Press::Right, chosen)));
        presses.extend([(Press::Right, 9), (Press::Left, 16)]);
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
        let step = editor.swatch(7, &stored, true);
        let both = [Some(rename(Some("apix"))), coloured(Some(Color::Cyan))];
        assert_eq!(step, Step::saving(both.into_iter().flatten()));
        assert_eq!(editor.focus(), Part::Colour);
        assert_eq!(editor.choice(&stored), Some(Color::Cyan));
        let mut editor = Editor::open(id(), Part::Colour, &stored);
        assert_eq!(editor.swatch(2, &stored, true), Step::default());
        assert_eq!(editor.swatch(7, &stored, false), Step::default());
        let step = editor.key(Press::Right, &stored, false);
        assert_eq!(step, Step::default());
        let yellow = values("api", Some(Color::Yellow), "n");
        assert_eq!(editor.revert(&yellow, false), Step::default());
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
        assert_eq!(step, paints(Some(Color::Black)));
        for _ in 0..3 {
            let step = key(&mut editor, Press::Right, &stored);
            assert_eq!(step, Step::default());
        }
        assert_eq!(editor.choice(&stored), Some(Color::Yellow));
        let named = rename(Some("x"));
        assert_eq!(editor.saved(&named, Ok(()), &stored), Step::default());
        let black = values("x", Some(Color::Black), "");
        let step = answered(&mut editor, Some(Color::Black), Ok(()), &black);
        assert_eq!(step, paints(Some(Color::Yellow)));
        key(&mut editor, Press::Right, &black);
        key(&mut editor, Press::Left, &black);
        let yellow = values("x", Some(Color::Yellow), "");
        let step = answered(&mut editor, Some(Color::Yellow), Ok(()), &yellow);
        assert_eq!(step, Step::default(), "yellow is stored by now");
        assert_eq!(editor.choice(&yellow), Some(Color::Yellow));
    }

    /// ANN-03 (pure supplement, #1203): Escape sends nothing, and the
    /// editor closes once the colour still waiting is saved too; exit, the
    /// jump and a small host close at once, so they send it first.
    #[test]
    fn ann_03_a_colour_still_waiting_is_saved_before_the_editor_closes() {
        let stored = Annotations::default();
        let black = values("", Some(Color::Black), "");
        let held = || {
            let mut editor = Editor::open(id(), Part::Colour, &stored);
            key(&mut editor, Press::Right, &stored);
            key(&mut editor, Press::Right, &stored);
            editor
        };
        let mut editor = held();
        let step = key(&mut editor, Press::Escape, &stored);
        assert_eq!(step, Step::default());
        let step = answered(&mut editor, Some(Color::Black), Ok(()), &black);
        assert_eq!(step, paints(Some(Color::Red)));
        let red = values("", Some(Color::Red), "");
        let step = answered(&mut editor, Some(Color::Red), Ok(()), &red);
        assert_eq!(step, CLOSED);
        let mut editor = held();
        key(&mut editor, Press::Enter, &stored);
        typed(&mut editor, "n", &stored);
        let note = Change::new(None, None, Some(Note::new("n".to_owned())));
        let both = [note, coloured(Some(Color::Red))].map(Option::unwrap);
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
    /// Revert field then restores that colour (#1496), which a click on the
    /// picker itself does not change.
    #[test]
    fn ann_03_a_colour_changed_elsewhere_shows_in_place_and_is_reverted_to() {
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
        assert_eq!(editor.revert(&changed, true), Step::default());
        let step = key(&mut editor, Press::Left, &changed);
        assert_eq!(step, paints(Some(Color::Magenta)));
        let magenta = values("api", Some(Color::Magenta), "n");
        answered(&mut editor, Some(Color::Magenta), Ok(()), &magenta);
        assert_eq!(editor.revert(&magenta, true), paints(Some(Color::Cyan)));
        assert_eq!(editor.choice(&magenta), Some(Color::Cyan));
        // Left and focused again before its colours are answered, the
        // picker reverts to the latest it showed.
        key(&mut editor, Press::Right, &changed);
        key(&mut editor, Press::Tab, &changed);
        key(&mut editor, Press::BackTab, &changed);
        key(&mut editor, Press::Right, &changed);
        editor.revert(&changed, true);
        assert_eq!(editor.choice(&changed), Some(Color::White));
    }
}
