//! How a climon2 executable fails: the exit status its thin main returns and
//! the one-line diagnostic it prints, naming the logs that recorded the failure,
//! and the lines of help climon2 itself wrote, if any, after it.
use crate::exit::CLIMON2_ERROR;
use std::{
    fmt, io,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Failure {
    pub code: u32,
    pub message: String,
    pub logs: Option<PathBuf>,
    /// Lines climon2 wrote itself, such as a usage hint: printed as they are,
    /// unlike the message, which may hold what a user typed.
    pub hint: Option<Hint>,
}

impl Failure {
    pub fn new(code: u32, message: impl fmt::Display) -> Self {
        Self {
            code,
            message: message.to_string(),
            logs: None,
            hint: None,
        }
    }

    /// Adds `hint`, lines of climon2's own, after the diagnostic.
    pub fn hinted(mut self, hint: Hint) -> Self {
        self.hint = Some(hint);
        self
    }

    /// Names the logs that recorded the failure; the first logs named keep it.
    pub fn logged(mut self, path: &Path) -> Self {
        if self.logs.is_none() {
            self.logs = Some(path.to_owned());
        }
        self
    }
}

/// Lines of help only climon2 writes, never holding what a user typed: so
/// they print as they are, line breaks and all.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hint(String);

impl Hint {
    pub(crate) fn new(text: String) -> Self {
        Self(text)
    }
}

/// An I/O failure ends with the climon2 error code.
impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::new(CLIMON2_ERROR, error)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}", one_line(&self.message))?;
        self.write_logs(out)?;
        self.write_hint(out)
    }
}

impl Failure {
    /// ` (logs: …)`, when logs recorded the failure.
    fn write_logs(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.logs {
            Some(logs) => write!(out, " (logs: {})", one_line(&logs.to_string_lossy())),
            None => Ok(()),
        }
    }

    /// The hint on the lines after, as climon2 wrote it.
    fn write_hint(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.hint {
            Some(Hint(hint)) => write!(out, "\n{hint}"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for Failure {}

fn one_line(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                character.escape_default().to_string()
            } else {
                character.to_string()
            }
        })
        .collect()
}
