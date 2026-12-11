//! A device-neutral key as the `tui` settings and the files the monitor
//! saves write it (docs/for-humans/guide/configuration.md, "Keys"): a key
//! plus Ctrl, Alt and Shift. Names ignore case and modifiers may come in any
//! order; a key is shown one way, Ctrl, Alt, Shift and then the key, letters
//! in upper case, and `Ctrl+]`, `Ctrl+^` and `Ctrl+_` as `Ctrl+5`, `Ctrl+6`
//! and `Ctrl+7`.
use super::ControlKey;
use std::fmt;

/// What a key is, without its modifiers. A letter is held in lower case.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Code {
    Char(char),
    Space,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
}

const NAMED: [(&str, Code); 8] = [
    ("Up", Code::Up),
    ("Down", Code::Down),
    ("Left", Code::Left),
    ("Right", Code::Right),
    ("PageUp", Code::PageUp),
    ("PageDown", Code::PageDown),
    ("Home", Code::Home),
    ("End", Code::End),
];

/// One key a command can be bound to.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Key {
    code: Code,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

/// Why a key string is not a key a command can have.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KeyError {
    /// The string names no key.
    Invalid,
    /// The key exists but belongs to the terminal or the shell, with why.
    Unbindable(Key, &'static str),
}

/// Ctrl and a letter the terminal or the shell keeps, with why.
const KEPT_LETTERS: [(char, &str); 7] = [
    ('c', "Ctrl+C is interrupt"),
    ('d', "Ctrl+D is end of input"),
    ('z', "Ctrl+Z is suspend"),
    ('h', "Ctrl+H is Backspace"),
    ('i', "Ctrl+I is Tab"),
    ('j', "Ctrl+J is Enter"),
    ('m', "Ctrl+M is Enter"),
];
const ESCAPE: &str = "Ctrl+[ is Escape";
const QUIT: &str = "Ctrl+\\ is quit";
const ALTGR: &str = "Ctrl+Alt is AltGr on Windows";
const ALT_SHIFT_O: &str = "Alt+Shift+O looks like the start of another key";

impl Key {
    /// The key `text` names, if a command may have it.
    pub fn parse(text: &str) -> Result<Self, KeyError> {
        let key = match single(text) {
            Some(character) => Self::plain(character),
            None => Self::modified(text).ok_or(KeyError::Invalid)?,
        };
        match key.kept() {
            Some(reason) => Err(KeyError::Unbindable(key, reason)),
            None => Ok(key),
        }
    }

    /// One printable character other than a space, a letter naming its key.
    fn plain(character: char) -> Self {
        Self::bare(Code::Char(character.to_ascii_lowercase()))
    }

    fn bare(code: Code) -> Self {
        Self {
            code,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    /// Modifiers and a key joined by `+`, or a named key alone, if the
    /// combination is one the grammar has.
    fn modified(text: &str) -> Option<Self> {
        let (modifiers, name) = text.rsplit_once('+').unwrap_or(("", text));
        let mut key = Self::bare(Code::Space);
        for modifier in modifiers.split('+').filter(|_| !modifiers.is_empty()) {
            let flag = match modifier.to_ascii_lowercase().as_str() {
                "ctrl" => &mut key.ctrl,
                "alt" => &mut key.alt,
                "shift" => &mut key.shift,
                _ => return None,
            };
            if std::mem::replace(flag, true) {
                return None;
            }
        }
        key.code = code(name, key.ctrl)?;
        key.allowed().then_some(key)
    }

    /// Whether the grammar has this combination of modifiers and key.
    fn allowed(self) -> bool {
        let Self {
            code,
            ctrl,
            alt,
            shift,
        } = self;
        match code {
            Code::Char(letter) if letter.is_ascii_lowercase() => ctrl || alt || shift,
            Code::Char(']' | '^' | '_' | '[' | '\\') | Code::Space => ctrl && !alt && !shift,
            Code::Char(_) => false,
            _ => ctrl != alt && !shift || !(ctrl || alt || shift),
        }
    }

    /// Why the terminal or the shell keeps this key, if it does.
    fn kept(self) -> Option<&'static str> {
        let Self {
            code,
            ctrl,
            alt,
            shift,
        } = self;
        match code {
            Code::Char(letter) if letter.is_ascii_lowercase() && ctrl && alt => Some(ALTGR),
            Code::Char('o') if alt && shift => Some(ALT_SHIFT_O),
            Code::Char(letter) if ctrl => kept_letter(letter),
            _ => None,
        }
    }

    pub fn code(self) -> Code {
        self.code
    }

    pub fn ctrl(self) -> bool {
        self.ctrl
    }

    pub fn alt(self) -> bool {
        self.alt
    }

    pub fn shift(self) -> bool {
        self.shift
    }
}

fn kept_letter(letter: char) -> Option<&'static str> {
    match letter {
        '[' => Some(ESCAPE),
        '\\' => Some(QUIT),
        _ => KEPT_LETTERS
            .iter()
            .find_map(|(kept, reason)| (*kept == letter).then_some(*reason)),
    }
}

/// The one character `text` is, if it is one printable character other
/// than a space.
fn single(text: &str) -> Option<char> {
    let mut characters = text.chars();
    let character = characters.next()?;
    let printable = !character.is_control() && !character.is_whitespace();
    (characters.next().is_none() && printable).then_some(character)
}

/// The key `name` names, ignoring case; with Ctrl, `5`, `6` and `7` are
/// `]`, `^` and `_`.
fn code(name: &str, ctrl: bool) -> Option<Code> {
    if let Some((_, code)) = NAMED
        .iter()
        .find(|(named, _)| named.eq_ignore_ascii_case(name))
    {
        return Some(*code);
    }
    if name.eq_ignore_ascii_case("Space") {
        return Some(Code::Space);
    }
    let character = single(name)?;
    Some(Code::Char(match character {
        '5' if ctrl => ']',
        '6' if ctrl => '^',
        '7' if ctrl => '_',
        other => other.to_ascii_lowercase(),
    }))
}

/// The prefix and the client keys, as keys a command could have.
impl From<ControlKey> for Key {
    fn from(key: ControlKey) -> Self {
        let code = match key.byte() {
            0x00 => Code::Space,
            byte => Code::Char(char::from(byte + 0x40).to_ascii_lowercase()),
        };
        Self {
            code,
            ctrl: true,
            alt: false,
            shift: false,
        }
    }
}

/// The one way a key is shown: `Ctrl+Alt+Shift+K`, letters in upper case.
impl fmt::Display for Key {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if held {
                formatter.write_str(name)?;
            }
        }
        match self.code {
            Code::Char(']') if self.ctrl => formatter.write_str("5"),
            Code::Char('^') if self.ctrl => formatter.write_str("6"),
            Code::Char('_') if self.ctrl => formatter.write_str("7"),
            Code::Char(character) => write!(formatter, "{}", character.to_ascii_uppercase()),
            Code::Space => formatter.write_str("Space"),
            named => {
                let name = NAMED.iter().find(|(_, code)| *code == named);
                formatter.write_str(name.map_or("", |(name, _)| name))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        Key::parse(text)
            .unwrap_or_else(|error| panic!("{text}: {error:?}"))
            .to_string()
    }

    fn refusal(text: &str) -> &'static str {
        match Key::parse(text) {
            Err(KeyError::Unbindable(_, reason)) => reason,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn spellings_of_one_key_are_equal_and_shown_one_way() {
        for (texts, expected) in [
            (&["t", "T"][..], "T"),
            (&["?"], "?"),
            (&["+"], "+"),
            (&["Shift+T", "shift+t", "SHIFT+T"], "Shift+T"),
            (&["Ctrl+T", "ctrl+t", "CTRL+t"], "Ctrl+T"),
            (
                &["Ctrl+Shift+T", "Shift+Ctrl+T", "shift+ctrl+t"],
                "Ctrl+Shift+T",
            ),
            (&["Alt+Shift+T", "Shift+Alt+t"], "Alt+Shift+T"),
            (&["Alt+x"], "Alt+X"),
            (&["Ctrl+]", "Ctrl+5", "ctrl+5"], "Ctrl+5"),
            (&["Ctrl+^", "Ctrl+6"], "Ctrl+6"),
            (&["Ctrl+_", "Ctrl+7"], "Ctrl+7"),
            (&["Ctrl+Space", "ctrl+space"], "Ctrl+Space"),
            (&["Up", "up"], "Up"),
            (&["pagedown", "PageDown"], "PageDown"),
            (&["Ctrl+Home", "ctrl+home"], "Ctrl+Home"),
            (&["Alt+End", "alt+END"], "Alt+End"),
            (&["Left"], "Left"),
            (&["Right"], "Right"),
            (&["Down"], "Down"),
            (&["PageUp"], "PageUp"),
            (&["]"], "]"),
        ] {
            let keys: Vec<Key> = texts.iter().map(|text| Key::parse(text).unwrap()).collect();
            assert!(keys.windows(2).all(|pair| pair[0] == pair[1]), "{texts:?}");
            assert_eq!(shown(texts[0]), expected);
        }
        assert_ne!(Key::parse("Ctrl+Shift+T"), Key::parse("Ctrl+T"));
        assert_ne!(Key::parse("Shift+T"), Key::parse("T"));
    }

    #[test]
    fn strings_outside_the_grammar_name_no_key() {
        for text in [
            "",
            " ",
            "Space",
            "Ctrl+F1",
            "F1",
            "Ctrl",
            "Ctrl+",
            "Ctrl+Ctrl+T",
            "Meta+T",
            "Ctrl++",
            "Shift+?",
            "Shift+Up",
            "Ctrl+Alt+Up",
            "Ctrl+Shift+Up",
            "Alt+Shift+Up",
            "Ctrl+1",
            "Ctrl+8",
            "Alt+5",
            "Ctrl+?",
            "Alt+]",
            "Ctrl+Shift+]",
            "Shift+Space",
            "Alt+Space",
            "ab",
            "\t",
            "Ctrl+Alt+]",
            "Ctrl+é",
            "Tab",
            "Shift+5",
        ] {
            assert_eq!(Key::parse(text), Err(KeyError::Invalid), "{text:?}");
        }
    }

    #[test]
    fn kept_keys_are_refused_with_their_reasons_with_or_without_shift() {
        for (letter, reason) in KEPT_LETTERS {
            for text in [format!("Ctrl+{letter}"), format!("Ctrl+Shift+{letter}")] {
                assert_eq!(refusal(&text), reason, "{text}");
            }
        }
        assert_eq!(refusal("Ctrl+["), ESCAPE);
        assert_eq!(refusal("Ctrl+\\"), QUIT);
        assert_eq!(refusal("Ctrl+Alt+T"), ALTGR);
        assert_eq!(refusal("Ctrl+Alt+Shift+C"), ALTGR);
        assert_eq!(refusal("Alt+Shift+O"), ALT_SHIFT_O);
        assert_eq!(refusal("Shift+Alt+o"), ALT_SHIFT_O);
        assert!(Key::parse("Alt+O").is_ok());
        assert!(Key::parse("Ctrl+O").is_ok());
        assert!(Key::parse("Alt+C").is_ok());
        match Key::parse("ctrl+shift+c") {
            Err(KeyError::Unbindable(key, _)) => assert_eq!(key.to_string(), "Ctrl+Shift+C"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_control_key_is_the_key_with_ctrl() {
        for (name, expected) in [
            ("Ctrl+]", "Ctrl+]"),
            ("Ctrl+T", "Ctrl+T"),
            ("Ctrl+A", "Ctrl+A"),
            ("Ctrl+Z", "Ctrl+Z"),
            ("Ctrl+Space", "Ctrl+Space"),
            ("Ctrl+^", "Ctrl+6"),
            ("Ctrl+_", "Ctrl+_"),
        ] {
            let key = Key::from(ControlKey::from_name(name).unwrap());
            let parsed = match Key::parse(expected) {
                Ok(key) | Err(KeyError::Unbindable(key, _)) => key,
                Err(KeyError::Invalid) => panic!("{expected}"),
            };
            assert_eq!(key, parsed, "{name}");
            assert!(key.ctrl() && !key.alt() && !key.shift());
        }
        let escape = Key::from(ControlKey::from_name("Ctrl+[").unwrap());
        assert_eq!(
            (escape.code(), escape.to_string()),
            (Code::Char('['), "Ctrl+[".into())
        );
        let quit = Key::from(ControlKey::from_name("Ctrl+\\").unwrap());
        assert_eq!(quit.code(), Code::Char('\\'));
    }

    #[test]
    fn accessors_report_the_modifiers() {
        let key = Key::parse("Alt+Shift+K").unwrap();
        assert_eq!(
            (key.code(), key.ctrl(), key.alt(), key.shift()),
            (Code::Char('k'), false, true, true)
        );
    }
}
