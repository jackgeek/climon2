//! The home lock seam (ADR 0003, ADR 0013): a lock one process at a time
//! holds on a file in a climon2 home, so that a second relay in the same home
//! refuses to start and can say which relay is running.
//!
//! - [`take`] holds the lock, or reports the note its holder left.
//! - [`Held::note`] leaves that note.
//! - On Unix a held lock can be handed to the program this process becomes
//!   by exec (`handover.rs`, `home_lock/unix.rs`): the lock stays with the
//!   open file across it. Windows hands it over in #551.
//!
//! The lock goes when its [`Held`] is dropped, and the operating system
//! drops it for a process that ends any other way, so no stale lock
//! survives a crash. The file itself stays: only the lock on it means
//! anything. No child process inherits it. How the lock is held is each
//! platform's: `flock` on Unix (`home_lock/unix.rs`), and on Windows an open
//! that lets no one else write (`home_lock/windows.rs`).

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
    match native::lock(path)? {
        Lock::Held(file) => Held::emptied(file).map(Taken::Held),
        Lock::Busy(mut file) => Ok(Taken::Busy(note(&mut file))),
    }
}

/// Waits until this process holds the lock on the file at `path`, opened
/// as [`take`] opens it, and leaves its note as it is (#513: one writer of
/// a store at a time, across processes).
pub fn wait(path: &Path) -> io::Result<Held> {
    native::wait(path).map(Held)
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

    /// Replaces the note a later taker is given.
    pub fn note(&mut self, text: &str) -> io::Result<()> {
        self.0.set_len(0)?;
        self.0.seek(SeekFrom::Start(0))?;
        self.0.write_all(text.as_bytes())
    }
}

#[cfg(unix)]
#[path = "home_lock/unix.rs"]
mod native;

#[cfg(windows)]
#[path = "home_lock/windows.rs"]
mod native;
