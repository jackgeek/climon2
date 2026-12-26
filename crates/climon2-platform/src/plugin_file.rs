//! The plugin file check seam (#2389, spec #2370 "The check before every
//! start"): whether a transport plugin's two files are the ones their user
//! installed. A host makes it before every start of a plugin, and a list
//! of plugins makes it too.
//!
//! The Unix form is here, over file facts a [`Source`] gives:
//! `plugin_file.unix.rs` reads them from the file system, and a test
//! supplies its own through [`Check::unix`]. Each of the two files is
//! resolved through any symbolic link first, and what it resolves to is
//! checked:
//!
//! - it is a regular file, and the executable has an execute bit;
//! - it is owned by the user or by root, and neither group nor others may
//!   write it;
//! - the folder its name is in and the folder its target is in are owned
//!   and kept the same way.
//!
//! What the check does not cover: the folders above those, and a change
//! made after it by the user or by root. It reads and never repairs.
//!
//! Windows has no form yet (#2440): there every plugin that is installed is
//! refused with [`Unchecked::NoForm`].
use std::{
    fmt, io,
    path::{Path, PathBuf},
    sync::Arc,
};

/// One of a plugin's two files.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum File {
    Executable,
    Metadata,
}

/// What a check found fault with: one of the two files, or a folder one of
/// them is in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Part {
    Executable,
    Metadata,
    Folder,
}

impl From<File> for Part {
    fn from(file: File) -> Self {
        match file {
            File::Executable => Self::Executable,
            File::Metadata => Self::Metadata,
        }
    }
}

/// Why a plugin's files fail the check.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    Missing(File),
    /// Not a regular file, or an executable with no execute bit.
    NotRegular(File),
    /// Someone other than the user and root could change the part.
    Replaceable(Part, How),
    /// Nothing was found wrong, because not everything was examined.
    Unchecked(Unchecked),
}

/// How someone other than the user and root could change a part.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum How {
    /// It is owned by neither the user nor root.
    OwnedByAnother,
    /// Group or others may write it.
    Writable,
}

/// Why a check examined less than everything.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unchecked {
    /// A file or a folder could not be examined.
    Unreadable,
    /// This platform has no form of the check yet, so no plugin passes.
    NoForm,
}

/// What is at a path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    File,
    Folder,
    Other,
}

/// What the Unix form reads of one path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Facts {
    pub kind: Kind,
    /// The owner's user ID.
    pub owner: u32,
    /// The permission bits.
    pub mode: u32,
}

/// Where the Unix form's file facts come from.
pub trait Source: fmt::Debug + Send + Sync {
    /// The user ID the host runs as.
    fn user(&self) -> u32;
    /// `path` with every symbolic link in it resolved.
    fn resolved(&self, path: &Path) -> io::Result<PathBuf>;
    /// The facts of what `path` leads to.
    fn facts(&self, path: &Path) -> io::Result<Facts>;
}

/// A plugin file check: this platform's own, or the Unix form over
/// supplied facts.
#[derive(Clone, Debug)]
pub struct Check(Option<Arc<dyn Source>>);

impl Check {
    /// This platform's check of the real files.
    pub fn real() -> Self {
        Self(None)
    }

    /// The Unix form over the facts `source` gives, on any platform.
    pub fn unix(source: impl Source + 'static) -> Self {
        Self(Some(Arc::new(source)))
    }

    /// Checks the plugin whose files are `executable` and `metadata`.
    /// Nothing is remembered: every call reads the facts afresh.
    pub fn run(&self, executable: &Path, metadata: &Path) -> Result<(), Refusal> {
        match &self.0 {
            None => os::check(executable, metadata),
            Some(source) => unix_form(source.as_ref(), executable, metadata),
        }
    }
}

const ROOT: u32 = 0;
/// The permission bits that let group or others write.
const OTHERS_WRITE: u32 = 0o022;
const EXECUTE: u32 = 0o111;

fn unix_form(source: &dyn Source, executable: &Path, metadata: &Path) -> Result<(), Refusal> {
    file(source, executable, File::Executable)?;
    file(source, metadata, File::Metadata)
}

/// One file's checks: what it resolves to, then both folders.
fn file(source: &dyn Source, path: &Path, file: File) -> Result<(), Refusal> {
    let target = source
        .resolved(path)
        .map_err(|error| absent(&error, file))?;
    itself(source, &target, file)?;
    folders(source, [path, &target])
}

fn absent(error: &io::Error, file: File) -> Refusal {
    if error.kind() == io::ErrorKind::NotFound {
        Refusal::Missing(file)
    } else {
        Refusal::Unchecked(Unchecked::Unreadable)
    }
}

/// The checks of what a file resolves to.
fn itself(source: &dyn Source, target: &Path, file: File) -> Result<(), Refusal> {
    let facts = examined(source, target)?;
    if !regular(facts, file) {
        return Err(Refusal::NotRegular(file));
    }
    kept(source, facts, file.into())
}

/// The checks of the folders that hold a file's name and its target.
fn folders(source: &dyn Source, paths: [&Path; 2]) -> Result<(), Refusal> {
    for folder in paths.into_iter().filter_map(Path::parent) {
        kept(source, examined(source, folder)?, Part::Folder)?;
    }
    Ok(())
}

fn examined(source: &dyn Source, path: &Path) -> Result<Facts, Refusal> {
    let unreadable = |_| Refusal::Unchecked(Unchecked::Unreadable);
    source.facts(path).map_err(unreadable)
}

fn regular(facts: Facts, file: File) -> bool {
    let runs = file == File::Metadata || facts.mode & EXECUTE != 0;
    facts.kind == Kind::File && runs
}

/// Whether only the user and root can change `part`.
fn kept(source: &dyn Source, facts: Facts, part: Part) -> Result<(), Refusal> {
    if facts.owner != source.user() && facts.owner != ROOT {
        return Err(Refusal::Replaceable(part, How::OwnedByAnother));
    }
    if facts.mode & OTHERS_WRITE != 0 {
        return Err(Refusal::Replaceable(part, How::Writable));
    }
    Ok(())
}

#[cfg(unix)]
#[path = "plugin_file.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "plugin_file.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
