//! The host name seam (#501, ADR 0013): the name a hub monitor and a relay
//! suggest for themselves when they pair, which is the machine's host name
//! (P22): `gethostname` on Unix (`host_name.unix.rs`), the DNS host name from
//! `GetComputerNameExW` on Windows (`host_name.windows.rs`), which #545
//! measured to agree with Winsock and `hostname.exe`.

use std::io;

/// The machine's host name, as `hostname` gives it. A name that is not
/// valid Unicode keeps what it can, with replacement characters for the
/// rest.
pub fn get() -> io::Result<String> {
    os::get()
}

#[cfg(unix)]
#[path = "host_name.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "host_name.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
