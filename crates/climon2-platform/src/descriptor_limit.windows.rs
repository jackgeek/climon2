//! Windows has no soft limit on open handles: its limit is the handle
//! table's size, so nothing is raised and nothing is put back.
use std::io;

pub(super) fn raise(_needed: u64) {}

pub(super) fn restore() -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    /// A raise changes nothing, so a restore has nothing to put back and
    /// succeeds.
    #[test]
    fn nothing_is_raised_and_a_restore_succeeds() {
        super::raise(u64::MAX);
        super::restore().unwrap();
    }
}
