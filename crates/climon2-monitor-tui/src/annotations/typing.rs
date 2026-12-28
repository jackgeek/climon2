//! What the keys and pastes do to the annotations editor's focused field
//! (annotations.md, "Keys" and "Limits"): text within the limits, a paste
//! cleaned and then cut to what fits, and the keys that move and delete.
//! Pure.
use super::{Annotations, Draft, Editor, Press, Step, Text};
use crate::router::{Begin, Pasted};
use climon2_monitor::annotations::{NAME_SCALARS, NOTE_BYTES};

impl Editor {
    /// A key that edits the focused field, which in the picker chooses.
    /// Text goes in as far as it fits, with no message for what does not.
    pub(super) fn edit(&mut self, press: Press<'_>, values: &Annotations) -> Step {
        self.wheeled = false;
        let paste = &mut self.paste;
        let cut = match &mut self.draft {
            Some(Draft::Name(name)) => named(name, press, paste),
            Some(Draft::Colour) => return Step::saving(self.cycle(press, values)),
            Some(Draft::Note(note)) => {
                let shown = (self.note_rows.get(), self.note_width.get());
                noted(note, press, paste, shown)
            }
            None => return Step::default(),
        };
        paste.cut(cut);
        Step::default()
    }
}

/// A key in the name: text as far as it fits, Backspace, Delete and the
/// cursor keys. Says whether text was cut.
fn named(name: &mut Text, press: Press<'_>, paste: &mut Paste) -> bool {
    let text = match press {
        Press::Typed(bytes) => line(bytes, false),
        Press::Pasted(part) => line(&paste.next(part), true),
        press => {
            moved(name, press);
            along(name, press, usize::MAX);
            return false;
        }
    };
    let taken = name.as_str().chars().count();
    fitted(name, &text, NAME_SCALARS - taken, |_| 1)
}

/// A key in the note: text as far as it fits, Enter's line feed,
/// Backspace, Delete and the cursor keys, as the field shows `page` rows
/// `width` cells wide. Says whether text was cut.
fn noted(
    note: &mut Text,
    press: Press<'_>,
    paste: &mut Paste,
    (page, width): (usize, usize),
) -> bool {
    let text = match press {
        Press::Typed(bytes) => line(bytes, false),
        Press::Pasted(part) => lines(&paste.next(part)),
        Press::Enter => "\n".to_owned(),
        press => {
            moved(note, press);
            along(note, press, width);
            paged(note, press, (page, width));
            return false;
        }
    };
    let taken = note.as_str().len();
    fitted(note, &text, NOTE_BYTES - taken, char::len_utf8)
}

/// Inserts the longest start of `text` whose characters, each taking what
/// `size` says, fit in `room`. Says whether that cut it.
fn fitted(field: &mut Text, text: &str, room: usize, size: fn(char) -> usize) -> bool {
    let mut taken = 0;
    let over = text.char_indices().find(|(_, character)| {
        taken += size(*character);
        taken > room
    });
    field.insert(&text[..over.map_or(text.len(), |(at, _)| at)]);
    over.is_some()
}

/// The paste under way, which can come in several parts: the bytes held
/// back for the next part, or none while the rest of it is dropped.
#[derive(Debug, Default)]
pub(super) struct Paste(Option<Vec<u8>>);

impl Paste {
    /// The bytes to take for `part`: those held back and its own, less those
    /// that only the next part can tell the meaning of. A part of a paste
    /// that did not begin here, or was cut, has none.
    fn next(&mut self, part: &Pasted) -> Vec<u8> {
        if part.begin != Begin::Continued {
            self.0 = Some(Vec::new());
        }
        let Some(mut bytes) = self.0.take() else {
            return Vec::new();
        };
        bytes.extend(&part.bytes);
        if !part.ends {
            let held = bytes.split_off(bytes.len() - unfinished(&bytes));
            self.0 = Some(held);
        }
        bytes
    }

    /// The paste was cut if `cut`: the rest of it is dropped.
    fn cut(&mut self, cut: bool) {
        self.0.take_if(|_| cut);
    }
}

/// How many of the last of `bytes` wait for those after them: a carriage
/// return, which a line feed may follow, or the start of a character.
fn unfinished(bytes: &[u8]) -> usize {
    if bytes.ends_with(b"\r") {
        return 1;
    }
    let last = bytes.utf8_chunks().last().map(|chunk| chunk.invalid());
    last.filter(|left| begun(left))
        .map_or_else(usize::default, <[u8]>::len)
}

/// Whether `bytes` are the start of a character, and not all of it.
fn begun(bytes: &[u8]) -> bool {
    let whole = std::str::from_utf8(bytes);
    whole.is_err_and(|error| error.error_len().is_none())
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
    use super::super::{
        Change, Note, Part,
        tests::{draft, id, key, paste, pasted, saves, typed, values},
    };
    use super::*;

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

    /// ANN-05 (pure supplement, #1496): a key past the name's 64 characters
    /// or the note's 4,096 bytes is ignored, one that fits after it is not,
    /// and Enter in a full note is ignored too; none has a message.
    #[test]
    fn ann_05_a_key_past_a_limit_is_ignored_with_no_message() {
        let stored = Annotations::default();
        let mut editor = Editor::open(id(), Part::Name, &stored);
        for _ in 0..63 {
            typed(&mut editor, "é", &stored);
        }
        for text in ["y", "z"] {
            typed(&mut editor, text, &stored);
            let full = format!("{}y", "é".repeat(63));
            assert_eq!((draft(&editor), editor.message()), (full, None));
        }
        key(&mut editor, Press::Back, &stored);
        typed(&mut editor, "z", &stored);
        assert!(draft(&editor).ends_with("éz"));

        let nearly = values("", None, &"n".repeat(4094));
        let mut editor = Editor::open(id(), Part::Note, &nearly);
        for (text, added) in [("界", ""), ("a", "a"), ("é", "a"), ("b", "ab")] {
            typed(&mut editor, text, &nearly);
            assert_eq!(draft(&editor)[4094..], *added, "after {text}");
            assert_eq!(editor.message(), None);
        }
        for press in [Press::Enter, Press::Typed(b"c")] {
            key(&mut editor, press, &nearly);
            assert!(draft(&editor).ends_with("nab"));
            assert_eq!(editor.message(), None);
        }
    }

    /// ANN-05 (pure supplement, #1496): a paste is cleaned for its field: in
    /// a name line breaks and tabs become spaces, in a note CR LF and CR
    /// become LF and tabs stay, and other control characters are dropped;
    /// then it is cut to the longest start that fits, on whole characters,
    /// at the cursor and with no message.
    #[test]
    fn ann_05_a_paste_is_cleaned_then_cut_to_what_fits() {
        let stored = Annotations::default();
        for (part, clean, limit) in [
            (Part::Name, "a b cd e", 64),
            (Part::Note, "a\nb\tcd\ne", 4096),
        ] {
            let mut editor = Editor::open(id(), part, &stored);
            pasted(&mut editor, "a\r\nb\tc\x01d\re\u{85}", &stored);
            assert_eq!(draft(&editor), clean);
            key(&mut editor, Press::Left, &stored);
            // The control character, dropped first, counts for nothing.
            let room = limit - clean.len();
            pasted(&mut editor, &format!("\x01{}y", "x".repeat(room)), &stored);
            let (before, after) = clean.split_at(clean.len() - 1);
            let filled = format!("{before}{}{after}", "x".repeat(room));
            assert_eq!((draft(&editor), editor.message()), (filled, None));
            pasted(&mut editor, "y", &stored);
            assert_eq!(draft(&editor).len(), limit);
        }
        let nearly = values("", None, &"n".repeat(4091));
        let mut editor = Editor::open(id(), Part::Note, &nearly);
        pasted(&mut editor, "界界z", &nearly);
        assert_eq!(draft(&editor)[4091..], *"界", "z is not taken");
        assert_eq!(editor.message(), None);
        let mut editor = Editor::open(id(), Part::Name, &stored);
        pasted(&mut editor, &"界".repeat(65), &stored);
        assert_eq!(draft(&editor), "界".repeat(64), "characters count");
    }

    /// ANN-05 (pure supplement, #1496): a paste read in parts is as one:
    /// a CR LF or a character split between them is whole, bytes that can
    /// begin none are replaced at once, and once cut nothing more of it goes
    /// in, though it would fit.
    #[test]
    fn ann_05_a_paste_in_parts_is_cleaned_and_cut_as_one() {
        let stored = Annotations::default();
        let parted = |parts: &[&[u8]], stored: &Annotations| {
            let mut editor = Editor::open(id(), Part::Note, stored);
            for (at, bytes) in parts.iter().enumerate() {
                let part = paste(bytes, at == 0, at + 1 == parts.len());
                editor.key(Press::Pasted(&part), stored, true);
            }
            draft(&editor)
        };
        let whole = |parts: &[&[u8]]| parted(parts, &stored);
        assert_eq!(whole(&[b"a\r", b"\nb", b"\rc\r"]), "a\nb\nc\n");
        let crab = "🦀".as_bytes();
        for at in 1..4 {
            let first = [b"a", &crab[..at]].concat();
            assert_eq!(whole(&[&first, &crab[at..], b"b"]), "a🦀b", "at {at}");
        }
        assert_eq!(whole(&[b"\xff", b"a"]), "\u{fffd}a");
        assert_eq!(whole(&[b"", b"\xe7", b""]), "\u{fffd}");
        let nearly = values("", None, &"n".repeat(4094));
        let cut = parted(&["界".as_bytes(), b"a", b"b"], &nearly);
        assert_eq!(cut.len(), 4094);
        let filled = parted(&[b"a", b"b", b"c"], &nearly);
        assert_eq!(filled[4094..], *"ab");
    }

    /// ANN-05 (pure supplement, #1496): the note's limit counts the bytes
    /// already in it, and a paste after an escape prefix is taken as any.
    #[test]
    fn ann_05_the_notes_own_bytes_count() {
        let nearly = values("", None, &"界".repeat(1365));
        let mut editor = Editor::open(id(), Part::Note, &nearly);
        let prefixed = Pasted {
            begin: Begin::Prefixed(0x1d),
            ..paste(b"ab", true, true)
        };
        editor.key(Press::Pasted(&prefixed), &nearly, true);
        assert_eq!(draft(&editor)[4095..], *"a");
    }

    /// ANN-05 (pure supplement, #1496): a paste a field did not see begin
    /// is dropped, as is the rest of one another field took the start of;
    /// the next paste goes in.
    #[test]
    fn ann_05_a_paste_belongs_to_the_field_it_began_in() {
        let stored = Annotations::default();
        let mut editor = Editor::open(id(), Part::Name, &stored);
        let rest = paste(b"rest", false, true);
        editor.key(Press::Pasted(&rest), &stored, true);
        assert_eq!(draft(&editor), "");
        editor.key(Press::Pasted(&paste(b"na", true, false)), &stored, true);
        editor.clicked(Part::Note, &stored, true);
        editor.key(Press::Pasted(&rest), &stored, true);
        assert_eq!(draft(&editor), "");
        pasted(&mut editor, "note", &stored);
        assert_eq!(draft(&editor), "note");
    }

    /// ANN-05 (pure supplement, #1496): a key that moves the cursor between
    /// two parts of a paste cuts nothing: the rest goes in where it is now.
    #[test]
    fn ann_05_a_move_within_a_paste_does_not_cut_it() {
        let stored = Annotations::default();
        for part in [Part::Name, Part::Note] {
            let mut editor = Editor::open(id(), part, &stored);
            editor.key(Press::Pasted(&paste(b"ac", true, false)), &stored, true);
            key(&mut editor, Press::Left, &stored);
            editor.key(Press::Pasted(&paste(b"b", false, true)), &stored, true);
            assert_eq!(draft(&editor), "abc");
        }
    }
}
