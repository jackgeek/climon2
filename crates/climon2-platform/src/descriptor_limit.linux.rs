//! Linux keeps the hard limit within what the kernel allows, so a raise is
//! bounded by the hard limit alone (#1256).
use std::io;

pub(super) fn raise(needed: u64) {
    super::unix::raise(needed, u64::MAX);
}

pub(super) fn restore() -> io::Result<()> {
    super::unix::restore()
}
