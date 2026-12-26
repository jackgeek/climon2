//! Client key vocabulary and the validated client-settings snapshot (plan 1.3).
//! The vocabulary is exactly the 32 C0 control bytes, named `Ctrl+Space`,
//! `Ctrl+A`..`Ctrl+Z`, `Ctrl+[`, `Ctrl+\`, `Ctrl+]`, `Ctrl+^` and `Ctrl+_`.
mod key;

pub use key::{Code, Key, KeyError};
use std::fmt;

const ESCAPE: ControlKey = ControlKey(0x1B);

/// One single-byte control key from the configurable vocabulary.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ControlKey(u8);

impl ControlKey {
    pub fn from_byte(byte: u8) -> Option<Self> {
        (byte < 0x20).then_some(Self(byte))
    }

    /// Accepts only the exact spellings; `Ctrl+@` is not an alias of Space,
    /// but `Ctrl+5`, `Ctrl+6` and `Ctrl+7` are `Ctrl+]`, `Ctrl+^` and
    /// `Ctrl+_`, as the monitor shows them (KEY-12).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.strip_prefix("Ctrl+")?.as_bytes() {
            b"Space" => Some(Self(0x00)),
            [key] => Self::from_key(*key),
            _ => None,
        }
    }

    /// The control key that Ctrl and the key `key` send.
    fn from_key(key: u8) -> Option<Self> {
        match key {
            b'A'..=b'_' => Some(Self(key - 0x40)),
            b'5'..=b'7' => Some(Self(key - b'5' + 0x1D)),
            _ => None,
        }
    }

    pub fn byte(self) -> u8 {
        self.0
    }
}

/// The vocabulary name, as shown to users (for example `Ctrl+T`).
impl fmt::Display for ControlKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            0x00 => formatter.write_str("Ctrl+Space"),
            byte => write!(formatter, "Ctrl+{}", char::from(byte + 0x40)),
        }
    }
}

/// The take-control key (`client.take_control_key`; #851): any key one
/// byte sends, a control key or a printable ASCII character other than a
/// space, so every client still carries it as one byte. It acts only while
/// a session shows the take control screen, where typed keys reach no session, so a
/// plain `t` never steals a key from one.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct TakeControlKey(u8);

impl TakeControlKey {
    pub fn from_byte(byte: u8) -> Option<Self> {
        (byte < 0x20 || (0x21..0x7f).contains(&byte)).then_some(Self(byte))
    }

    /// A control key's exact vocabulary name, or any spelling of a key
    /// that sends one byte: `t` and `T` are `t`, `Shift+T` is `T`.
    pub fn from_name(name: &str) -> Option<Self> {
        ControlKey::from_name(name)
            .map(Self::from)
            .or_else(|| Key::parse(name).ok().and_then(Self::sent))
    }

    /// The one byte `key` sends, if it sends one.
    fn sent(key: Key) -> Option<Self> {
        let Code::Char(character) = key.code() else {
            return (key.code() == Code::Space && key.ctrl()).then_some(Self(0));
        };
        let byte = u8::try_from(character).ok().filter(u8::is_ascii)?;
        Self::from_byte(typed(byte, key)?)
    }

    pub fn byte(self) -> u8 {
        self.0
    }

    /// The key a command registry binds it as.
    pub fn key(self) -> Key {
        match ControlKey::from_byte(self.0) {
            Some(control) => Key::from(control),
            None => Key::typed(char::from(self.0)),
        }
    }
}

/// The byte the ASCII character `byte` sends with `key`'s modifiers: as
/// it is, upper case with Shift, its control byte with Ctrl; none with Alt
/// or more than one modifier.
fn typed(byte: u8, key: Key) -> Option<u8> {
    let upper = byte.to_ascii_uppercase();
    match (key.ctrl(), key.alt(), key.shift()) {
        (false, false, false) => Some(byte),
        (false, false, true) => Some(upper),
        (true, false, false) => Some(upper ^ 0x40),
        _ => None,
    }
}

impl From<ControlKey> for TakeControlKey {
    fn from(key: ControlKey) -> Self {
        Self(key.byte())
    }
}

/// A control key by its vocabulary name, any other key as the registry
/// shows it: `T`, `Shift+T`, `?`.
impl fmt::Display for TakeControlKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match ControlKey::from_byte(self.0) {
            Some(control) => control.fmt(formatter),
            None => self.key().fmt(formatter),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsError {
    TakeControlIsEscape,
    Conflict,
}

impl fmt::Display for SettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TakeControlIsEscape => "take_control_key may not be Ctrl+[",
            Self::Conflict => "escape_prefix and take_control_key are the same key",
        })
    }
}

impl std::error::Error for SettingsError {}

/// A validated client-settings snapshot; `None` disables that binding.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClientSettings {
    escape_prefix: Option<ControlKey>,
    take_control_key: Option<TakeControlKey>,
}

impl ClientSettings {
    pub fn new(
        escape_prefix: Option<ControlKey>,
        take_control_key: Option<TakeControlKey>,
    ) -> Result<Self, SettingsError> {
        if take_control_key == Some(ESCAPE.into()) {
            return Err(SettingsError::TakeControlIsEscape);
        }
        if escape_prefix.is_some() && escape_prefix.map(TakeControlKey::from) == take_control_key {
            return Err(SettingsError::Conflict);
        }
        Ok(Self {
            escape_prefix,
            take_control_key,
        })
    }

    pub fn escape_prefix(&self) -> Option<ControlKey> {
        self.escape_prefix
    }

    pub fn take_control_key(&self) -> Option<TakeControlKey> {
        self.take_control_key
    }
}

impl Default for ClientSettings {
    /// Ctrl+] escapes and `t` takes control (#851).
    fn default() -> Self {
        Self {
            escape_prefix: Some(ControlKey(0x1D)),
            take_control_key: Some(TakeControlKey(b't')),
        }
    }
}
