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
    use super::Unsound;
    use std::{fs, io, os::unix::fs::PermissionsExt, path::Path};

    /// The contract's Unix half of the retry: a look that fails is not
    /// tried again, whatever its error, even one a Windows holder gives.
    #[test]
    fn a_look_that_fails_is_made_once() {
        let mut looks = 0;
        let outcome: Result<(), _> = super::patiently(Path::new("relay-identity.json"), || {
            looks += 1;
            Err(Unsound::Unreadable(io::Error::from_raw_os_error(
                libc::EACCES,
            )))
        });

        let Err(Unsound::Unreadable(error)) = outcome else {
            panic!("the look's own failure stands");
        };
        assert_eq!(error.raw_os_error(), Some(libc::EACCES));
        assert_eq!(looks, 1);
    }

    /// The folder is what is flushed: one that cannot be opened fails the
    /// flush with the open's own error, and a real one is flushed.
    #[test]
    fn the_folder_itself_is_flushed() {
        let folder = tempfile::tempdir().expect("a folder");

        super::sync_folder(folder.path()).expect("a real folder is flushed");

        let missing = super::sync_folder(&folder.path().join("gone")).unwrap_err();
        assert_eq!(missing.kind(), io::ErrorKind::NotFound);
    }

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
