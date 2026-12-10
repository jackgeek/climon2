//! The home's running monitors, as their status files in `links/status/`
//! say (#793; spec #705 as amended on 2026-12-08; resolution #780, items 3
//! and 4). A monitor runs while it holds the lock beside its file, which is
//! tested with a shared try: so a `list` never takes a monitor's lock, and
//! two `list` runs at once never take each other for a monitor. A file
//! whose lock is free, or that is gone, is ignored. Nothing here makes,
//! changes or deletes a file.
use climon2_core::monitor_status::{self, FOLDER, Read};
use climon2_platform::{home_lock, key_storage::KeyStore};
use std::{fs, io, path::Path, time::SystemTime};

/// A running monitor, as its status file says.
#[derive(Debug)]
pub(super) enum Running {
    /// Its file as read, and when it was last written.
    Read(Read, SystemTime),
    /// Its file could not be used: damaged or unreadable.
    Unusable,
}

/// Every monitor running in the home whose links folder is `links`, in no
/// order; none when it has no status folder. A status folder that can't
/// be read is one monitor whose file can't be used, so `list` still
/// lists what the store says (#793).
pub(super) fn running(links: &Path) -> Vec<Running> {
    let folder = links.join(FOLDER);
    if !folder.exists() {
        return Vec::new();
    }
    let listed = KeyStore::open(&folder).and_then(|store| Ok((names(&folder)?, store)));
    match listed {
        Ok((names, store)) => names
            .iter()
            .filter_map(|name| monitor(&store, name))
            .collect(),
        Err(error) => vec![unusable(&folder, &error)],
    }
}

/// The name each status file in `folder` has, its `.json` left off: a
/// temporary file, whose name starts with a dot, is none.
fn names(folder: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder)? {
        let file = entry?.file_name().to_string_lossy().into_owned();
        let name = file
            .strip_suffix(".json")
            .filter(|_| !file.starts_with('.'));
        names.extend(name.map(str::to_owned));
    }
    Ok(names)
}

/// The monitor whose status file in `store` is named `name`, if it runs.
fn monitor(store: &KeyStore, name: &str) -> Option<Running> {
    let file = format!("{name}.json");
    match runs(&store.directory().join(format!("{name}.lock"))) {
        Ok(true) => read(store, &file),
        Ok(false) => None,
        Err(error) => Some(unusable(&store.directory().join(file), &error)),
    }
}

/// Whether a monitor holds the lock at `lock`: not when no one does, or
/// there is no lock file.
fn runs(lock: &Path) -> io::Result<bool> {
    match home_lock::shared(lock) {
        Ok(shared) => Ok(shared.is_none()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// The running monitor whose status file in `store` is `file`: none when
/// the file is gone, the monitor having ended meanwhile.
fn read(store: &KeyStore, file: &str) -> Option<Running> {
    let path = store.directory().join(file);
    let written = fs::symlink_metadata(&path).and_then(|metadata| metadata.modified());
    let read = store
        .load(file)
        .transpose()?
        .and_then(|bytes| monitor_status::decode(&bytes))
        .and_then(|read| Ok(Running::Read(read, written?)));
    Some(read.unwrap_or_else(|error| unusable(&path, &error)))
}

/// A running monitor whose status file at `path` could not be used for
/// `error`, which the log is told once.
fn unusable(path: &Path, error: &io::Error) -> Running {
    tracing::warn!(file = %path.display(), %error, "a running monitor's status file is not used");
    Running::Unusable
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Makes the lock file at `path` one whose lock can't be tried: a link
    /// on Unix, which is never followed, and a folder elsewhere.
    fn untestable(path: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink("elsewhere", path).unwrap();
        #[cfg(not(unix))]
        fs::create_dir(path).unwrap();
    }

    /// A lock that can't be tried is taken for a running monitor's whose
    /// file can't be used, and a temporary file is no monitor's.
    #[test]
    fn a_lock_that_cannot_be_tried_is_a_monitor_whose_file_is_not_used() {
        let directory = tempfile::tempdir().unwrap();
        let links = directory.path().join("links");
        KeyStore::open(&links).unwrap();
        let store = KeyStore::open(&links.join(FOLDER)).unwrap();
        let name = "0123456789abcdef0123456789abcdef";
        store.store(&format!("{name}.json"), b"{}").unwrap();
        store.store(&format!(".{name}.json"), b"{}").unwrap();
        untestable(&store.directory().join(format!("{name}.lock")));
        let running = running(&links);
        assert!(matches!(running[..], [Running::Unusable]), "{running:?}");
    }
}
