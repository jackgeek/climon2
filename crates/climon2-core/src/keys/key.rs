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
    Delete,
    /// Outside the binding vocabulary: it moves between areas.
    Tab,
}

const NAMED: [(&str, Code); 10] = [
    ("Up", Code::Up),
    ("Down", Code::Down),
    ("Left", Code::Left),
    ("Right", Code::Right),
    ("PageUp", Code::PageUp),
    ("PageDown", Code::PageDown),
    ("Home", Code::Home),
    ("End", Code::End),
    ("Delete", Code::Delete),
    ("Tab", Code::Tab),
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
    /// The key exists but belongs to the terminal, the shell or the
    /// monitor's areas, with why.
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
const TAB: &str = "Tab moves between areas";
const SHIFT_TAB: &str = "Shift+Tab moves between areas";
/// Ctrl held, and neither Alt nor Shift.
const CTRL_ALONE: (bool, bool, bool) = (true, false, false);

impl Key {
    /// The key `text` names, if a command may have it.
    pub fn parse(text: &str) -> Result<Self, KeyError> {
        single(text)
            .map(Self::plain)
            .or_else(|| Self::modified(text))
            .ok_or(KeyError::Invalid)
            .and_then(Self::bindable)
    }

    /// The key `text` names, whether or not a command may have it: `Tab`
    /// is a key no command can be given.
    pub fn named(text: &str) -> Option<Self> {
        match Self::parse(text) {
            Ok(key) | Err(KeyError::Unbindable(key, _)) => Some(key),
            Err(KeyError::Invalid) => None,
        }
    }

    /// A key a device decoded, if a command may have it: one the grammar
    /// has and the terminal or the shell does not keep, as [`Key::parse`]
    /// would say of its name.
    pub fn checked(self) -> Result<Self, KeyError> {
        let plain = matches!(self.code, Code::Char(_)) && self.held() == (false, false, false);
        if !(plain || self.allowed()) {
            return Err(KeyError::Invalid);
        }
        self.bindable()
    }

    /// This key, unless the terminal or the shell keeps it.
    fn bindable(self) -> Result<Self, KeyError> {
        self.kept()
            .map_or(Ok(self), |reason| Err(KeyError::Unbindable(self, reason)))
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
        let held = modifiers
            .split('+')
            .filter(|_| !modifiers.is_empty())
            .try_fold(Self::bare(Code::Space), Self::holding)?;
        let key = Self {
            code: code(name, held.ctrl)?,
            ..held
        };
        key.allowed().then_some(key)
    }

    /// This key with `modifier` held too, unless it names none or is
    /// already held.
    fn holding(mut self, modifier: &str) -> Option<Self> {
        let flag = match modifier.to_ascii_lowercase().as_str() {
            "ctrl" => &mut self.ctrl,
            "alt" => &mut self.alt,
            "shift" => &mut self.shift,
            _ => return None,
        };
        (!std::mem::replace(flag, true)).then_some(self)
    }

    /// Ctrl, Alt and Shift, whether each is held.
    fn held(self) -> (bool, bool, bool) {
        (self.ctrl, self.alt, self.shift)
    }

    /// Whether the grammar has this combination of modifiers and key.
    fn allowed(self) -> bool {
        match self.code {
            Code::Char(character) => self.allowed_with(character),
            Code::Space => self.held() == CTRL_ALONE,
            Code::Tab => matches!(self.held(), (false, false, _)),
            _ => self.one_or_no_modifier(),
        }
    }

    /// Whether at most one of Ctrl and Alt is held, and not Shift, as a
    /// named key takes.
    fn one_or_no_modifier(self) -> bool {
        !(self.shift || self.ctrl && self.alt)
    }

    /// Whether the grammar has these modifiers with `character`: a letter
    /// takes any, the five punctuation keys only Ctrl.
    fn allowed_with(self, character: char) -> bool {
        match character {
            'a'..='z' => self.held() != (false, false, false),
            ']' | '^' | '_' | '[' | '\\' => self.held() == CTRL_ALONE,
            _ => false,
        }
    }

    /// Why the terminal, the shell or the monitor's areas keep this key, if
    /// one does.
    fn kept(self) -> Option<&'static str> {
        match self.code {
            Code::Char(character) => self.kept_with(character),
            Code::Tab => Some([TAB, SHIFT_TAB][usize::from(self.shift)]),
            _ => None,
        }
    }

    /// Why the terminal or the shell keeps these modifiers with `character`,
    /// if one does.
    fn kept_with(self, character: char) -> Option<&'static str> {
        match (character, self.held()) {
            ('a'..='z', (true, true, _)) => Some(ALTGR),
            ('o', (_, true, true)) => Some(ALT_SHIFT_O),
            (letter, (true, _, _)) => kept_letter(letter),
            _ => None,
        }
    }

    /// A key a device decoded, bindable or not: Ctrl+C is a key a command
    /// cannot have, and none ever matches it. A letter names its key.
    pub fn new(code: Code, ctrl: bool, alt: bool, shift: bool) -> Self {
        let code = match code {
            Code::Char(character) => Code::Char(character.to_ascii_lowercase()),
            other => other,
        };
        Self {
            code,
            ctrl,
            alt,
            shift,
        }
    }

    /// The key that types the printable ASCII `character`: a letter's
    /// upper case is `Shift` and the letter.
    pub(crate) fn typed(character: char) -> Self {
        Self {
            shift: character.is_ascii_uppercase(),
            ..Self::plain(character)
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
    NAMED
        .iter()
        .find(|(named, _)| named.eq_ignore_ascii_case(name))
        .map(|(_, code)| *code)
        .or_else(|| name.eq_ignore_ascii_case("Space").then_some(Code::Space))
        .or_else(|| single(name).map(|character| Code::Char(typed(character, ctrl))))
}

/// The character a key `character` stands for: with Ctrl, `5`, `6` and `7`
/// are `]`, `^` and `_`.
fn typed(character: char, ctrl: bool) -> char {
    match (character, ctrl) {
        ('5', true) => ']',
        ('6', true) => '^',
        ('7', true) => '_',
        (other, _) => other.to_ascii_lowercase(),
    }
}

/// How `character` is shown: with Ctrl, `]`, `^` and `_` are `5`, `6` and
/// `7`; letters are upper case.
fn shown(character: char, ctrl: bool) -> char {
    match (character, ctrl) {
        (']', true) => '5',
        ('^', true) => '6',
        ('_', true) => '7',
        (other, _) => other.to_ascii_uppercase(),
    }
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
        let modifiers = [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ];
        modifiers
            .iter()
            .filter(|(held, _)| *held)
            .try_for_each(|(_, name)| formatter.write_str(name))?;
        match self.code {
            Code::Char(character) => write!(formatter, "{}", shown(character, self.ctrl)),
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
            "Ctrl+Tab",
            "Alt+Tab",
            "Ctrl+Shift+Tab",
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

    /// KEY-09 and SET-03 (pure supplement, #1499): `Tab` and `Shift+Tab`
    /// are keys no command can be given, in any spelling, by name or
    /// decoded; `Ctrl+I` keeps its own reason; a name that is no key's
    /// names none.
    #[test]
    fn tab_and_shift_tab_are_kept_for_moving_between_areas() {
        for (text, shift, reason) in [
            ("Tab", false, "Tab moves between areas"),
            ("tab", false, "Tab moves between areas"),
            ("Shift+Tab", true, "Shift+Tab moves between areas"),
            ("shift+TAB", true, "Shift+Tab moves between areas"),
        ] {
            let key = Key::new(Code::Tab, false, false, shift);
            assert_eq!(refusal(text), reason, "{text}");
            assert_eq!(key.checked(), Err(KeyError::Unbindable(key, reason)));
            assert_eq!(Key::named(text), Some(key));
            assert_eq!(key.to_string(), ["Tab", "Shift+Tab"][usize::from(shift)]);
        }
        assert_eq!(refusal("Ctrl+I"), "Ctrl+I is Tab");
        assert_ne!(Key::named("Ctrl+I"), Key::named("Tab"));
        assert_eq!(Key::named("Ctrl+T"), Key::parse("Ctrl+T").ok());
        assert_eq!(Key::named("Ctrl+Tab"), None);
    }

    /// KEY-09 (pure supplement, #853): a decoded key is checked as its
    /// name would be: one outside the grammar names no key, a kept one is
    /// refused with its reason, and any other is itself.
    #[test]
    fn a_decoded_key_is_checked_as_its_name_would_be() {
        let decoded = |code, ctrl, alt, shift| Key::new(code, ctrl, alt, shift).checked();
        assert_eq!(
            decoded(Code::Up, false, false, true),
            Err(KeyError::Invalid)
        );
        assert_eq!(
            decoded(Code::Char('1'), true, false, false),
            Err(KeyError::Invalid)
        );
        let tab = decoded(Code::Char('i'), true, false, false);
        assert!(
            matches!(tab, Err(KeyError::Unbindable(_, "Ctrl+I is Tab"))),
            "{tab:?}"
        );
        let altgr = decoded(Code::Char('t'), true, true, false);
        assert!(
            matches!(altgr, Err(KeyError::Unbindable(_, ALTGR))),
            "{altgr:?}"
        );
        let shown = |key: Result<Key, KeyError>| key.map(|key| key.to_string());
        assert_eq!(
            shown(decoded(Code::Char('T'), false, true, true)),
            Ok("Alt+Shift+T".to_owned())
        );
        assert_eq!(
            shown(decoded(Code::Down, false, true, false)),
            Ok("Alt+Down".to_owned())
        );
        assert_eq!(
            shown(decoded(Code::Char('e'), false, false, false)),
            Ok("E".to_owned())
        );
        assert_eq!(
            shown(decoded(Code::Char('?'), false, false, false)),
            Ok("?".to_owned())
        );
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
