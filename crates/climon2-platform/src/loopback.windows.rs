//! Loopback listeners on Windows.
use windows_sys::Win32::Networking::WinSock::WSAEAFNOSUPPORT;

/// The error of a machine without the address family.
pub(super) const NO_SUCH_FAMILY: i32 = WSAEAFNOSUPPORT;
