//! The relay on Windows: what differs from macOS and Linux. Windows cannot
//! replace a running process, so its upgrade restart starts the new
//! version's relay and waits for it (#551; ADR 0013, decision 5;
//! `climon2_platform::upgrade`).
use climon2_core::layout::ExecutableHome;
use std::net::SocketAddr;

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

/// The console events a test sends a relay that is closing its links for
/// a restart, standing for the signals: 1 for a closed console, 2 for
/// Ctrl+C.
#[cfg(test)]
pub(crate) const STOPPING_SIGNALS: [u32; 2] = [1, 2];

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

    /// The relay watches the installation it runs from, if any.
    #[test]
    fn the_relay_watches_the_installation_it_runs_from() {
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
