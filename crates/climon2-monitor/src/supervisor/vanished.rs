//! A local session whose metadata is gone is over (#293): its daemon
//! removes the metadata only once the session has ended, so a passive
//! retry could only fail again until discovery stopped listing it.
use crate::machine::SessionAt;
use climon2_core::layout::HomeLayout;
use std::{fs, io::ErrorKind};

/// Whether `id` is a local session whose metadata `home` no longer holds.
/// Metadata that cannot be examined for any other reason may still be
/// there, so it proves nothing.
pub(super) fn vanished(home: &HomeLayout, id: &SessionAt) -> bool {
    id.local_id().is_some_and(|id| {
        fs::symlink_metadata(home.metadata(id))
            .is_err_and(|error| error.kind() == ErrorKind::NotFound)
    })
}
