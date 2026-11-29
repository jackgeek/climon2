//! What `c2 monitor` is told (spec #488, CM6): nothing, which starts the
//! monitor, or a verb for the hub monitor's links. Pure data: nothing here
//! opens a socket or reads a PIN.
use crate::cli::UsageError;
use std::ffi::OsString;

const PAIR: &str = "pair";
const LIST: &str = "list";
const EDIT: &str = "edit";
const DISCONNECT: &str = "disconnect";
const RECONNECT: &str = "reconnect";
const FORGET: &str = "forget";
const NAME: &str = "--name";
const ADDRESS: &str = "--address";
const JSON: &str = "--json";

/// The arguments of `c2 monitor`, and of the monitor executable the CLI
/// hands them to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MonitorArgs {
    /// Bare `c2 monitor`: the monitor itself.
    Start,
    /// A link command: a verb, and what it takes.
    Link(Link),
}

/// A link command of `c2 monitor` (CM6).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Link {
    /// `c2 monitor pair <host:port> [--name <name>]`, or `c2 monitor pair
    /// <relay>` to pair again: pair with the relay `relay` names, as the
    /// user typed it, a remembered relay or an address, and remember it as
    /// `name` when one is given. The PIN is read from the terminal or
    /// stdin, never from an argument (P13, CM10-14).
    Pair { relay: String, name: Option<String> },
    /// `c2 monitor list [--json]`: the remembered relays (CM21-23).
    List { json: bool },
    /// `c2 monitor edit <relay>` with `--name`, `--address` or both: change
    /// the remembered relay `relay` names (CM7).
    Edit { relay: String, edit: Edit },
    /// `c2 monitor disconnect`, `reconnect` or `forget <relay>`: a verb that
    /// takes the relay `relay` names and nothing else (CM16-19).
    Named { relay: String, verb: Verb },
}

/// A verb that takes one relay and nothing else.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verb {
    /// Disconnect it (CM16).
    Disconnect,
    /// Reconnect it (CM16).
    Reconnect,
    /// Forget it, asking nothing (CM17).
    Forget,
}

impl Verb {
    /// The verb's full name.
    fn word(self) -> &'static str {
        [DISCONNECT, RECONNECT, FORGET][self as usize]
    }
}

/// What an edit changes: the name, the address or both, never nothing
/// (CM7).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Edit {
    Name(String),
    Address(String),
    Both { name: String, address: String },
}

impl Edit {
    /// The edit of `name` and `address`; none when it would change
    /// nothing.
    fn of(name: Option<String>, address: Option<String>) -> Option<Self> {
        match (name, address) {
            (Some(name), Some(address)) => Some(Self::Both { name, address }),
            (Some(name), None) => Some(Self::Name(name)),
            (None, address) => address.map(Self::Address),
        }
    }

    /// The new name, if the edit changes it.
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Name(name) | Self::Both { name, .. } => Some(name),
            Self::Address(_) => None,
        }
    }

    /// The new address, if the edit changes it.
    pub fn address(&self) -> Option<&str> {
        match self {
            Self::Address(address) | Self::Both { address, .. } => Some(address),
            Self::Name(_) => None,
        }
    }
}

impl MonitorArgs {
    /// Nothing, or a verb by its name or its one-letter shortcut, and what
    /// that verb takes. Anything else is a usage error.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, UsageError> {
        let arguments: Vec<_> = arguments.into_iter().collect();
        let Some((verb, rest)) = arguments.split_first() else {
            return Ok(Self::Start);
        };
        let make = verb_named(verb)?;
        make(Words::read(rest)?).map(Self::Link).ok_or(UsageError)
    }

    /// These arguments as [`MonitorArgs::parse`] reads them back.
    pub fn arguments(&self) -> Vec<OsString> {
        match self {
            Self::Start => Vec::new(),
            Self::Link(link) => link.words().into_iter().map(OsString::from).collect(),
        }
    }
}

impl Link {
    /// The words of this command, as [`MonitorArgs::parse`] reads them.
    fn words(&self) -> Vec<&str> {
        match self {
            Self::Pair { relay, name } => flagged(PAIR, relay, &[(NAME, name.as_deref())]),
            Self::List { json } => [LIST].into_iter().chain(json.then_some(JSON)).collect(),
            Self::Edit { relay, edit } => flagged(
                EDIT,
                relay,
                &[(NAME, edit.name()), (ADDRESS, edit.address())],
            ),
            Self::Named { relay, verb } => vec![verb.word(), relay],
        }
    }
}

/// `verb` and `relay`, then each flag that has a value, with it.
fn flagged<'a>(
    verb: &'a str,
    relay: &'a str,
    flags: &[(&'a str, Option<&'a str>)],
) -> Vec<&'a str> {
    let given = flags
        .iter()
        .filter_map(|(flag, value)| value.map(|value| [*flag, value]));
    [verb, relay].into_iter().chain(given.flatten()).collect()
}

/// What a verb makes of the words after it, if they are what it takes.
type Make = fn(Words) -> Option<Link>;

/// Each verb: its name, its shortcut, and what it makes of its words.
const VERBS: [(&str, &str, Make); 6] = [
    (PAIR, "p", pair),
    (LIST, "l", list),
    (EDIT, "e", edit),
    (DISCONNECT, "d", |words| words.named(Verb::Disconnect)),
    (RECONNECT, "r", |words| words.named(Verb::Reconnect)),
    (FORGET, "f", |words| words.named(Verb::Forget)),
];

/// What the verb `verb`, by its name or its shortcut, makes of its words.
fn verb_named(verb: &OsString) -> Result<Make, UsageError> {
    let found = VERBS
        .iter()
        .find(|(name, shortcut, _)| verb == name || verb == shortcut);
    found.map(|(_, _, make)| *make).ok_or(UsageError)
}

/// `pair` takes one relay and may take `--name`.
fn pair(words: Words) -> Option<Link> {
    let Words {
        relays,
        name,
        address: None,
        json: false,
    } = words
    else {
        return None;
    };
    let relay = one(relays)?;
    Some(Link::Pair { relay, name })
}

/// `list` takes nothing but `--json`.
fn list(words: Words) -> Option<Link> {
    let Words {
        relays,
        name: None,
        address: None,
        json,
    } = words
    else {
        return None;
    };
    relays.is_empty().then_some(Link::List { json })
}

/// `edit` takes one relay and `--name`, `--address` or both.
fn edit(words: Words) -> Option<Link> {
    let Words {
        relays,
        name,
        address,
        json: false,
    } = words
    else {
        return None;
    };
    let relay = one(relays)?;
    let edit = Edit::of(name, address)?;
    Some(Link::Edit { relay, edit })
}

/// The one relay of `relays`, if there is exactly one.
fn one(relays: Vec<String>) -> Option<String> {
    let [relay] = <[String; 1]>::try_from(relays).ok()?;
    Some(relay)
}

/// The words after a verb: the relays it names, and its flags.
#[derive(Default)]
struct Words {
    relays: Vec<String>,
    name: Option<String>,
    address: Option<String>,
    json: bool,
}

impl Words {
    /// The words of `rest`: each flag at most once, a flag's value after
    /// it, and every other word a relay. A word that is no known flag but
    /// looks like one is a usage error.
    fn read(rest: &[OsString]) -> Result<Self, UsageError> {
        let mut words = Self::default();
        let mut rest = rest.iter();
        while let Some(word) = rest.next() {
            words.add(text(word)?, &mut rest)?;
        }
        Ok(words)
    }

    /// Adds `word`, taking a flag's value from `rest`.
    fn add<'a>(
        &mut self,
        word: &str,
        rest: &mut impl Iterator<Item = &'a OsString>,
    ) -> Result<(), UsageError> {
        match word {
            JSON => once(&mut self.json),
            NAME => value(&mut self.name, rest.next()),
            ADDRESS => value(&mut self.address, rest.next()),
            relay => self.relay(relay),
        }
    }

    /// Adds `word` as a relay.
    fn relay(&mut self, word: &str) -> Result<(), UsageError> {
        self.relays.push(named(word)?);
        Ok(())
    }

    /// `verb` and the one relay, when nothing else was given.
    fn named(self, verb: Verb) -> Option<Link> {
        let relay = self.relay_only()?;
        Some(Link::Named { relay, verb })
    }

    /// The one relay, when nothing else was given.
    fn relay_only(self) -> Option<String> {
        let Self {
            relays,
            name: None,
            address: None,
            json: false,
        } = self
        else {
            return None;
        };
        one(relays)
    }
}

/// Raises a switch given for the first time.
fn once(switch: &mut bool) -> Result<(), UsageError> {
    if std::mem::replace(switch, true) {
        return Err(UsageError);
    }
    Ok(())
}

/// Keeps a flag's value given for the first time.
fn value(slot: &mut Option<String>, given: Option<&OsString>) -> Result<(), UsageError> {
    let given = named(text(given.ok_or(UsageError)?)?)?;
    if slot.replace(given).is_some() {
        return Err(UsageError);
    }
    Ok(())
}

/// A word as Unicode text.
fn text(word: &OsString) -> Result<&str, UsageError> {
    word.to_str().ok_or(UsageError)
}

/// A relay, or a flag's value: not empty and not a flag, so that no flag
/// is ever taken for one.
fn named(word: &str) -> Result<String, UsageError> {
    if word.is_empty() || word.starts_with('-') {
        return Err(UsageError);
    }
    Ok(word.to_owned())
}
