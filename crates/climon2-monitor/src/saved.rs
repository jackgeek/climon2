//! How the monitor reads and writes a file it saves in a climon2 home
//! (docs/for-humans/behaviour/monitor/saved-files.md, "Reading" and
//! "Writing"): the preferences file and the saved key bindings file (#849,
//! #853). The rules both files share are here once (#974):
//!
//! - **What cannot be read is left alone.** A file that is there but cannot
//!   be read, after up to a second on Windows, does not count as missing
//!   and is never replaced: not by a save that cannot read it, and not by
//!   any save of a run that could not read it at start-up (#1259,
//!   [`SavedFile::save`]).
//! - **What counts as missing.** A file that was read but is not TOML or
//!   has no whole-number `version` of at least 1 ([`open`]).
//! - **Nothing is lost.** A file that counts as missing but is there may be
//!   another release's. Before a new one replaces it, it is kept beside it
//!   as `<name>.1.bak`, or the next number nothing has yet; when it cannot
//!   be kept it is not replaced.
//! - **`version` never goes down.** A write leaves a version higher than
//!   this release's as it is.
//! - **Whole files only.** A new file that only the user can read is
//!   written beside the old one, then renamed over it, so it is never seen
//!   half written.
use climon2_core::{config::edit, preferences::Field};
use climon2_platform::{patience::Patience, private, process};
use std::{
    ffi::{OsStr, OsString},
    fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use toml_edit::{DocumentMut, Item};

/// A value of a saved file, and a list of them.
pub use toml_edit::{Array, Value};

const VERSION: &str = "version";

/// A saved file that can be used: TOML with a valid `version`.
#[derive(Debug)]
pub struct Saved {
    /// The file's text, which a change edits.
    pub text: String,
    /// The text as TOML, to read values from. It is not for writing back:
    /// printed, it does not keep every byte (#965).
    pub document: DocumentMut,
    version: i64,
}

impl Saved {
    /// Gives `take` the value of each of `fields` that the file holds, and
    /// returns the problem of the first one that `take` says is wrong. Any
    /// other field is ignored: one a later release added, or one climon2 no
    /// longer uses.
    pub fn read<'a>(
        &self,
        fields: &'a [Field],
        mut take: impl FnMut(&'a Field, &Value) -> bool,
    ) -> Option<String> {
        let mut problem = None;
        for field in fields {
            let Some(item) = self.document.get(field.name) else {
                continue;
            };
            if !item.as_value().is_some_and(|value| take(field, value)) {
                problem.get_or_insert_with(|| format!("{} must be {}", field.name, field.kind));
            }
        }
        problem
    }
}

/// The file `text` with the field `name` now `value`, a TOML literal, and
/// every other byte as it was. A field written as a table, as only a
/// mistake by hand can, is first taken out; that alone may change the
/// layout around it.
pub fn with_field(text: &str, name: &str, value: &str) -> Option<String> {
    let put = |text: &str| edit::put(text, &[name], value);
    put(text).or_else(|| {
        let mut document: DocumentMut = text.parse().ok()?;
        document.remove(name)?;
        put(&document.to_string())
    })
}

/// Why a saved file that is there cannot be used.
#[derive(Debug)]
pub enum Unusable {
    /// It could not be read: what it holds is not known.
    Unread(String),
    /// It was read and counts as missing.
    Invalid(String),
}

impl fmt::Display for Unusable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::Unread(why) | Self::Invalid(why)) = self;
        formatter.write_str(why)
    }
}

/// A saved file as a start found it.
pub struct Opened {
    /// What saves changes to it.
    pub file: SavedFile,
    /// What it held; `None` when there was none.
    pub found: Result<Option<Saved>, Unusable>,
}

/// Reads the saved file at `path` for a start, which waits for all its
/// files together with one `patience`.
pub fn open(path: PathBuf, patience: &mut Patience) -> Opened {
    let found = read(&path, patience);
    let unread = matches!(found, Err(Unusable::Unread(_)));
    Opened {
        file: SavedFile { path, unread },
        found,
    }
}

/// A saved file for the rest of the run that read it at start-up.
#[derive(Debug)]
pub struct SavedFile {
    path: PathBuf,
    /// It was there and could not be read, so this run knows nothing of
    /// what it holds and never writes it.
    unread: bool,
}

impl SavedFile {
    /// Whether the file was there at start-up and could not be read.
    pub fn unread(&self) -> bool {
        self.unread
    }

    /// Saves one change to the file, which is read again first. `change`
    /// makes it to the text of a file that can be used, whose version is
    /// raised to `version` if it is lower. Without such a file a new one is
    /// made: `version`, then what `fresh` gives; a file that counts as
    /// missing but is there is kept as a backup first. A file that cannot be
    /// read, now or at start-up, is not replaced. A failed save leaves the
    /// file as it was.
    pub fn save(
        &self,
        version: i64,
        change: impl FnOnce(&str) -> Option<String>,
        fresh: impl FnOnce() -> String,
    ) -> io::Result<()> {
        if self.unread {
            let name = name(&self.path);
            let why = format!("{name} could not be read when the monitor started");
            return Err(io::Error::other(why));
        }
        save(&self.path, version, change, fresh)
    }
}

fn read(path: &Path, patience: &mut Patience) -> Result<Option<Saved>, Unusable> {
    match patience.attempt(path, || fs::read(path)) {
        Ok(bytes) => parsed(bytes).map(Some).map_err(Unusable::Invalid),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => {
            let why = format!("cannot read {}: {error}", name(path));
            Err(Unusable::Unread(why))
        }
    }
}

fn parsed(bytes: Vec<u8>) -> Result<Saved, String> {
    let text = String::from_utf8(bytes).map_err(|_| "not TOML: invalid UTF-8".to_owned())?;
    let document = text
        .parse::<DocumentMut>()
        .map_err(|error| format!("not TOML: {}", error.message().trim_end()))?;
    let version = document.get(VERSION).and_then(Item::as_integer);
    let version = version
        .filter(|version| *version >= 1)
        .ok_or("version is missing or not a whole number of at least 1")?;
    Ok(Saved {
        text,
        document,
        version,
    })
}

/// [`SavedFile::save`] for a file this run may write. Its read and its
/// replace wait for a holder together.
fn save(
    path: &Path,
    version: i64,
    change: impl FnOnce(&str) -> Option<String>,
    fresh: impl FnOnce() -> String,
) -> io::Result<()> {
    let new = || format!("{VERSION} = {version}\n{}", fresh());
    let mut patience = Patience::default();
    match read(path, &mut patience) {
        Ok(Some(saved)) => {
            let text = saved.raised(version).and_then(|text| change(&text));
            replace_changed(path, text, &mut patience)
        }
        Ok(None) => replace(path, new().as_bytes(), &mut patience),
        Err(Unusable::Invalid(_)) => {
            let link = |from: &Path, to: &Path| fs::hard_link(from, to);
            replace_keeping(path, new().as_bytes(), &mut patience, link)
        }
        Err(Unusable::Unread(why)) => Err(io::Error::other(why)),
    }
}

/// Replaces the file at `path` with its changed `text`, unless the change
/// could not be made.
fn replace_changed(path: &Path, text: Option<String>, patience: &mut Patience) -> io::Result<()> {
    let text = text.ok_or_else(|| {
        let name = name(path);
        io::Error::other(format!("{name} cannot be changed in place"))
    })?;
    replace(path, text.as_bytes(), patience)
}

impl Saved {
    /// The text with at least `version`.
    fn raised(self, version: i64) -> Option<String> {
        if self.version < version {
            edit::put(&self.text, &[VERSION], &version.to_string())
        } else {
            Some(self.text)
        }
    }
}

/// Replaces the file at `path` with `bytes`: written to a private temporary
/// file beside it, then renamed over it. What interrupted saves left there
/// is removed first, and a failed save removes what it wrote.
fn replace(path: &Path, bytes: &[u8], patience: &mut Patience) -> io::Result<()> {
    staged(path, bytes, |temporary| {
        patience.attempt(path, || fs::rename(temporary, path))
    })
}

/// As [`replace`], with the file at `path` kept as a backup first: `link`
/// gives it a second name, which needs no leave to read it, keeps `path`
/// there throughout, and must fail when anything has that name.
fn replace_keeping(
    path: &Path,
    bytes: &[u8],
    patience: &mut Patience,
    link: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    staged(path, bytes, |temporary| {
        let backup = keep(path, |from, to| patience.attempt(from, || link(from, to)))?;
        let renamed = patience.attempt(path, || fs::rename(temporary, path));
        renamed.inspect_err(|_| {
            // The file was not replaced, so it needs no second name.
            let _ = fs::remove_file(&backup);
        })?;
        tracing::info!(backup = %name(&backup), "unusable saved file kept as a backup");
        Ok(())
    })
}

/// Keeps the file at `path` as `<name>.<number>.bak` beside it, with the
/// first number nothing there has: the backup's path.
fn keep(path: &Path, mut link: impl FnMut(&Path, &Path) -> io::Result<()>) -> io::Result<PathBuf> {
    let mut number = 0_u64;
    loop {
        number += 1;
        let backup = beside(path, &format!("{number}.bak"));
        match link(path, &backup) {
            Ok(()) => return Ok(backup),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                let why = format!("cannot keep a backup of {}: {error}", name(path));
                return Err(io::Error::new(error.kind(), why));
            }
        }
    }
}

/// Writes `bytes` to this process's private temporary file beside `path`
/// and has `publish` put it at `path`. What interrupted saves left there is
/// removed first, and a failure removes the temporary file.
fn staged(
    path: &Path,
    bytes: &[u8],
    publish: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    remove_leftovers(path);
    let temporary = temporary(path);
    let saved = write_private(&temporary, bytes).and_then(|()| publish(&temporary));
    if saved.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    saved
}

/// The file name of `path`, as a message names it.
fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// `path` with `.` and `suffix` after its name.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(format!(".{suffix}"));
    PathBuf::from(name)
}

/// This process's temporary file for `path`, so two monitors saving in one
/// home never write the same one.
fn temporary(path: &Path) -> PathBuf {
    beside(path, &format!("{}.tmp", std::process::id()))
}

/// Removes the temporary files that saves interrupted before their rename
/// left beside `path`: those of processes no longer running, and this
/// process's own, which only an earlier process with its pid can have left.
/// Those of running processes may still be saving, so they stay.
fn remove_leftovers(path: &Path) {
    let Some(name) = path.file_name().and_then(OsStr::to_str) else {
        return;
    };
    let Some(entries) = path.parent().and_then(|home| fs::read_dir(home).ok()) else {
        return;
    };
    for entry in entries.flatten() {
        let leftover = temporary_pid(name, &entry.file_name())
            .is_some_and(|pid| pid == std::process::id() || ended(pid));
        if leftover {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The pid in `name`, if it names a temporary file of the file `saved`.
fn temporary_pid(saved: &str, name: &OsStr) -> Option<u32> {
    name.to_str()?
        .strip_prefix(saved)?
        .strip_prefix('.')?
        .strip_suffix(".tmp")?
        .parse()
        .ok()
}

/// Whether no process runs as `pid` any more. A failed check, as for another
/// user's process, is no evidence that it ended.
fn ended(pid: u32) -> bool {
    matches!(process::start_time(pid), Ok(None))
}

/// A new private file: on Unix readable and writable by its owner alone
/// whatever the umask, on Windows with the private descriptor; an existing
/// file or link at `path` is refused.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = private::create_private_file(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "saved.toml";

    /// A folder whose `saved.toml` holds `text`.
    fn holding(text: &str) -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(NAME);
        fs::write(&path, text).unwrap();
        (folder, path)
    }

    /// SET-06: each known field is given to its reader, the first wrong one
    /// is the problem whatever comes after it, and a field no release here
    /// knows is no problem. A field that is a table is wrong unseen.
    #[test]
    fn set06_the_first_wrong_field_is_the_problem() {
        use climon2_core::preferences::fields;
        let read = |text: &str| {
            let saved = parsed(text.as_bytes().to_vec()).unwrap();
            let mut seen = Vec::new();
            let problem = saved.read(fields(), |field, value| {
                seen.push(field.name);
                value.as_bool().is_some()
            });
            (seen, problem)
        };
        assert_eq!(read("version = 1\nlater = 3\n"), (vec![], None));
        let good = "version = 1\nbell = true\nchrome = false\n";
        assert_eq!(read(good), (vec!["chrome", "bell"], None));
        let bell = Some("bell must be true or false".to_owned());
        let wrong = "version = 1\nfirst_run_hint_shown = 2\nbell = 1\nchrome = true\n";
        let seen = vec!["chrome", "bell", "first_run_hint_shown"];
        assert_eq!(read(wrong), (seen, bell.clone()));
        assert_eq!(read("version = 1\n[bell]\non = true\n"), (vec![], bell));
    }

    /// SET-07: one field is changed or added and every other byte stays; a
    /// field that is a table gives way to its value.
    #[test]
    fn set07_a_field_is_changed_where_it_stands() {
        let put = |text| with_field(text, "bell", "true");
        assert_eq!(
            put("bell = false # b\r\nx=1").unwrap(),
            "bell = true # b\r\nx=1"
        );
        assert_eq!(put("x = 1\n").unwrap(), "x = 1\nbell = true\n");
        assert_eq!(
            put("x = 1\n[bell]\non = 1\n").unwrap(),
            "x = 1\nbell = true\n"
        );
        assert_eq!(put("bell = "), None);
    }

    /// Every name in `folder`, sorted.
    fn names(folder: &tempfile::TempDir) -> Vec<String> {
        let entries = fs::read_dir(folder.path()).unwrap();
        let mut names: Vec<String> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// SET-07: a write raises a lower version to the one given, and never
    /// lowers a higher one, even one written another way; the same version
    /// written another way stays as it is.
    #[test]
    fn set07_a_write_never_lowers_the_version() {
        for (before, after) in [
            ("version = 1 # v\r\n", "version = 2 # v\r\nx = 1\r\n"),
            ("version = 2 # v\n", "version = 2 # v\nx = 1\n"),
            ("version = 0x7 # v\n", "version = 0x7 # v\nx = 1\n"),
            ("version = 0x2 # v\n", "version = 0x2 # v\nx = 1\n"),
        ] {
            let (_folder, path) = holding(before);
            let add = |text: &str| edit::put(text, &["x"], "1");
            save(&path, 2, add, || unreachable!()).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), after);
        }
    }

    /// SET-07: a change that cannot be made writes nothing.
    #[test]
    fn set07_a_change_that_cannot_be_made_leaves_the_file() {
        let (folder, path) = holding("version = 1\n");
        let error = save(&path, 2, |_| None, || unreachable!()).unwrap_err();
        assert_eq!(error.to_string(), "saved.toml cannot be changed in place");
        assert_eq!(fs::read_to_string(&path).unwrap(), "version = 1\n");
        assert_eq!(names(&folder), [NAME]);
    }

    /// SET-06: when the backup cannot be made the file is not replaced, and
    /// nothing is left beside it.
    #[test]
    fn set06_a_file_that_cannot_be_kept_is_not_replaced() {
        let (folder, path) = holding("broken");
        let refused = |_: &Path, _: &Path| Err(io::ErrorKind::PermissionDenied.into());
        let error = replace_keeping(&path, b"new", &mut Patience::default(), refused).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        let error = error.to_string();
        assert!(
            error.starts_with("cannot keep a backup of saved.toml: "),
            "{error}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken");
        assert_eq!(names(&folder), [NAME]);
    }

    /// SET-06: a file that was kept but then not replaced is not left with
    /// a backup too, so failing saves do not pile them up. A folder cannot
    /// be replaced by a file, and the link here only says it was kept.
    #[test]
    fn set06_a_failed_replacement_leaves_no_backup() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(NAME);
        fs::create_dir(&path).unwrap();
        let link = |_: &Path, backup: &Path| fs::write(backup, "kept");
        assert!(replace_keeping(&path, b"new", &mut Patience::default(), link).is_err());
        assert!(path.is_dir());
        assert_eq!(names(&folder), [NAME]);
    }
}
