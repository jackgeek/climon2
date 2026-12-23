//! What `c2 web` is told (spec #1300; resolution #1142, items 1 and 6):
//! nothing, which runs the web monitor, or a verb: `pair` for the web
//! monitor already running, `revoke` for the home's paired browsers and
//! passkeys whether one runs or not. Pure data: nothing here opens a socket or reads a file.
use crate::cli::{Syntax, UsageError};
use std::ffi::OsString;

const PAIR: &str = "pair";
const REVOKE: &str = "revoke";

/// The arguments of `c2 web`, and of the web monitor's executable the CLI
/// hands them to. The flags that replace a setting for one run, and the
/// other verbs, arrive with their own tickets.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum WebArgs {
    /// Bare `c2 web`: the web monitor itself.
    #[default]
    Run,
    /// `c2 web pair`: pair a browser with the web monitor that runs
    /// (resolution #1142, items 8 to 10). It takes nothing yet: the choice
    /// of a public address comes with those addresses.
    Pair,
    /// `c2 web revoke <browser-or-passkey>`: revoke the paired browser
    /// that the text names, by its name or its browser ID, or the passkey
    /// with that passkey ID, as the user typed it (resolution #1142,
    /// items 2, 4 and 5). Nothing is asked first.
    /// Revoking everything comes with
    /// [#1357](https://github.com/jackgeek/climon2/issues/1357).
    Revoke(String),
}

/// How each verb is written, in usage order.
static VERBS: [Syntax; 2] = [
    Syntax {
        name: PAIR,
        shortcut: "p",
        operands: "",
        summary: "Pair a browser with the running web monitor",
        flags: &[],
    },
    Syntax {
        name: REVOKE,
        shortcut: "r",
        operands: "<browser-or-passkey>",
        summary: "Revoke a paired browser, by its name or browser ID, or a passkey, by its passkey ID",
        flags: &[],
    },
];

/// Whether `word` is the verb that `syntax` writes, by its name or its
/// shortcut.
fn names(syntax: &Syntax, word: &OsString) -> bool {
    syntax.name == word.as_os_str() || syntax.shortcut == word.as_os_str()
}

/// The browser or the passkey that `word` names. None when it names
/// none: it is empty, is not text, or starts with a hyphen, as only an
/// option does.
fn browser(word: &OsString) -> Option<String> {
    let named = word.to_str()?;
    (!named.is_empty() && !named.starts_with('-')).then(|| named.to_owned())
}

/// How each verb is written, in usage order.
pub fn verbs() -> Vec<&'static Syntax> {
    VERBS.iter().collect()
}

impl WebArgs {
    /// Nothing, `pair` by its name or its shortcut alone, or `revoke` by
    /// either with the one browser or passkey it takes. Anything else is a
    /// usage error.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, UsageError> {
        let arguments: Vec<_> = arguments.into_iter().collect();
        match arguments.as_slice() {
            [] => Ok(Self::Run),
            [verb] if names(&VERBS[0], verb) => Ok(Self::Pair),
            [verb, named] if names(&VERBS[1], verb) => {
                browser(named).map(Self::Revoke).ok_or(UsageError)
            }
            _ => Err(UsageError),
        }
    }

    /// These arguments as [`WebArgs::parse`] reads them back.
    pub fn arguments(&self) -> Vec<OsString> {
        match self {
            Self::Run => Vec::new(),
            Self::Pair => vec![OsString::from(PAIR)],
            Self::Revoke(browser) => vec![OsString::from(REVOKE), OsString::from(browser)],
        }
    }
}
