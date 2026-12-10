//! Everything of a start that can refuse the monitor whatever its
//! consumer, checked in order: the climon2 home and executable home, then
//! the one configuration snapshot, whose limits must hold one session's
//! terminal model. A consumer checks its own device first.
use crate::Error;
use climon2_core::{
    SessionId, VersionName,
    config::{ConfigError, ConfigSource, MandatoryAllocation, MonitorConfig},
    layout::{ExecutableHome, ExecutableLayout, HomeLayout, VersionBinary},
    protocol::TerminalSize,
};
use climon2_platform::{home, logging::LogFile};
use climon2_vt::{Geometry, Mandatory, Model, Parser, Presentation};
use std::{io, path::Path};

/// A validated start: nothing has touched a consumer's device yet.
pub struct Startup {
    pub log: LogFile,
    pub version: VersionName,
    /// The canonical climon2 home, whose sessions the monitor discovers.
    pub home: HomeLayout,
    /// Where each session's exact-release client library is loaded from.
    pub executable: ExecutableHome,
    pub config: MonitorConfig,
}

impl Startup {
    pub fn read() -> Result<Self, Error> {
        let home = home::canonical()?;
        let log = LogFile::monitor(&home)?;
        Self::configured(&home, log)
    }

    /// [`Startup::read`] for a `c2 monitor` command other than the monitor
    /// itself, such as `pair`: it logs to the CLI's general log, as any
    /// command does (R1).
    pub fn read_command() -> Result<Self, Error> {
        let home = home::canonical()?;
        let log = LogFile::general(&home)?;
        Self::configured(&home, log)
    }

    fn configured(home: &Path, log: LogFile) -> Result<Self, Error> {
        let logged = |error: io::Error| Error::from(error).logged(log.path());
        let installed = installed().map_err(logged)?;
        let home = HomeLayout::at(home)
            .map_err(io::Error::other)
            .map_err(logged)?;
        let config = configuration(&home).map_err(logged)?;
        Ok(Self {
            log,
            version: installed.version().clone(),
            home,
            executable: installed.home(),
            config,
        })
    }
}

/// The version folder this monitor runs from, found exactly as the CLI finds
/// its own executable home.
fn installed() -> io::Result<ExecutableLayout> {
    home::executable_layout(VersionBinary::Monitor)?.map_err(|error| {
        io::Error::other(format!("cannot find the climon2 executable home: {error}"))
    })
}

/// The one configuration snapshot: the client bindings, whose escape prefix
/// the monitor needs to reach its actions, and the `monitor` section, whose
/// limits must hold one session's terminal model. Nothing reads the file
/// again.
fn configuration(home: &HomeLayout) -> io::Result<MonitorConfig> {
    ConfigSource::read(home)
        .and_then(|source| source.monitor())
        .and_then(admissible)
        .map_err(io::Error::other)
}

/// The snapshot, if its limits hold the mandatory allocation of one session
/// at the largest geometry a session can have, and its record ceiling is
/// one a link's Hello may state.
fn admissible(config: MonitorConfig) -> Result<MonitorConfig, ConfigError> {
    let limits = config.settings().limits;
    limits.hold(largest_mandatory_allocation(limits.history_rows()))?;
    receivable(limits.library().wire_frame_bytes).map(|()| config)
}

/// Refuses `payload.wire_frame_bytes`, `largest`, the longest record the
/// hub monitor's Hello says it accepts, when it is below the least link
/// revision 1 allows a Hello to state (#514; the owner's decision of
/// 2026-11-29), as the relay refuses its own.
fn receivable(largest: u32) -> Result<(), ConfigError> {
    match climon2_link::Hello::new(env!("CARGO_PKG_VERSION"), "", largest) {
        Some(_) => Ok(()),
        None => Err(ConfigError::Invalid(format!(
            "monitor.limits.payload.wire_frame_bytes ({largest}) must be at least 4096, \
             the least record ceiling a link allows"
        ))),
    }
}

/// The mandatory allocation `climon2-vt` charges a model keeping
/// `history_rows` rows at the largest session geometry: the current model,
/// and the first history chunk, which holds the recent page and is admitted
/// at the first scroll; beside them the monitor's one shared parser.
fn largest_mandatory_allocation(history_rows: u32) -> MandatoryAllocation {
    let largest = Geometry::LARGEST;
    let Mandatory {
        current_model,
        recent_page,
    } = Model::mandatory(largest, history_rows as usize);
    MandatoryAllocation {
        size: TerminalSize {
            cols: largest.cols(),
            rows: largest.rows(),
        },
        parser: Parser::BYTES as u64,
        current_model: current_model as u64,
        recent_page: recent_page as u64,
    }
}

/// The monitor's own enclosing session, if it runs inside one.
pub fn own_session() -> Option<SessionId> {
    let value = std::env::var_os("CLIMON2_SESSION_ID")?;
    let parsed = value.to_str().and_then(|text| text.parse().ok());
    if parsed.is_none() {
        tracing::warn!("CLIMON2_SESSION_ID is not a session ID; no row is this monitor");
    }
    parsed
}

/// The documented normal-shell baseline (terminal contract, #63) for a
/// host of `size`: what a consumer that owns a terminal returns it to. It
/// is the release of a presentation that never entered an alternate
/// screen.
pub fn baseline(size: TerminalSize) -> Vec<u8> {
    Presentation::new(size.cols, size.rows).release()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_ceiling(largest: u32) -> MonitorConfig {
        let text = format!(
            r#"{{"monitor": {{"limits": {{"payload": {{"wire_frame_bytes": {largest}}}}}}}}}"#
        );
        MonitorConfig::parse(text.as_bytes()).unwrap()
    }

    /// A record ceiling below the least a link's Hello may state is
    /// refused at start, naming the setting, and the least is accepted.
    #[test]
    fn a_record_ceiling_below_4096_is_refused_at_start() {
        let refused = admissible(with_ceiling(4095)).unwrap_err();
        assert_eq!(
            refused.to_string(),
            "config.jsonc is invalid: monitor.limits.payload.wire_frame_bytes (4095) \
             must be at least 4096, the least record ceiling a link allows"
        );
        assert!(admissible(with_ceiling(4096)).is_ok());
    }
}
