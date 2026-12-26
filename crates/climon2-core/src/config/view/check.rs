//! The five reads of a `config.toml` (#1056): `exec`, `attach`, the monitor
//! with its terminal model check, the relay, and the web monitor with the
//! same check (#1323), each with the real loader. The whole file through
//! all five finds the first error across settings;
//! each setting the file sets, alone through them, finds whether it is
//! wrong on its own.
use super::Held;
use crate::config::{
    AttachConfig, ConfigError, ExecConfig, Fitted, MonitorConfig, RelayConfig, web::WebConfig,
};
use toml::{Table, Value};

/// One command's read of a file: the limits it fitted, or its refusal.
type Read = fn(&[u8], Held) -> Result<Vec<Fitted>, ConfigError>;

/// Every read, named by the command that makes it, in the order the
/// refusing commands are named.
const READS: [(&str, Read); 5] = [
    ("exec", exec),
    ("attach", attach),
    ("monitor", monitor),
    ("relay", relay),
    ("web", web),
];

fn exec(text: &[u8], _: Held) -> Result<Vec<Fitted>, ConfigError> {
    ExecConfig::parse(text).map(|_| Vec::new())
}

fn attach(text: &[u8], _: Held) -> Result<Vec<Fitted>, ConfigError> {
    AttachConfig::parse(text).map(|_| Vec::new())
}

fn monitor(text: &[u8], held: Held) -> Result<Vec<Fitted>, ConfigError> {
    let config = MonitorConfig::parse(text).and_then(held)?;
    Ok(config.settings().limits.fitted())
}

fn relay(text: &[u8], _: Held) -> Result<Vec<Fitted>, ConfigError> {
    RelayConfig::parse(text).map(|config| config.limits.fitted())
}

/// The limits that gave way are those of the monitor's read, but for a
/// total that only a web view's own memory raises.
fn web(text: &[u8], held: Held) -> Result<Vec<Fitted>, ConfigError> {
    let config = WebConfig::parse(text).and_then(|config| config.admitted(held))?;
    Ok(config.monitor().settings().limits.fitted())
}

/// What the reads make of a whole file.
#[derive(Debug, Default)]
pub(in crate::config) struct Reads {
    /// Each limit the file leaves unset that gave way, in every read that
    /// accepts the file. One that two reads moved is as the first has it.
    pub(in crate::config) fitted: Vec<Fitted>,
    pub(in crate::config) refusal: Option<Refusal>,
}

impl Reads {
    fn fits(&mut self, limit: Fitted) {
        if !self.fitted.iter().any(|known| known.path == limit.path) {
            self.fitted.push(limit);
        }
    }
}

/// Why some reads refuse a file.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct Refusal {
    /// Each different error, in the order of the reads.
    pub errors: Vec<String>,
    /// The commands whose reads refuse it, in that order.
    pub commands: Vec<&'static str>,
}

/// `text` through every read. `c2 config set` and `unset` judge a change
/// by it too (#1058).
pub(in crate::config) fn reads(text: &[u8], held: Held) -> Reads {
    let mut reads = Reads::default();
    for (command, read) in READS {
        match read(text, held) {
            Ok(fitted) => fitted.into_iter().for_each(|limit| reads.fits(limit)),
            Err(error) => {
                let refusal = reads.refusal.get_or_insert_default();
                let error = error.to_string();
                if !refusal.errors.contains(&error) {
                    refusal.errors.push(error);
                }
                refusal.commands.push(command);
            }
        }
    }
    reads
}

/// Why the setting at `path` set to `value` is wrong on its own: the
/// first refusal of a file that sets only it, without the setting's path.
pub(super) fn alone(path: &str, value: &Value, held: Held) -> Option<String> {
    let text = only(path, value);
    READS
        .iter()
        .find_map(|(_, read)| read(text.as_bytes(), held).err())
        .map(|error| reason(path, &error))
}

/// A file that sets only `path` to `value`.
fn only(path: &str, value: &Value) -> String {
    let mut keys = path.rsplit('.').map(str::to_owned);
    let last = keys.next().unwrap_or_default();
    let innermost = Table::from_iter([(last, value.clone())]);
    let file = keys.fold(innermost, |table, key| {
        Table::from_iter([(key, Value::Table(table))])
    });
    file.to_string()
}

/// `error`'s detail, less the path it names first when it names `path`.
fn reason(path: &str, error: &ConfigError) -> String {
    let message = error.to_string();
    let detail = message
        .strip_prefix("config.toml is invalid: ")
        .unwrap_or(&message);
    let rest = detail.strip_prefix(path);
    let own = rest.and_then(|rest| {
        rest.strip_prefix(": ").or_else(|| {
            rest.strip_prefix(' ')
                .filter(|rest| rest.starts_with("must "))
        })
    });
    own.unwrap_or(detail).to_owned()
}
