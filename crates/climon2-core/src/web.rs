//! What `c2 web` is told (spec #1300; resolution #1142, items 1 and 6):
//! nothing, which runs the web monitor, or a verb for the web monitor
//! already running. Pure data: nothing here opens a socket or reads a file.
use crate::cli::{Syntax, UsageError};
use std::ffi::OsString;

const PAIR: &str = "pair";

/// The arguments of `c2 web`, and of the web monitor's executable the CLI
/// hands them to. The flags that replace a setting for one run, and the
/// other verbs, arrive with their own tickets.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WebArgs {
    /// Bare `c2 web`: the web monitor itself.
    #[default]
    Run,
    /// `c2 web pair`: pair a browser with the web monitor that runs
    /// (resolution #1142, items 8 to 10). It takes nothing yet: the choice
    /// of a public address comes with those addresses.
    Pair,
}

/// How each verb is written, in usage order.
static VERBS: [Syntax; 1] = [Syntax {
    name: PAIR,
    shortcut: "p",
    operands: "",
    summary: "Pair a browser with the running web monitor",
    flags: &[],
}];

/// How each verb is written, in usage order.
pub fn verbs() -> Vec<&'static Syntax> {
    VERBS.iter().collect()
}

impl WebArgs {
    /// Nothing, or `pair` by its name or its shortcut alone. Anything else
    /// is a usage error.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, UsageError> {
        let arguments: Vec<_> = arguments.into_iter().collect();
        match arguments.as_slice() {
            [] => Ok(Self::Run),
            [verb]
                if VERBS[0].name == verb.as_os_str() || VERBS[0].shortcut == verb.as_os_str() =>
            {
                Ok(Self::Pair)
            }
            _ => Err(UsageError),
        }
    }

    /// These arguments as [`WebArgs::parse`] reads them back.
    pub fn arguments(&self) -> Vec<OsString> {
        match self {
            Self::Run => Vec::new(),
            Self::Pair => vec![OsString::from(PAIR)],
        }
    }
}
