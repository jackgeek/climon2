//! What `c2 web` is told (spec #1300; resolution #1142, items 1 and 6):
//! nothing but flags, which runs the web monitor, or a verb: `pair` for the
//! web monitor already running, `status` for whether one runs, and `list`,
//! `edit` and `revoke` for the home's paired browsers and passkeys whether
//! one runs or not. Pure data:
//! nothing here opens a socket or reads a file.
use crate::{
    cli::{
        Syntax, UsageError,
        flags::{
            BROWSER_NAME, NOTIFICATIONS, PAIR_ADDRESS, PORT, REVOKE_ALL, TRANSPORT, WEB_ADDRESS,
            WEB_JSON,
        },
    },
    config::web::{self, Origin, Transport, WebConfig, WebSettings},
};
use std::ffi::{OsStr, OsString};

const PAIR: &str = "pair";
const STATUS: &str = "status";
const LIST: &str = "list";
const EDIT: &str = "edit";
const REVOKE: &str = "revoke";
/// The one value of `edit`'s `--notifications`.
const OFF: &str = "off";

/// The verbs of `c2 web` for the list of the home's paired browsers.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Browsers {
    /// `c2 web list [-j]`: list the home's paired browsers, then its
    /// passkeys (resolution #1142, items 5, 11 and 13), as a table, or as
    /// one line of JSON when `json` is set.
    List { json: bool },
    /// `c2 web edit [-n <name>] [--notifications off] <browser>`: give
    /// the paired browser that `browser` names, by its name or its browser
    /// ID, the new name `name`, turn its notifications off when
    /// `notifications_off`, or both, each as the user typed it (resolution
    /// #1142, items 2, 3 and 5). At least one of the two is asked for.
    /// Nothing here turns notifications on: only the browser itself does
    /// that.
    Edit {
        browser: String,
        name: Option<String>,
        notifications_off: bool,
    },
    /// `c2 web revoke`: revoke one paired browser or passkey, or
    /// everything. Nothing is asked first.
    Revoke(Revoked),
}

impl Browsers {
    /// These arguments as [`WebArgs::parse`] reads them back.
    fn arguments(&self) -> Vec<OsString> {
        match self {
            Self::List { json } => reporting(LIST, *json),
            Self::Edit {
                browser,
                name,
                notifications_off,
            } => {
                let name = name.iter().flat_map(|name| [BROWSER_NAME.long, name]);
                let off = [NOTIFICATIONS.long, OFF];
                let off = off.into_iter().filter(|_| *notifications_off);
                let words = [EDIT].into_iter().chain(name).chain(off);
                words
                    .chain([browser.as_str()])
                    .map(OsString::from)
                    .collect()
            }
            Self::Revoke(revoked) => [REVOKE, revoked.argument()].map(OsString::from).to_vec(),
        }
    }
}

/// `verb`, which reports something, with `--json` when `json` is set.
fn reporting(verb: &str, json: bool) -> Vec<OsString> {
    let json = json.then_some(WEB_JSON.long);
    [verb].into_iter().chain(json).map(OsString::from).collect()
}

/// The address that `pair --address` names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PairAt {
    /// `localhost`, at the web monitor's own port.
    Localhost,
    /// This public address.
    Public(Origin),
}

/// How `--address` names `localhost`, beside the address a browser names.
const LOCALHOST: &str = "localhost";

impl PairAt {
    /// `text` as an address to pair at: an `https` origin, `localhost`, or
    /// `http://localhost` with a port or none. `localhost` is one address
    /// on every port, so its port chooses nothing.
    fn parse(text: &str) -> Option<Self> {
        if text == LOCALHOST || web::is_localhost(text) {
            return Some(Self::Localhost);
        }
        Origin::parse(text).map(Self::Public)
    }

    /// As [`Self::parse`] reads it back.
    fn text(&self) -> String {
        match self {
            Self::Localhost => LOCALHOST.to_owned(),
            Self::Public(origin) => origin.to_string(),
        }
    }
}

/// `pair`, for the address `address` when one is named, as
/// [`WebArgs::parse`] reads it back.
fn pair_arguments(address: Option<&PairAt>) -> Vec<OsString> {
    let pair = [OsString::from(PAIR)];
    let named = address.map(|address| [PAIR_ADDRESS.long.into(), address.text().into()]);
    pair.into_iter()
        .chain(named.into_iter().flatten())
        .collect()
}

/// The arguments of `c2 web`, and of the web monitor's executable the CLI
/// hands them to.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WebArgs {
    /// `c2 web` and its flags: the web monitor itself.
    Run(Replaced),
    /// `c2 web pair [-a <address>]`: pair a browser with the web monitor
    /// that runs (resolution #1142, items 8 to 10), at the address named,
    /// when one is. Whether the web monitor serves a public address is
    /// for the command to find out.
    Pair(Option<PairAt>),
    /// `c2 web status [-j]`: say whether the web monitor runs, where, and
    /// how many web views and paired browsers it has (resolution #1142,
    /// items 7, 11 and 13), as text, or as one line of JSON when `json`
    /// is set.
    Status { json: bool },
    /// `c2 web list`, `c2 web edit` and `c2 web revoke`: the list of the
    /// home's paired browsers, shown or changed.
    Browsers(Browsers),
}

/// What `c2 web revoke` revokes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Revoked {
    /// `c2 web revoke <browser-or-passkey>`: the paired browser that the
    /// text names, by its name or its browser ID, or the passkey with
    /// that passkey ID, as the user typed it (resolution #1142, items 2,
    /// 4 and 5).
    One(String),
    /// `c2 web revoke --all`: every paired browser and every passkey,
    /// with every web view disconnected (resolution #1142, items 1, 4
    /// and 14).
    All,
}

impl Revoked {
    /// The words after the verb that say this.
    fn argument(&self) -> &str {
        match self {
            Self::One(named) => named,
            Self::All => REVOKE_ALL.long,
        }
    }
}

impl Default for WebArgs {
    /// Bare `c2 web`.
    fn default() -> Self {
        Self::Run(Replaced::default())
    }
}

/// What the flags of `c2 web` put in place of a setting, for that run
/// only (resolution #1142, item 6). Nothing here is ever written to
/// `config.toml`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Replaced {
    /// `--port`: in place of `web.port`.
    pub port: Option<u16>,
    /// Each `--address`, in order, none twice, in place of all of
    /// `web.addresses`; empty when none was given.
    pub addresses: Vec<Origin>,
    /// `--transport`: in place of `web.transport`.
    pub transport: Option<Transport>,
}

impl Replaced {
    /// Flags in their long form, each with its value: `--port` and
    /// `--transport` at most once, `--address` for each address. A value
    /// its setting would refuse is a usage error, and so is anything else.
    fn parse(arguments: &[OsString]) -> Result<Self, UsageError> {
        let mut replaced = Self::default();
        for pair in arguments.chunks(2) {
            let [flag, value] = pair else {
                return Err(UsageError);
            };
            let value = value.to_str().ok_or(UsageError)?;
            replaced.take(flag, value).ok_or(UsageError)?;
        }
        Ok(replaced)
    }

    /// Takes the `value` of `flag`. None when the flag is not one of the
    /// three, is given a second time, or has a value its setting refuses.
    fn take(&mut self, flag: &OsStr, value: &str) -> Option<()> {
        if flag == PORT.long {
            once(&mut self.port, web::port(value))
        } else if flag == TRANSPORT.long {
            once(&mut self.transport, Transport::parse(value))
        } else if flag == WEB_ADDRESS.long {
            self.address(Origin::parse(value)?)
        } else {
            None
        }
    }

    /// Takes one more address. None for one given already, and for one
    /// more than `web.addresses` may list.
    fn address(&mut self, address: Origin) -> Option<()> {
        let room = self.addresses.len() < usize::from(web::MOST_ADDRESSES);
        if !room || self.addresses.contains(&address) {
            return None;
        }
        self.addresses.push(address);
        Some(())
    }

    /// These flags as [`WebArgs::parse`] reads them back.
    fn arguments(&self) -> Vec<OsString> {
        let port = self.port.map(|port| (PORT, port.to_string()));
        let addresses = self.addresses.iter();
        let addresses = addresses.map(|address| (WEB_ADDRESS, address.to_string()));
        let transport = self.transport.as_ref();
        let transport = transport.map(|transport| (TRANSPORT, transport.name().to_owned()));
        let given = port.into_iter().chain(addresses).chain(transport);
        given
            .flat_map(|(flag, value)| [flag.long.into(), value.into()])
            .collect()
    }

    /// `settings` as they are for this run: each flag given is in place of
    /// its setting, and every other setting is as it was.
    pub fn over(&self, settings: &WebSettings) -> WebSettings {
        let mut settings = settings.clone();
        settings.port = self.port.unwrap_or(settings.port);
        if !self.addresses.is_empty() {
            settings.addresses.clone_from(&self.addresses);
        }
        if let Some(transport) = &self.transport {
            settings.transport = transport.clone();
        }
        settings
    }

    /// `config` as it is for this run (see [`Self::over`]).
    pub fn applied(&self, config: WebConfig) -> WebConfig {
        let web = self.over(config.web());
        config.with_web(web)
    }
}

/// Puts `value` in `place`. None when there is no value, or the place
/// holds one already.
fn once<T>(place: &mut Option<T>, value: Option<T>) -> Option<()> {
    if place.is_some() {
        return None;
    }
    *place = Some(value?);
    Some(())
}

/// How each verb is written, in usage order.
static VERBS: [Syntax; 5] = [
    Syntax {
        name: PAIR,
        shortcut: "p",
        operands: "",
        summary: "Pair a browser with the running web monitor",
        flags: &[PAIR_ADDRESS],
    },
    Syntax {
        name: STATUS,
        shortcut: "s",
        operands: "",
        summary: "Say whether the web monitor runs, where, and how full it is",
        flags: &[WEB_JSON],
    },
    Syntax {
        name: LIST,
        shortcut: "l",
        operands: "",
        summary: "List the paired browsers, then the passkeys",
        flags: &[WEB_JSON],
    },
    Syntax {
        name: EDIT,
        shortcut: "e",
        operands: "<browser>",
        summary: "Rename a paired browser, named by its name or browser ID, or turn its notifications off",
        flags: &[BROWSER_NAME, NOTIFICATIONS],
    },
    Syntax {
        name: REVOKE,
        shortcut: "r",
        operands: "[<browser-or-passkey>]",
        summary: "Revoke a paired browser, by its name or browser ID, or a passkey, by its passkey ID, or everything with --all",
        flags: &[REVOKE_ALL],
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

/// What follows the verb `pair`: nothing, or `--address` and one address
/// ([`PairAt`]). Anything else is a usage error.
fn pair(rest: &[OsString]) -> Result<WebArgs, UsageError> {
    match rest {
        [] => Ok(WebArgs::Pair(None)),
        [flag, value] if flag == PAIR_ADDRESS.long => {
            let address = value.to_str().and_then(PairAt::parse);
            address.map(Some).map(WebArgs::Pair).ok_or(UsageError)
        }
        _ => Err(UsageError),
    }
}

/// What follows the verb `status`: nothing, or `--json`.
fn status(rest: &[OsString]) -> Result<WebArgs, UsageError> {
    json(rest).map(|json| WebArgs::Status { json })
}

/// What follows the verb `list`: nothing, or `--json`.
fn list(rest: &[OsString]) -> Result<WebArgs, UsageError> {
    json(rest).map(|json| WebArgs::Browsers(Browsers::List { json }))
}

/// Whether `rest` is `--json`: it may be nothing, too. Anything else is a
/// usage error.
fn json(rest: &[OsString]) -> Result<bool, UsageError> {
    match rest {
        [] => Ok(false),
        [flag] if flag == WEB_JSON.long => Ok(true),
        _ => Err(UsageError),
    }
}

/// What follows the verb `edit`, as it was found so far.
#[derive(Default)]
struct Edited<'a> {
    name: Option<&'a OsString>,
    notifications: Option<&'a OsString>,
    named: Option<&'a OsString>,
}

impl<'a> Edited<'a> {
    /// Where the value that belongs to `word` goes, and that value: the one
    /// of `words` after an option, or the word itself.
    fn takes(
        &mut self,
        word: &'a OsString,
        words: &mut std::slice::Iter<'a, OsString>,
    ) -> (&mut Option<&'a OsString>, Option<&'a OsString>) {
        if word == BROWSER_NAME.long {
            (&mut self.name, words.next())
        } else if word == NOTIFICATIONS.long {
            (&mut self.notifications, words.next())
        } else {
            (&mut self.named, Some(word))
        }
    }

    /// What `rest` gives, each thing once and none without its value.
    fn of(rest: &'a [OsString]) -> Result<Self, UsageError> {
        let mut edited = Self::default();
        let mut words = rest.iter();
        while let Some(word) = words.next() {
            let (place, value) = edited.takes(word, &mut words);
            if place.is_some() || value.is_none() {
                return Err(UsageError);
            }
            *place = value;
        }
        Ok(edited)
    }

    /// The new name, if one is given, and whether notifications are turned
    /// off. One of the two is what `edit` is for.
    fn changes(&self) -> Result<(Option<String>, bool), UsageError> {
        let changes = (self.renamed()?, self.silenced()?);
        if changes == (None, false) {
            return Err(UsageError);
        }
        Ok(changes)
    }

    /// The new name, if one is given.
    fn renamed(&self) -> Result<Option<String>, UsageError> {
        let name = self.name.map(|name| name.to_str().ok_or(UsageError));
        Ok(name.transpose()?.map(str::to_owned))
    }

    /// Whether notifications are turned off.
    fn silenced(&self) -> Result<bool, UsageError> {
        match self.notifications {
            Some(value) if value != OFF => Err(UsageError),
            given => Ok(given.is_some()),
        }
    }
}

/// What follows the verb `edit`: `--name` with the new name,
/// `--notifications off`, or both, and the one browser, in any order.
/// Anything else is a usage error: `edit` changes nothing without an
/// option, takes each once, and never turns notifications on.
fn edit(rest: &[OsString]) -> Result<WebArgs, UsageError> {
    let edited = Edited::of(rest)?;
    let (name, notifications_off) = edited.changes()?;
    let browser = edited.named.and_then(browser).ok_or(UsageError)?;
    Ok(WebArgs::Browsers(Browsers::Edit {
        browser,
        name,
        notifications_off,
    }))
}

/// What follows the verb `revoke`: the one browser or passkey, or `--all`
/// and nothing beside it. Anything else is a usage error.
fn revoke(rest: &[OsString]) -> Result<WebArgs, UsageError> {
    match rest {
        [flag] if flag == REVOKE_ALL.long => Ok(WebArgs::Browsers(Browsers::Revoke(Revoked::All))),
        [named] => {
            let named = browser(named).ok_or(UsageError)?;
            Ok(WebArgs::Browsers(Browsers::Revoke(Revoked::One(named))))
        }
        _ => Err(UsageError),
    }
}

/// What reads the words after each verb of [`VERBS`], in that order.
const READERS: [Reader; 5] = [pair, status, list, edit, revoke];

/// What reads the arguments after a verb.
type Reader = fn(&[OsString]) -> Result<WebArgs, UsageError>;

impl WebArgs {
    /// A verb, by its name or its shortcut, with what it takes after it:
    /// `pair` with the address it may name, `status` and `list` with
    /// `--json` or nothing, `edit` with a new name and the one browser, and
    /// `revoke` with the one browser or passkey, or with `--all`. Without a
    /// verb, the flags of the web monitor itself, which may be none.
    /// Anything else is a usage error.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, UsageError> {
        let arguments: Vec<_> = arguments.into_iter().collect();
        let verb = arguments.split_first().and_then(|(word, rest)| {
            let verbs = VERBS.iter().zip(READERS);
            let mut read = verbs.filter(|(syntax, _)| names(syntax, word));
            read.next().map(|(_, reader)| reader(rest))
        });
        verb.unwrap_or_else(|| Replaced::parse(&arguments).map(Self::Run))
    }

    /// These arguments as [`WebArgs::parse`] reads them back.
    pub fn arguments(&self) -> Vec<OsString> {
        match self {
            Self::Run(replaced) => replaced.arguments(),
            Self::Pair(address) => pair_arguments(address.as_ref()),
            Self::Status { json } => reporting(STATUS, *json),
            Self::Browsers(browsers) => browsers.arguments(),
        }
    }
}
