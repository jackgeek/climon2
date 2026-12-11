//! What the CLI shows a person: `--help`, for every command or one, and the
//! short hint a usage error prints. Both are drawn from the command table
//! and the flags, so they never disagree with what the parser takes.
use super::{
    Subcommand, Syntax,
    flags::{self, Flag, FlagError},
    subcommand, subcommands,
};
use crate::failure::{Failure, Hint};
use std::fmt::{self, Write};

/// A usage error: what was wrong, and with which command, if one was named.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Usage {
    command: Option<&'static str>,
    pub problem: Problem,
}

/// What was wrong with the arguments.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Problem {
    NoCommand,
    UnknownCommand(String),
    /// A prefix of more than one command's name: the word, and the names.
    AmbiguousCommand(String, Vec<&'static str>),
    /// A flag the command does not take, as written.
    UnknownFlag(String),
    /// A flag that takes a value, given without one.
    MissingValue(Flag),
    /// Flags the command takes, but not in a form it accepts.
    Wrong,
}

impl From<FlagError> for Problem {
    fn from(error: FlagError) -> Self {
        match error {
            FlagError::Unknown(flag) => Self::UnknownFlag(flag),
            FlagError::MissingValue(flag) => Self::MissingValue(flag),
        }
    }
}

impl Usage {
    pub(super) fn new(command: Option<&'static Subcommand>, problem: Problem) -> Self {
        Self {
            command: command.map(|command| command.syntax.name),
            problem,
        }
    }

    /// `word`, a prefix of each of `names`.
    pub fn ambiguous(word: &str, names: Vec<&'static str>) -> Self {
        Self {
            command: None,
            problem: Problem::AmbiguousCommand(word.to_owned(), names),
        }
    }

    pub fn exit_code(&self) -> u32 {
        crate::exit::USAGE_ERROR
    }

    /// Wrong arguments for the command named `command`: what a sibling
    /// executable, handed a command's arguments, reports.
    pub fn wrong(command: &str) -> Self {
        Self::new(subcommand(command), Problem::Wrong)
    }

    /// The command named, if one was.
    pub fn command(&self) -> Option<&'static str> {
        self.command
    }
}

impl fmt::Display for Usage {
    /// The problem, on one line.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let r#for = self
            .command
            .map(|name| format!(" for '{name}'"))
            .unwrap_or_default();
        match &self.problem {
            Problem::NoCommand => write!(formatter, "no command given"),
            Problem::UnknownCommand(name) => write!(formatter, "unknown command '{name}'"),
            Problem::AmbiguousCommand(word, names) => write!(
                formatter,
                "ambiguous command '{word}': could be {}",
                names.join(", ")
            ),
            Problem::UnknownFlag(flag) => write!(formatter, "unknown option '{flag}'{for}"),
            Problem::MissingValue(flag) => write!(
                formatter,
                "option '{}' needs a value {}",
                flag.long,
                flag.value.unwrap_or_default()
            ),
            Problem::Wrong => write!(formatter, "wrong arguments{for}"),
        }
    }
}

impl Usage {
    /// The usage of the command the problem concerns, and where to read
    /// more: lines drawn from the command table alone.
    pub fn hint(&self) -> Hint {
        let command = self.command.and_then(subcommand);
        let topic = self
            .command
            .map(|name| format!("{name} "))
            .unwrap_or_default();
        Hint::new(format!(
            "{}\nRun 'c2 {topic}--help' for more.",
            usage_line(command)
        ))
    }
}

impl std::error::Error for Usage {}

/// A usage error fails with its code: the problem on one line, then the hint.
impl From<Usage> for Failure {
    fn from(usage: Usage) -> Self {
        Failure::new(usage.exit_code(), &usage).hinted(usage.hint())
    }
}

/// `usage: c2 …` for `command`, or for any command.
fn usage_line(command: Option<&Subcommand>) -> String {
    match command {
        Some(command) => {
            let synopsis = command.syntax.synopsis();
            let gap = if synopsis.is_empty() { "" } else { " " };
            format!("usage: c2 {}{gap}{synopsis}", command.syntax.name)
        }
        None => "usage: c2 <command> [options]".to_owned(),
    }
}

/// `--help`'s text: every command's, or the one `command` names.
pub fn help(command: Option<&str>) -> String {
    match command.and_then(subcommand) {
        Some(command) => command_help(command),
        None => overview(),
    }
}

fn overview() -> String {
    let mut text = usage_line(None) + "\n\nCommands:\n";
    let commands: Vec<_> = subcommands()
        .iter()
        .map(|command| &command.syntax)
        .collect();
    entries(&mut text, &commands);
    text += "\nOptions:\n";
    options(&mut text, &[flags::HELP, flags::VERSION]);
    text + "\nRun 'c2 -h <command>' for a command's options."
}

fn command_help(command: &Subcommand) -> String {
    let syntax = &command.syntax;
    let mut text = usage_line(Some(command));
    write!(text, "\n\n{}.", syntax.summary).unwrap();
    write!(text, " Shortcut: c2 {}", super::names::letter(syntax.name)).unwrap();
    text += "\n";
    let verbs = command.verbs();
    if !verbs.is_empty() {
        text += "\nVerbs:\n";
        entries(&mut text, &verbs);
    }
    text += "\nOptions:\n";
    options(&mut text, &command.options());
    text.trim_end().to_owned()
}

/// One entry per command or verb: its names and what it does, then how it
/// is written.
fn entries(text: &mut String, syntaxes: &[&Syntax]) {
    let width = column(syntaxes.iter().map(|syntax| syntax.names()));
    for syntax in syntaxes {
        writeln!(text, "  {:width$}  {}", syntax.names(), syntax.summary).unwrap();
        let synopsis = syntax.synopsis();
        if !synopsis.is_empty() {
            writeln!(text, "  {:width$}  {synopsis}", "").unwrap();
        }
    }
}

/// One line per flag: both its forms, and what it does.
fn options(text: &mut String, flags: &[Flag]) {
    let width = column(flags.iter().map(Flag::both));
    for flag in flags {
        writeln!(text, "  {:width$}  {}", flag.both(), flag.description()).unwrap();
    }
}

fn column(cells: impl Iterator<Item = String>) -> usize {
    cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
}
