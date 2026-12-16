//! The edit itself: where one setting's value is in the source text, the
//! text with that value replaced or its line removed, and the check that
//! nothing else changed. Places come from the byte spans of the read-only
//! `toml_edit` document; no document is ever printed (#965).
use std::ops::Range;
use toml::{Table, Value};
use toml_edit::{Document, Item};

/// Where a setting is written in the source text.
#[derive(Debug)]
pub(super) struct Place {
    /// Its key's bytes; for a dotted key, the last part's.
    key: Range<usize>,
    /// Its value's bytes, without the space or comment around them.
    value: Range<usize>,
    /// Whether it is inside an inline table.
    inline: bool,
}

/// The value at `keys` in `table`, if it has one.
pub(super) fn lookup<'a>(table: &'a Table, keys: &[String]) -> Option<&'a Value> {
    let (last, tables) = keys.split_last()?;
    let mut table = table;
    for key in tables {
        table = table.get(key)?.as_table()?;
    }
    table.get(last)
}

/// Where `source` writes the value at `keys`; `None` when it is not one
/// value there, as a table under its own header is not.
pub(super) fn locate(source: &str, keys: &[String]) -> Option<Place> {
    let document = Document::parse(source).ok()?;
    let (key, item, inline) = descend(document.as_item(), keys)?;
    let value = item.as_value().and_then(toml_edit::Value::span)?;
    Some(Place { key, value, inline })
}

/// What `keys` lead to from `top`: the last key's bytes, what it holds,
/// and whether an inline table was passed on the way.
fn descend<'a>(top: &'a Item, keys: &[String]) -> Option<(Range<usize>, &'a Item, bool)> {
    let mut at = (None, top, false);
    for name in keys {
        let (_, item, inline) = at;
        let (key, inner) = item.as_table_like()?.get_key_value(name)?;
        at = (key.span(), inner, inline | item.is_inline_table());
    }
    let (key, item, inline) = at;
    Some((key?, item, inline))
}

/// `source` with the value at `place` written as `value`.
pub(super) fn replaced(source: &str, place: &Place, value: &str) -> String {
    let Range { start, end } = place.value;
    [&source[..start], value, &source[end..]].concat()
}

/// The byte order mark a file may start with.
const MARK: char = '\u{feff}';

/// `source` without the lines the setting at `place` is written on, with
/// any comment after it; `None` inside an inline table, where a line
/// holds more than the setting.
pub(super) fn removed(source: &str, place: &Place) -> Option<String> {
    if place.inline {
        return None;
    }
    let before = &source[..place.key.start];
    let mark = before
        .chars()
        .take_while(|c| *c == MARK)
        .map(char::len_utf8);
    let start = before.rfind('\n').map_or(mark.sum(), |newline| newline + 1);
    let after = &source[place.value.end..];
    let end = after
        .find('\n')
        .map_or(source.len(), |newline| place.value.end + newline + 1);
    Some([&source[..start], &source[end..]].concat())
}

/// Whether `text` is `before` with only the value at `keys` changed: it
/// holds `wanted` there, or nothing, and every other value is as it was.
/// A table the removal leaves empty counts as no change.
pub(super) fn check(
    before: &Table,
    text: &str,
    keys: &[String],
    wanted: Option<&Value>,
) -> Option<()> {
    let mut after: Table = text.parse().ok()?;
    let mut expected = before.clone();
    let holds = lookup(&after, keys) == wanted;
    put(&mut expected, keys, wanted);
    put(&mut after, keys, wanted);
    (holds && expected == after).then_some(())
}

/// Sets `keys` in `table` to `value`, making each table on the way that
/// is missing, or removes it and each table that leaves empty.
fn put(table: &mut Table, keys: &[String], value: Option<&Value>) {
    let keys = keys.split_first().into_iter();
    keys.for_each(|(key, rest)| match rest.is_empty() {
        true => leaf(table, key, value),
        false => within(table, key, rest, value),
    });
}

/// [`put`] of `rest` in the table at `key`. What is there and is not a
/// table is left as it is.
fn within(table: &mut Table, key: &str, rest: &[String], value: Option<&Value>) {
    if value.is_some() {
        table
            .entry(key)
            .or_insert_with(|| Value::Table(Table::new()));
    }
    if let Some(Value::Table(inner)) = table.get_mut(key) {
        put(inner, rest, value);
        if inner.is_empty() {
            table.remove(key);
        }
    }
}

fn leaf(table: &mut Table, key: &str, value: Option<&Value>) {
    match value {
        Some(value) => table.insert(key.to_owned(), value.clone()),
        None => table.remove(key),
    };
}

/// A file that sets only `keys`, to `value`.
pub(super) fn only(keys: &[String], value: &Value) -> String {
    let file = keys.iter().rev().fold(value.clone(), |inner, key| {
        Value::Table(Table::from_iter([(key.clone(), inner)]))
    });
    file.as_table().map(Table::to_string).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Vec<String> {
        vec!["scrollback".to_owned(), "max_rows".to_owned()]
    }

    /// The check on the new text is what stands between a wrong edit and
    /// the user's file: it passes only the change that was asked for.
    #[test]
    fn check_passes_only_the_change_that_was_asked_for() {
        let before: Table = "a = 1\n[scrollback]\nmax_rows = 5\n".parse().unwrap();
        let six = Value::Integer(6);
        let set = |text: &str| check(&before, text, &keys(), Some(&six));
        assert_eq!(set("a = 1\n[scrollback]\nmax_rows = 6\n"), Some(()));
        assert_eq!(set("a = 1\n[scrollback]\nmax_rows = 7\n"), None);
        assert_eq!(set("a = 2\n[scrollback]\nmax_rows = 6\n"), None);
        assert_eq!(set("[scrollback]\nmax_rows = 6\n"), None);
        assert_eq!(set("a = 1\n[scrollback]\nmax_rows = 6\nb = 1\n"), None);
        assert_eq!(set("a = 1\n[scrollback]\nmax_rows = 6\n= x"), None);
        let unset = |text: &str| check(&before, text, &keys(), None);
        assert_eq!(unset("a = 1\n[scrollback]\n"), Some(()));
        assert_eq!(unset("a = 1\n"), Some(()));
        assert_eq!(unset("a = 1\n[scrollback]\nmax_rows = 5\n"), None);
        assert_eq!(unset("[scrollback]\n"), None);
        assert_eq!(unset("a = 1\n[scrollback]\nother = 1\n"), None);
    }
}
