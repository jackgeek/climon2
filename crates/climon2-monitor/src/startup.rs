//! Everything of a start that can refuse the monitor whatever its
//! consumer, checked in order: the climon2 home and executable home, then
//! the one configuration snapshot, whose limits must hold one session's
//! terminal model. A consumer checks its own device first.
use crate::Error;
use climon2_core::{
    SessionId, VersionName,
    config::{ConfigSource, Limits, MonitorConfig},
    layout::{ExecutableHome, ExecutableLayout, HomeLayout, VersionBinary},
    protocol::TerminalSize,
};
use climon2_embed::admission::{self, Amount};
use climon2_platform::{enclosing, home, logging::LogFile};
use climon2_vt::{Parser, Presentation};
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
        .and_then(climon2_config::admissible)
        .map_err(io::Error::other)
}

/// What the monitor holds outside admission whatever it shows: its one
/// terminal parser.
pub(crate) const OUTSIDE: Amount = Amount {
    bytes: Parser::BYTES as u64,
    descriptors: 0,
};

/// The descriptor limit a monitor with `limits` needs, for memory and not
/// descriptors to decide how many local sessions of one release it connects
/// (#1256). The program that runs the monitor decides whether to raise its
/// own; this library never does. Remembered relays are not counted: their
/// links hold descriptors, but by default also memory that would hold
/// sessions needing more.
pub fn descriptors_needed(limits: &Limits) -> u64 {
    admission::descriptors_needed(&limits.admission(), &limits.library(), OUTSIDE)
}

/// The session this monitor runs inside, whose row it never shows.
pub fn own_session() -> Option<SessionId> {
    enclosing::current().map(|session| session.id)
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
    use climon2_core::config::{LINK_CREDIT_LEAST, LINK_RECORD_LEAST, Limits};

    /// #1256: the default limits admit 97 sessions of one release, which
    /// take 12 descriptors each beside the release's 12 and a headroom of
    /// 64.
    #[test]
    fn the_default_limits_need_1240_descriptors() {
        assert_eq!(super::descriptors_needed(&Limits::default()), 1_240);
    }

    /// The leasts `climon2-config` checks the monitor's limits against are
    /// the link's own: a Hello states the least record ceiling and not one
    /// byte less, and the least first credit is the link's (#1056).
    #[test]
    fn the_configs_link_leasts_are_the_links() {
        assert!(climon2_link::Hello::new("0.1.0", "", LINK_RECORD_LEAST).is_some());
        assert!(climon2_link::Hello::new("0.1.0", "", LINK_RECORD_LEAST - 1).is_none());
        assert_eq!(LINK_CREDIT_LEAST, u64::from(climon2_link::CREDIT_LEAST));
    }
}
