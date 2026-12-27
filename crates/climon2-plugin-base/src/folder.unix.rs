//! Linux and macOS: the folder's mode keeps the other users out, from the
//! moment it is made.
use std::{fs::Permissions, os::unix::fs::PermissionsExt};
use tempfile::Builder;

pub(super) fn private(builder: &mut Builder<'_, '_>) {
    builder.permissions(Permissions::from_mode(0o700));
}
