//! `c2 config set` and `c2 config unset` (#1058, #1059; resolution
//! #1037): the only commands that write `config.toml`. The edit is
//! `climon2-core`'s, text in and text out; here the file is read, and the
//! new text swapped in whole or, with no file, made into one.
//!
//! - **Writing.** The text goes to a temporary file only the user can
//!   read, beside the file, which is then renamed over it: the file is
//!   the old one or the new one, never part of either. The new file has
//!   the old one's permissions. A file the user may not write is refused.
//! - **No file.** `set` makes one only the user can read. It is written
//!   whole under a temporary name and then given its own name, which
//!   fails when anything has that name by then: a file made meanwhile is
//!   never replaced, and no part of a file is ever at `config.toml`. A
//!   climon2 home that is missing is made first, as a private folder.
//! - **A symbolic link** is followed: the file it points at is replaced,
//!   with the temporary file beside that file, and the link stays.
//! - **Another program may hold the file** for a moment on Windows: the
//!   read waits up to a second for it, and so does the write (#1259).
//! - **No home owner check**, no log and no owner record: a changed
//!   setting harms no session of another host.
use crate::Error;
use climon2_core::{
    config::{
        ConfigError,
        edit::{self, Change, Request},
    },
    exit::CLIMON2_ERROR,
    layout::HomeLayout,
};
use climon2_platform::{home, patience::Patience, private};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions, Permissions},
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Makes `change` to the setting at `path` and says what it did. A
/// refusal, or a write that fails, leaves the file as it was.
pub fn run(path: &str, change: &Change) -> Result<u32, Error> {
    let home = home::named()?;
    let link = home.config();
    let file = link.display().to_string();
    let found = read(&link).map_err(unreadable)?;
    let request = Request {
        file: &file,
        path,
        change,
        held: climon2_config::admissible,
    };
    let text = found.as_ref().map(|(_, text)| text.as_slice());
    let outcome = edit::apply(&request, text).map_err(failed)?;
    let target = found.as_ref().map(|(target, _)| target.as_path());
    let written = outcome
        .text
        .as_ref()
        .map_or(Ok(()), |text| store(&home, target, text.as_bytes()));
    written.map_err(|error| failed(format!("cannot write {file}: {error}")))?;
    outcome.lines.iter().for_each(|line| println!("{line}"));
    Ok(0)
}

/// The file `link` names, through any symbolic links, and its bytes;
/// `None` when there is none.
fn read(link: &Path) -> io::Result<Option<(PathBuf, Vec<u8>)>> {
    present(Patience::default().attempt(link, || resolved(link)))
}

/// The file `link` names, through any symbolic links, and its bytes.
fn resolved(link: &Path) -> io::Result<(PathBuf, Vec<u8>)> {
    let target = fs::canonicalize(link)?;
    let text = fs::read(&target)?;
    Ok((target, text))
}

/// `found`, with a file that is not there as `None`.
fn present<T>(found: io::Result<T>) -> io::Result<Option<T>> {
    match found {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Puts `bytes` in the `config.toml` of `home`: over the file `target`
/// it was read from, or as a new file when there was none.
fn store(home: &HomeLayout, target: Option<&Path>, bytes: &[u8]) -> io::Result<()> {
    match target {
        Some(target) => replace(target, bytes, |from, to| fs::rename(from, to)),
        None => create(home, bytes, |from, to| fs::hard_link(from, to)),
    }
}

/// Replaces the file `target` with `bytes`, keeping its permissions: a
/// private temporary file beside it is written, then renamed over it by
/// `rename`. A failure leaves `target` as it was and no temporary file.
fn replace(
    target: &Path,
    bytes: &[u8],
    rename: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let mut patience = Patience::default();
    let permissions = patience.attempt(target, || writable(target))?;
    staged(target, bytes, Some(permissions), |from, to| {
        patience.attempt(target, || rename(from, to))
    })
}

/// Makes the `config.toml` of `home`, which has none, holding `bytes`,
/// and the home itself when it is missing. The file is written whole
/// under a temporary name and `link` then gives it its own name, which
/// must fail when anything has that name already. A failure leaves no
/// `config.toml` and no temporary file.
fn create(
    home: &HomeLayout,
    bytes: &[u8],
    link: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    folder(home.root())?;
    staged(&home.config(), bytes, None, |temporary, file| {
        Patience::default().attempt(file, || link(temporary, file))?;
        // The file now has both names: one that stays costs nothing but
        // the name, so the change is not failed for it.
        let _ = fs::remove_file(temporary);
        Ok(())
    })
}

/// The climon2 home at `root`, made as a private folder when nothing is
/// there. One that exists is used as it is, as every command uses it.
fn folder(root: &Path) -> io::Result<()> {
    if fs::metadata(root).is_ok() {
        return Ok(());
    }
    root.parent().map_or(Ok(()), fs::create_dir_all)?;
    private::private_directory(root)
}

/// Writes `bytes` to this process's temporary file beside `target` and
/// has `publish` put that file at `target`. A failure removes the
/// temporary file.
fn staged(
    target: &Path,
    bytes: &[u8],
    permissions: Option<Permissions>,
    publish: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let temporary = temporary(target);
    // Only an earlier process with this pid, ended before its rename, can
    // have left one.
    let _ = fs::remove_file(&temporary);
    let written = write(&temporary, bytes, permissions);
    let written = written.and_then(|()| publish(&temporary, target));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// The permissions of `target`, once this user is known to be allowed to
/// write it: a rename would replace even a file they may not.
fn writable(target: &Path) -> io::Result<Permissions> {
    let file = OpenOptions::new().write(true).open(target)?;
    Ok(file.metadata()?.permissions())
}

/// This process's temporary file for `target`, so two commands at once
/// never write the same one.
fn temporary(target: &Path) -> PathBuf {
    let mut name = OsString::from(target);
    name.push(format!(".{}.tmp", std::process::id()));
    PathBuf::from(name)
}

/// A new file at `temporary` holding `bytes`, private while it is
/// written and, once it is whole, with `permissions` when there are any
/// to keep; never opened through a link or over an existing file.
fn write(temporary: &Path, bytes: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
    let mut file = private::create_private_file(temporary)?;
    file.write_all(bytes)?;
    permissions.map_or(Ok(()), |permissions| file.set_permissions(permissions))?;
    file.sync_all()
}

fn unreadable(error: io::Error) -> Error {
    failed(ConfigError::Unreadable(error.to_string()))
}

fn failed(error: impl std::fmt::Display) -> Error {
    Error::new(CLIMON2_ERROR, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(folder: &Path) -> Vec<OsString> {
        let entries = fs::read_dir(folder).unwrap();
        entries.map(|entry| entry.unwrap().file_name()).collect()
    }

    #[test]
    fn a_failed_rename_leaves_the_old_file_and_no_temporary_file() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("config.toml");
        fs::write(&target, "old").unwrap();
        let refused = replace(&target, b"new", |from, _| {
            assert_eq!(fs::read(from).unwrap(), b"new");
            assert_eq!(from, temporary(&target));
            Err(io::Error::other("no rename today"))
        });
        assert_eq!(refused.unwrap_err().to_string(), "no rename today");
        assert_eq!(fs::read(&target).unwrap(), b"old");
        assert_eq!(names(folder.path()), ["config.toml"]);
    }

    fn home(folder: &Path) -> HomeLayout {
        HomeLayout::at(&folder.join("home")).unwrap()
    }

    #[test]
    fn a_new_file_never_replaces_one_made_meanwhile() {
        let folder = tempfile::tempdir().unwrap();
        let home = home(folder.path());
        let made = create(&home, b"new", |from, to| {
            // Another command makes the file after this one found none.
            fs::write(to, "theirs")?;
            fs::hard_link(from, to)
        });
        assert_eq!(made.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(home.config()).unwrap(), b"theirs");
        assert_eq!(names(home.root()), ["config.toml"]);
    }

    #[test]
    fn a_new_file_is_whole_before_it_has_its_name() {
        let folder = tempfile::tempdir().unwrap();
        let home = home(folder.path());
        let made = create(&home, b"new", |from, to| {
            assert_eq!(fs::read(from).unwrap(), b"new");
            assert_eq!(from, temporary(to));
            assert!(!to.exists());
            Err(io::Error::other("no link today"))
        });
        assert_eq!(made.unwrap_err().to_string(), "no link today");
        assert_eq!(names(home.root()), [] as [&str; 0]);
        create(&home, b"new", |from, to| fs::hard_link(from, to)).unwrap();
        assert_eq!(fs::read(home.config()).unwrap(), b"new");
        assert_eq!(names(home.root()), ["config.toml"]);
    }

    #[test]
    fn a_temporary_file_an_ended_process_left_does_not_stop_the_write() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("config.toml");
        fs::write(&target, "old").unwrap();
        fs::write(temporary(&target), "half").unwrap();
        replace(&target, b"new", |from, to| fs::rename(from, to)).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(names(folder.path()), ["config.toml"]);
    }
}
