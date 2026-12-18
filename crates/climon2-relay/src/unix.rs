//! The relay's upgrade restart on macOS and Linux (#509): every link closes,
//! the terminal goes back to the shell, and the launcher replaces this
//! process with the new version's relay, handed the listener and the home's
//! lock.
use crate::{host::Ending, start, upgrade::Restart};
use climon2_core::layout::ExecutableHome;
use climon2_platform::{
    descriptor_limit,
    handover::{self, Handover},
    home_lock::Held,
    link_socket::LinkListener,
};
use std::{ffi::OsString, io, os::unix::process::CommandExt, path::Path, process::Command};

/// No firewall climon2 knows of blocks a listener on macOS or Linux by
/// default, so the screen warns of none.
pub(crate) fn firewall_may_block(_address: std::net::SocketAddr) -> bool {
    false
}

/// The installation whose current version the relay watches for an
/// upgrade: the one it runs from.
pub(crate) fn watched(executables: Option<&ExecutableHome>) -> Option<&ExecutableHome> {
    executables
}

/// Restarts the relay into the version `restart` names, in the same
/// terminal (#509; resolution #194, items 16-19): every link closes as
/// "restarting for an upgrade" and every client is left, `release` gives
/// the terminal back to the shell, and the launcher replaces this process
/// with the new version's relay, started with the same arguments and handed
/// the listener and the home's lock. A termination signal that came
/// meanwhile stops the relay instead, with that signal's ending. Returns
/// otherwise only when the restart fails; nothing falls back to this
/// version.
pub(crate) fn restarted(
    serving: start::Serving,
    release: impl FnOnce() -> Option<Ending>,
    restart: Restart,
) -> io::Result<Ending> {
    let Restart { into, launcher } = restart;
    tracing::info!(%into, "relay restarting for an upgrade");
    let mut command = Command::new(launcher);
    command.arg("relay").args(serving.arguments.arguments());
    let handover = serving
        .restart()
        .map(|(listeners, lock)| Handover::new(listeners, lock));
    if let Some(ending) = release() {
        tracing::info!(
            status = ending.status(),
            "relay stopped during its upgrade restart"
        );
        return Ok(ending);
    }
    // The new relay raises the user's own limit, not this one's (#1256).
    let handed = handover
        .and_then(|handover| handover.pass(&mut command))
        .and_then(|()| descriptor_limit::restore());
    eprintln!("climon2: relay restarting into climon2 {into} for an upgrade");
    Err(exec(command, handed, &into))
}

/// The error of a restart into `into` whose hand-over went as `handed`:
/// its own, or that of running `command` in this process's place.
fn exec(
    mut command: Command,
    handed: io::Result<()>,
    into: &climon2_core::VersionName,
) -> io::Error {
    let error = handed.err().unwrap_or_else(|| command.exec());
    io::Error::new(
        error.kind(),
        format!("cannot restart the relay into climon2 {into}: {error}"),
    )
}

/// What `environment` hands over from a relay that restarted for an
/// upgrade, if it was started by one.
pub(crate) fn handed(environment: &[(OsString, OsString)]) -> Option<&OsString> {
    let (_, value) = environment
        .iter()
        .rev()
        .find(|(name, _)| name == handover::VARIABLE)?;
    Some(value)
}

/// The listeners and the lock at `lock` that `value` hands over to this
/// relay from the one it replaces.
pub(crate) fn take_over(value: &OsString, lock: &Path) -> io::Result<(Vec<LinkListener>, Held)> {
    Handover::take(value, lock).map(Handover::into_parts)
}

/// The signals a test sends a relay that is closing its links for a
/// restart: a termination and a hang-up.
#[cfg(test)]
pub(crate) const STOPPING_SIGNALS: [u32; 2] = [15, 1];

#[cfg(test)]
mod tests {
    use super::*;

    /// REV-08 (#509): a relay started by one restarting for an upgrade
    /// finds the hand-over in its environment by its exact name, the last
    /// one set winning; any other relay finds none.
    #[test]
    fn rev_08_the_hand_over_is_found_by_its_exact_name() {
        let pair = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        let environment = [
            pair("PATH", "/usr/bin"),
            pair(handover::VARIABLE, "4,8"),
            pair(handover::VARIABLE, "12,16"),
            pair(&handover::VARIABLE.to_ascii_lowercase(), "20,24"),
        ];
        assert_eq!(handed(&environment), Some(&OsString::from("12,16")));
        assert_eq!(handed(&environment[..2]), Some(&OsString::from("4,8")));
        assert_eq!(handed(&environment[..1]), None);
        assert_eq!(handed(&environment[3..]), None, "names differ in case");
    }
}
