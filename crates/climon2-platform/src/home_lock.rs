//! The home lock seam (ADR 0003, ADR 0013): a lock one process at a time
//! holds on a file in a climon2 home, so that a second relay in the same home
//! refuses to start and can say which relay is running.
//!
//! - [`take`] holds the lock, or reports the note its holder left;
//!   [`open`] and [`Opened::take`] do it in two steps.
//! - [`Held::note`] leaves that note.
//! - [`Held::names`] tells whether the file at a path is still the one the
//!   lock is held on, and [`Held::remove`] deletes the file and lets the
//!   lock go: so that whoever deletes a lock file deletes it only while it
//!   holds the lock, and a taker whose file was deleted before it locked
//!   it can tell (#712).
//! - [`shared`] tries the lock in a mode many can hold at once, which no
//!   one can take while another holds it alone (#793): so that a reader
//!   that only asks whether a lock is held never looks held itself to
//!   another such reader.
//! - A held lock can be handed to the relay that takes this one's place
//!   (`handover.rs`, #509; on Windows #551): the lock stays with the open
//!   file, so it stays held while any process keeps that file open.
//!
//! The lock goes when its [`Held`] is dropped, and the operating system
//! drops it for a process that ends any other way, so no stale lock
//! survives a crash. The file itself stays: only the lock on it means
//! anything. No child process inherits it. How the lock is held is each
//! platform's: `flock` on Unix (`home_lock.unix.rs`), and on Windows an open
//! that lets no one else write (`home_lock.windows.rs`).
//!
//! The one difference a caller sees is the file's: Unix can delete a held
//! lock file, so the file a path names may not be the one locked, and
//! [`Held::names`] tells; Windows lets no one delete or replace a held lock
//! file, so there it always is, and [`Held::remove`] lets the lock go before
//! it deletes the file.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
};

/// The lock, for as long as this value lives.
#[derive(Debug)]
pub struct Held(File);

/// What became of an attempt to take the lock.
#[derive(Debug)]
pub enum Taken {
    /// This process holds the lock now.
    Held(Held),
    /// Another holder has it, and left this note: empty when it has left
    /// none yet.
    Busy(String),
}

/// What a platform's attempt at the lock found: the file, open, either held
/// by this process or readable for the holder's note.
enum Lock {
    Held(File),
    Busy(File),
}

/// Takes the lock on the file at `path`, creating the file owner-only when
/// it is missing and never opening it through a link. The folder must
/// exist. A new holder starts with no note, whatever the last one left.
pub fn take(path: &Path) -> io::Result<Taken> {
    open(path)?.take()
}

/// The lock file at `path`, made owner-only when it is missing and, on
/// Unix, open, its lock not yet tried: the first step of [`take`].
#[derive(Debug)]
pub struct Opened(os::Opened);

/// Makes the lock file at `path` as [`take`] makes it, without trying its
/// lock.
pub fn open(path: &Path) -> io::Result<Opened> {
    os::opened(path).map(Opened)
}

impl Opened {
    /// Tries the lock, as [`take`] does. On Windows, a file deleted since it
    /// was made is an error of kind `NotFound`.
    pub fn take(self) -> io::Result<Taken> {
        match os::tried(self.0)? {
            Lock::Held(file) => Held::emptied(file).map(Taken::Held),
            Lock::Busy(mut file) => Ok(Taken::Busy(note(&mut file))),
        }
    }
}

/// Waits until this process holds the lock on the file at `path`, opened
/// as [`take`] opens it, and leaves its note as it is (#513: one writer of
/// a store at a time, across processes).
pub fn wait(path: &Path) -> io::Result<Held> {
    os::wait(path).map(Held)
}

/// The lock, shared with any other process that shares it, for as long as
/// this value lives: no one takes it meanwhile.
#[derive(Debug)]
pub struct Shared {
    _file: File,
}

/// Tries the lock on the file at `path` shared, without making the file:
/// none when another holds it, and an error of kind `NotFound` when there
/// is no file. Many may share it at once; while any does, [`take`] finds it
/// busy. The file is never opened through a link, and its note is left as
/// it is.
pub fn shared(path: &Path) -> io::Result<Option<Shared>> {
    Ok(os::shared(path)?.map(|file| Shared { _file: file }))
}

/// The note in `file`. A note that cannot be read as text is no note: a
/// failed read leaves it empty.
fn note(file: &mut File) -> String {
    let mut note = String::new();
    let _ = file.read_to_string(&mut note);
    note
}

impl Held {
    /// The lock on `file`, with no note yet.
    fn emptied(file: File) -> io::Result<Self> {
        file.set_len(0)?;
        Ok(Self(file))
    }

    /// Whether the file at `path` is the one this lock is held on: not when
    /// it is gone, or another file has its name. On Unix a file can be
    /// deleted while it is open, so one deleted between [`open`] and
    /// [`Opened::take`] is locked to no purpose; on Windows the holder's
    /// open lets no one delete or replace it.
    pub fn names(&self, path: &Path) -> io::Result<bool> {
        os::names(&self.0, path)
    }

    /// Deletes the lock file at `path` and lets the lock go. On Unix the
    /// file is deleted while the lock is held. Windows cannot delete a file
    /// its holder has open, so there the lock goes first, and the file is
    /// left, with an error, when another taker opened it meanwhile.
    pub fn remove(self, path: &Path) -> io::Result<()> {
        os::remove(self.0, path)
    }

    /// Replaces the note a later taker is given.
    pub fn note(&mut self, text: &str) -> io::Result<()> {
        self.0.set_len(0)?;
        self.0.seek(SeekFrom::Start(0))?;
        self.0.write_all(text.as_bytes())
    }
}

/// A held lock can be handed to the relay that takes this process's place
/// (`handover.rs`, #509; on Windows #551, ADR 0013, decision 5): the lock
/// stays with the open file, so it stays held while any process keeps that
/// file open.
impl Held {
    /// The open file that holds the lock, which keeps it for as long as it
    /// stays open, in this process or in one it is handed to.
    pub(crate) fn into_file(self) -> File {
        self.0
    }

    /// Whether `file`, a file this process was handed, is open on the lock
    /// file at `path` and holds its lock: an error when not. On Unix, where
    /// a lock belongs to the open file, `file` takes the lock when nobody
    /// holds it; on Windows nothing about it is changed.
    pub(crate) fn check_handed(file: &File, path: &Path) -> io::Result<()> {
        os::check_handed(file, path)
    }

    /// The lock `file` holds, once it has passed [`Self::check_handed`].
    pub(crate) fn from_handed(file: File) -> Self {
        Self(file)
    }
}

#[cfg(unix)]
#[path = "home_lock.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "home_lock.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;

#[cfg(test)]
mod tests {
    use super::*;

    /// The path of a lock file in a new private folder, and that folder.
    fn lock_file() -> (tempfile::TempDir, std::path::PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let private = folder.path().join("private");
        crate::private::private_directory(&private).unwrap();
        (folder, private.join("one.lock"))
    }

    fn held(taken: Taken) -> Held {
        let Taken::Held(held) = taken else {
            panic!("the lock was busy");
        };
        held
    }

    /// #712: taken in two steps, the lock is the one `take` gives: held
    /// once, busy for the next taker, and on the file its path names.
    #[test]
    fn a_lock_opened_then_taken_is_held_on_the_file_its_path_names() {
        let (_folder, path) = lock_file();
        let opened = open(&path).unwrap();
        assert!(path.is_file());
        let held = held(opened.take().unwrap());
        assert!(held.names(&path).unwrap());
        assert!(matches!(
            open(&path).unwrap().take().unwrap(),
            Taken::Busy(_)
        ));
        drop(held);
        assert!(matches!(take(&path).unwrap(), Taken::Held(_)));
    }

    /// #712: removing a held lock deletes its file and lets the lock go.
    #[test]
    fn a_removed_lock_is_gone_and_free() {
        let (_folder, path) = lock_file();
        held(take(&path).unwrap()).remove(&path).unwrap();
        assert!(!path.exists());
        held(take(&path).unwrap());
    }

    /// #793: a lock is shared by any number at once and only while no one
    /// holds it; while it is shared no one takes it, and its note stays.
    #[test]
    fn a_lock_is_shared_by_many_only_while_no_one_holds_it() {
        let (_folder, path) = lock_file();
        let mut holder = held(take(&path).unwrap());
        holder.note("pid 7").unwrap();
        assert!(shared(&path).unwrap().is_none());
        drop(holder);
        let one = shared(&path).unwrap().expect("shared once it was let go");
        let other = shared(&path).unwrap().expect("shared by two at once");
        let Taken::Busy(note) = take(&path).unwrap() else {
            panic!("taken while it was shared");
        };
        assert_eq!(note, "pid 7");
        drop((one, other));
        held(take(&path).unwrap());
    }

    /// #793: a lock file that is not there is not made by a shared try.
    #[test]
    fn a_missing_lock_file_is_not_found_and_not_made() {
        let (_folder, path) = lock_file();
        let error = shared(&path).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!path.exists());
    }
}
