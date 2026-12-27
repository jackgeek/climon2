//! Private files and folders on Unix (ADR 0003, "Private files and
//! folders"): a file is created with mode `0600` and a folder with `0700`,
//! a name is opened with `O_NOFOLLOW` so never through a symlink, and a
//! folder is private when this user owns it and it has no group or other
//! permission.
use std::{
    fs::{self, DirBuilder, File, Metadata, OpenOptions},
    io,
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};

pub(super) fn private_directory(path: &Path) -> io::Result<()> {
    create_directory(path)?;
    check_directory(path)
}

/// A new file only this user can read and write once the umask is
/// applied, never opened through a symlink or over an existing file:
/// every file climon2 creates is created here.
pub(super) fn create_new_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

/// An existing file to read, never through a symlink and only when it is a
/// regular file: a directory or FIFO at the name is refused unopened or
/// unread.
pub(super) fn open_plain_file(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(super::not_plain(path));
    }
    Ok(file)
}

/// As [`create_new_file`], made exactly owner-only whatever the umask.
/// A file that cannot be made private is removed again.
pub(super) fn create_private_file(path: &Path) -> io::Result<File> {
    let file = create_new_file(path)?;
    if let Err(error) = file.set_permissions(fs::Permissions::from_mode(0o600)) {
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(file)
}

/// A rename on Unix needs no right on the file's descriptor, so this is
/// [`create_private_file`].
pub(super) fn create_renamable_file(path: &Path) -> io::Result<File> {
    create_private_file(path)
}

/// Whether this user owns `file` and it has no group or other permission.
pub(super) fn has_private_descriptor(file: &File) -> io::Result<bool> {
    Ok(is_private(&file.metadata()?, crate::unix::effective_uid()))
}

/// Whether a file with `metadata` is private to the user `owner`.
fn is_private(metadata: &Metadata, owner: u32) -> bool {
    metadata.uid() == owner && metadata.mode() & 0o077 == 0
}

fn create_directory(path: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    Ok(())
}

/// A real directory, not a link, that this user owns and nobody else has any
/// permission on; otherwise the "unsafe runtime directory" refusal.
pub(super) fn check_directory(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() {
        return Err(unsafe_directory(path, "not a real directory"));
    }
    if metadata.uid() != crate::unix::effective_uid() {
        return Err(unsafe_directory(path, "wrong owner"));
    }
    if metadata.mode() & 0o077 != 0 {
        return Err(unsafe_directory(path, "group or other permissions"));
    }
    Ok(())
}

fn unsafe_directory(path: &Path, problem: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("unsafe runtime directory {}: {problem}", path.display()),
    )
}

#[cfg(test)]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt};

    /// A file this user owns is private exactly when its group and everyone
    /// else have no permission on it, whatever the user's own.
    #[test]
    fn a_file_is_private_when_its_user_owns_it_and_nobody_else_has_any_permission() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("file");
        let file = crate::private::create_private_file(&path).expect("a private file");
        let private = |mode: u32| {
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("a mode");
            crate::private::has_private_descriptor(&file).expect("its metadata")
        };

        for mode in [0o600, 0o400, 0o700, 0o000] {
            assert!(private(mode), "{mode:o}");
        }
        for mode in [0o640, 0o620, 0o610, 0o604, 0o602, 0o601] {
            assert!(!private(mode), "{mode:o}");
        }
    }

    /// No test can make a file another user owns without root, so the owner
    /// check is pinned here against a user other than this one.
    #[test]
    fn an_owner_only_file_another_user_owns_is_not_private() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("file");
        let file = crate::private::create_private_file(&path).expect("a private file");
        let metadata = file.metadata().expect("its metadata");
        let user = crate::unix::effective_uid();

        assert!(super::is_private(&metadata, user));
        assert!(!super::is_private(&metadata, user + 1));
    }
}
