//! The annotations editor (#861; docs/for-humans/behaviour/monitor/
//! annotations.md): the status drawer, or the status bar, grown downward
//! to edit one session's name, colour and note. Each field is saved when
//! the focus leaves it and when the editor closes, sending only that field
//! and only when it differs from the value stored; a failed save keeps its
//! draft and the focus, and Escape then warns before it discards. Keys and
//! clicks change the editor; what it asks the library to save comes back
//! as a change. Pure.
mod draw;
mod text;

pub(crate) use draw::{Layout, Look, drawn as draw_colour};

use crate::router::{Key, Routed};
use climon2_monitor::{
    SessionAt,
    annotations::{Annotations, Change, Color, Fields, NAME_SCALARS, NOTE_BYTES, Name, Note},
};
use std::cell::Cell;
use text::Text;

/// What a key past the name's limit says (annotations.md, "Limits").
pub(crate) const NAME_LIMIT: &str = "Names are at most 64 characters";
/// What a key past the note's limit says.
pub(crate) const NOTE_LIMIT: &str = "Notes are at most 4096 bytes";
/// The focused field changed on another monitor.
pub(crate) const CHANGED: &str = "Changed on another monitor";
/// The first Escape after a failed save.
pub(crate) const DISCARD: &str = "Not saved. Esc again discards it";
/// The connection was lost while a field was being edited.
pub(crate) const UNSAVED: &str = "Not connected: changes not saved";

/// The colour picker's choices, in order: none, the seven colours, then
/// the bright form of each.
const COLOURS: usize = 15;

/// One of the editor's three fields.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Part {
    Name,
    Colour,
    Note,
}

impl Part {
    const ALL: [Self; 3] = [Self::Name, Self::Colour, Self::Note];

    /// The field after it, or before it, wrapping.
    fn next(self, forward: bool) -> Self {
        let step = [Self::ALL.len() - 1, 1][usize::from(forward)];
        Self::ALL[(self as usize + step) % Self::ALL.len()]
    }

    /// Its label, which a failed save's message names.
    pub(crate) fn label(self) -> &'static str {
        ["Name", "Colour", "Note"][self as usize]
    }

    /// Whether `fields` includes it.
    fn among(self, fields: Fields) -> bool {
        [fields.name, fields.color, fields.note][self as usize]
    }
}

/// The colour picker's choice `index`, 0 for none.
pub(crate) fn colour(index: usize) -> Option<Color> {
    Color::from_number(u32::try_from(index).unwrap_or(0))
}

/// The picker's index of `colour`.
fn index(colour: Option<Color>) -> usize {
    colour.map_or(0, |colour| colour.number() as usize)
}

/// A field's draft: what the user has typed or chosen and not yet saved.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Draft {
    Name(Text),
    Colour(usize),
    Note(Text),
}

impl Draft {
    /// `part`'s value in `values`, as a draft.
    fn of(part: Part, values: &Annotations) -> Self {
        let text = |text: Option<&str>| Text::holding(text.unwrap_or_default());
        match part {
            Part::Name => Self::Name(text(values.name.as_ref().map(Name::as_str))),
            Part::Colour => Self::Colour(index(values.color)),
            Part::Note => Self::Note(text(values.note.as_ref().map(Note::as_str))),
        }
    }

    /// The draft `change` saves of `part`.
    fn saved(part: Part, change: &Change) -> Self {
        let values = Annotations {
            name: change.name().flatten().cloned(),
            color: change.color().flatten(),
            note: change.note().flatten().cloned(),
        };
        Self::of(part, &values)
    }

    /// The change that saves it: a cleared field as unset, text exactly
    /// as typed; none for text no field can hold.
    fn change(&self) -> Option<Change> {
        let text = |text: &Text| (!text.as_str().is_empty()).then(|| text.as_str().to_owned());
        match self {
            Self::Name(name) => {
                set(text(name), Name::new).map(|name| Change::new(Some(name), None, None))
            }
            Self::Colour(chosen) => Some(Change::new(None, Some(colour(*chosen)), None)),
            Self::Note(note) => {
                set(text(note), Note::new).map(|note| Change::new(None, None, Some(note)))
            }
        }
        .flatten()
    }

    /// The same value, whatever the cursor: text compares by its text.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Name(one) | Self::Note(one), Self::Name(two) | Self::Note(two)) => {
                one.as_str() == two.as_str()
            }
            _ => self == other,
        }
    }
}

/// A field's new value: unset for none, or `valid`'s for the text, and no
/// value at all when `valid` refuses it.
fn set<T>(text: Option<String>, valid: fn(String) -> Option<T>) -> Option<Option<T>> {
    text.map_or(Some(None), |text| valid(text).map(Some))
}

/// What a key means in the editor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Press<'a> {
    Escape,
    Enter,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Back,
    Delete,
    /// Typed text.
    Typed(&'a [u8]),
    /// Pasted text.
    Pasted(&'a [u8]),
}

/// The keys with a meaning of their own, as the host sends them.
const KEYS: [(&[u8], Press<'static>); 10] = [
    (b"\x1b", Press::Escape),
    (b"\r", Press::Enter),
    (b"\t", Press::Tab),
    (b"\x1b[Z", Press::BackTab),
    (b"\x7f", Press::Back),
    (b"\x08", Press::Back),
    (b"\x1b[3~", Press::Delete),
    (b"\x1b[5~", Press::PageUp),
    (b"\x1b[6~", Press::PageDown),
    (b"\x1b[H", Press::Home),
];

/// The cursor keys, by their final byte.
const CURSOR_KEYS: [(u8, Press<'static>); 6] = [
    (b'A', Press::Up),
    (b'B', Press::Down),
    (b'C', Press::Right),
    (b'D', Press::Left),
    (b'H', Press::Home),
    (b'F', Press::End),
];

/// What `input` means in the editor: keys and pasted text, nothing else.
pub(crate) fn press(input: &Routed) -> Option<Press<'_>> {
    match input {
        Routed::Key(key) => keyed(key),
        Routed::Paste(pasted) => Some(Press::Pasted(&pasted.bytes)),
        _ => None,
    }
}

/// What a key means in the editor.
fn keyed(key: &Key) -> Option<Press<'_>> {
    match key {
        Key::Escape => Some(Press::Escape),
        Key::Cursor(last) => found(&CURSOR_KEYS, last),
        Key::Bytes(bytes) => found(&KEYS, &bytes.as_slice()).or_else(|| typed(bytes)),
        Key::Keypad(_) => None,
    }
}

/// Typed text: anything but an escape sequence.
fn typed(bytes: &[u8]) -> Option<Press<'_>> {
    (bytes.first() != Some(&0x1b)).then_some(Press::Typed(bytes))
}

fn found<T: PartialEq>(keys: &[(T, Press<'static>)], key: &T) -> Option<Press<'static>> {
    keys.iter()
        .find(|(each, _)| each == key)
        .map(|(_, press)| *press)
}

/// What the editor asks for after a key or click: a field's change to
/// save, and whether it closes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Step {
    pub(crate) save: Option<Change>,
    pub(crate) close: bool,
}

/// The annotations editor, open on one session.
#[derive(Debug)]
pub(crate) struct Editor {
    id: SessionAt,
    focus: Part,
    draft: Draft,
    /// The focused field's value when it was focused, which Revert field
    /// restores; a change from another monitor replaces it.
    revert: Draft,
    message: Option<String>,
    /// A failed save's draft is pending: Escape warns before it discards.
    failed: bool,
    /// Escape warned once since the save failed.
    warned: bool,
    /// The saves asked for and not yet answered, by field.
    saving: Vec<(Part, Change)>,
    /// Escape asked to close once the saves are answered.
    closing: bool,
    /// The first note line shown, and how many show, as last drawn.
    note_top: Cell<usize>,
    note_rows: Cell<usize>,
}

impl Editor {
    /// The editor open on `id`, whose annotations are `values`, focused on
    /// `part`.
    pub(crate) fn open(id: SessionAt, part: Part, values: &Annotations) -> Self {
        let draft = Draft::of(part, values);
        Self {
            id,
            focus: part,
            revert: draft.clone(),
            draft,
            message: None,
            failed: false,
            warned: false,
            saving: Vec::new(),
            closing: false,
            note_top: Cell::new(0),
            note_rows: Cell::new(1),
        }
    }

    /// The session it edits.
    pub(crate) fn id(&self) -> &SessionAt {
        &self.id
    }

    pub(crate) fn focus(&self) -> Part {
        self.focus
    }

    /// Whether a failed save's draft is pending.
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    /// A key, with the session's stored `values`, which can be saved when
    /// `writable`: any message goes first.
    pub(crate) fn key(&mut self, press: Press<'_>, values: &Annotations, writable: bool) -> Step {
        self.message = None;
        match press {
            Press::Escape => self.escape(values, writable),
            Press::Tab | Press::BackTab => self.moved(press == Press::Tab, values, writable),
            press => self.other(press, values, writable),
        }
    }

    /// Enter in the name or colour saves it and moves on; any other key
    /// edits the focused field, when it can be saved.
    fn other(&mut self, press: Press<'_>, values: &Annotations, writable: bool) -> Step {
        if press == Press::Enter && self.focus != Part::Note {
            return self.moved(true, values, writable);
        }
        if writable {
            self.edit(press);
        }
        Step::default()
    }

    /// A click on `part` focuses it, saving the field it leaves.
    pub(crate) fn clicked(&mut self, part: Part, values: &Annotations, writable: bool) -> Step {
        self.message = None;
        if part == self.focus {
            return Step::default();
        }
        let save = self.leave(values, writable);
        self.refocus(part, values);
        Step { save, close: false }
    }

    /// A click on the picker's swatch `chosen` chooses it, focusing the
    /// picker first.
    pub(crate) fn swatch(&mut self, chosen: usize, values: &Annotations, writable: bool) -> Step {
        let step = self.clicked(Part::Colour, values, writable);
        if writable {
            self.draft = Draft::Colour(chosen.min(COLOURS - 1));
        }
        step
    }

    /// Revert field: the focused field's value from when it was focused.
    pub(crate) fn revert(&mut self) {
        self.message = None;
        self.draft = self.revert.clone();
    }

    /// The editor closes now for exit, the attention jump or a host too
    /// small: the focused field is saved first, if it can be.
    pub(crate) fn finish(&mut self, values: &Annotations, writable: bool) -> Option<Change> {
        self.leave(values, writable)
    }

    /// A save the editor asked for came to `result`: a failure brings the
    /// focus back to its field with its draft and why; says whether the
    /// editor closes now, its last save done after Escape.
    pub(crate) fn saved(
        &mut self,
        change: &Change,
        result: Result<(), String>,
        values: &Annotations,
    ) -> bool {
        let Some(at) = self.saving.iter().position(|(_, each)| each == change) else {
            return false;
        };
        let (part, change) = self.saving.remove(at);
        let Err(why) = result else {
            return self.closing && self.saving.is_empty();
        };
        self.refocus(part, values);
        self.draft = Draft::saved(part, &change);
        self.message = Some(format!("{} not saved: {why}", part.label()));
        (self.failed, self.warned, self.closing) = (true, false, false);
        false
    }

    /// Another monitor changed `fields`, now `values`: the focused field's
    /// draft stays, says so, and Revert field restores the new value.
    pub(crate) fn elsewhere(&mut self, fields: Fields, values: &Annotations) {
        if self.focus.among(fields) {
            self.message = Some(CHANGED.to_owned());
            self.revert = Draft::of(self.focus, values);
        }
    }

    /// Escape: after a failed save, warns once, then discards and closes;
    /// otherwise saves the focused field and closes once every save is
    /// answered, or at once when nothing can be saved.
    fn escape(&mut self, values: &Annotations, writable: bool) -> Step {
        if self.failed {
            let warned = std::mem::replace(&mut self.warned, true);
            self.message = (!warned).then(|| DISCARD.to_owned());
            return Step {
                save: None,
                close: warned,
            };
        }
        let save = self.leave(values, writable);
        self.closing = true;
        let close = !writable || self.saving.is_empty();
        Step { save, close }
    }

    /// Tab, Shift+Tab, or Enter in the name or colour: saves the field
    /// left and moves on.
    fn moved(&mut self, forward: bool, values: &Annotations, writable: bool) -> Step {
        let save = self.leave(values, writable);
        self.refocus(self.focus.next(forward), values);
        Step { save, close: false }
    }

    /// The focus moves to `part`, its draft its value now.
    fn refocus(&mut self, part: Part, values: &Annotations) {
        self.focus = part;
        self.draft = self.shown(part, values);
        self.revert = self.draft.clone();
        self.note_top.set(0);
    }

    /// The focused field's change, when it can be saved and its draft
    /// differs from the value stored: it is awaited from now on, and a
    /// failed save's draft is pending no longer.
    fn leave(&mut self, values: &Annotations, writable: bool) -> Option<Change> {
        let differs = !self.draft.same(&Draft::of(self.focus, values));
        let change = self.draft.change().filter(|_| writable && differs)?;
        self.saving.push((self.focus, change.clone()));
        (self.failed, self.warned) = (false, false);
        Some(change)
    }

    /// What `part` shows: a save awaited for it, else the value stored.
    fn shown(&self, part: Part, values: &Annotations) -> Draft {
        let awaited = self.saving.iter().rev().find(|(each, _)| *each == part);
        awaited.map_or_else(
            || Draft::of(part, values),
            |(_, change)| Draft::saved(part, change),
        )
    }

    /// Whether the focused field's draft differs from what it would show.
    pub(crate) fn edited(&self, values: &Annotations) -> bool {
        !self.draft.same(&self.shown(self.focus, values))
    }
}

impl Editor {
    /// A key that edits the focused field.
    fn edit(&mut self, press: Press<'_>) {
        match &mut self.draft {
            Draft::Name(name) => self.message = named(name, press),
            Draft::Colour(chosen) => cycled(chosen, press),
            Draft::Note(note) => {
                let page = self.note_rows.get();
                self.message = noted(note, press, page);
            }
        }
    }
}

/// A key in the name: text within the limit, Backspace, Delete and the
/// cursor keys; returns the limit's message for text past it.
fn named(name: &mut Text, press: Press<'_>) -> Option<String> {
    let text = match press {
        Press::Typed(bytes) => line(bytes, false),
        Press::Pasted(bytes) => line(bytes, true),
        press => {
            moved(name, press, 1);
            return None;
        }
    };
    let fits = name.as_str().chars().count() + text.chars().count() <= NAME_SCALARS;
    within(name, &text, fits, NAME_LIMIT)
}

/// A key in the note: text within the limit, Enter's line feed,
/// Backspace, Delete and the cursor keys, the page keys `page` lines;
/// returns the limit's message for text past it.
fn noted(note: &mut Text, press: Press<'_>, page: usize) -> Option<String> {
    let text = match press {
        Press::Typed(bytes) => line(bytes, false),
        Press::Pasted(bytes) => lines(bytes),
        Press::Enter => "\n".to_owned(),
        press => {
            moved(note, press, page);
            return None;
        }
    };
    let fits = note.as_str().len() + text.len() <= NOTE_BYTES;
    within(note, &text, fits, NOTE_LIMIT)
}

/// Inserts `text` when it `fits`; otherwise refuses it whole, saying
/// `limit`.
fn within(field: &mut Text, text: &str, fits: bool, limit: &str) -> Option<String> {
    if !fits {
        return Some(limit.to_owned());
    }
    field.insert(text);
    None
}

/// A move of a field's cursor, or a delete at it.
type Motion = fn(&mut Text);

/// The keys that move a field's cursor or delete at it.
const MOTIONS: [(Press<'static>, Motion); 6] = [
    (Press::Back, Text::back),
    (Press::Delete, Text::delete),
    (Press::Left, Text::left),
    (Press::Right, Text::right),
    (Press::Home, Text::home),
    (Press::End, Text::end),
];

/// What each key but text does to a field's text: Up and Down move a
/// line, and the page keys `page` lines.
fn moved(text: &mut Text, press: Press<'_>, page: usize) {
    if let Some((_, motion)) = MOTIONS.iter().find(|(each, _)| *each == press) {
        motion(text);
    }
    let page = isize::try_from(page).unwrap_or(isize::MAX);
    let lines = [
        (Press::Up, 1),
        (Press::Down, -1),
        (Press::PageUp, page),
        (Press::PageDown, -page),
    ];
    if let Some((_, lines)) = lines.iter().find(|(each, _)| *each == press) {
        text.lines(*lines);
    }
}

/// Left and Up go back through the picker's choices, Right and Down
/// forward, wrapping at both ends.
fn cycled(chosen: &mut usize, press: Press<'_>) {
    let step = match press {
        Press::Left | Press::Up => COLOURS - 1,
        Press::Right | Press::Down => 1,
        _ => 0,
    };
    *chosen = (*chosen + step) % COLOURS;
}

/// Typed or pasted text for one line: a pasted line break or tab becomes
/// a space, and every other control character is dropped.
fn line(bytes: &[u8], pasted: bool) -> String {
    let text = String::from_utf8_lossy(bytes);
    let spaced = |character: char| match character {
        '\r' | '\n' | '\t' if pasted => Some(' '),
        character if character.is_control() => None,
        character => Some(character),
    };
    text.replace("\r\n", "\n")
        .chars()
        .filter_map(spaced)
        .collect()
}

/// Pasted text for the note: CR LF and CR become LF, tabs stay, and every
/// other control character is dropped.
fn lines(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let kept = |character: &char| !character.is_control() || matches!(character, '\n' | '\t');
    text.chars().filter(kept).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> SessionAt {
        SessionAt::local("00000000-0000-4000-8000-0000000000e1".parse().unwrap())
    }

    fn values(name: &str, colour: Option<Color>, note: &str) -> Annotations {
        Annotations {
            name: Name::new(name.to_owned()),
            color: colour,
            note: Note::new(note.to_owned()),
        }
    }

    fn rename(name: Option<&str>) -> Change {
        let name = name.map(|name| Name::new(name.to_owned()).unwrap());
        Change::new(Some(name), None, None).unwrap()
    }

    fn typed(editor: &mut Editor, text: &str, values: &Annotations) -> Step {
        editor.key(Press::Typed(text.as_bytes()), values, true)
    }

    fn key(editor: &mut Editor, press: Press<'_>, values: &Annotations) -> Step {
        editor.key(press, values, true)
    }

    fn draft(editor: &Editor) -> String {
        match &editor.draft {
            Draft::Name(text) | Draft::Note(text) => text.as_str().to_owned(),
            Draft::Colour(chosen) => named_choice(*chosen),
        }
    }

    fn named_choice(chosen: usize) -> String {
        colour(chosen).map_or("none".to_owned(), |colour| colour.token().to_owned())
    }

    fn saves(change: Option<Change>) -> Step {
        Step {
            save: change,
            close: false,
        }
    }

    /// The keys a host sends, and pastes, as the editor takes them.
    #[test]
    fn ann_04_the_hosts_keys_are_the_editors() {
        use crate::router::{Begin, Pasted};
        let key = |bytes: &[u8]| Routed::Key(Key::Bytes(bytes.to_vec()));
        assert_eq!(press(&Routed::Key(Key::Escape)), Some(Press::Escape));
        assert_eq!(press(&key(b"\x1b[3~")), Some(Press::Delete));
        assert_eq!(press(&key(b"\x1b[Z")), Some(Press::BackTab));
        assert_eq!(press(&Routed::Key(Key::Cursor(b'F'))), Some(Press::End));
        assert_eq!(press(&Routed::Key(Key::Cursor(b'x'))), None);
        assert_eq!(press(&key(b"ab")), Some(Press::Typed(b"ab")));
        assert_eq!(press(&key(b"\x1b[24~")), None);
        assert_eq!(press(&Routed::Key(Key::Keypad(b'p'))), None);
        let pasted = Routed::Paste(Pasted {
            begin: Begin::Started,
            bytes: b"p".to_vec(),
            ends: true,
        });
        assert_eq!(press(&pasted), Some(Press::Pasted(b"p")));
        assert_eq!(press(&Routed::Focus(true)), None);
    }

    /// ANN-04 and ANN-05 (pure supplement): the name takes typing,
    /// Backspace, Delete and the cursor keys; Enter saves it and moves to
    /// the colour, sending only a name that differs from the value
    /// stored, exactly as typed; a cleared name is sent as unset.
    #[test]
    fn ann_04_the_name_is_edited_and_enter_saves_it() {
        let stored = values("api", None, "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        assert_eq!((editor.id(), editor.focus()), (&id(), Part::Name));
        typed(&mut editor, " x", &stored);
        key(&mut editor, Press::Home, &stored);
        key(&mut editor, Press::Delete, &stored);
        key(&mut editor, Press::End, &stored);
        key(&mut editor, Press::Left, &stored);
        key(&mut editor, Press::Back, &stored);
        key(&mut editor, Press::Right, &stored);
        key(&mut editor, Press::Up, &stored);
        typed(&mut editor, "\x07!", &stored);
        assert_eq!(draft(&editor), "pix!");
        let step = key(&mut editor, Press::Enter, &stored);
        assert_eq!(step, saves(Some(rename(Some("pix!")))));
        assert_eq!(editor.focus(), Part::Colour);
        // Unchanged, nothing is sent; cleared, it is sent as unset.
        let mut editor = Editor::open(id(), Part::Name, &stored);
        assert_eq!(key(&mut editor, Press::Tab, &stored), saves(None));
        let mut editor = Editor::open(id(), Part::Name, &stored);
        for _ in 0..3 {
            key(&mut editor, Press::Back, &stored);
        }
        assert_eq!(
            key(&mut editor, Press::BackTab, &stored),
            saves(Some(rename(None)))
        );
        assert_eq!(editor.focus(), Part::Note);
        let spaced = Annotations::default();
        let mut editor = Editor::open(id(), Part::Name, &spaced);
        typed(&mut editor, " a ", &spaced);
        assert_eq!(
            key(&mut editor, Press::Tab, &spaced),
            saves(Some(rename(Some(" a "))))
        );
    }

    /// ANN-03 (pure supplement): the picker cycles through the fifteen
    /// choices both ways, wrapping at both ends; nothing is sent until the
    /// field is left, then one change with the colour; a swatch clicked is
    /// chosen; the border previews the choice.
    #[test]
    fn ann_03_the_picker_cycles_and_wraps() {
        let stored = Annotations::default();
        let mut editor = Editor::open(id(), Part::Colour, &stored);
        assert_eq!(key(&mut editor, Press::Left, &stored), Step::default());
        assert_eq!(draft(&editor), "bright-white");
        assert_eq!(editor.border(&stored), Some(Color::BrightWhite));
        key(&mut editor, Press::Down, &stored);
        assert_eq!(draft(&editor), "none");
        key(&mut editor, Press::Right, &stored);
        key(&mut editor, Press::Right, &stored);
        key(&mut editor, Press::Up, &stored);
        typed(&mut editor, "x", &stored);
        assert_eq!(draft(&editor), "red");
        let red = Change::new(None, Some(Some(Color::Red)), None).unwrap();
        assert_eq!(key(&mut editor, Press::Enter, &stored), saves(Some(red)));
        assert_eq!(editor.focus(), Part::Note);
        assert_eq!(editor.border(&stored), None, "the session's colour");
        let step = editor.swatch(6, &stored, true);
        assert_eq!(
            (step, editor.focus(), draft(&editor)),
            (Step::default(), Part::Colour, "cyan".to_owned())
        );
        let cyan = Change::new(None, Some(Some(Color::Cyan)), None).unwrap();
        assert_eq!(key(&mut editor, Press::Escape, &stored).save, Some(cyan));
    }

    /// ANN-04 (pure supplement): in the note Enter starts a new line, Up
    /// and Down move by line and the page keys by the lines shown, Home
    /// and End to the line's start and end; Tab saves it.
    #[test]
    fn ann_04_the_note_takes_lines() {
        let stored = Annotations::default();
        let mut editor = Editor::open(id(), Part::Note, &stored);
        typed(&mut editor, "one", &stored);
        key(&mut editor, Press::Enter, &stored);
        typed(&mut editor, "two", &stored);
        key(&mut editor, Press::Enter, &stored);
        typed(&mut editor, "three", &stored);
        key(&mut editor, Press::Up, &stored);
        key(&mut editor, Press::Home, &stored);
        typed(&mut editor, ">", &stored);
        editor.note_rows.set(5);
        key(&mut editor, Press::PageUp, &stored);
        key(&mut editor, Press::End, &stored);
        typed(&mut editor, "!", &stored);
        key(&mut editor, Press::PageDown, &stored);
        key(&mut editor, Press::Down, &stored);
        key(&mut editor, Press::Delete, &stored);
        key(&mut editor, Press::Left, &stored);
        key(&mut editor, Press::Right, &stored);
        key(&mut editor, Press::Back, &stored);
        assert_eq!(draft(&editor), "one!\n>two\nthr");
        assert_eq!(editor.note_lines(&stored), 3);
        let note = Note::new("one!\n>two\nthr".to_owned());
        let change = Change::new(None, None, Some(note)).unwrap();
        assert_eq!(key(&mut editor, Press::Tab, &stored), saves(Some(change)));
        assert_eq!(editor.focus(), Part::Name);
    }

    /// ANN-05 (pure supplement): a key past the name's 64 characters or
    /// the note's 4096 bytes is ignored, and a paste that would not fit is
    /// refused whole, each with the limit's message until the next key; a
    /// pasted name's line breaks and tabs become spaces, a pasted note's CR
    /// LF and CR become LF and its tabs stay, and other control characters
    /// are dropped.
    #[test]
    fn ann_05_limits_and_paste_normalisation() {
        let stored = Annotations::default();
        let mut editor = Editor::open(id(), Part::Name, &stored);
        editor.key(Press::Pasted(b"a\r\nb\tc\x01d\re"), &stored, true);
        assert_eq!(draft(&editor), "a b cd e");
        editor.key(Press::Pasted("x".repeat(57).as_bytes()), &stored, true);
        assert_eq!(editor.message(), Some(NAME_LIMIT));
        assert_eq!(draft(&editor), "a b cd e");
        typed(&mut editor, &"é".repeat(56), &stored);
        assert_eq!(
            (draft(&editor).chars().count(), editor.message()),
            (64, None)
        );
        typed(&mut editor, "z", &stored);
        assert_eq!(editor.message(), Some(NAME_LIMIT));
        key(&mut editor, Press::Back, &stored);
        assert_eq!(editor.message(), None);
        let mut editor = Editor::open(id(), Part::Note, &stored);
        editor.key(Press::Pasted(b"a\r\nb\rc\td\x1be"), &stored, true);
        assert_eq!(draft(&editor), "a\nb\nc\tde");
        editor.key(Press::Pasted("x".repeat(4090).as_bytes()), &stored, true);
        assert_eq!(editor.message(), Some(NOTE_LIMIT));
        typed(&mut editor, &"y".repeat(4088), &stored);
        assert_eq!((draft(&editor).len(), editor.message()), (4096, None));
        key(&mut editor, Press::Enter, &stored);
        assert_eq!(editor.message(), Some(NOTE_LIMIT));
    }

    /// ANN-04 (pure supplement): Revert field restores the focused field's
    /// value from when it was focused; a click on a field focuses it,
    /// saving the one left, and on the focused field does nothing.
    #[test]
    fn ann_04_revert_and_clicks() {
        let stored = values("api", Some(Color::Red), "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        editor.revert();
        assert_eq!(draft(&editor), "api");
        typed(&mut editor, "2", &stored);
        assert_eq!(editor.clicked(Part::Name, &stored, true), Step::default());
        let step = editor.clicked(Part::Note, &stored, true);
        assert_eq!(step, saves(Some(rename(Some("api2")))));
        assert_eq!(
            (editor.focus(), draft(&editor)),
            (Part::Note, "n".to_owned())
        );
        // The name shows the save awaited until its answer comes.
        assert!(!editor.edited(&stored));
        editor.clicked(Part::Name, &stored, true);
        assert_eq!(draft(&editor), "api2");
    }

    /// ANN-06 (pure supplement): a failed save keeps its draft and brings
    /// the focus back to its field, naming the field and never its value;
    /// the first Escape warns, the second discards and closes; a later
    /// successful save ends the pending draft.
    #[test]
    fn ann_06_a_failed_save_keeps_the_draft_and_escape_warns_first() {
        let stored = values("api", None, "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        let change = key(&mut editor, Press::Tab, &stored).save.unwrap();
        let other = rename(Some("other"));
        assert!(!editor.saved(&other, Err("ignored".to_owned()), &stored));
        assert!(!editor.saved(&change, Err("refused".to_owned()), &stored));
        assert_eq!(
            (editor.focus(), draft(&editor)),
            (Part::Name, "apix".to_owned())
        );
        assert_eq!(editor.message(), Some("Name not saved: refused"));
        assert!(editor.failed());
        assert_eq!(key(&mut editor, Press::Escape, &stored), Step::default());
        assert_eq!(editor.message(), Some(DISCARD));
        let discarded = Step {
            save: None,
            close: true,
        };
        assert_eq!(key(&mut editor, Press::Escape, &stored), discarded);
        // Saved again, the draft is pending no more.
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "y", &stored);
        let change = key(&mut editor, Press::Enter, &stored).save.unwrap();
        editor.saved(&change, Err("refused".to_owned()), &stored);
        let again = key(&mut editor, Press::Enter, &stored).save.unwrap();
        assert!(!editor.failed());
        assert!(!editor.saved(&again, Ok(()), &stored));
    }

    /// ANN-04 and ANN-08 (pure supplement): Escape saves the focused field
    /// and closes once its save is answered, or at once with nothing to
    /// save or nothing that can be saved; read-only, nothing is edited and
    /// nothing is sent, though Tab still moves; exit and the jump save
    /// first.
    #[test]
    fn ann_08_escape_saves_then_closes_and_read_only_edits_nothing() {
        let stored = values("api", None, "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        let closed = Step {
            save: None,
            close: true,
        };
        assert_eq!(key(&mut editor, Press::Escape, &stored), closed);
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        let step = key(&mut editor, Press::Escape, &stored);
        assert_eq!(
            (step.save.clone(), step.close),
            (Some(rename(Some("apix"))), false)
        );
        assert!(editor.saved(&step.save.unwrap(), Ok(()), &stored));
        let mut editor = Editor::open(id(), Part::Name, &stored);
        editor.key(Press::Typed(b"x"), &stored, false);
        assert_eq!(draft(&editor), "api");
        editor.key(Press::Tab, &stored, false);
        assert_eq!(editor.focus(), Part::Colour);
        assert_eq!(editor.key(Press::Escape, &stored, false), closed);
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        assert!(editor.edited(&stored));
        assert_eq!(
            editor.key(Press::Escape, &stored, false),
            closed,
            "discarded"
        );
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "z", &stored);
        assert_eq!(editor.finish(&stored, true), Some(rename(Some("apiz"))));
        assert_eq!(editor.finish(&stored, false), None);
    }

    /// ANN-07 (pure supplement): a change from another monitor to the
    /// focused field keeps its draft and says so, and Revert field then
    /// restores the new value; a change to another field says nothing.
    #[test]
    fn ann_07_a_change_elsewhere_keeps_the_draft() {
        let stored = values("api", None, "n");
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        let changed = values("web", None, "n");
        let colour = Fields {
            color: true,
            ..Fields::default()
        };
        editor.elsewhere(colour, &changed);
        assert_eq!(editor.message(), None);
        let name = Fields {
            name: true,
            ..Fields::default()
        };
        editor.elsewhere(name, &changed);
        assert_eq!(
            (editor.message(), draft(&editor)),
            (Some(CHANGED), "apix".to_owned())
        );
        editor.revert();
        assert_eq!(draft(&editor), "web");
        assert_eq!(Part::Note.label(), "Note");
    }
}
