//! Every flag the CLI takes, once: its long form, its one-letter short form,
//! the value it takes and what it does. The parser, `--help` and usage
//! hints all read flags from here, so a flag added here is parsed, shown and
//! documented alike.
use std::ffi::OsString;

/// A flag: `--long`, or `-s` for short, with a value after it when `value`
/// names one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Flag {
    pub long: &'static str,
    pub short: char,
    /// The value's placeholder, such as `<ip>:<port>`, when it takes one.
    pub value: Option<&'static str>,
    /// Whether a command takes it more than once, each time with its own
    /// value: the command's parser keeps every one.
    pub repeatable: bool,
    pub help: &'static str,
}

pub const FORCE: Flag = Flag {
    long: "--force",
    short: 'f',
    value: None,
    repeatable: false,
    help: "Use the climon2 home even if another host owns it",
};
pub const KEEP: Flag = Flag {
    long: "--keep",
    short: 'k',
    value: None,
    repeatable: false,
    help: "Keep the session after its command ends",
};
pub const DETACHED: Flag = Flag {
    long: "--detached",
    short: 'd',
    value: None,
    repeatable: false,
    help: "Start the session without attaching (implies --keep)",
};
pub const NESTED: Flag = Flag {
    long: "--nested",
    short: 'n',
    value: None,
    repeatable: false,
    help: "Start a nested session without a warning",
};
pub const JSON: Flag = Flag {
    long: "--json",
    short: 'j',
    value: None,
    repeatable: false,
    help: "Print JSON instead of a table",
};
pub const NAME: Flag = Flag {
    long: "--name",
    short: 'n',
    value: Some("<name>"),
    repeatable: false,
    help: "The name to remember the relay by",
};
pub const ADDRESS: Flag = Flag {
    long: "--address",
    short: 'a',
    value: Some("<host:port>"),
    repeatable: false,
    help: "The relay's new address",
};
pub const LISTEN: Flag = Flag {
    long: "--listen",
    short: 'l',
    value: Some("<ip>:<port>"),
    repeatable: true,
    help: "An address to listen on, such as 0.0.0.0:7222 or [::]:7222; by default the last ones used, at first 127.0.0.1:7222",
};
pub const HELP: Flag = Flag {
    long: "--help",
    short: 'h',
    value: None,
    repeatable: false,
    help: "Show help",
};
pub const VERSION: Flag = Flag {
    long: "--version",
    short: 'v',
    value: None,
    repeatable: false,
    help: "Show the version",
};

impl Flag {
    /// `-s, --long <value>`, as help lists it.
    pub fn both(&self) -> String {
        format!("-{}, {}", self.short, self.long) + &self.placeholder()
    }

    /// `[-s <value>]`, as a synopsis shows it, then `...` when it can be
    /// repeated.
    pub fn synopsis(&self) -> String {
        let more = ["", "..."][usize::from(self.repeatable)];
        format!("[-{}{}]{more}", self.short, self.placeholder())
    }

    /// What it does, as help and the commands guide say it: its help, and
    /// that it can be repeated when it can.
    pub fn description(&self) -> String {
        let more = ["", " (can be repeated)"][usize::from(self.repeatable)];
        format!("{}{more}", self.help)
    }

    fn placeholder(&self) -> String {
        self.value
            .map(|value| format!(" {value}"))
            .unwrap_or_default()
    }

    /// Whether `arg` is this flag, by either form.
    pub fn is(&self, arg: &str) -> bool {
        arg == self.long || arg.strip_prefix('-') == Some(self.short.encode_utf8(&mut [0; 4]))
    }
}

/// Why the flags of a command's arguments are not ones it takes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FlagError {
    /// A flag the command does not take, as written.
    Unknown(String),
    /// A flag that takes a value, given last or inside a cluster.
    MissingValue(Flag),
}

/// How far flags reach in a command's arguments.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reach {
    /// Flags go anywhere among the words.
    Anywhere,
    /// Flags come first: the first word, `--` or a repeated flag ends them,
    /// and what follows is left as it is (exec's command and its arguments).
    /// A repeated flag is the first word, so `--` is put before it.
    Leading,
    /// Flags come first, and anything that is not wholly flags it takes is
    /// the operand, even when it starts with `-` (a selector such as `-AB-`).
    BeforeOperand,
}

/// `arguments` with each flag in its long form: a short form such as `-l`
/// and each letter of a cluster such as `-kd` becomes its long form, and a
/// flag's value is kept as it is after it. `--` and what follows it are left
/// as they are. A flag not in `flags` is an error, and so is one in
/// `refused`: a flag known, but not taken here, never an operand.
pub fn expand(
    flags: &[Flag],
    refused: &[Flag],
    reach: Reach,
    arguments: Vec<OsString>,
) -> Result<Vec<OsString>, FlagError> {
    let known: Vec<Flag> = flags.iter().chain(refused).copied().collect();
    let mut expanded = Vec::new();
    let mut seen: Vec<Flag> = Vec::new();
    let mut rest = arguments.into_iter();
    while let Some(arg) = rest.next() {
        let written = match written_flags(&known, &arg) {
            Err(_) if reach == Reach::BeforeOperand => None,
            written => written?,
        };
        if let Some(flag) = written.iter().flatten().find(|flag| refused.contains(flag)) {
            return Err(FlagError::Unknown(written_as(flag, &arg)));
        }
        let Some(given) = written else {
            let ends = arg == "--" || reach != Reach::Anywhere;
            expanded.push(arg);
            if ends {
                break;
            }
            continue;
        };
        if reach != Reach::Anywhere && repeats(&seen, &given) {
            // A repeated flag is the operand, as written: for exec, its
            // command, which `--` marks as one.
            if reach == Reach::Leading {
                expanded.push("--".into());
            }
            expanded.push(arg);
            break;
        }
        for (position, flag) in given.iter().enumerate() {
            expanded.push(flag.long.into());
            if flag.value.is_some() {
                let last = position + 1 == given.len();
                let value = rest.next().filter(|_| last);
                expanded.push(value.ok_or(FlagError::MissingValue(*flag))?);
            }
        }
        seen.extend(given);
    }
    expanded.extend(rest);
    Ok(expanded)
}

/// `flag` as `arg` writes it: its long form, or its short one.
fn written_as(flag: &Flag, arg: &OsString) -> String {
    if *arg == flag.long {
        flag.long.to_owned()
    } else {
        format!("-{}", flag.short)
    }
}

/// Whether `given` holds a flag twice, or one already `seen`.
fn repeats(seen: &[Flag], given: &[Flag]) -> bool {
    given
        .iter()
        .enumerate()
        .any(|(index, flag)| seen.contains(flag) || given[..index].contains(flag))
}

/// The flags `arg` writes, in order, or none when it is a word: not a `-`
/// followed by at least one more character, or `--`.
fn written_flags(flags: &[Flag], arg: &OsString) -> Result<Option<Vec<Flag>>, FlagError> {
    let bytes = arg.as_encoded_bytes();
    if bytes.len() < 2 || bytes[0] != b'-' || arg == "--" {
        return Ok(None);
    }
    let unknown = || FlagError::Unknown(arg.to_string_lossy().into_owned());
    let text = arg.to_str().ok_or_else(unknown)?;
    if text.starts_with("--") {
        let flag = flags.iter().find(|flag| flag.long == text);
        return flag.map(|flag| Some(vec![*flag])).ok_or_else(unknown);
    }
    text[1..]
        .chars()
        .map(|short| {
            let flag = flags.iter().find(|flag| flag.short == short);
            flag.copied()
                .ok_or_else(|| FlagError::Unknown(format!("-{short}")))
        })
        .collect::<Result<_, _>>()
        .map(Some)
}
