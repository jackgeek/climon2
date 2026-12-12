//! The relay's upgrade restart on Windows (#551; ADR 0013, decision 5):
//! Windows cannot replace a running process, so every link closes, the
//! console goes back to the shell's state, and the relay starts the new
//! version's relay through the launcher, with its original arguments,
//! handing it the listener and the home's lock. It then waits for it as
//! every Windows hand-off waits (docs/for-humans/windows/lifecycle.md,
//! "Hand-offs") and exits with its status.
use crate::{host::Ending, start, upgrade::Restart};
use climon2_core::layout::ExecutableHome;
use climon2_platform::{
    handover::{self, Handover},
    home_lock::Held,
    link_socket::LinkListener,
};
use std::{ffi::OsString, io, net::SocketAddr, path::Path, process::Command};

/// Whether Windows Defender Firewall may block a listener on `address`:
/// climon2 changes no rule, and loopback is never blocked (ADR 0013,
/// decision 8; WLNK-05).
pub(crate) fn firewall_may_block(address: SocketAddr) -> bool {
    !address.ip().is_loopback()
}

/// The installation whose current version the relay watches for an
/// upgrade: the one it runs from.
pub(crate) fn watched(executables: Option<&ExecutableHome>) -> Option<&ExecutableHome> {
    executables
}

/// Restarts the relay into the version `restart` names, in the same console
/// (#551; resolution #194, items 16-19): every link closes as "restarting
/// for an upgrade" and every client is left, `release` gives the console
/// back, and the launcher starts the new version's relay with the same
/// arguments, handed the listener and the home's lock, while this relay
/// waits for it and exits with its status. A console event that came
/// meanwhile stops the relay instead, with that event's ending. Returns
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
    eprintln!("climon2: relay restarting into climon2 {into} for an upgrade");
    let error = match handover {
        Ok(handover) => handover.replace(command),
        Err(error) => error,
    };
    Err(io::Error::new(
        error.kind(),
        format!("cannot restart the relay into climon2 {into}: {error}"),
    ))
}

/// What `environment` hands over from a relay that restarted for an
/// upgrade, if it was started by one.
pub(crate) fn handed(environment: &[(OsString, OsString)]) -> Option<&OsString> {
    let (_, value) = environment
        .iter()
        .rev()
        .find(|(name, _)| name.eq_ignore_ascii_case(handover::VARIABLE))?;
    Some(value)
}

/// The listeners and the lock at `lock` that `value` hands over to this
/// relay from the one it replaces.
pub(crate) fn take_over(value: &OsString, lock: &Path) -> io::Result<(Vec<LinkListener>, Held)> {
    Handover::take(value, lock).map(Handover::into_parts)
}

/// The console events a test sends a relay that is closing its links for
/// a restart, standing for the signals: 1 for a closed console, 2 for
/// Ctrl+C.
#[cfg(test)]
pub(crate) const STOPPING_SIGNALS: [u32; 2] = [1, 2];

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

    /// REV-08-W (#551): a relay started by one restarting for an upgrade
    /// finds the hand-over in its environment, whatever the case of its
    /// name, the last one set winning; any other relay finds none.
    #[test]
    fn rev_08_w_the_hand_over_is_found_by_its_name_in_any_case() {
        let pair = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        let environment = [
            pair("PATH", r"C:\Windows"),
            pair(handover::VARIABLE, "4,8"),
            pair(&handover::VARIABLE.to_ascii_lowercase(), "12,16"),
        ];
        assert_eq!(handed(&environment), Some(&OsString::from("12,16")));
        assert_eq!(handed(&environment[..1]), None);
        let folder = tempfile::tempdir().unwrap();
        let installed = ExecutableHome::new(&folder.path().canonicalize().unwrap()).unwrap();
        assert!(watched(Some(&installed)).is_some());
        assert!(watched(None).is_none());
    }

    /// WLNK-05 (ADR 0013, decision 8): only a listener on an address that
    /// is not loopback may be blocked by Windows Defender Firewall.
    #[test]
    fn wlnk_05_only_a_listener_off_loopback_may_be_blocked() {
        let at = |ip: std::net::IpAddr| firewall_may_block(SocketAddr::new(ip, 7222));
        assert!(!at(Ipv4Addr::LOCALHOST.into()));
        assert!(!at(Ipv6Addr::LOCALHOST.into()));
        assert!(at(Ipv4Addr::new(10, 0, 0, 7).into()));
        assert!(at(Ipv4Addr::UNSPECIFIED.into()));
    }
}
