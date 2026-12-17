//! `c2 config set` and `c2 config unset` (#1058; resolution #1037): one
//! change to one setting of a `config.toml`, as a pure function from the
//! file's text to its new text or a refusal. The caller reads the file and
//! writes what comes back.
//!
//! The setting is found by the byte spans of the read-only `toml_edit`
//! document and the source text itself is changed there, so every other
//! byte stays: comments, order, CRLF endings, a byte order mark, a missing
//! final newline. An edited document is never printed (#965). The new text
//! is parsed again before it is returned: the setting must hold the value
//! asked for, or be gone, and every other value must be as it was.
//!
//! A change that would turn a file every command accepts into one some
//! command refuses is refused. A file already refused is changed when the
//! value is right on its own, so `set` can repair it.
//!
//! A setting the file does not set gets a line of its own (#1059), in its
//! table or under a new header, and with no file the text of a new one is
//! returned. A table the file writes with dotted keys or inline is not
//! added to.
//!
//! [`put`] and [`remove`] make the same edits to any other TOML file climon2
//! saves, as the monitor's preferences file (#974) and its saved key
//! bindings file (#975) are, with none of `config.toml`'s checks.
mod add;
mod splice;
mod target;

pub use super::view::Held;
use super::{Fitted, document, view::check};
use add::Line;
use splice::Place;
use target::Target;
use toml::{Table, Value};

/// What to do to one setting.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    /// Give it this value, written as the command line takes it.
    Set(String),
    /// Remove it, so its default applies.
    Unset,
}

/// One `c2 config set` or `c2 config unset`.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// Where `config.toml` is, as the messages name it.
    pub file: &'a str,
    /// The setting's full path.
    pub path: &'a str,
    pub change: &'a Change,
    /// The monitor's terminal model check, which only the monitor library
    /// can make.
    pub held: Held,
}

/// What a change that was not refused does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Outcome {
    /// The file's new text, or `None` when nothing is to be written.
    pub text: Option<String>,
    /// What to tell the user, a line each.
    pub lines: Vec<String>,
}

const REMINDER: &str = "Programs already running keep the value they started with.";

/// What `request` does to the file `text` (`None` when there is none), or
/// why it is refused. A refusal writes nothing. With no file, the text
/// that comes back is that of a new one.
pub fn apply(request: &Request<'_>, text: Option<&[u8]>) -> Result<Outcome, String> {
    let target = target::of(request.path, request.file)?;
    let wanted = wanted(request, &target)?;
    let exists = text.is_some();
    let text = text.unwrap_or_default();
    let before = document(text).map_err(|error| error.to_string())?;
    let edit = Edit {
        request,
        target: &target,
        wanted: wanted.as_ref(),
        source: std::str::from_utf8(text).unwrap_or_default(),
        exists,
    };
    edit.made(&before)
}

/// `source`, the text of a TOML file, with the value at `keys` now
/// `value`, a TOML literal, and every other byte as it was. A value the
/// file does not hold goes on a line of its own, where `c2 config set`
/// would add it. `None` when `source` is not TOML, `value` is not one
/// value, or `keys` name a table there.
pub fn put(source: &str, keys: &[&str], value: &str) -> Option<String> {
    let before: Table = source.parse().ok()?;
    let value = target::literal(value)?;
    let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
    let text = match splice::lookup(&before, &keys) {
        Some(_) => splice::locate(source, &keys)
            .map(|place| splice::replaced(source, &place, &value.to_string())),
        None => Some(Line::new(&keys, &value).added(source)),
    };
    text.filter(|text| splice::check(&before, text, &keys, Some(&value)).is_some())
}

/// `source`, the text of a TOML file, without the value at `keys`: its
/// lines are removed with any comment on them, as `c2 config unset` does,
/// and every other byte stays. A value the file does not hold changes
/// nothing. `None` when `source` is not TOML, or `keys` name a table there
/// or a value inside an inline table.
pub fn remove(source: &str, keys: &[&str]) -> Option<String> {
    let before: Table = source.parse().ok()?;
    let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
    if splice::lookup(&before, &keys).is_none() {
        return Some(source.to_owned());
    }
    let place = splice::locate(source, &keys)?;
    let text = splice::removed(source, &place)?;
    splice::check(&before, &text, &keys, None).map(|()| text)
}

/// The value `request` sets, or `None` when it removes the setting.
fn wanted(request: &Request<'_>, target: &Target) -> Result<Option<Value>, String> {
    match request.change {
        Change::Set(argument) => target.value(request.path, argument).map(Some),
        Change::Unset => Ok(None),
    }
}

/// One change to a file that is TOML.
struct Edit<'a> {
    request: &'a Request<'a>,
    target: &'a Target,
    /// The value to set, or `None` to remove the setting.
    wanted: Option<&'a Value>,
    source: &'a str,
    /// Whether there is a file; without one `source` is empty.
    exists: bool,
}

impl Edit<'_> {
    /// The change to a file that holds `before`.
    fn made(&self, before: &Table) -> Result<Outcome, String> {
        match splice::lookup(before, &self.target.keys) {
            Some(old) => self.changed(before, old),
            None => self.absent(before),
        }
    }

    /// The file does not set the setting: `set` adds it, and `unset`
    /// says so.
    fn absent(&self, before: &Table) -> Result<Outcome, String> {
        match self.wanted {
            Some(value) => self.added(before, &Line::new(&self.target.keys, value)),
            None => self.missing(),
        }
    }

    /// The file with `line` added, or a new file holding it, checked. A
    /// header that names a table the file writes another way fails the
    /// check.
    fn added(&self, before: &Table, line: &Line<'_>) -> Result<Outcome, String> {
        let text = match self.exists {
            true => line.added(self.source),
            false => line.alone(),
        };
        let file = self.request.file;
        let by_hand = || {
            let table = line.table();
            format!(
                "{file} does not write {table} under a [{table}] header of its own (it uses \
                 dotted keys or an inline table), so `c2 config set` cannot add to it. Add \
                 `{}` to that table by hand.",
                line.text()
            )
        };
        splice::check(before, &text, &self.target.keys, self.wanted).ok_or_else(by_hand)?;
        self.judged(text, None)
    }

    fn missing(&self) -> Result<Outcome, String> {
        let Request { file, path, .. } = self.request;
        let fitted = read(self.source.as_bytes(), self.request.held).fitted;
        let fitted: Vec<&Fitted> = fitted.iter().filter(|f| f.path == **path).collect();
        let mut lines = vec![format!("{file} does not set {path}{}", self.tail(&fitted))];
        lines.extend(fitted.into_iter().map(now));
        Ok(Outcome { text: None, lines })
    }

    /// The file sets the setting to `old`: the new text, checked, unless
    /// it already holds the value asked for.
    fn changed(&self, before: &Table, old: &Value) -> Result<Outcome, String> {
        let Request { file, path, .. } = self.request;
        if self.wanted == Some(old) {
            let line = format!("{path} is already {old} in {file}; nothing written.");
            return Ok(Outcome {
                text: None,
                lines: vec![line],
            });
        }
        let place = splice::locate(self.source, &self.target.keys).ok_or_else(|| {
            format!(
                "{path} is written as a table of its own in {file}, so `c2 config` cannot \
                 change it. Edit the file by hand."
            )
        })?;
        let text = self.spliced(&place, old)?;
        let more = format!(
            "changing {path} would change more of {file} than that, so nothing was \
             written. Edit the file by hand."
        );
        splice::check(before, &text, &self.target.keys, self.wanted).ok_or(more)?;
        self.judged(text, Some(old))
    }

    /// The source with the value at `place` replaced, or its line removed.
    fn spliced(&self, place: &Place, old: &Value) -> Result<String, String> {
        let Request { file, path, .. } = self.request;
        match self.wanted {
            Some(value) => Ok(splice::replaced(self.source, place, &value.to_string())),
            None => splice::removed(self.source, place).ok_or_else(|| {
                let key = self.target.keys.last().map_or("", String::as_str);
                format!(
                    "{path} is inside an inline table in {file}, so `c2 config unset` cannot \
                     remove it. Remove `{key} = {old}` from that table by hand."
                )
            }),
        }
    }

    /// The outcome of writing `text`, unless the change must be refused:
    /// a file every read accepted would be refused by one, or a file
    /// already refused would be given a value wrong on its own.
    fn judged(&self, text: String, old: Option<&Value>) -> Result<Outcome, String> {
        let held = self.request.held;
        let before = read(self.source.as_bytes(), held);
        let after = read(text.as_bytes(), held);
        if let Some(error) = self.refusal(&before, &after) {
            return Err(self.refused(&error));
        }
        let was = self.was(old, &before);
        let mut lines = vec![self.headline(&was, &after), REMINDER.to_owned()];
        lines.extend(moved(self.request.path, &before, &after));
        let file = self.request.file;
        let wrong = after.errors.iter();
        lines.extend(wrong.map(|error| format!("Still wrong in {file}: {error}")));
        Ok(Outcome {
            text: Some(text),
            lines,
        })
    }

    /// Why the change is not written, if it is not.
    fn refusal(&self, before: &Reads, after: &Reads) -> Option<String> {
        let first = after.errors.first()?;
        if before.errors.is_empty() {
            return Some(first.clone());
        }
        let alone = splice::only(&self.target.keys, self.wanted?);
        let alone = read(alone.as_bytes(), self.request.held);
        alone.errors.into_iter().next()
    }

    fn refused(&self, error: &str) -> String {
        let path = self.request.path;
        match self.wanted {
            Some(value) => format!("{path} cannot be {value}: {error}"),
            None => format!("{path} cannot be removed: {error}"),
        }
    }

    /// The line that says what changed.
    fn headline(&self, was: &str, after: &Reads) -> String {
        let Request { file, path, .. } = self.request;
        match self.wanted {
            Some(value) => format!("{path} = {value} in {file} (was {was})"),
            None => {
                let fitted: Vec<&Fitted> =
                    after.fitted.iter().filter(|f| f.path == **path).collect();
                format!("{path} removed from {file}{}", self.tail(&fitted))
            }
        }
    }

    /// What the setting held before the change: the value `old` the file
    /// set, or else what applied, by the reads of the file as it was.
    fn was(&self, old: Option<&Value>, before: &Reads) -> String {
        let path = self.request.path;
        let fitted = before.fitted.iter().find(|fitted| fitted.path == path);
        match (old, fitted) {
            (Some(old), _) => old.to_string(),
            (None, Some(Fitted { value, fits, .. })) => {
                format!("in use at {value}, to fit {fits}")
            }
            (None, None) => self.target.unset.clone(),
        }
    }

    /// How a sentence about the setting being unset ends: with what
    /// applies instead, unless a line about `fitted`, the value it gave
    /// way to, follows.
    fn tail(&self, fitted: &[&Fitted]) -> &str {
        if fitted.is_empty() {
            &self.target.tail
        } else {
            "."
        }
    }
}

/// What the four reads make of a file: `exec`, `attach`, the monitor with
/// its terminal model check, and the relay. A file is valid when all four
/// accept it.
struct Reads {
    /// Each limit the file leaves unset that gave way, in every read that
    /// accepts the file.
    fitted: Vec<Fitted>,
    /// Each different refusal, without `config.toml is invalid: `, in the
    /// order of the reads; none when the file is valid.
    errors: Vec<String>,
}

/// How the loader starts every refusal of a file that is TOML.
const INVALID: &str = "config.toml is invalid: ";

/// `text` through the four reads, the ones `c2 config` checks a file by.
fn read(text: &[u8], held: Held) -> Reads {
    let check::Reads { fitted, refusal } = check::reads(text, held);
    let errors = refusal.map(|refusal| refusal.errors).unwrap_or_default();
    let detail = |error: &String| error.strip_prefix(INVALID).unwrap_or(error).to_owned();
    Reads {
        fitted,
        errors: errors.iter().map(detail).collect(),
    }
}

/// A line for each limit the file leaves unset that the change moved:
/// the value now in use, or that it is back at its default. A limit that
/// was itself set to a value says so in the headline.
fn moved(path: &str, before: &Reads, after: &Reads) -> Vec<String> {
    let now_fitted = after.fitted.iter().filter(|f| !before.fitted.contains(f));
    let back = before
        .fitted
        .iter()
        .filter(|was| was.path != path && !after.fitted.iter().any(|f| f.path == was.path));
    let back = back.map(|was| format!("{} is back at its default.", was.path));
    now_fitted.map(now).chain(back).collect()
}

fn now(fitted: &Fitted) -> String {
    let Fitted { path, value, fits } = fitted;
    format!("{path} is in use at {value}, to fit {fits}.")
}
