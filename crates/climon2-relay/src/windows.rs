//! The relay's upgrade restart on Windows, which #551 builds: Windows cannot
//! replace a running process, so the relay will start the new version's
//! relay, hand it the listener and the home's lock, and wait for it. Until
//! then a Windows relay watches for no new current version, so it never
//! restarts, and nothing hands a Windows relay anything.
use crate::{host::Ending, start, upgrade::Restart};
use climon2_core::layout::ExecutableHome;
use climon2_platform::{home_lock::Held, link_socket::LinkListener};
use std::{ffi::OsString, io, net::SocketAddr, path::Path};

/// Whether Windows Defender Firewall may block a listener on `address`:
/// climon2 changes no rule, and loopback is never blocked (ADR 0013,
/// decision 8; WLNK-05).
pub(crate) fn firewall_may_block(address: SocketAddr) -> bool {
    !address.ip().is_loopback()
}

/// No installation is watched for an upgrade until #551.
pub(crate) fn watched(_executables: Option<&ExecutableHome>) -> Option<&ExecutableHome> {
    None
}

/// A restart, which comes only from a watched installation: never, until
/// #551.
pub(crate) fn restarted(
    _serving: start::Serving,
    _release: impl FnOnce() -> Option<Ending>,
    _restart: Restart,
) -> io::Result<Ending> {
    Err(unsupported())
}

/// Nothing is handed over to a Windows relay until #551.
pub(crate) fn handed(_environment: &[(OsString, OsString)]) -> Option<&OsString> {
    None
}

/// Taking over, which nothing hands a Windows relay until #551.
pub(crate) fn take_over(_value: &OsString, _lock: &Path) -> io::Result<(LinkListener, Held)> {
    Err(unsupported())
}

fn unsupported() -> io::Error {
    io::Error::other("a Windows relay restarts for an upgrade from #551")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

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
