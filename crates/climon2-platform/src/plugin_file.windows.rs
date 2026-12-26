//! Windows has no plugin file check yet (#2440). Until it has, a plugin
//! that is installed is refused, never passed unchecked.
use super::{Checked, File, Refusal, Unchecked};
use std::path::Path;

pub(super) fn check(executable: &Path, _metadata: &Path) -> Result<Checked, Refusal> {
    match executable.try_exists() {
        Ok(false) => Err(Refusal::Missing(File::Executable)),
        _ => Err(Refusal::Unchecked(Unchecked::NoForm)),
    }
}
