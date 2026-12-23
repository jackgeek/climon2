//! The annotations editor (#861; docs/for-humans/behaviour/monitor/
//! annotations.md): the panel under the session that edits one session's
//! name, colour and note. The name and note are saved
//! when the focus leaves them and when the editor closes, sending only that
//! field and only when it differs from the value stored; a failed save
//! keeps its draft and the focus, and Escape then warns before it discards.
//! A colour is saved the moment it is chosen, one save at a time (#1203).
//! The editor stays open without the keys, with no draft, on whichever
//! session is selected (#1495).
//! Keys and clicks change the editor; what it asks the library to save
//! comes back as changes. Pure.
mod draw;
mod keys;
mod layout;
mod picker;
mod text;
pub(crate) mod wrap;

pub(crate) use draw::{Look, drawn as draw_colour, named as colour_name};
pub(crate) use keys::Leave;
pub(crate) use layout::{Layout, Shown};

use crate::router::{Key, Routed};
use climon2_monitor::{
    SessionAt,
    annotations::{Annotations, Change, Color, Fields, NAME_SCALARS, NOTE_BYTES, Name, Note},
};
use picker::coloured;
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

/// The focused field's draft: what the user has typed and not yet saved.
/// The colour has none: it is saved as it is chosen.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Draft {
    Name(Text),
    Colour,
    Note(Text),
}

impl Draft {
    /// `part`'s value in `values`, as a draft.
    fn of(part: Part, values: &Annotations) -> Self {
        let text = |text: Option<&str>| Text::holding(text.unwrap_or_default());
        match part {
            Part::Name => Self::Name(text(values.name.as_ref().map(Name::as_str))),
            Part::Colour => Self::Colour,
            Part::Note => Self::Note(text(values.note.as_ref().map(Note::as_str))),
        }
    }

    /// The change that saves it: a cleared field as unset, text exactly
    /// as typed; none for text no field can hold, nor for the colour.
    fn change(&self) -> Option<Change> {
        let text = |text: &Text| (!text.as_str().is_empty()).then(|| text.as_str().to_owned());
        match self {
            Self::Name(name) => {
                set(text(name), Name::new).map(|name| Change::new(Some(name), None, None))
            }
            Self::Colour => None,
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

/// What the editor asks for after a key, a click or a save's answer: the
/// changes to save, in order, and where the keys go now, if they leave it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Step {
    pub(crate) saves: Vec<Change>,
    pub(crate) leave: Option<Leave>,
}

impl Step {
    /// Saves `changes`, if any, and keeps the keys.
    fn saving(changes: impl IntoIterator<Item = Change>) -> Self {
        Self {
            saves: changes.into_iter().collect(),
            leave: None,
        }
    }
}

/// The annotations editor, open on one session: the one it was opened on
/// while it holds the keys, otherwise the selected one.
#[derive(Debug)]
pub(crate) struct Editor {
    id: SessionAt,
    /// The field that has the keys, or last had them.
    focus: Part,
    /// The focused field's draft: none while the editor does not hold the
    /// keys.
    draft: Option<Draft>,
    /// The values when the focused field was focused, whose own Revert
    /// field restores; a change from another monitor to the name or note
    /// being edited replaces them.
    revert: Annotations,
    message: Option<String>,
    /// While a failed save's draft is pending, whether Escape has warned
    /// since: it warns before it discards.
    failed: Option<bool>,
    /// The saves asked for and not yet answered, by field.
    saving: Vec<(Part, Change)>,
    /// The latest colour chosen while an earlier one's save is unanswered:
    /// it is sent once that is.
    waiting: Option<Option<Color>>,
    /// Where the keys go once the saves are answered; meanwhile it takes
    /// no key.
    leaving: Option<Leave>,
    /// The first row shown of the wrapped note, how many show and how wide
    /// they are, as last drawn.
    note_top: Cell<usize>,
    note_rows: Cell<usize>,
    note_width: Cell<usize>,
}

impl Editor {
    /// The editor open on `id`, whose annotations are `values`, focused on
    /// `part`.
    pub(crate) fn open(id: SessionAt, part: Part, values: &Annotations) -> Self {
        Self {
            id,
            focus: part,
            draft: Some(Draft::of(part, values)),
            revert: values.clone(),
            message: None,
            failed: None,
            saving: Vec::new(),
            waiting: None,
            leaving: None,
            note_top: Cell::new(0),
            note_rows: Cell::new(1),
            note_width: Cell::new(usize::MAX),
        }
    }

    /// The session it edits.
    pub(crate) fn id(&self) -> &SessionAt {
        &self.id
    }

    /// The field that has the keys, or last had them.
    pub(crate) fn focus(&self) -> Part {
        self.focus
    }

    /// Whether a failed save's draft is pending.
    pub(crate) fn failed(&self) -> bool {
        self.failed.is_some()
    }

    /// A key, with the session's stored `values`, which can be saved when
    /// `writable`: any message goes first. Once the keys are to leave, none
    /// acts: what is typed next was not meant for the field.
    pub(crate) fn key(&mut self, press: Press<'_>, values: &Annotations, writable: bool) -> Step {
        if self.leaving.is_some() {
            return Step::default();
        }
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
            return self.edit(press, values);
        }
        Step::default()
    }

    /// A click on `part` focuses it, saving the field it leaves; the keys
    /// stay, if they were to leave.
    pub(crate) fn clicked(&mut self, part: Part, values: &Annotations, writable: bool) -> Step {
        self.message = None;
        self.leaving = None;
        if self.focused() == Some(part) {
            return Step::default();
        }
        let left = self.leave(values, writable);
        self.refocus(part, values);
        Step::saving(left)
    }

    /// Revert field: the focused field's value from when it was focused,
    /// which for the colour is a choice like any other.
    pub(crate) fn revert(&mut self, values: &Annotations, writable: bool) -> Step {
        if self.leaving.is_some() {
            return Step::default();
        }
        self.message = None;
        self.draft = Some(Draft::of(self.focus, &self.revert));
        if writable && self.focus == Part::Colour {
            return Step::saving(self.choose(self.revert.color, values));
        }
        Step::default()
    }

    /// The editor closes now for exit, the attention jump or a host too
    /// small: the focused field and a colour still waiting are saved first,
    /// if they can be.
    pub(crate) fn finish(&mut self, values: &Annotations, writable: bool) -> Vec<Change> {
        let left = self.leave(values, writable);
        let waiting = self.waiting.take().filter(|_| writable);
        left.into_iter().chain(waiting.and_then(coloured)).collect()
    }

    /// A save the editor asked for came to `result`, the session's values
    /// now `values`: a colour chosen meanwhile is saved in its turn, and
    /// keys that are to leave go once the last save is done. A failure
    /// keeps them in the editor and says why.
    pub(crate) fn saved(
        &mut self,
        change: &Change,
        result: Result<(), String>,
        values: &Annotations,
    ) -> Step {
        let Some(at) = self.saving.iter().position(|(_, each)| each == change) else {
            return Step::default();
        };
        let (part, change) = self.saving.remove(at);
        if let Err(why) = result {
            self.unsaved(part, &change, values);
            self.message = Some(format!("{} not saved: {why}", part.label()));
            self.leaving = None;
            return Step::default();
        }
        let saves = Vec::from_iter(self.turn(part, values));
        let leave = self.left();
        Step { saves, leave }
    }

    /// The save of `part` as `change` failed: the focus comes back to the
    /// name or note with its draft, while the picker, which has none, goes
    /// back to the colour stored.
    fn unsaved(&mut self, part: Part, change: &Change, values: &Annotations) {
        if part == Part::Colour {
            self.waiting = None;
            return;
        }
        self.refocus(part, values);
        let mut kept = values.clone();
        kept.apply(change);
        self.draft = Some(Draft::of(part, &kept));
        self.failed = Some(false);
    }

    /// Another monitor changed `fields`, now `values`: the name or note
    /// being edited keeps its draft, says so, and Revert field restores the
    /// new value. The picker shows a new colour in place.
    pub(crate) fn elsewhere(&mut self, fields: Fields, values: &Annotations) {
        let text = self.focused().filter(|part| *part != Part::Colour);
        if text.is_some_and(|part| part.among(fields)) {
            self.message = Some(CHANGED.to_owned());
            self.revert = values.clone();
        }
    }

    /// Escape: after a failed save, warns once, then discards and closes;
    /// otherwise saves the focused field and closes once every save is
    /// answered, or at once when nothing can be saved.
    fn escape(&mut self, values: &Annotations, writable: bool) -> Step {
        if let Some(warned) = &mut self.failed {
            let warned = std::mem::replace(warned, true);
            self.message = (!warned).then(|| DISCARD.to_owned());
            return Step {
                saves: Vec::new(),
                leave: warned.then_some(Leave::Closed),
            };
        }
        if !writable {
            return Step {
                saves: Vec::new(),
                leave: Some(Leave::Closed),
            };
        }
        self.release(Leave::Closed, values, writable)
    }

    /// Tab, Shift+Tab, or Enter in the name or colour: saves the field
    /// left and moves on; a draft that cannot be saved keeps the keys.
    fn moved(&mut self, forward: bool, values: &Annotations, writable: bool) -> Step {
        if self.stuck(values, writable) {
            return Step::default();
        }
        let left = self.leave(values, writable);
        self.refocus(self.focus.next(forward), values);
        Step::saving(left)
    }

    /// The focus moves to `part`, its draft its value now.
    fn refocus(&mut self, part: Part, values: &Annotations) {
        self.focus = part;
        self.revert = self.shown(values);
        self.draft = Some(Draft::of(part, &self.revert));
        self.note_top.set(0);
    }

    /// The focused field's change, when it can be saved and its draft
    /// differs from the value stored or being saved: it is awaited from now
    /// on, and a failed save's draft is pending no longer.
    fn leave(&mut self, values: &Annotations, writable: bool) -> Option<Change> {
        let changed = writable && self.edited(values);
        let change = self.draft.as_ref()?.change().filter(|_| changed)?;
        self.saving.push((self.focus, change.clone()));
        self.failed = None;
        Some(change)
    }

    /// What the fields show without a draft: the values stored, under the
    /// saves awaited and the colour waiting for its turn.
    fn shown(&self, values: &Annotations) -> Annotations {
        let mut shown = values.clone();
        for (_, change) in &self.saving {
            shown.apply(change);
        }
        shown.color = self.waiting.unwrap_or(shown.color);
        shown
    }

    /// Whether the focused field's draft differs from what it would show.
    pub(crate) fn edited(&self, values: &Annotations) -> bool {
        let shown = Draft::of(self.focus, &self.shown(values));
        let draft = self.draft.as_ref();
        draft.is_some_and(|draft| !draft.same(&shown))
    }
}

impl Editor {
    /// A key that edits the focused field, which in the picker chooses.
    fn edit(&mut self, press: Press<'_>, values: &Annotations) -> Step {
        match &mut self.draft {
            Some(Draft::Name(name)) => self.message = named(name, press),
            Some(Draft::Colour) => return Step::saving(self.cycle(press, values)),
            Some(Draft::Note(note)) => {
                let shown = (self.note_rows.get(), self.note_width.get());
                self.message = noted(note, press, shown);
            }
            None => {}
        }
        Step::default()
    }
}

/// A key in the name: text within the limit, Backspace, Delete and the
/// cursor keys; returns the limit's message for text past it.
fn named(name: &mut Text, press: Press<'_>) -> Option<String> {
    let text = match press {
        Press::Typed(bytes) => line(bytes, false),
        Press::Pasted(bytes) => line(bytes, true),
        press => {
            moved(name, press);
            along(name, press, usize::MAX);
            return None;
        }
    };
    let fits = name.as_str().chars().count() + text.chars().count() <= NAME_SCALARS;
    within(name, &text, fits, NAME_LIMIT)
}

/// A key in the note: text within the limit, Enter's line feed,
/// Backspace, Delete and the cursor keys, as the field shows `page` rows
/// `width` cells wide; returns the limit's message for text past it.
fn noted(note: &mut Text, press: Press<'_>, (page, width): (usize, usize)) -> Option<String> {
    let text = match press {
        Press::Typed(bytes) => line(bytes, false),
        Press::Pasted(bytes) => lines(bytes),
        Press::Enter => "\n".to_owned(),
        press => {
            moved(note, press);
            along(note, press, width);
            paged(note, press, (page, width));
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
const MOTIONS: [(Press<'static>, Motion); 4] = [
    (Press::Back, Text::back),
    (Press::Delete, Text::delete),
    (Press::Left, Text::left),
    (Press::Right, Text::right),
];

/// What a key of [`MOTIONS`] does to a field's text.
fn moved(text: &mut Text, press: Press<'_>) {
    if let Some((_, motion)) = MOTIONS.iter().find(|(each, _)| *each == press) {
        motion(text);
    }
}

/// Home and End go to the start and end of the cursor's row, in a field
/// `width` cells wide.
fn along(text: &mut Text, press: Press<'_>, width: usize) {
    match press {
        Press::Home => text.home(width),
        Press::End => text.end(width),
        _ => {}
    }
}

/// Up and Down move a row in the note, `width` cells wide, and the page
/// keys `page` rows.
fn paged(text: &mut Text, press: Press<'_>, (page, width): (usize, usize)) {
    let page = isize::try_from(page).unwrap_or(isize::MAX);
    let rows = [
        (Press::Up, 1),
        (Press::Down, -1),
        (Press::PageUp, page),
        (Press::PageDown, -page),
    ];
    if let Some((_, rows)) = rows.iter().find(|(each, _)| *each == press) {
        text.rows(*rows, width);
    }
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

    pub(super) fn id() -> SessionAt {
        SessionAt::local("00000000-0000-4000-8000-0000000000e1".parse().unwrap())
    }

    pub(super) fn values(name: &str, colour: Option<Color>, note: &str) -> Annotations {
        Annotations {
            name: Name::new(name.to_owned()),
            color: colour,
            note: Note::new(note.to_owned()),
        }
    }

    pub(super) fn rename(name: Option<&str>) -> Change {
        let name = name.map(|name| Name::new(name.to_owned()).unwrap());
        Change::new(Some(name), None, None).unwrap()
    }

    pub(super) fn typed(editor: &mut Editor, text: &str, values: &Annotations) -> Step {
        editor.key(Press::Typed(text.as_bytes()), values, true)
    }

    pub(super) fn key(editor: &mut Editor, press: Press<'_>, values: &Annotations) -> Step {
        editor.key(press, values, true)
    }

    pub(super) fn draft(editor: &Editor) -> String {
        match &editor.draft {
            Some(Draft::Name(text) | Draft::Note(text)) => text.as_str().to_owned(),
            Some(Draft::Colour) | None => String::new(),
        }
    }

    pub(super) fn saves(change: Option<Change>) -> Step {
        Step::saving(change)
    }

    pub(super) const CLOSED: Step = Step {
        saves: Vec::new(),
        leave: Some(Leave::Closed),
    };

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
        typed(&mut editor, "\x07\t!", &stored);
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
        let note = Note::new("one!\n>two\nthr".to_owned());
        let change = Change::new(None, None, Some(note)).unwrap();
        assert_eq!(key(&mut editor, Press::Tab, &stored), saves(Some(change)));
        assert_eq!(editor.focus(), Part::Name);
        // Before any frame a page is one line; Down goes one line too, and
        // a typed tab is dropped.
        let stored = values("", None, "a\nb\nc\nd");
        let mut editor = Editor::open(id(), Part::Note, &stored);
        key(&mut editor, Press::PageUp, &stored);
        typed(&mut editor, "1\t", &stored);
        key(&mut editor, Press::PageUp, &stored);
        key(&mut editor, Press::PageUp, &stored);
        key(&mut editor, Press::Down, &stored);
        typed(&mut editor, "2", &stored);
        assert_eq!(draft(&editor), "a\nb2\nc1\nd");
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
        assert_eq!(editor.revert(&stored, true), Step::default());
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
        let change = key(&mut editor, Press::Tab, &stored).saves.remove(0);
        let other = rename(Some("other"));
        for (change, why) in [(&other, "ignored"), (&change, "refused")] {
            let step = editor.saved(change, Err(why.to_owned()), &stored);
            assert_eq!(step, Step::default());
        }
        assert_eq!(
            (editor.focus(), draft(&editor)),
            (Part::Name, "apix".to_owned())
        );
        assert_eq!(editor.message(), Some("Name not saved: refused"));
        assert!(editor.failed());
        assert_eq!(key(&mut editor, Press::Escape, &stored), Step::default());
        assert_eq!(editor.message(), Some(DISCARD));
        assert_eq!(key(&mut editor, Press::Escape, &stored), CLOSED);
        // Saved again, the draft is pending no more.
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "y", &stored);
        let change = key(&mut editor, Press::Enter, &stored).saves.remove(0);
        editor.saved(&change, Err("refused".to_owned()), &stored);
        let again = key(&mut editor, Press::Enter, &stored).saves.remove(0);
        assert!(!editor.failed());
        assert_eq!(editor.saved(&again, Ok(()), &stored), Step::default());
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
        assert_eq!(key(&mut editor, Press::Escape, &stored), CLOSED);
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        let renamed = rename(Some("apix"));
        let step = key(&mut editor, Press::Escape, &stored);
        assert_eq!(step, saves(Some(renamed.clone())));
        assert_eq!(editor.saved(&renamed, Ok(()), &stored), CLOSED);
        let mut editor = Editor::open(id(), Part::Name, &stored);
        editor.key(Press::Typed(b"x"), &stored, false);
        assert_eq!(draft(&editor), "api");
        editor.key(Press::Tab, &stored, false);
        assert_eq!(editor.focus(), Part::Colour);
        assert_eq!(editor.key(Press::Escape, &stored, false), CLOSED);
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "x", &stored);
        assert!(editor.edited(&stored));
        assert_eq!(
            editor.key(Press::Escape, &stored, false),
            CLOSED,
            "discarded"
        );
        let mut editor = Editor::open(id(), Part::Name, &stored);
        typed(&mut editor, "z", &stored);
        assert_eq!(editor.finish(&stored, true), [rename(Some("apiz"))]);
        assert_eq!(editor.finish(&stored, false), []);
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
        editor.revert(&changed, true);
        assert_eq!(draft(&editor), "web");
        assert_eq!(Part::Note.label(), "Note");
    }
}
