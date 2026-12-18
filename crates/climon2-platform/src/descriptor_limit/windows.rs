//! Windows has no soft limit on open handles.

/// Windows needs nothing: its limit is the handle table's size.
pub fn raise(_needed: u64) {}
