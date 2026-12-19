//! `c2 monitor`, `c2 relay` and `c2 web`: hand off to an executable of the
//! CLI's own version.
use crate::Error;
use climon2_core::{layout::VersionBinary, monitor::MonitorArgs, relay::RelayArgs, web::WebArgs};
use std::{ffi::OsString, process::Command};

/// A subcommand that another program of the CLI's own version carries out
/// whole.
pub(crate) enum Sibling {
    Monitor(MonitorArgs),
    Relay(RelayArgs),
    Web(WebArgs),
}

impl Sibling {
    /// Hands off to the program. Returns only on failure, as [`run`] does.
    pub(crate) fn run(&self) -> Result<u32, Error> {
        match self {
            Self::Monitor(arguments) => monitor(arguments),
            Self::Relay(arguments) => relay(arguments),
            Self::Web(arguments) => web(arguments),
        }
    }
}

/// `c2 monitor` and `c2 m`: this version's monitor, given the verb and its
/// arguments, if any.
pub fn monitor(arguments: &MonitorArgs) -> Result<u32, Error> {
    run(VersionBinary::Monitor, "monitor", arguments.arguments())
}

/// `c2 relay` and `c2 r`: this version's relay, given the arguments the CLI
/// was given.
pub fn relay(arguments: &RelayArgs) -> Result<u32, Error> {
    run(VersionBinary::Relay, "relay", arguments.arguments())
}

/// `c2 web` and `c2 w`: this version's web monitor, given the arguments the
/// CLI was given (spec #1300).
pub fn web(arguments: &WebArgs) -> Result<u32, Error> {
    run(VersionBinary::Web, "web monitor", arguments.arguments())
}

/// Returns only on failure: success hands off to `binary` of the CLI's own
/// version, found with the layout code used for every sibling, as a client
/// hand-off does: on Unix it replaces this process, on Windows this process
/// waits for it and exits with its status.
fn run(binary: VersionBinary, name: &str, arguments: Vec<OsString>) -> Result<u32, Error> {
    let layout = crate::executable_layout()?;
    let mut sibling = Command::new(layout.binary(layout.version(), binary));
    sibling.args(arguments);
    let error = crate::native::exec_client(sibling);
    Err(Error::new(
        125,
        format!(
            "cannot start the climon2 {} {name}: {error}",
            layout.version()
        ),
    ))
}
