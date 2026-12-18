//! The relay on macOS and Linux: what differs from Windows. Its upgrade
//! restart replaces this process by exec (`climon2_platform::upgrade`).
use climon2_core::layout::ExecutableHome;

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

/// The signals a test sends a relay that is closing its links for a
/// restart: a termination and a hang-up.
#[cfg(test)]
pub(crate) const STOPPING_SIGNALS: [u32; 2] = [15, 1];
