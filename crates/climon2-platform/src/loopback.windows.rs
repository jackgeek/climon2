//! Loopback listeners on Windows.
use windows_sys::Win32::Networking::WinSock::WSAEAFNOSUPPORT;

/// The web monitor is not built here yet (#1433).
pub(super) const SERVED: bool = false;

/// The error of a machine without the address family.
pub(super) const NO_SUCH_FAMILY: i32 = WSAEAFNOSUPPORT;
