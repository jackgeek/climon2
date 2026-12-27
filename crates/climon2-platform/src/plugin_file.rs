//! The plugin file check seam (#2389, spec #2370 "The check before every
//! start"): whether a transport plugin's two files are the ones their user
//! installed. A host makes it before every start of a plugin, and a list
//! of plugins makes it too.
//!
//! Each platform's form can be made anywhere, over facts a test supplies.
//! The Unix form is here, over file facts a [`Source`] gives:
//! `plugin_file.unix.rs` reads them from the file system, and a test
//! supplies its own through [`Check::unix`]. Each of the two files is
//! resolved through any symbolic link first, and what it resolves to is
//! checked:
//!
//! - it is a regular file, and the executable is one its user may run;
//! - it is owned by the user or by root, and neither group nor others may
//!   write it;
//! - the folder its name is in, the folder of every link on the way and
//!   the folder its target is in are owned and kept the same way.
//!
//! A check that passes gives the two paths it resolved and checked
//! ([`Checked`]), and a host reads and starts those, not the names.
//!
//! What the check does not cover: the folders above those, and a change
//! made after it by the user or by root. It comes before the use, so it
//! cannot bind what happens to a file afterwards: the host starts a
//! program by the path that was checked, not from a file it holds open.
//! It reads and never repairs.
//!
//! The Windows form (#2440) is in `plugin_file.access.rs`. It follows no
//! link: a file, or the folder it is in, that is one is refused. The two
//! files and their folder must be owned by the user, Administrators, SYSTEM
//! or TrustedInstaller, and let nobody else do more than read and execute
//! them. A refusal carries the path at fault and the account. Everything
//! said above of what the check does not cover holds there too.
use std::{
    borrow::Cow,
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
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Refusal {
    Missing(File),
    /// Not a regular file, or an executable its user may not run.
    NotRegular(File),
    /// Someone other than the user and root could change the part.
    Replaceable(Part, How),
    /// On Windows, a file or folder is a link, or someone other than the
    /// user and those Windows trusts could change it.
    Exposed(Exposed),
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
    /// Where the symbolic link at `path` leads, as a path of its own, or
    /// `None` when what is at `path` is no link.
    fn link(&self, path: &Path) -> io::Result<Option<PathBuf>>;
    /// The facts of what `path` leads to.
    fn facts(&self, path: &Path) -> io::Result<Facts>;
}

/// The two files of a plugin that passed the check, as the paths the
/// check resolved them to and examined: the ones to read and to start.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Checked {
    pub executable: PathBuf,
    pub metadata: PathBuf,
}

/// A plugin file check: this platform's own, or either form over supplied
/// facts.
#[derive(Clone, Debug)]
pub struct Check(Form);

#[derive(Clone, Debug)]
enum Form {
    Real,
    Unix(Arc<dyn Source>),
    Windows(Arc<dyn AccessSource>),
}

impl Check {
    /// This platform's check of the real files.
    pub fn real() -> Self {
        Self(Form::Real)
    }

    /// The Unix form over the facts `source` gives, on any platform.
    pub fn unix(source: impl Source + 'static) -> Self {
        Self(Form::Unix(Arc::new(source)))
    }

    /// The Windows form over the facts `source` gives, on any platform.
    pub fn windows(source: impl AccessSource + 'static) -> Self {
        Self(Form::Windows(Arc::new(source)))
    }

    /// Checks the plugin whose files are `executable` and `metadata`,
    /// giving the paths it resolved them to. Nothing is remembered: every
    /// call reads the facts afresh.
    pub fn run(&self, executable: &Path, metadata: &Path) -> Result<Checked, Refusal> {
        match &self.0 {
            Form::Real => os::check(executable, metadata),
            Form::Unix(source) => unix_form(source.as_ref(), executable, metadata),
            Form::Windows(source) => access::check(source.as_ref(), executable, metadata),
        }
    }

    /// `file_name`, found in a folder, as the name a plugin's files are
    /// looked up by: in lower case on Windows, where the file system ignores
    /// case, and as it is elsewhere. Only the letters `A` to `Z` change, so
    /// no other character ever becomes one of a plugin's name.
    pub fn looked_up_as<'a>(&self, file_name: &'a str) -> Cow<'a, str> {
        let ignores_case = match &self.0 {
            Form::Real => os::IGNORES_CASE,
            Form::Unix(_) => false,
            Form::Windows(_) => true,
        };
        if ignores_case {
            file_name.to_ascii_lowercase().into()
        } else {
            file_name.into()
        }
    }
}

const ROOT: u32 = 0;
/// The permission bits that let group or others write.
const OTHERS_WRITE: u32 = 0o022;
/// The permission bits that let the owner, the group and others run.
const EXECUTE: u32 = 0o111;
const OWNER_EXECUTE: u32 = 0o100;
const OTHERS_EXECUTE: u32 = 0o011;

/// The most symbolic links the check follows from one name. No operating
/// system follows a longer chain.
const MOST_LINKS: usize = 40;

const UNREADABLE: Refusal = Refusal::Unchecked(Unchecked::Unreadable);

fn unix_form(source: &dyn Source, executable: &Path, metadata: &Path) -> Result<Checked, Refusal> {
    Ok(Checked {
        executable: file(source, executable, File::Executable)?,
        metadata: file(source, metadata, File::Metadata)?,
    })
}

/// One file's checks: what it resolves to, then the folder of each name
/// on the way to it. Gives what it resolves to.
fn file(source: &dyn Source, path: &Path, file: File) -> Result<PathBuf, Refusal> {
    let found = found(source, path).map_err(|error| absent(&error, file))?;
    let (target, mut names) = found.ok_or(UNREADABLE)?;
    itself(source, &target, file)?;
    names.push(target.clone());
    folders(source, &names)?;
    Ok(target)
}

/// What `path` resolves to, with the names on the way to it.
fn found(source: &dyn Source, path: &Path) -> io::Result<Option<(PathBuf, Vec<PathBuf>)>> {
    let target = source.resolved(path)?;
    Ok(names(source, path)?.map(|names| (target, names)))
}

fn absent(error: &io::Error, file: File) -> Refusal {
    if error.kind() == io::ErrorKind::NotFound {
        Refusal::Missing(file)
    } else {
        UNREADABLE
    }
}

/// `path` and then each name a symbolic link on the way from it leads to,
/// up to the first that is no link. There is none to give when the links
/// do not end within [`MOST_LINKS`].
fn names(source: &dyn Source, path: &Path) -> io::Result<Option<Vec<PathBuf>>> {
    let mut names = vec![path.to_owned()];
    for _ in 0..=MOST_LINKS {
        match source.link(&names[names.len() - 1])? {
            Some(next) => names.push(next),
            None => return Ok(Some(names)),
        }
    }
    Ok(None)
}

/// The checks of what a file resolves to.
fn itself(source: &dyn Source, target: &Path, file: File) -> Result<(), Refusal> {
    let facts = examined(source, target)?;
    if !regular(source.user(), facts, file) {
        return Err(Refusal::NotRegular(file));
    }
    kept(source, facts, file.into())
}

/// The checks of the folder that holds each of `names`.
fn folders(source: &dyn Source, names: &[PathBuf]) -> Result<(), Refusal> {
    for folder in names.iter().filter_map(|name| name.parent()) {
        kept(source, examined(source, folder)?, Part::Folder)?;
    }
    Ok(())
}

fn examined(source: &dyn Source, path: &Path) -> Result<Facts, Refusal> {
    source.facts(path).map_err(|_| UNREADABLE)
}

fn regular(user: u32, facts: Facts, file: File) -> bool {
    let runs = file == File::Metadata || runs(user, facts);
    facts.kind == Kind::File && runs
}

/// Whether `user` may run a file with `facts`: by its owner's bit when
/// the file is the user's own, and by any bit when the user is root. For
/// a file of root's the group's bit or the others' bit serves, since the
/// facts do not say which groups the user is in.
fn runs(user: u32, facts: Facts) -> bool {
    let serving = if user == ROOT {
        EXECUTE
    } else if facts.owner == user {
        OWNER_EXECUTE
    } else {
        OTHERS_EXECUTE
    };
    facts.mode & serving != 0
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

#[path = "plugin_file.access.rs"]
mod access;
pub use access::{AccessFacts, AccessSource, Exposed, Exposure, Grant, Sid};

// Neutral, so every platform builds, tests and mutates its rules.
#[allow(dead_code, reason = "Only plugin_file.windows.rs has a list to read.")]
#[path = "plugin_file.access_list.rs"]
mod access_list;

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
