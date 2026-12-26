//! A plugin's kind (#977, item 25) and its name (#902, item 2): the word the user's settings, a flag or a
//! relay's record names a plugin by. The host's plugin code
//! (`climon2-plugin-host`) alone turns one into a file name.
use std::fmt;

/// What a plugin extends. Its word in commands and output is a compiled-in
/// list's, in lowercase letters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PluginKind {
    Transport,
}

impl PluginKind {
    /// Every kind there is.
    pub const ALL: [Self; 1] = [Self::Transport];

    /// The kind `word` names, by its name or its one-letter short form.
    pub fn parse(word: &str) -> Option<Self> {
        let named = |kind: &Self| word == kind.as_str() || word == kind.shortcut();
        Self::ALL.into_iter().find(named)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Transport => "transport",
        }
    }

    fn shortcut(self) -> &'static str {
        match self {
            Self::Transport => "t",
        }
    }
}

/// The word that starts no plugin, which no plugin may have as its name.
const NONE: &str = "none";

/// The longest plugin name, in bytes.
const LONGEST: usize = 32;

/// 1 to 32 of `a-z`, `0-9` and `-`, starting with a letter, and never
/// `none`. Having one proves the grammar was checked.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct PluginName(String);

impl PluginName {
    pub fn parse(text: &str) -> Option<Self> {
        let lettered = text.starts_with(|first: char| first.is_ascii_lowercase());
        let named = lettered && text.bytes().all(may_hold) && text != NONE;
        (named && text.len() <= LONGEST).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PluginName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Whether a plugin's name may hold `byte`.
fn may_hold(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
}
