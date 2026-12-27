//! Windows: the system's place for temporary files is the user's own, and a
//! folder made there takes its access list, which names no other user.
use tempfile::Builder;

pub(super) fn private(_builder: &mut Builder<'_, '_>) {}
