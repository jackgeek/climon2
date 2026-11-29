//! What `c2 monitor` is told (spec #488, CM6): nothing, which starts the
//! monitor, or a verb for the hub monitor's links. Pure data: nothing here
//! opens a socket or reads a PIN.
use crate::cli::UsageError;
use std::ffi::OsString;

const PAIR: &str = "pair";
const PAIR_SHORTCUT: &str = "p";
const FORGET: &str = "forget";
const FORGET_SHORTCUT: &str = "f";

/// The arguments of `c2 monitor`, and of the monitor executable the CLI
/// hands them to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MonitorArgs {
    /// Bare `c2 monitor`: the monitor itself.
    Start,
    /// `c2 monitor pair <host:port>`, or `c2 monitor pair <relay>` to pair
    /// again: pair with the relay `relay` names, as the user typed it, a
    /// remembered relay or an address. The PIN is read from the terminal or
    /// stdin, never from an argument (P13, CM10, CM13).
    Pair { relay: String },
    /// `c2 monitor forget <relay>`: forget the remembered relay `relay`
    /// names (CM16-17).
    Forget { relay: String },
}

impl MonitorArgs {
    /// Nothing, or `pair` (or `p`) or `forget` (or `f`) and one relay.
    /// Anything else is a usage error.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, UsageError> {
        let arguments: Vec<_> = arguments.into_iter().collect();
        match arguments.as_slice() {
            [] => Ok(Self::Start),
            [verb, relay] => verb_named(verb).and_then(|make| named(relay).map(make)),
            _ => Err(UsageError),
        }
    }

    /// These arguments as [`MonitorArgs::parse`] reads them back.
    pub fn arguments(&self) -> Vec<OsString> {
        match self {
            Self::Start => Vec::new(),
            Self::Pair { relay } => vec![PAIR.into(), relay.into()],
            Self::Forget { relay } => vec![FORGET.into(), relay.into()],
        }
    }
}

/// What a verb makes of the relay it is given.
type Make = fn(String) -> MonitorArgs;

/// Each verb that takes a relay: its name, its shortcut, and the arguments
/// it makes of the relay.
const VERBS: [(&str, &str, Make); 2] = [
    (PAIR, PAIR_SHORTCUT, |relay| MonitorArgs::Pair { relay }),
    (FORGET, FORGET_SHORTCUT, |relay| MonitorArgs::Forget {
        relay,
    }),
];

/// What the verb `verb`, by its name or its shortcut, makes of a relay.
fn verb_named(verb: &OsString) -> Result<Make, UsageError> {
    let found = VERBS
        .iter()
        .find(|(name, shortcut, _)| verb == name || verb == shortcut);
    found.map(|(_, _, make)| *make).ok_or(UsageError)
}

/// A verb's relay: Unicode, not empty and not a flag, so that no flag is
/// ever taken for one.
fn named(relay: &OsString) -> Result<String, UsageError> {
    relay
        .to_str()
        .filter(|relay| !relay.is_empty() && !relay.starts_with('-'))
        .map(str::to_owned)
        .ok_or(UsageError)
}
