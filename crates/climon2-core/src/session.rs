//! Session environment is a pure projection of exact inherited OS strings.
use crate::{
    SessionId,
    enclosing::{
        DEPTH_VARIABLE, Enclosing, ID_VARIABLE, INHERITED_DEPTH_VARIABLE, TERMINAL_VARIABLE,
        inherited_depth,
    },
    exit::{INTERRUPTED, TERMINAL_GONE},
    lifetime::Start,
};
use std::{
    ffi::{OsStr, OsString},
    fmt, io,
    num::NonZeroU32,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DepthOverflow;

impl fmt::Display for DepthOverflow {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("session depth exceeds u32")
    }
}

impl std::error::Error for DepthOverflow {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionEnvironment {
    pub values: Vec<(OsString, OsString)>,
    pub depth: NonZeroU32,
    /// Stderr text without a trailing newline; absent at top level.
    pub nested_warning: Option<String>,
}

impl SessionEnvironment {
    /// The environment of session `id`'s command, started inside `enclosing`.
    /// The session variables and the command's terminal identity
    /// (`TERM=xterm-256color`, `COLORTERM=truecolor`) replace any inherited
    /// value; the enclosing session's terminal, the client startup envelope
    /// and another session's starting annotations are dropped, and everything
    /// else passes through exactly. The daemon adds the new session's own
    /// terminal.
    pub fn for_session(
        id: &SessionId,
        inherited: &[(OsString, OsString)],
        enclosing: Option<&Enclosing>,
    ) -> Result<Self, DepthOverflow> {
        let depth = NonZeroU32::MIN
            .checked_add(enclosing.map_or(0, |session| session.depth.get()))
            .ok_or(DepthOverflow)?;
        let nested_warning = enclosing.map(nested_warning);
        let handed_down = inherited_depth(inherited).saturating_add(1);
        let mut values: Vec<_> = inherited
            .iter()
            .filter(|(key, _)| !is_replaced_key(key))
            .cloned()
            .collect();
        values.push((ID_VARIABLE.into(), id.as_str().into()));
        values.push((DEPTH_VARIABLE.into(), depth.to_string().into()));
        values.push((
            INHERITED_DEPTH_VARIABLE.into(),
            handed_down.to_string().into(),
        ));
        values.extend(
            TERMINAL_IDENTITY
                .iter()
                .map(|(name, value)| ((*name).into(), (*value).into())),
        );
        Ok(Self {
            values,
            depth,
            nested_warning,
        })
    }
}

impl SessionEnvironment {
    /// What `exec` shows before it starts this session: nothing at top level
    /// or for a deliberate nested start; otherwise the nesting warning, and
    /// for a session `exec` attaches to, whose client clears the screen, the
    /// prompt.
    pub fn notice(&self, start: Start, nested: NestedStart) -> Notice<'_> {
        let Some(warning) = self.nested_warning.as_deref() else {
            return Notice::Quiet;
        };
        match (nested, start.attaches()) {
            (NestedStart::Deliberate, _) => Notice::Quiet,
            (NestedStart::Warned, false) => Notice::Warn(warning),
            (NestedStart::Warned, true) => Notice::Ask(warning),
        }
    }
}

/// How `exec` starts a session nested in another: warned by default, or
/// deliberately, with `--nested`, which neither warns nor waits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NestedStart {
    Warned,
    Deliberate,
}

/// What `exec` shows before it starts a session.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Notice<'a> {
    /// Nothing.
    Quiet,
    /// The warning, on stderr, then the session starts.
    Warn(&'a str),
    /// The warning and [`PROMPT`], on the terminal (stdout); the session
    /// starts only on Enter.
    Ask(&'a str),
}

/// The line under the nesting warning while `exec` waits for a key.
pub const PROMPT: &str = "Press Enter to start it, or Ctrl+C to cancel.";

/// What the terminal gives a waiting [`PROMPT`] next.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    /// One byte typed; the bytes after it stay unread.
    Key(u8),
    /// The terminal went away.
    Gone,
    /// A signal or console event that ends the process arrived: the status
    /// to exit with.
    Ended(u32),
}

/// What answered [`PROMPT`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Answer {
    /// Enter: the session starts.
    Start,
    /// Ctrl+C: nothing starts.
    Cancel,
    /// The terminal went away before either.
    Gone,
    /// The process was told to end, with this status.
    Ended(u32),
}

impl Answer {
    /// Takes input until Enter or Ctrl+C, ignoring any other key, or until
    /// the terminal goes away or the process is told to end. An interrupted
    /// read is tried again; input after the answer is never taken.
    pub fn read(mut next: impl FnMut() -> io::Result<Input>) -> io::Result<Self> {
        loop {
            if let Some(answer) = retried(next())?.and_then(Self::of_input) {
                return Ok(answer);
            }
        }
    }

    /// An ending recorded by the time the prompt is done wins over any
    /// answer, Enter included: the process was told to end.
    pub fn or_ended(self, ended: Option<u32>) -> Self {
        ended.map_or(self, Self::Ended)
    }

    fn of_input(input: Input) -> Option<Self> {
        match input {
            Input::Key(key) => Self::of_key(key),
            Input::Gone => Some(Self::Gone),
            Input::Ended(status) => Some(Self::Ended(status)),
        }
    }

    fn of_key(key: u8) -> Option<Self> {
        match key {
            b'\r' | b'\n' => Some(Self::Start),
            0x03 => Some(Self::Cancel),
            _ => None,
        }
    }

    /// `exec`'s exit status when nothing starts: 130 as for Ctrl+C in a
    /// client, 129 as for a client's terminal that went away, or the status
    /// the ending gave.
    pub fn status(self) -> Option<u32> {
        match self {
            Self::Start => None,
            Self::Cancel => Some(INTERRUPTED),
            Self::Gone => Some(TERMINAL_GONE),
            Self::Ended(status) => Some(status),
        }
    }
}

/// No input from an interrupted read.
fn retried(input: io::Result<Input>) -> io::Result<Option<Input>> {
    match input {
        Err(error) if error.kind() == io::ErrorKind::Interrupted => Ok(None),
        other => other.map(Some),
    }
}

/// The terminal identity every session's command sees.
pub const TERMINAL_IDENTITY: [(&str, &str); 2] =
    [("TERM", "xterm-256color"), ("COLORTERM", "truecolor")];

const REPLACED_KEYS: [&str; 8] = [
    ID_VARIABLE,
    DEPTH_VARIABLE,
    TERMINAL_VARIABLE,
    INHERITED_DEPTH_VARIABLE,
    "TERM",
    "COLORTERM",
    crate::startup_envelope::ENVIRONMENT_VARIABLE,
    crate::wire::STARTUP_VARIABLE,
];

fn is_replaced_key(key: &OsStr) -> bool {
    REPLACED_KEYS.iter().any(|replaced| key == *replaced)
}

/// The nesting warning, without a trailing newline: what `exec` shows before
/// a start inside `enclosing`.
fn nested_warning(enclosing: &Enclosing) -> String {
    format!(
        "Starting climon2 session nested for the {} time",
        ordinal(enclosing.depth.get())
    )
}

/// Which session a process is within, by depth, without a trailing newline:
/// what bare `c2` shows beside its usage error.
pub fn within_session(enclosing: &Enclosing) -> String {
    format!("Within {} climon2 session", ordinal(enclosing.depth.get()))
}

const ORDINAL_SUFFIXES: [&str; 10] = ["th", "st", "nd", "rd", "th", "th", "th", "th", "th", "th"];

pub fn ordinal(value: u32) -> String {
    let suffix = if (11..=13).contains(&(value % 100)) {
        "th"
    } else {
        ORDINAL_SUFFIXES[(value % 10) as usize]
    };
    format!("{value}{suffix}")
}
