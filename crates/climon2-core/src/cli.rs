//! CLI argument data without terminal, process or environment access.
use crate::{
    config::{
        edit::Change,
        view::{Form, Shown},
    },
    lifetime::Start,
    monitor::MonitorArgs,
    relay::RelayArgs,
    selector::Selector,
    session::NestedStart,
    wire::{Annotations, Invalid},
};
use std::{ffi::OsString, fmt, iter::Peekable, vec};

pub mod flags;
mod help;

use flags::{
    CHANGED, COLOR, CONFIG_JSON, DEFAULTS, DETACHED, FORCE, Flag, JSON, KEEP, LISTEN, LIVE, NESTED,
    NO_DEADLINES, NOTE, RELAY_TRANSPORT, RESOLVED, ROLE, Reach, SESSION_NAME,
};
pub use help::{Problem, Usage, help};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandArgs {
    pub command: OsString,
    pub args: Vec<OsString>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CliArgs {
    Exec {
        start: Start,
        nested: NestedStart,
        /// `--name`, `--color` and `--note`: what the session starts with.
        annotations: Annotations,
        command: CommandArgs,
    },
    List {
        json: bool,
    },
    Attach(Selector),
    Kill(Selector),
    Monitor(MonitorArgs),
    Relay(RelayArgs),
    /// `home`: the climon2 home, its owner and whether this host owns it.
    Home,
    /// `home release [--force]`: remove the home's owner record (ADR 0014);
    /// `--force` releases it while it holds sessions, this host's or another's.
    HomeRelease {
        force: bool,
    },
    /// `config`: every setting, or those under `path`, as `shown` says
    /// (#1055), written as `form` says (#1056). It only reads
    /// `config.toml`.
    Config {
        shown: Shown,
        path: Option<String>,
        form: Form,
    },
    /// `config set` and `config unset`: one `change` to the setting at
    /// `path` (#1058). The only commands that write `config.toml`.
    ConfigChange {
        path: String,
        change: Change,
    },
    /// `plugin`: what is asked of the plugins there are. Only `check` starts
    /// one, and none creates anything.
    Plugin(PluginArgs),
    /// A command the home owner check can refuse, given `--force` as its first
    /// argument: a home another host owns, or whose owner record cannot be read,
    /// is used anyway, unclaimed (ADR 0014).
    Forced(Box<CliArgs>),
    /// `--help`, for every command or for the one it names.
    Help(Option<&'static str>),
    Version,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PluginArgs {
    /// `plugin list`: every transport plugin found and what the host's
    /// checks say of it (#2388).
    List { json: bool },
    /// `plugin options <kind> <name>`: the options file a user could save
    /// for that plugin, commented (#2390). The two words are as typed; the
    /// command says which one names nothing.
    Options { kind: String, name: String },
    /// `plugin check <kind> <name>`: plays the host against that plugin and
    /// reports how it keeps the contract (#2435). The only verb that starts
    /// a plugin. `deadlines` is false with `--no-deadlines`.
    Check {
        kind: String,
        name: String,
        deadlines: bool,
        /// `--live`: what to do once that report is made (#2436).
        live: Option<LiveArgs>,
    },
}

/// `plugin check --live`: starts the plugin for good, with its user's
/// options and its real provider. Both words are as typed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LiveArgs {
    /// `--role`: what to run it as.
    pub role: Option<String>,
    /// `--address`: what to ask it about at the hub end.
    pub address: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsageError;

impl UsageError {
    pub fn exit_code(&self) -> u32 {
        crate::exit::USAGE_ERROR
    }
}

impl fmt::Display for UsageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("wrong arguments")
    }
}

impl std::error::Error for UsageError {}

impl CliArgs {
    /// The command itself, and whether `--force` was given before its arguments.
    pub fn unforced(self) -> (Self, bool) {
        match self {
            Self::Forced(command) => (*command, true),
            command => (command, false),
        }
    }

    /// Arguments exclude argv[0]. Once the command is read, no trailing argument
    /// is interpreted by climon2; empty and non-Unicode arguments stay intact.
    pub fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Self, Usage> {
        let mut arguments = arguments.into_iter();
        let subcommand = arguments
            .next()
            .ok_or(Usage::new(None, Problem::NoCommand))?;
        let remaining: Vec<_> = arguments.collect();
        let name = subcommand.to_str();
        match SUBCOMMANDS
            .iter()
            .find(|command| name.is_some_and(|name| command.is_named(name)))
        {
            Some(command) => command.parse_all(remaining),
            None => parse_flag(&subcommand, &remaining),
        }
    }
}

/// Each command's full name and its single-letter shortcut, in usage order:
/// the one list the parser and the usage line's test share.
pub fn commands() -> impl Iterator<Item = (&'static str, &'static str)> {
    SUBCOMMANDS
        .iter()
        .map(|command| (command.syntax.name, command.syntax.shortcut))
}

/// How a command or a verb is written and what it does: what `--help`, the
/// usage hints and the guide's tables show of it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Syntax {
    pub name: &'static str,
    /// Its single-letter synonym, or empty when it has none.
    pub shortcut: &'static str,
    /// What follows its flags, such as `<session-id>`.
    pub operands: &'static str,
    pub summary: &'static str,
    pub flags: &'static [Flag],
}

impl Syntax {
    /// `name` or `name|shortcut`... as `name, s`.
    pub fn names(&self) -> String {
        match self.shortcut {
            "" => self.name.to_owned(),
            shortcut => format!("{}, {shortcut}", self.name),
        }
    }

    /// Its flags, then its operands: `[-f] [-j]`, `[-n <name>] <relay>`.
    pub fn synopsis(&self) -> String {
        let flags = self.flags.iter().map(Flag::synopsis);
        let operands = Some(self.operands.to_owned()).filter(|text| !text.is_empty());
        flags.chain(operands).collect::<Vec<_>>().join(" ")
    }
}

type Parser = fn(Vec<OsString>) -> Result<CliArgs, Problem>;

/// A command: how it is written, its parser, whether it takes `--force`
/// first (attach, kill, list, monitor and relay, which the home owner check
/// can refuse; `exec` takes it among its own options), how far its flags
/// reach, and its verbs, if it takes any.
pub struct Subcommand {
    pub syntax: Syntax,
    parse: Parser,
    forcible: bool,
    reach: Reach,
    verbs: fn() -> Vec<&'static Syntax>,
}

impl Subcommand {
    /// Its verbs, in usage order.
    pub fn verbs(&self) -> Vec<&'static Syntax> {
        (self.verbs)()
    }

    /// Every flag it or its verbs take, `--help` last, each once.
    pub fn options(&self) -> Vec<Flag> {
        let verbs = self.verbs();
        let all = self.syntax.flags.iter();
        let all = all.chain(verbs.iter().flat_map(|verb| verb.flags));
        let mut options: Vec<Flag> = Vec::new();
        for flag in all.chain([&flags::HELP]) {
            if !options.iter().any(|known| known.long == flag.long) {
                options.push(*flag);
            }
        }
        options
    }

    /// `--help` or `-h` alone is its help; otherwise short flags expanded,
    /// then the command itself. Help anywhere else is an unknown option.
    fn parse_all(&'static self, arguments: Vec<OsString>) -> Result<CliArgs, Usage> {
        if let [flag] = arguments.as_slice()
            && flag.to_str().is_some_and(|text| flags::HELP.is(text))
        {
            return Ok(CliArgs::Help(Some(self.syntax.name)));
        }
        let mut options = self.options();
        options.retain(|flag| *flag != flags::HELP);
        let expanded = flags::expand(&options, &[flags::HELP], self.reach, arguments)
            .map_err(|error| Usage::new(Some(self), Problem::from(error)))?;
        self.parse_forcible(expanded)
            .map_err(|problem| Usage::new(Some(self), problem))
    }

    /// `--force` only as the first argument, once: a second is the command's
    /// own, as `exec`'s options are.
    fn parse_forcible(&self, arguments: Vec<OsString>) -> Result<CliArgs, Problem> {
        match arguments.split_first() {
            Some((first, rest)) if self.forcible && first == FORCE.long => {
                (self.parse)(rest.to_vec()).map(|command| forced(command, true))
            }
            _ => (self.parse)(arguments),
        }
    }

    fn is_named(&self, name: &str) -> bool {
        name == self.syntax.name || name == self.syntax.shortcut
    }
}

/// The command named `name`, by its full name or its shortcut.
pub fn subcommand(name: &str) -> Option<&'static Subcommand> {
    SUBCOMMANDS.iter().find(|command| command.is_named(name))
}

/// Every command, in usage order.
pub fn subcommands() -> &'static [Subcommand] {
    &SUBCOMMANDS
}

fn no_verbs() -> Vec<&'static Syntax> {
    Vec::new()
}

/// Every command, in usage order.
static SUBCOMMANDS: [Subcommand; 9] = [
    Subcommand {
        syntax: Syntax {
            name: "exec",
            shortcut: "e",
            operands: "[--] <command> [args...]",
            summary: "Run a command in a new session",
            flags: &EXEC_FLAGS,
        },
        parse: parse_exec,
        forcible: false,
        reach: Reach::Leading,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "attach",
            shortcut: "a",
            operands: "<session-id>",
            summary: "Attach to a session",
            flags: &[FORCE],
        },
        parse: |arguments| Ok(parse_selector(arguments, CliArgs::Attach)?),
        forcible: true,
        reach: Reach::BeforeOperand,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "kill",
            shortcut: "k",
            operands: "<session-id>",
            summary: "End a session",
            flags: &[FORCE],
        },
        parse: |arguments| Ok(parse_selector(arguments, CliArgs::Kill)?),
        forcible: true,
        reach: Reach::BeforeOperand,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "list",
            shortcut: "l",
            operands: "",
            summary: "List sessions",
            flags: &[FORCE, JSON],
        },
        parse: |arguments| Ok(parse_list(arguments)?),
        forcible: true,
        reach: Reach::Anywhere,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "monitor",
            shortcut: "m",
            operands: "[<verb>]",
            summary: "Start the monitor, or manage its links to relays",
            flags: &[FORCE],
        },
        parse: |arguments| Ok(CliArgs::Monitor(MonitorArgs::parse(arguments)?)),
        forcible: true,
        reach: Reach::Anywhere,
        verbs: crate::monitor::verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "relay",
            shortcut: "r",
            operands: "",
            summary: "Run a relay that monitors on other machines can link to",
            flags: &[FORCE, LISTEN, RELAY_TRANSPORT],
        },
        parse: |arguments| Ok(CliArgs::Relay(RelayArgs::parse(arguments)?)),
        forcible: true,
        reach: Reach::Anywhere,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "home",
            shortcut: "h",
            operands: "[<verb>]",
            summary: "Show the climon2 home and the host that owns it",
            flags: &[],
        },
        parse: |arguments| Ok(parse_home(arguments)?),
        forcible: false,
        reach: Reach::Anywhere,
        verbs: || vec![&RELEASE],
    },
    Subcommand {
        syntax: Syntax {
            name: "config",
            shortcut: "c",
            operands: "[<path>]",
            summary: "Show every setting: its value, its default and what it does",
            flags: &[DEFAULTS, CHANGED, CONFIG_JSON],
        },
        parse: |arguments| Ok(parse_config(arguments)?),
        forcible: false,
        reach: Reach::Anywhere,
        verbs: || vec![&SET, &UNSET],
    },
    Subcommand {
        syntax: Syntax {
            name: "plugin",
            shortcut: "p",
            operands: "<verb>",
            summary: "Show the transport plugins climon2 finds",
            flags: &[],
        },
        parse: |arguments| Ok(CliArgs::Plugin(parse_plugin(arguments)?)),
        forcible: false,
        reach: Reach::Anywhere,
        verbs: || vec![&PLUGIN_LIST, &PLUGIN_OPTIONS, &PLUGIN_CHECK],
    },
];

static PLUGIN_LIST: Syntax = Syntax {
    name: "list",
    shortcut: "l",
    operands: "",
    summary: "List every plugin, what it supports and whether it can be used",
    flags: &[JSON],
};

static PLUGIN_OPTIONS: Syntax = Syntax {
    name: "options",
    shortcut: "o",
    operands: "transport <name>",
    summary: "Print an options file for a plugin, every option commented out",
    flags: &[],
};

static PLUGIN_CHECK: Syntax = Syntax {
    name: "check",
    shortcut: "c",
    operands: "transport <name>",
    summary: "Run a plugin and report whether it keeps climon2's contract",
    flags: &[NO_DEADLINES, LIVE, ROLE, RESOLVED],
};

/// `config set`: the only command, with `config unset`, that writes
/// `config.toml`.
static SET: Syntax = Syntax {
    name: "set",
    shortcut: "",
    operands: "<path> <value>",
    summary: "Set one setting in config.toml",
    flags: &[],
};

static UNSET: Syntax = Syntax {
    name: "unset",
    shortcut: "",
    operands: "<path>",
    summary: "Remove one setting from config.toml, so its default applies",
    flags: &[],
};

/// `home release`: its `--force` releases a home that holds sessions.
static RELEASE: Syntax = Syntax {
    name: "release",
    shortcut: "",
    operands: "",
    summary: "Release this host's ownership of the home",
    flags: &[RELEASE_FORCE],
};

const RELEASE_FORCE: Flag = Flag {
    help: "Release it even while it holds sessions, this host's or another's",
    ..FORCE
};

/// Help takes nothing, or one command, by its name or its shortcut, whose
/// help it is; version takes nothing. Given anything else, version is an
/// unknown option, as any other flag is.
fn parse_flag(name: &OsString, remaining: &[OsString]) -> Result<CliArgs, Usage> {
    let text = name.to_str().unwrap_or_default();
    let alone = remaining.is_empty();
    if flags::HELP.is(text) {
        return help_on(remaining);
    }
    if alone && flags::VERSION.is(text) {
        return Ok(CliArgs::Version);
    }
    let written = name.to_string_lossy().into_owned();
    let problem = if is_flag(name) {
        Problem::UnknownFlag(written)
    } else {
        Problem::UnknownCommand(written)
    };
    Err(Usage::new(None, problem))
}

/// `--help`'s topic: every command, or the one command named.
fn help_on(remaining: &[OsString]) -> Result<CliArgs, Usage> {
    let Some((topic, rest)) = remaining.split_first() else {
        return Ok(CliArgs::Help(None));
    };
    let named = topic.to_str().and_then(subcommand);
    match (named, rest) {
        (Some(command), []) => Ok(CliArgs::Help(Some(command.syntax.name))),
        (Some(command), _) => Err(Usage::new(Some(command), Problem::Wrong)),
        (None, _) => Err(Usage::new(
            None,
            Problem::UnknownCommand(topic.to_string_lossy().into_owned()),
        )),
    }
}

fn parse_exec(arguments: Vec<OsString>) -> Result<CliArgs, Problem> {
    let mut args = arguments.into_iter().peekable();
    let options = ExecOptions::read(&mut args);
    let exec = CliArgs::Exec {
        start: options.start(),
        nested: if options.has(NESTED) {
            NestedStart::Deliberate
        } else {
            NestedStart::Warned
        },
        annotations: options.annotations().map_err(Problem::Annotation)?,
        command: command(args)?,
    };
    Ok(forced(exec, options.has(FORCE)))
}

/// `command`, given `--force` or not (ADR 0014).
fn forced(command: CliArgs, force: bool) -> CliArgs {
    if force {
        CliArgs::Forced(Box::new(command))
    } else {
        command
    }
}

/// exec's options. `--force` (ADR 0014) is one of them, so it goes in any
/// order with the others, as the other commands' only option it comes first.
const EXEC_FLAGS: [Flag; 7] = [FORCE, KEEP, DETACHED, NESTED, SESSION_NAME, COLOR, NOTE];

/// The options exec was given, each with its value when it takes one.
struct ExecOptions(Vec<(Flag, Option<OsString>)>);

impl ExecOptions {
    /// exec's leading options, in any order, each once: [`flags::expand`]
    /// has already made every short form long, refused any other flag before
    /// the command, put `--` before a repeated one and found every value.
    fn read(args: &mut Peekable<vec::IntoIter<OsString>>) -> Self {
        let mut given = Vec::new();
        while let Some(flag) = args.peek().and_then(exec_flag) {
            args.next();
            given.push((flag, flag.value.and_then(|_| args.next())));
        }
        Self(given)
    }

    fn has(&self, flag: Flag) -> bool {
        self.0.iter().any(|(given, _)| *given == flag)
    }

    /// `--detached` implies `--keep`, so with both it is `--detached` alone.
    fn start(&self) -> Start {
        if self.has(DETACHED) {
            Start::Detached
        } else if self.has(KEEP) {
            Start::Kept
        } else {
            Start::Ordinary
        }
    }

    /// `--name`, `--color` and `--note`. A note's CR LF pairs become line
    /// feeds, as the wire asks of every client.
    fn annotations(&self) -> Result<Annotations, Invalid> {
        let name = self.text(SESSION_NAME, Invalid::Name)?;
        let color = self.text(COLOR, Invalid::Color)?;
        let note = self.text(NOTE, Invalid::Note)?;
        Annotations::given(name, color, note.map(|note| note.replace("\r\n", "\n")))
    }

    /// `flag`'s value, `invalid` when it is not Unicode.
    fn text(&self, flag: Flag, invalid: Invalid) -> Result<Option<String>, Invalid> {
        let given = self.0.iter().find(|(given, _)| *given == flag);
        let value = given.and_then(|(_, value)| value.as_ref());
        value
            .map(|value| value.to_str().map(str::to_owned).ok_or(invalid))
            .transpose()
    }
}

fn exec_flag(arg: &OsString) -> Option<Flag> {
    EXEC_FLAGS.into_iter().find(|flag| arg == flag.long)
}

/// A `-` and at least one character more, other than `--`: a lone `-` is a
/// command's name.
fn is_flag(arg: &OsString) -> bool {
    let bytes = arg.as_encoded_bytes();
    bytes.len() > 1 && bytes[0] == b'-' && arg != "--"
}

/// An optional `--`, then a nonempty command and its untouched arguments.
fn command(mut args: impl Iterator<Item = OsString>) -> Result<CommandArgs, UsageError> {
    let mut command = args.next().ok_or(UsageError)?;
    if command == "--" {
        command = args.next().ok_or(UsageError)?;
    }
    if command.is_empty() {
        return Err(UsageError);
    }
    Ok(CommandArgs {
        command,
        args: args.collect(),
    })
}

fn parse_list(arguments: Vec<OsString>) -> Result<CliArgs, UsageError> {
    json_only(&arguments).map(|json| CliArgs::List { json })
}

/// Whether `--json` was given, where nothing else may be.
fn json_only(arguments: &[OsString]) -> Result<bool, UsageError> {
    match arguments {
        [] => Ok(false),
        [flag] if flag == JSON.long => Ok(true),
        _ => Err(UsageError),
    }
}

/// `home` takes nothing, or `release` and then optionally `--force`.
fn parse_home(arguments: Vec<OsString>) -> Result<CliArgs, UsageError> {
    match arguments.split_first() {
        None => Ok(CliArgs::Home),
        Some((action, flags)) if action == RELEASE.name => parse_release(flags),
        Some(_) => Err(UsageError),
    }
}

/// `config` takes `--defaults` or `--changed`, not both, `--json`, and at
/// most one table or setting, in any order.
fn parse_config(arguments: Vec<OsString>) -> Result<CliArgs, UsageError> {
    if let Some(change) = config_change(&arguments) {
        return change;
    }
    let (flags, operands): (Vec<_>, Vec<_>) = arguments.into_iter().partition(|argument| {
        [DEFAULTS, CHANGED, CONFIG_JSON]
            .iter()
            .any(|f| argument == f.long)
    });
    let given = |flag: Flag| flags.iter().any(|argument| argument == flag.long);
    let form = [Form::Text, Form::Json][usize::from(given(CONFIG_JSON))];
    Ok(CliArgs::Config {
        shown: shown(given(DEFAULTS), given(CHANGED))?,
        path: config_path(&operands)?,
        form,
    })
}

/// `config set <path> <value>` or `config unset <path>`, when the first
/// word is one of the two verbs.
fn config_change(arguments: &[OsString]) -> Option<Result<CliArgs, UsageError>> {
    let words: Option<Vec<&str>> = arguments.iter().map(|word| word.to_str()).collect();
    let words = words?;
    let (verb, operands) = words.split_first()?;
    let verbs = [SET.name, UNSET.name];
    verbs.contains(verb).then(|| changed(verb, operands))
}

/// The change `verb` makes with exactly its `operands`, none of them a
/// flag, which [`flags::expand`] has made long.
fn changed(verb: &str, operands: &[&str]) -> Result<CliArgs, UsageError> {
    let (path, change) = match operands {
        [path, value] if verb == SET.name => (*path, Change::Set((*value).to_owned())),
        [path] if verb == UNSET.name => (*path, Change::Unset),
        _ => return Err(UsageError),
    };
    let path = path.to_owned();
    let flagged = operands.iter().any(|word| word.starts_with("--"));
    (!flagged)
        .then_some(CliArgs::ConfigChange { path, change })
        .ok_or(UsageError)
}

/// What `--defaults` and `--changed` show; both is wrong.
fn shown(defaults: bool, changed: bool) -> Result<Shown, UsageError> {
    match (defaults, changed) {
        (true, true) => Err(UsageError),
        (true, false) => Ok(Shown::Defaults),
        (false, true) => Ok(Shown::Changed),
        (false, false) => Ok(Shown::Every),
    }
}

/// The one table or setting `config` may name, as Unicode.
fn config_path(operands: &[OsString]) -> Result<Option<String>, UsageError> {
    match operands {
        [] => Ok(None),
        [path] => path
            .to_str()
            .map(|path| Some(path.to_owned()))
            .ok_or(UsageError),
        _ => Err(UsageError),
    }
}

/// `plugin` takes the verb `list`, `options` or `check`, and then what that takes.
fn parse_plugin(arguments: Vec<OsString>) -> Result<PluginArgs, UsageError> {
    let (verb, rest) = arguments.split_first().ok_or(UsageError)?;
    let verbs: [(&Syntax, ParsePlugin); 3] = [
        (&PLUGIN_LIST, plugin_list),
        (&PLUGIN_OPTIONS, plugin_options),
        (&PLUGIN_CHECK, plugin_check),
    ];
    let named = |(syntax, _): &&(&Syntax, _)| verb == syntax.name || verb == syntax.shortcut;
    let (_, parse) = verbs.iter().find(named).ok_or(UsageError)?;
    parse(rest)
}

type ParsePlugin = fn(&[OsString]) -> Result<PluginArgs, UsageError>;

fn plugin_list(arguments: &[OsString]) -> Result<PluginArgs, UsageError> {
    json_only(arguments).map(|json| PluginArgs::List { json })
}

fn plugin_options(operands: &[OsString]) -> Result<PluginArgs, UsageError> {
    plugin_named(operands).map(|(kind, name)| PluginArgs::Options { kind, name })
}

/// `plugin check` takes its flags each once and anywhere, beside its kind
/// and name. `--role` and `--address` say more of `--live`, and are nothing
/// without it.
fn plugin_check(arguments: &[OsString]) -> Result<PluginArgs, UsageError> {
    let mut operands = arguments.to_vec();
    let live = live_args(&mut operands)?;
    let deadlines = !taken(&mut operands, &NO_DEADLINES);
    let (kind, name) = plugin_named(&operands)?;
    Ok(PluginArgs::Check {
        kind,
        name,
        deadlines,
        live,
    })
}

/// Takes `--live` and what says more of it out of `operands`.
fn live_args(operands: &mut Vec<OsString>) -> Result<Option<LiveArgs>, UsageError> {
    let more = LiveArgs {
        role: taken_value(operands, &ROLE)?,
        address: taken_value(operands, &RESOLVED)?,
    };
    let live = taken(operands, &LIVE);
    if !live && more != LiveArgs::default() {
        return Err(UsageError);
    }
    Ok(live.then_some(more))
}

/// Takes `flag` out of `operands`, once. Says whether it was there.
fn taken(operands: &mut Vec<OsString>, flag: &Flag) -> bool {
    let given = operands.iter().position(|word| word == flag.long);
    given.map(|index| operands.remove(index)).is_some()
}

/// Takes `flag` and the value after it out of `operands`, once. Gives the
/// value, if the flag was there.
fn taken_value(operands: &mut Vec<OsString>, flag: &Flag) -> Result<Option<String>, UsageError> {
    let Some(index) = operands.iter().position(|word| word == flag.long) else {
        return Ok(None);
    };
    let mut both = operands.drain(index..operands.len().min(index + 2));
    let value = both.nth(1).and_then(|word| word.into_string().ok());
    value.map(Some).ok_or(UsageError)
}

/// Exactly a kind and a name, neither of them a flag, which
/// [`flags::expand`] has made long.
fn plugin_named(operands: &[OsString]) -> Result<(String, String), UsageError> {
    let words: Option<Vec<&str>> = operands.iter().map(|word| word.to_str()).collect();
    match words.as_deref() {
        Some([kind, name]) if ![kind, name].iter().any(|word| word.starts_with("--")) => {
            Ok(((*kind).to_owned(), (*name).to_owned()))
        }
        _ => Err(UsageError),
    }
}

fn parse_release(flags: &[OsString]) -> Result<CliArgs, UsageError> {
    match flags {
        [] => Ok(CliArgs::HomeRelease { force: false }),
        [flag] if flag == FORCE.long => Ok(CliArgs::HomeRelease { force: true }),
        _ => Err(UsageError),
    }
}

/// `attach` and `kill` take exactly one selector.
fn parse_selector(
    arguments: Vec<OsString>,
    operation: fn(Selector) -> CliArgs,
) -> Result<CliArgs, UsageError> {
    match arguments.as_slice() {
        [selector] => Selector::parse(selector).map(operation),
        _ => Err(UsageError),
    }
}
