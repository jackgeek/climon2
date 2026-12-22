//! The key storage seam (ADR 0003, ADR 0013): the owner-only folder that
//! holds a climon2 home's pairing records and private keys, `links/`. Keys
//! are plain owner-only files, as SSH keys are; there is no passphrase and no
//! operating-system keychain.
//!
//! - [`KeyStore::open`] creates the folder when missing and requires it to
//!   be private.
//! - [`KeyStore::store`] replaces a file's whole contents atomically.
//! - [`KeyStore::load`] reads a file back. A file that is there has three
//!   outcomes, told apart by what was observed and never by an error code:
//!   its contents; damage, when it was opened and found wrong; and
//!   unreadable, when the open or the read itself failed. Neither failure
//!   is ever an absent or empty file.
//!
//! What the bytes mean is the caller's: contents this seam accepts can
//! still be malformed for their reader. The rules are here; how a file is
//! opened without following a link, what makes it reachable by others, and
//! how it is replaced are each platform's (`key_storage.unix.rs`,
//! `key_storage.windows.rs`).

use crate::private::private_directory;
use climon2_core::pairing::Unreadable;
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
};

/// One home's key files, in a folder only its user can reach.
#[derive(Debug)]
pub struct KeyStore {
    directory: PathBuf,
}

impl KeyStore {
    /// Opens the key folder at `directory`, creating it owner-only when it
    /// is missing. A folder anyone else could change is refused with the
    /// "unsafe runtime directory" error and never repaired.
    pub fn open(directory: &Path) -> io::Result<Self> {
        private_directory(directory)?;
        Ok(Self {
            directory: directory.to_path_buf(),
        })
    }

    /// The folder this store keeps.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Replaces the whole contents of the key file `name`. The contents go
    /// to a new owner-only temporary file beside it, which is flushed to
    /// disk and renamed over the old name, so a reader or a crash finds the
    /// old contents or the new ones and nothing between. A link or a looser
    /// file already at `name` is replaced, never written through. Empty
    /// contents are refused, because [`KeyStore::load`] reads an empty file
    /// as damaged.
    ///
    /// A process killed mid-write leaves its temporary file behind: it is
    /// owner-only, named `.<name>.<random>.tmp`, and never read.
    ///
    /// On Windows a replace that a holder of the file refuses is tried
    /// again for up to a second first, as a read is; then it fails, naming
    /// the key file, and the temporary file is removed. On Unix nothing
    /// holds a file against a rename, so it is tried once. Unix makes the
    /// rename durable by flushing the folder; Windows cannot flush a folder.
    pub fn store(&self, name: &str, contents: &[u8]) -> io::Result<()> {
        let path = self.path(name)?;
        refuse_empty(&path, contents)?;
        let temporary = self.temporary(name)?;
        self.publish(&temporary, &path, contents)
    }

    /// The contents of the key file `name`, or `None` when no such file
    /// exists. A file that is there and gives no contents is one of two
    /// errors, each naming the file:
    ///
    /// - **Damaged** (`InvalidData`): it was opened and found wrong: a
    ///   link, a folder or other special file, a file another user owns or
    ///   can reach, or an empty file.
    /// - **Unreadable** ([`Unreadable`]): the open or the read itself
    ///   failed. The operating system's error is kept.
    ///
    /// On Windows a read that a holder of the file refuses is tried again
    /// for up to a second first (ADR 0013, decision 3): access denied, a
    /// sharing violation or a lock violation. On Unix nothing holds a file
    /// against a reader, so it is looked at once.
    pub fn load(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let path = self.path(name)?;
        os::patiently(&path, || look(&path)).map_err(|unsound| unsound.error(&path))
    }

    /// Where the key file `name` lives. A name is one plain file name: no
    /// separator, and neither `.` nor `..`, so no name leaves the folder.
    fn path(&self, name: &str) -> io::Result<PathBuf> {
        let mut parts = Path::new(name).components();
        match (parts.next(), parts.next()) {
            (Some(Component::Normal(part)), None) if part == name => Ok(self.directory.join(name)),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{name:?} is not a key file name"),
            )),
        }
    }

    /// A temporary name no other writer of `name` picks, in the same folder
    /// so the rename never crosses a file system.
    fn temporary(&self, name: &str) -> io::Result<PathBuf> {
        let unique = crate::randomness::u64()?;
        Ok(self.directory.join(format!(".{name}.{unique:016x}.tmp")))
    }

    /// Writes `contents` to `temporary` and replaces `path` with it,
    /// removing `temporary` when either step fails, then makes the replace
    /// durable with the folder where the platform can.
    fn publish(&self, temporary: &Path, path: &Path, contents: &[u8]) -> io::Result<()> {
        let published = write_new(temporary, contents)
            .and_then(|file| os::replace(file, temporary, path))
            .map_err(|error| not_replaced(path, &error));
        if published.is_err() {
            let _ = fs::remove_file(temporary);
        }
        published?;
        os::sync_folder(&self.directory)
    }
}

/// Refuses empty contents for the key file at `path`.
fn refuse_empty(path: &Path, contents: &[u8]) -> io::Result<()> {
    if contents.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("no contents to store in key file {}", path.display()),
        ));
    }
    Ok(())
}

/// Why a key file that is there gave no contents.
enum Unsound {
    /// It was opened and found wrong, or seen to be a link.
    Damaged(&'static str),
    /// The open or the read failed with this error.
    Unreadable(io::Error),
}

impl Unsound {
    /// The error [`KeyStore::load`] gives for the key file at `path`.
    fn error(self, path: &Path) -> io::Error {
        match self {
            Self::Damaged(problem) => io::Error::new(
                io::ErrorKind::InvalidData,
                format!("damaged key file {}: {problem}", path.display()),
            ),
            Self::Unreadable(cause) => Unreadable::error(path, cause),
        }
    }
}

/// One look at the key file at `path`: its whole contents, or `None` when
/// nothing is there.
fn look(path: &Path) -> Result<Option<Vec<u8>>, Unsound> {
    match os::open(path) {
        Ok(file) => read_sound(file).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(unopened(path, error)),
    }
}

/// Why the key file at `path` did not open: damage when the platform sees
/// that what is there is no key file, and otherwise the open's own `error`.
fn unopened(path: &Path, error: io::Error) -> Unsound {
    os::never_opens(path).map_or(Unsound::Unreadable(error), Unsound::Damaged)
}

/// The whole contents of an opened key file, or what makes them
/// untrustworthy: the platform's kind, owner and access problems first,
/// then an empty file. A check or a read that fails makes it unreadable.
fn read_sound(mut file: File) -> Result<Vec<u8>, Unsound> {
    if let Some(problem) = os::problem(&file).map_err(Unsound::Unreadable)? {
        return Err(Unsound::Damaged(problem));
    }
    let mut contents = Vec::new();
    file.read_to_end(&mut contents)
        .map_err(Unsound::Unreadable)?;
    if contents.is_empty() {
        return Err(Unsound::Damaged("empty"));
    }
    Ok(contents)
}

/// The pairing store's files are this folder's: the store parses and
/// applies policy in `climon2-core`, and reads and replaces files here.
impl climon2_core::pairing::KeyFiles for KeyStore {
    fn load(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        KeyStore::load(self, name)
    }

    fn store(&self, name: &str, contents: &[u8]) -> io::Result<()> {
        KeyStore::store(self, name, contents)
    }
}

/// Writes `contents` to a new owner-only file and flushes them to disk,
/// handing the still-open file on to the replace.
fn write_new(path: &Path, contents: &[u8]) -> io::Result<File> {
    let mut file = os::create(path)?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(file)
}

/// A replace that failed, naming the key file it was for.
fn not_replaced(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("cannot replace key file {}: {error}", path.display()),
    )
}

#[cfg(feature = "test-hooks")]
#[path = "key_storage.hook.rs"]
pub mod hook;

// Neutral, so every platform builds, tests and mutates its rules. Only
// Windows calls it: `key_storage.windows.rs` and `patience.windows.rs`.
#[allow(
    dead_code,
    reason = "Only key_storage.windows.rs and patience.windows.rs call the retry."
)]
#[path = "key_storage.retry.rs"]
pub(crate) mod retry;

#[cfg(unix)]
#[path = "key_storage.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "key_storage.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
