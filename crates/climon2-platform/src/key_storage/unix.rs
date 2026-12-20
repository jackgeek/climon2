//! Key files on Unix (ADR 0003): opened with `O_NOFOLLOW`, owner-only by
//! file mode, replaced by `rename` and made durable by flushing the folder.

use super::Unsound;
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

/// A new owner-only file: a rename on Unix needs no access to the file.
pub(super) use crate::private::create_renamable_file as create;

/// The key file at `path`, opened for reading and never through a link.
pub(super) fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

/// What is seen at `path` that never opens as a key file, if anything: a
/// link, which the open refuses to follow.
pub(super) fn never_opens(path: &Path) -> Option<&'static str> {
    let link = fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_symlink());
    link.then_some("a link")
}

/// One look at a key file. Nothing on Unix holds a file against a reader,
/// so a look that fails is not tried again (#778, item 2).
pub(super) fn patiently<T>(
    _path: &Path,
    look: impl FnOnce() -> Result<T, Unsound>,
) -> Result<T, Unsound> {
    look()
}

/// What makes the opened key file damaged before it is read, if anything.
pub(super) fn problem(file: &File) -> io::Result<Option<&'static str>> {
    Ok(mode_problem(
        &file.metadata()?,
        crate::peer::effective_uid(),
    ))
}

/// What makes a file with `metadata` damaged for the user `owner`.
fn mode_problem(metadata: &Metadata, owner: u32) -> Option<&'static str> {
    if !metadata.is_file() {
        Some("not a regular file")
    } else if metadata.uid() != owner {
        Some("wrong owner")
    } else if metadata.mode() & 0o077 != 0 {
        Some("group or other permissions")
    } else {
        None
    }
}

/// Renames `temporary` over `path`; the written file is closed after.
pub(super) fn replace(_written: File, temporary: &Path, path: &Path) -> io::Result<()> {
    fs::rename(temporary, path)
}

/// Flushes the folder, and with it the rename, to disk.
pub(super) fn sync_folder(directory: &Path) -> io::Result<()> {
    File::open(directory)?.sync_all()
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt};

    /// No test can make a file another user owns without root, so the owner
    /// check is pinned here against a user other than this one.
    #[test]
    fn an_owner_only_file_another_user_owns_is_damaged() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("relay-identity.json");
        fs::write(&path, b"secret key").expect("a key file");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("owner only");
        let metadata = fs::metadata(&path).expect("its metadata");
        let me = crate::peer::effective_uid();

        assert_eq!(
            super::mode_problem(&metadata, me.wrapping_add(1)),
            Some("wrong owner")
        );
        assert_eq!(super::mode_problem(&metadata, me), None);
    }
}
