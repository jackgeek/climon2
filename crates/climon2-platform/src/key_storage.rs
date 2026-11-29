//! The key storage seam (ADR 0003, ADR 0013): the owner-only folder that
//! holds a climon2 home's pairing records and private keys, `links/`. Keys
//! are plain owner-only files, as SSH keys are; there is no passphrase and no
//! operating-system keychain.
//!
//! - [`KeyStore::open`] creates the folder when missing and requires it to
//!   be private.
//! - [`KeyStore::store`] replaces a file's whole contents atomically.
//! - [`KeyStore::load`] reads a file back, and reports a damaged one as an
//!   error, never as an absent or empty one.
//!
//! What the bytes mean is the caller's: contents this seam accepts can
//! still be malformed for their reader. The rules are here; how a file is
//! opened without following a link, what makes it reachable by others, and
//! how it is replaced are each platform's (`key_storage/unix.rs`,
//! `key_storage/windows.rs`).

use crate::private::{create_private_file, private_directory};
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
    pub fn store(&self, name: &str, contents: &[u8]) -> io::Result<()> {
        let path = self.path(name)?;
        refuse_empty(&path, contents)?;
        let temporary = self.temporary(name)?;
        self.publish(&temporary, &path, contents)
    }

    /// The contents of the key file `name`, or `None` when no such file
    /// exists. Anything else at that name is damage and an `InvalidData`
    /// error naming the file: a file that cannot be read, a link, a folder
    /// or other special file, a file another user owns or can reach, and an
    /// empty file.
    pub fn load(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let path = self.path(name)?;
        open_existing(&path)?
            .map(|file| read_sound(&path, file))
            .transpose()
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
            .and_then(|file| native::replace(file, temporary, path))
            .map_err(|error| not_replaced(path, &error));
        if published.is_err() {
            let _ = fs::remove_file(temporary);
        }
        published?;
        native::sync_folder(&self.directory)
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

/// The key file at `path`, opened for reading and never through a link, or
/// `None` when nothing is there. Any other failure to open it is damage.
fn open_existing(path: &Path) -> io::Result<Option<File>> {
    match native::open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(damaged(path, &error)),
    }
}

/// The whole contents of the opened key file at `path`, or the damage that
/// makes them untrustworthy: the platform's kind, owner and access problems
/// first, then an empty file.
fn read_sound(path: &Path, mut file: File) -> io::Result<Vec<u8>> {
    if let Some(problem) = native::problem(&file).map_err(|error| damaged(path, &error))? {
        return Err(damaged(path, &problem));
    }
    let mut contents = Vec::new();
    file.read_to_end(&mut contents)
        .map_err(|error| damaged(path, &error))?;
    if contents.is_empty() {
        return Err(damaged(path, &"empty"));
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
    let mut file = create_private_file(path)?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(file)
}

fn damaged(path: &Path, problem: &dyn std::fmt::Display) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("damaged key file {}: {problem}", path.display()),
    )
}

/// A replace that failed, naming the key file it was for.
fn not_replaced(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!("cannot replace key file {}: {error}", path.display()),
    )
}

#[cfg(unix)]
#[path = "key_storage/unix.rs"]
mod native;

#[cfg(windows)]
#[path = "key_storage/windows.rs"]
mod native;
