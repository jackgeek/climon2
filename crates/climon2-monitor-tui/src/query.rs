//! The search field at the top of the command palette and of the key
//! bindings screen (keys.md, "Command palette" and "Key bindings screen"):
//! typing, Backspace, Left, Right, Home and End edit it, and a paste goes in
//! as one line, as in the session search. It is drawn as a [field], and so is
//! the session search. The letters a query matched are marked here too, and
//! a list with none says so.
use crate::{
    dialog::cells,
    field,
    paint::HostCursor,
    router::{Begin, Key, Pasted, Routed},
    theme,
};
use climon2_monitor::search::{Edit, Search};
use ratatui::{buffer::Buffer, layout::Rect, style::Style};

/// What a list of commands says when the query matches none.
pub(crate) const NO_COMMAND: &str = "No command matches";

/// What an editing key does to the query.
type Editing = fn(&mut Search) -> Edit;

/// The cursor keys that edit, by their final byte.
const CURSOR_KEYS: [(u8, Editing); 4] = [
    (b'C', Search::right),
    (b'D', Search::left),
    (b'H', Search::home),
    (b'F', Search::end),
];

/// The other keys that edit, by their bytes: Backspace (DEL or BS), and
/// Home and End in their `CSI ~` forms.
const KEYS: [(&[u8], Editing); 4] = [
    (b"\x7f", Search::backspace),
    (b"\x08", Search::backspace),
    (b"\x1b[1~", Search::home),
    (b"\x1b[4~", Search::end),
];

fn found<T: PartialEq>(keys: &[(T, Editing)], key: &T) -> Option<Editing> {
    let mut keys = keys.iter();
    keys.find(|(each, _)| each == key).map(|(_, edit)| *edit)
}

/// Edits `query` with a key or a paste; any other input changes nothing.
pub(crate) fn edit(query: &mut Search, input: &Routed) -> Edit {
    match input {
        Routed::Key(Key::Cursor(last)) => edited(query, found(&CURSOR_KEYS, last)),
        Routed::Key(Key::Bytes(bytes)) => typed(query, bytes),
        Routed::Paste(pasted) => paste(query, pasted),
        _ => Edit::Unchanged,
    }
}

fn edited(query: &mut Search, edit: Option<Editing>) -> Edit {
    edit.map_or(Edit::Unchanged, |edit| edit(query))
}

/// A key sent as `bytes`: one that edits, or text.
fn typed(query: &mut Search, bytes: &[u8]) -> Edit {
    match found(&KEYS, &bytes) {
        Some(edit) => edit(query),
        None => text(query, bytes),
    }
}

/// A typed character goes in; an escape sequence is none.
pub(crate) fn text(query: &mut Search, bytes: &[u8]) -> Edit {
    if bytes.first() == Some(&0x1b) {
        return Edit::Unchanged;
    }
    let edits = bytes.iter().map(|byte| query.typed(*byte));
    edits.last().unwrap_or(Edit::Unchanged)
}

/// A bracketed paste fills the query as one line once it ends.
fn paste(query: &mut Search, pasted: &Pasted) -> Edit {
    if pasted.begin != Begin::Continued {
        query.paste_start();
    }
    query.paste_data(&pasted.bytes);
    if pasted.ends {
        query.paste_end()
    } else {
        Edit::Unchanged
    }
}

/// The query between its brackets, scrolled to keep its cursor in view, or
/// while it is empty `placeholder`; returns the cursor, unless the line has
/// no room.
pub(crate) fn draw(
    query: &Search,
    placeholder: &str,
    area: Rect,
    buffer: &mut Buffer,
) -> Option<HostCursor> {
    let placeholder = query.text().is_empty().then_some(placeholder);
    let place = (area, Style::new().bold());
    field::draw(query.shown(field::room(area)), placeholder, place, buffer)
}

/// Draws in `style` the `letters` a query matched, by their index in the
/// name at the start of `row`, which shows its first `shown` cells.
pub(crate) fn mark(letters: &[usize], shown: usize, row: Rect, style: Style, buffer: &mut Buffer) {
    let letters = letters.iter().filter(|letter| **letter < shown);
    for letter in letters {
        let cell = Rect::new(row.x + cells(*letter), row.y, 1, 1);
        theme::lay(buffer, cell, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(bytes: &[u8]) -> Routed {
        Routed::Key(Key::Bytes(bytes.to_vec()))
    }

    /// KEY-07 and KEY-08 (pure supplement, #1501): typed characters and
    /// Backspace change the query at its cursor, which Left, Right, Home and
    /// End move; a paste goes in as one line once it ends; any other input,
    /// and a key that means nothing here, changes nothing.
    #[test]
    fn key_08_keys_and_pastes_edit_the_query() {
        let mut query = Search::new(64);
        let mut after = |input: Routed, wanted: Edit| {
            assert_eq!(edit(&mut query, &input), wanted, "{input:?}");
            let (_, cursor) = query.shown(60);
            (query.text().to_owned(), cursor)
        };
        let is = |text: &str, cursor| (text.to_owned(), cursor);
        let (changed, unchanged) = (Edit::Changed, Edit::Unchanged);
        let cursor = |last| Routed::Key(Key::Cursor(last));
        assert_eq!(after(key(b"a"), changed), is("a", 1));
        assert_eq!(after(key(b"b"), changed), is("ab", 2));
        assert_eq!(after(cursor(b'D'), unchanged), is("ab", 1));
        assert_eq!(after(cursor(b'H'), unchanged), is("ab", 0));
        assert_eq!(after(cursor(b'C'), unchanged), is("ab", 1));
        assert_eq!(after(cursor(b'F'), unchanged), is("ab", 2));
        assert_eq!(after(key(b"\x1b[1~"), unchanged), is("ab", 0));
        assert_eq!(after(key(b"\x1b[4~"), unchanged), is("ab", 2));
        assert_eq!(after(key(b"\x7f"), changed), is("a", 1));
        assert_eq!(after(key(b"\x08"), changed), is("", 0));
        let pasted = |begin, bytes: &[u8], ends| {
            Routed::Paste(Pasted {
                begin,
                bytes: bytes.to_vec(),
                ends,
            })
        };
        assert_eq!(
            after(pasted(Begin::Started, b"ex", false), unchanged),
            is("", 0)
        );
        assert_eq!(
            after(pasted(Begin::Continued, b"it\r\n", true), changed),
            is("exit ", 5)
        );
        for nothing in [
            cursor(b'A'),
            key(b"\x1b[5~"),
            key(b"\r"),
            Routed::Key(Key::Escape),
            Routed::Key(Key::Keypad(b'p')),
            Routed::Focus(true),
        ] {
            assert_eq!(after(nothing, unchanged), is("exit ", 5));
        }
    }
}
