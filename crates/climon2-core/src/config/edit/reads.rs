//! The four reads of a `config.toml`: `exec`, `attach`, the monitor with
//! its terminal model check, and the relay, each by the real loader. A
//! file is valid when all four accept it.
//!
//! `c2 config` marking mistakes (#1056) needs the same reads: whichever of
//! the two lands second folds them into one.
use crate::config::{AttachConfig, ConfigError, ExecConfig, Fitted, MonitorConfig, RelayConfig};

/// The monitor's terminal model check: the snapshot with its limits
/// holding one session's terminal model, or why they cannot.
pub type Held = fn(MonitorConfig) -> Result<MonitorConfig, ConfigError>;

/// What the four reads make of a file.
#[derive(Debug, Default)]
pub(super) struct Reads {
    /// Each limit the file leaves unset that gave way, in every read that
    /// accepts the file.
    pub(super) fitted: Vec<Fitted>,
    /// Each different refusal, without `config.toml is invalid: `, in the
    /// order of the reads; none when the file is valid.
    pub(super) errors: Vec<String>,
}

/// `text` through every read.
pub(super) fn read(text: &[u8], held: Held) -> Reads {
    let monitor = MonitorConfig::parse(text).and_then(held);
    let results = [
        ExecConfig::parse(text).map(|_| Vec::new()),
        AttachConfig::parse(text).map(|_| Vec::new()),
        monitor.map(|config| config.settings().limits.fitted()),
        RelayConfig::parse(text).map(|config| config.limits.fitted()),
    ];
    let mut reads = Reads::default();
    for result in results {
        match result {
            Ok(fitted) => reads.fitted.extend(fitted),
            Err(error) => reads.refuse(&error),
        }
    }
    reads
}

impl Reads {
    fn refuse(&mut self, error: &ConfigError) {
        let error = error.to_string();
        let detail = error.strip_prefix(INVALID).unwrap_or(&error);
        if !self.errors.iter().any(|known| known == detail) {
            self.errors.push(detail.to_owned());
        }
    }
}

/// How the loader starts every refusal of a file that is TOML.
const INVALID: &str = "config.toml is invalid: ";
