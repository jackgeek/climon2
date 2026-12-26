//! Loopback listeners on macOS and Linux.

/// The error of a machine without the address family.
pub(super) const NO_SUCH_FAMILY: i32 = libc::EAFNOSUPPORT;
