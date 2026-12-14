//! `c2 config set` and `c2 config unset` (#1058; resolution #1037): the
//! only commands that write `config.toml`. The edit is `climon2-core`'s,
//! text in and text out; here the file is read, and the new text swapped
//! in whole.
//!
//! - **Writing.** The text goes to a temporary file only the user can
//!   read, beside the file, which is then renamed over it: the file is
//!   the old one or the new one, never part of either. The new file has
//!   the old one's permissions. A file the user may not write is refused.
//! - **A symbolic link** is followed: the file it points at is replaced,
//!   with the temporary file beside that file, and the link stays.
//! - **No home owner check**, no log and no owner record: a changed
//!   setting harms no session of another host.
use crate::Error;
use climon2_core::{
    config::{
        ConfigError,
        edit::{self, Change, Request},
    },
    exit::CLIMON2_ERROR,
};
use climon2_platform::{home, private};
use std::{
    ffi::OsString,
    fs::{self, OpenOptions, Permissions},
    io::{self, Write},
    path::{Path, PathBuf},
};

/// Makes `change` to the setting at `path` and says what it did. A
/// refusal, or a write that fails, leaves the file as it was.
pub fn run(path: &str, change: &Change) -> Result<u32, Error> {
    let link = home::named()?.config();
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
    let target = found.as_ref().map(|(target, _)| target);
    let written = outcome
        .text
        .as_ref()
        .zip(target)
        .map_or(Ok(()), |(text, target)| {
            replace(target, text.as_bytes(), |from, to| fs::rename(from, to))
        });
    written.map_err(|error| failed(format!("cannot write {file}: {error}")))?;
    outcome.lines.iter().for_each(|line| println!("{line}"));
    Ok(0)
}

/// The file `link` names, through any symbolic links, and its bytes;
/// `None` when there is none.
fn read(link: &Path) -> io::Result<Option<(PathBuf, Vec<u8>)>> {
    let found = fs::canonicalize(link).and_then(|target| {
        let text = fs::read(&target)?;
        Ok((target, text))
    });
    match found {
        Ok(found) => Ok(Some(found)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Replaces the file `target` with `bytes`, keeping its permissions: a
/// private temporary file beside it is written, then renamed over it by
/// `rename`. A failure leaves `target` as it was and no temporary file.
fn replace(
    target: &Path,
    bytes: &[u8],
    rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let permissions = writable(target)?;
    let temporary = temporary(target);
    // Only an earlier process with this pid, ended before its rename, can
    // have left one.
    let _ = fs::remove_file(&temporary);
    let written = write(&temporary, bytes, permissions);
    let written = written.and_then(|()| rename(&temporary, target));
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
/// written and with `permissions` once it is whole; never opened through
/// a link or over an existing file.
fn write(temporary: &Path, bytes: &[u8], permissions: Permissions) -> io::Result<()> {
    let mut file = private::create_private_file(temporary)?;
    file.write_all(bytes)?;
    file.set_permissions(permissions)?;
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
