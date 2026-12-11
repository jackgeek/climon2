//! CLI argument data without terminal, process or environment access.
use crate::{
    lifetime::Start, monitor::MonitorArgs, relay::RelayArgs, selector::Selector,
    session::NestedStart,
};
use std::{ffi::OsString, fmt, iter::Peekable, vec};

pub mod flags;
mod help;
pub mod names;

use flags::{DETACHED, FORCE, Flag, JSON, KEEP, LISTEN, NESTED, Reach};
pub use help::{Problem, Usage, help};
use names::Miss;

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
    /// A command the home owner check can refuse, given `--force` as its first
    /// argument: a home another host owns, or whose owner record cannot be read,
    /// is used anyway, unclaimed (ADR 0014).
    Forced(Box<CliArgs>),
    /// `--help`, for every command or for the one it names.
    Help(Option<&'static str>),
    Version,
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
        match subcommand.to_str().map(find) {
            Some(Ok(command)) => command.parse_all(remaining),
            Some(Err(Miss::Ambiguous(names))) => {
                Err(Usage::ambiguous(&subcommand.to_string_lossy(), names))
            }
            _ => parse_flag(&subcommand, &remaining),
        }
    }
}

/// Each command's full name and its one-letter form, in usage order.
pub fn commands() -> impl Iterator<Item = (&'static str, &'static str)> {
    SUBCOMMANDS
        .iter()
        .map(|command| (command.syntax.name, names::letter(command.syntax.name)))
}

/// How a command or a verb is written and what it does: what `--help`, the
/// usage hints and the guide's tables show of it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Syntax {
    /// Its name: any prefix of it no other name shares works too, so its
    /// first letter always does.
    pub name: &'static str,
    /// What follows its flags, such as `<session-id>`.
    pub operands: &'static str,
    pub summary: &'static str,
    pub flags: &'static [Flag],
}

impl Syntax {
    /// Its name and its one-letter form: `exec, e`.
    pub fn names(&self) -> String {
        format!("{}, {}", self.name, names::letter(self.name))
    }

    /// Its flags, then its operands: `[-f] [-j]`, `[-n <name>] <relay>`.
    pub fn synopsis(&self) -> String {
        let flags = self.flags.iter().map(Flag::synopsis);
        let operands = Some(self.operands.to_owned()).filter(|text| !text.is_empty());
        flags.chain(operands).collect::<Vec<_>>().join(" ")
    }
}

type Parser = fn(Vec<OsString>) -> Result<CliArgs, UsageError>;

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
            .map_err(|_| Usage::new(Some(self), Problem::Wrong))
    }

    /// `--force` only as the first argument, once: a second is the command's
    /// own, as `exec`'s options are.
    fn parse_forcible(&self, arguments: Vec<OsString>) -> Result<CliArgs, UsageError> {
        match arguments.split_first() {
            Some((first, rest)) if self.forcible && first == FORCE.long => {
                (self.parse)(rest.to_vec()).map(|command| forced(command, true))
            }
            _ => (self.parse)(arguments),
        }
    }
}

/// The command `word` names: its name, or a prefix of it no other shares.
fn find(word: &str) -> Result<&'static Subcommand, Miss> {
    let name = names::matching(word, SUBCOMMANDS.iter().map(|command| command.syntax.name))?;
    Ok(SUBCOMMANDS
        .iter()
        .find(|command| command.syntax.name == name)
        .expect("a matched name is a command's"))
}

/// The command `word` names, as [`CliArgs::parse`] reads it.
pub fn subcommand(word: &str) -> Option<&'static Subcommand> {
    find(word).ok()
}

/// Every command, in usage order.
pub fn subcommands() -> &'static [Subcommand] {
    &SUBCOMMANDS
}

fn no_verbs() -> Vec<&'static Syntax> {
    Vec::new()
}

/// Every command, in usage order.
static SUBCOMMANDS: [Subcommand; 7] = [
    Subcommand {
        syntax: Syntax {
            name: "exec",
            operands: "[--] <command> [args...]",
            summary: "Run a command in a new session",
            flags: &[FORCE, KEEP, DETACHED, NESTED],
        },
        parse: parse_exec,
        forcible: false,
        reach: Reach::Leading,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "attach",
            operands: "<session-id>",
            summary: "Attach to a session",
            flags: &[FORCE],
        },
        parse: |arguments| parse_selector(arguments, CliArgs::Attach),
        forcible: true,
        reach: Reach::BeforeOperand,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "kill",
            operands: "<session-id>",
            summary: "End a session",
            flags: &[FORCE],
        },
        parse: |arguments| parse_selector(arguments, CliArgs::Kill),
        forcible: true,
        reach: Reach::BeforeOperand,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "list",
            operands: "",
            summary: "List sessions",
            flags: &[FORCE, JSON],
        },
        parse: parse_list,
        forcible: true,
        reach: Reach::Anywhere,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "monitor",
            operands: "[<verb>]",
            summary: "Start the monitor, or manage its links to relays",
            flags: &[FORCE],
        },
        parse: |arguments| MonitorArgs::parse(arguments).map(CliArgs::Monitor),
        forcible: true,
        reach: Reach::Anywhere,
        verbs: crate::monitor::verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "relay",
            operands: "",
            summary: "Run a relay that monitors on other machines can link to",
            flags: &[FORCE, LISTEN],
        },
        parse: |arguments| RelayArgs::parse(arguments).map(CliArgs::Relay),
        forcible: true,
        reach: Reach::Anywhere,
        verbs: no_verbs,
    },
    Subcommand {
        syntax: Syntax {
            name: "home",
            operands: "[<verb>]",
            summary: "Show the climon2 home and the host that owns it",
            flags: &[],
        },
        parse: parse_home,
        forcible: false,
        reach: Reach::Anywhere,
        verbs: || vec![&RELEASE],
    },
];

/// `home release`: its `--force` releases a home that holds sessions.
static RELEASE: Syntax = Syntax {
    name: "release",
    operands: "",
    summary: "Release this host's ownership of the home",
    flags: &[RELEASE_FORCE],
};

const RELEASE_FORCE: Flag = Flag {
    help: "Release it even while it holds sessions, this host's or another's",
    ..FORCE
};

/// Help takes nothing, or one command, by its name or a prefix of it, whose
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
    match (topic.to_str().map(find), rest) {
        (Some(Ok(command)), []) => Ok(CliArgs::Help(Some(command.syntax.name))),
        (Some(Ok(command)), _) => Err(Usage::new(Some(command), Problem::Wrong)),
        (Some(Err(Miss::Ambiguous(names))), _) => {
            Err(Usage::ambiguous(&topic.to_string_lossy(), names))
        }
        _ => Err(Usage::new(
            None,
            Problem::UnknownCommand(topic.to_string_lossy().into_owned()),
        )),
    }
}

fn parse_exec(arguments: Vec<OsString>) -> Result<CliArgs, UsageError> {
    let mut args = arguments.into_iter().peekable();
    let options = exec_options(&mut args)?;
    let exec = CliArgs::Exec {
        start: start(&options),
        nested: if options.contains(&ExecOption::Nested) {
            NestedStart::Deliberate
        } else {
            NestedStart::Warned
        },
        command: command(args)?,
    };
    Ok(forced(exec, options.contains(&ExecOption::Force)))
}

/// `command`, given `--force` or not (ADR 0014).
fn forced(command: CliArgs, force: bool) -> CliArgs {
    if force {
        CliArgs::Forced(Box::new(command))
    } else {
        command
    }
}

/// `--detached` implies `--keep`, so with both it is `--detached` alone.
fn start(options: &[ExecOption]) -> Start {
    if options.contains(&ExecOption::Detached) {
        Start::Detached
    } else if options.contains(&ExecOption::Keep) {
        Start::Kept
    } else {
        Start::Ordinary
    }
}

/// exec's options. `--force` (ADR 0014) is one of them, so it goes in any
/// order with the others, as the other commands' only option it comes first.
#[derive(Clone, Copy, PartialEq)]
enum ExecOption {
    Keep,
    Detached,
    Nested,
    Force,
}

/// Each of exec's options, by its flag: [`flags::expand`] has already made
/// every short form long.
const EXEC_OPTIONS: [(Flag, ExecOption); 4] = [
    (KEEP, ExecOption::Keep),
    (DETACHED, ExecOption::Detached),
    (NESTED, ExecOption::Nested),
    (FORCE, ExecOption::Force),
];

impl ExecOption {
    fn of(arg: &OsString) -> Option<Self> {
        EXEC_OPTIONS
            .iter()
            .find(|(flag, _)| arg == flag.long)
            .map(|(_, option)| *option)
    }
}

/// exec's leading options, in any order, each at most once: a repeated
/// option is the command. Any other flag before the command is a usage
/// error; `--` ends the options, so a command can still start with `-`.
fn exec_options(
    args: &mut Peekable<vec::IntoIter<OsString>>,
) -> Result<Vec<ExecOption>, UsageError> {
    let mut options = Vec::new();
    while let Some(arg) = args.peek() {
        match ExecOption::of(arg) {
            Some(option) if !options.contains(&option) => options.push(option),
            None if is_flag(arg) => return Err(UsageError),
            _ => break,
        }
        args.next();
    }
    Ok(options)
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
    match arguments.as_slice() {
        [] => Ok(CliArgs::List { json: false }),
        [flag] if flag == JSON.long => Ok(CliArgs::List { json: true }),
        _ => Err(UsageError),
    }
}

/// `home` takes nothing, or `release` and then optionally `--force`.
fn parse_home(arguments: Vec<OsString>) -> Result<CliArgs, UsageError> {
    match arguments.split_first() {
        None => Ok(CliArgs::Home),
        Some((action, flags)) if is_release(action) => parse_release(flags),
        Some(_) => Err(UsageError),
    }
}

/// `release`, or a prefix of it.
fn is_release(word: &OsString) -> bool {
    let word = word.to_str().unwrap_or_default();
    names::matching(word, [RELEASE.name]).is_ok()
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
