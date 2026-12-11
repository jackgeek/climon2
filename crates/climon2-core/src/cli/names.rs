//! A word typed for a command or a verb, matched to its name: the name
//! itself, or any prefix of it no other name shares. Flags never match by
//! prefix; only command and verb names do.

/// Why a word names no one name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Miss {
    /// No name is, or starts with, the word; an empty word names none.
    None,
    /// The word starts more than one name, and is none of them.
    Ambiguous(Vec<&'static str>),
}

/// The name `word` means: the name it is, else the one name it starts.
pub fn matching(
    word: &str,
    names: impl IntoIterator<Item = &'static str>,
) -> Result<&'static str, Miss> {
    let names: Vec<_> = names.into_iter().collect();
    if let Some(name) = names.iter().find(|name| **name == word) {
        return Ok(name);
    }
    let started: Vec<_> = names
        .into_iter()
        .filter(|name| !word.is_empty() && name.starts_with(word))
        .collect();
    match started.as_slice() {
        [] => Err(Miss::None),
        [name] => Ok(name),
        _ => Err(Miss::Ambiguous(started)),
    }
}

/// The first letter of `name`, its shortest form.
pub fn letter(name: &'static str) -> &'static str {
    let end = name.chars().next().map_or(0, char::len_utf8);
    &name[..end]
}
