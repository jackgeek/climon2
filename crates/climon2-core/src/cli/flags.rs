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
/// `exec`'s `--name`; `-n` is its `--nested`.
pub const SESSION_NAME: Flag = Flag {
    short: 'N',
    help: "Name the session",
    ..NAME
};
pub const COLOR: Flag = Flag {
    long: "--color",
    short: 'c',
    value: Some("<color>"),
    repeatable: false,
    help: "Colour the session: black, red, green, yellow, blue, magenta, cyan or white, or bright- and one of them, such as bright-red",
};
pub const NOTE: Flag = Flag {
    long: "--note",
    short: 'm',
    value: Some("<text>"),
    repeatable: false,
    help: "Write a note about the session",
};
pub const JSON: Flag = Flag {
    long: "--json",
    short: 'j',
    value: None,
    repeatable: false,
    help: "Print JSON instead of a table",
};
/// `web status`'s and `web list`'s `--json`.
pub const WEB_JSON: Flag = Flag {
    help: "Print one line of JSON instead of text",
    ..JSON
};
pub const DEFAULTS: Flag = Flag {
    long: "--defaults",
    short: 'd',
    value: None,
    repeatable: false,
    help: "Show every setting at its default, without reading config.toml",
};
pub const CHANGED: Flag = Flag {
    long: "--changed",
    short: 'c',
    value: None,
    repeatable: false,
    help: "Show only the settings config.toml sets",
};
/// `config`'s `--json`: its view is a commented file, not a table.
pub const CONFIG_JSON: Flag = Flag {
    help: "Print JSON instead of the commented config.toml",
    ..JSON
};
pub const NAME: Flag = Flag {
    long: "--name",
    short: 'n',
    value: Some("<name>"),
    repeatable: false,
    help: "The name to remember the relay by",
};
/// `web edit`'s `--name`: the same flag as `monitor`'s, for a browser.
pub const BROWSER_NAME: Flag = Flag {
    help: "The paired browser's new name",
    ..NAME
};
/// `web edit`'s `--notifications`: its one value turns them off. Only the
/// browser itself turns them on.
pub const NOTIFICATIONS: Flag = Flag {
    long: "--notifications",
    short: 'N',
    value: Some("off"),
    repeatable: false,
    help: "Turn the paired browser's notifications off; only the browser itself turns them on",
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
/// `web`'s `--port`.
pub const PORT: Flag = Flag {
    long: "--port",
    short: 'p',
    value: Some("<port>"),
    repeatable: false,
    help: "Serve on this port for this run, in place of the web.port setting",
};
/// `web`'s `--address`; `monitor edit` has its own.
pub const WEB_ADDRESS: Flag = Flag {
    long: "--address",
    short: 'a',
    value: Some("<https origin>"),
    repeatable: true,
    help: "Serve at this public address for this run, in place of the web.addresses setting",
};
/// `web pair`'s `--address`: the same flag as `web`'s, taken once.
pub const PAIR_ADDRESS: Flag = Flag {
    long: "--address",
    short: 'a',
    value: Some("<https origin>"),
    repeatable: false,
    help: "Pair at this public address of the web monitor, without asking which",
};
/// `web revoke`'s `--all`. Its letter is `--address`'s too: after the verb
/// `revoke` it is this flag, which the parser settles by the verb named.
pub const REVOKE_ALL: Flag = Flag {
    long: "--all",
    short: 'a',
    value: None,
    repeatable: false,
    help: "Revoke every paired browser and passkey, and disconnect every web view",
};
/// `web`'s `--transport`.
pub const TRANSPORT: Flag = Flag {
    long: "--transport",
    short: 't',
    value: Some("<name>|none"),
    repeatable: false,
    help: "Start this transport plugin, or none, for this run, in place of the web.transport setting",
};
/// `web`'s `--no-console`.
pub const NO_CONSOLE: Flag = Flag {
    long: "--no-console",
    short: 'C',
    value: None,
    repeatable: false,
    help: "Print lines in the terminal, in place of the web monitor console",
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

    /// What a usage error says when this flag is given without its value.
    pub fn missing_value(&self) -> String {
        format!("option '{}' needs a value{}", self.long, self.placeholder())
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
    let mut expansion = Expansion {
        known: flags.iter().chain(refused).copied().collect(),
        refused,
        reach,
        expanded: Vec::new(),
        seen: Vec::new(),
    };
    let mut rest = arguments.into_iter();
    while let Some(arg) = rest.next() {
        if expansion.take(arg, &mut rest)? == Step::End {
            break;
        }
    }
    expansion.expanded.extend(rest);
    Ok(expansion.expanded)
}

/// Whether [`expand`] reads on after an argument, or leaves the rest as it
/// is.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Next,
    End,
}

/// [`expand`] part way: the flags it knows and refuses, how far they reach,
/// what it has written and the flags it has seen.
struct Expansion<'a> {
    known: Vec<Flag>,
    refused: &'a [Flag],
    reach: Reach,
    expanded: Vec<OsString>,
    seen: Vec<Flag>,
}

impl Expansion<'_> {
    /// Writes `arg`, taking a flag's value from `rest`.
    fn take(
        &mut self,
        arg: OsString,
        rest: &mut impl Iterator<Item = OsString>,
    ) -> Result<Step, FlagError> {
        let Some(given) = self.flags_of(&arg)? else {
            return Ok(self.word(arg));
        };
        if self.ends_at(&given) {
            return Ok(self.repeated(arg));
        }
        for (position, flag) in given.iter().enumerate() {
            let last = position + 1 == given.len();
            self.flag(*flag, last, rest)?;
        }
        self.seen.extend(given);
        Ok(Step::Next)
    }

    /// The flags `arg` writes, none when it is a word, and an error for a
    /// flag refused here.
    fn flags_of(&self, arg: &OsString) -> Result<Option<Vec<Flag>>, FlagError> {
        let written = self.leniently(written_flags(&self.known, arg))?;
        let refused = written
            .iter()
            .flatten()
            .find(|flag| self.refused.contains(flag));
        match refused {
            Some(flag) => Err(FlagError::Unknown(written_as(flag, arg))),
            None => Ok(written),
        }
    }

    /// Before an operand, what is not wholly known flags is the operand: a
    /// word, not an error.
    fn leniently(
        &self,
        written: Result<Option<Vec<Flag>>, FlagError>,
    ) -> Result<Option<Vec<Flag>>, FlagError> {
        match written {
            Err(_) if self.reach == Reach::BeforeOperand => Ok(None),
            written => written,
        }
    }

    /// Writes the word `arg`; `--` ends the flags, and so does any word
    /// unless flags reach anywhere.
    fn word(&mut self, arg: OsString) -> Step {
        let ends = arg == "--" || self.reach != Reach::Anywhere;
        self.expanded.push(arg);
        if ends { Step::End } else { Step::Next }
    }

    /// Whether `given` repeats a flag where flags come first, which ends
    /// them.
    fn ends_at(&self, given: &[Flag]) -> bool {
        self.reach != Reach::Anywhere && repeats(&self.seen, given)
    }

    /// A repeated flag is the operand, as written: for exec, its command,
    /// which `--` marks as one.
    fn repeated(&mut self, arg: OsString) -> Step {
        if self.reach == Reach::Leading {
            self.expanded.push("--".into());
        }
        self.expanded.push(arg);
        Step::End
    }

    /// Writes `flag` long, and its value from `rest` when it takes one; only
    /// the `last` flag of a cluster can.
    fn flag(
        &mut self,
        flag: Flag,
        last: bool,
        rest: &mut impl Iterator<Item = OsString>,
    ) -> Result<(), FlagError> {
        self.expanded.push(flag.long.into());
        if flag.value.is_some() {
            let value = rest.next().filter(|_| last);
            self.expanded
                .push(value.ok_or(FlagError::MissingValue(flag))?);
        }
        Ok(())
    }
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
    if !is_flag_word(arg) {
        return Ok(None);
    }
    let text = arg
        .to_str()
        .ok_or_else(|| FlagError::Unknown(arg.to_string_lossy().into_owned()))?;
    match text.strip_prefix("--") {
        Some(_) => long_flag(flags, text),
        None => short_flags(flags, &text[1..]),
    }
    .map(Some)
}

/// A `-` and at least one character more, other than `--`.
fn is_flag_word(arg: &OsString) -> bool {
    let bytes = arg.as_encoded_bytes();
    bytes.len() > 1 && bytes[0] == b'-' && arg != "--"
}

/// The flag `--long` writes.
fn long_flag(flags: &[Flag], text: &str) -> Result<Vec<Flag>, FlagError> {
    let flag = flags.iter().find(|flag| flag.long == text);
    flag.map(|flag| vec![*flag])
        .ok_or_else(|| FlagError::Unknown(text.to_owned()))
}

/// The flags each letter of a cluster such as `kd` writes.
fn short_flags(flags: &[Flag], letters: &str) -> Result<Vec<Flag>, FlagError> {
    letters
        .chars()
        .map(|short| {
            let flag = flags.iter().find(|flag| flag.short == short);
            flag.copied()
                .ok_or_else(|| FlagError::Unknown(format!("-{short}")))
        })
        .collect()
}
