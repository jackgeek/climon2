//! Two helpers for the system calls Unix platform files make. They call no
//! operating system themselves, so the file is neutral and built everywhere
//! (#1584 point 3); Windows builds them unused.

use std::{ffi::c_int, io};

/// One EINTR policy for blocking system calls: an interrupted call is
/// retried by the caller; every other error is final.
#[allow(
    dead_code,
    reason = "only Unix code calls it; Windows builds it unused"
)]
pub(crate) fn retry_if_interrupted(error: io::Error) -> io::Result<()> {
    if error.kind() == io::ErrorKind::Interrupted {
        return Ok(());
    }
    Err(error)
}

/// One failure test for C calls that report failure as -1 with errno set.
#[allow(
    dead_code,
    reason = "only Unix code calls it; Windows builds it unused"
)]
pub(crate) fn checked(result: c_int) -> io::Result<c_int> {
    if result == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(result)
}
