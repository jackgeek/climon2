//! Private files and folders (ADR 0003): every file climon2 creates and every
//! folder it manages for one user. A new file is never opened through a link
//! or over an existing file, and a folder that anyone but its user could
//! change is refused, with the "unsafe runtime directory" error, rather than
//! repaired.
//!
//! - [`create_new_file`] creates a new file only its user can read and write.
//! - [`create_private_file`] does the same, owner-only whatever the umask.
//! - [`private_directory`] creates a managed folder when missing, then
//!   requires it to be private.
//! - [`require_private_directory`] requires the same of a folder that is
//!   there, and makes none.
//! - [`open_plain_file`] opens a file to read only when it is a plain file,
//!   never through a link.
//! - [`open_private_file`] opens one only when it is also private, in a
//!   private folder: a file that only climon2 writes.
//!
//! "Private" is a file mode on Unix (`private.unix.rs`): `0600` for a file,
//! `0700` for a folder, owned by the effective user. On Windows
//! (`private.windows.rs`) it is the private descriptor: the process token's
//! user as owner, and a protected access list that grants that user alone
//! full control.

use std::{fs::File, io, path::Path};

/// A new file at `path` that only this user can read and write, never
/// created through a link or over an existing name: every file climon2
/// creates is created here. On Unix its mode is `0600` less the umask, so a
/// umask may take the user's own bits away; on Windows, which has no umask,
/// it carries the private descriptor.
pub fn create_new_file(path: &Path) -> io::Result<File> {
    os::create_new_file(path)
}

/// As [`create_new_file`], and exactly owner-only whatever the umask: mode
/// `0600` on Unix, where a file that cannot be made so is removed again. On
/// Windows it is [`create_new_file`].
pub fn create_private_file(path: &Path) -> io::Result<File> {
    os::create_private_file(path)
}

/// Creates the folder at `path` private when it is missing, and then
/// requires it to be private: a real directory, not a link of any kind,
/// owned by this user, with no group or other permission on Unix and
/// exactly the private descriptor on Windows. Anything else is refused with
/// the "unsafe runtime directory" error and left as it is, never repaired.
/// A missing parent is not created.
pub fn private_directory(path: &Path) -> io::Result<()> {
    os::private_directory(path)
}

/// Requires the folder at `path` to be private as [`private_directory`] does,
/// with the same refusal, and makes none: a folder that is missing is an
/// error of kind `NotFound`.
pub fn require_private_directory(path: &Path) -> io::Result<()> {
    os::check_directory(path)
}

/// The existing file at `path`, opened to read, never through a link and
/// only when it is a plain file: a directory or a link at the name is
/// refused, and so on Unix is a FIFO, which is never waited on.
pub fn open_plain_file(path: &Path) -> io::Result<File> {
    os::open_plain_file(path)
}

/// As [`open_plain_file`], and only when the file is private to this user, in
/// a private folder: what [`create_private_file`] made in a
/// [`private_directory`], and nobody changed since. The folder is refused as
/// [`require_private_directory`] refuses it, and the file with an error of
/// kind `InvalidData` that names it. Both are left as they are, never
/// repaired. For a file that only climon2 writes: one the user may write by
/// hand has whatever access their editor gave it.
pub fn open_private_file(path: &Path) -> io::Result<File> {
    path.parent().map_or(Ok(()), require_private_directory)?;
    let file = open_plain_file(path)?;
    if !has_private_descriptor(&file)? {
        return Err(not_private(path));
    }
    Ok(file)
}

/// As [`create_private_file`], with whatever the platform needs to rename
/// the file through the handle this gives. For the key store's replace
/// alone (ADR 0013, decision 4). On Unix a rename needs nothing of the
/// file. On Windows the handle is opened with the right to delete: while it
/// is open, a program that does not share delete access cannot open the
/// file.
pub(crate) fn create_renamable_file(path: &Path) -> io::Result<File> {
    os::create_renamable_file(path)
}

/// Whether the open `file` is private to this user: owned by the effective
/// user with no group or other permission on Unix; on Windows, owned by the
/// user's SID and holding exactly the private access list a new file is
/// created with (ADR 0013). Anything else lets someone other than its user
/// reach it, or is someone else's.
pub(crate) fn has_private_descriptor(file: &File) -> io::Result<bool> {
    os::has_private_descriptor(file)
}

/// The refusal of a name that is not a plain file.
fn not_plain(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{} is not a plain file", path.display()),
    )
}

/// The refusal of a file that others than its user can reach, or that is
/// another user's.
fn not_private(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{} is not private to its user", path.display()),
    )
}

#[cfg(unix)]
#[path = "private.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "private.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
