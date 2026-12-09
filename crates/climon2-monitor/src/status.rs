//! This monitor's status file and its lock (#792, porting #712's; spec
//! #705 as amended on 2026-12-08; resolution #780): every running monitor
//! of a home writes its link threads' last reports to an owner-only file of
//! its own in `links/status/`, `<name>.json`, and holds the lock on
//! `<name>.lock` beside it for as long as it runs. `<name>` is the
//! monitor's instance ID, 32 hexadecimal digits, so a status file matches
//! the relay's log line for that monitor. The operating system lets the
//! lock go when the monitor ends, however it ends, so a file whose lock is
//! free is stale. A starting monitor deletes the stale files it finds, a
//! temporary file a write cut short among them; a monitor that ends cleanly
//! removes its own file, then its lock. `c2 monitor list` deletes nothing.
//!
//! A sweep deletes a monitor's files only while it holds that monitor's
//! lock itself, so it never deletes a running monitor's. A monitor makes
//! its lock file before it locks it, and a sweep at that instant takes the
//! file for a stale one: on Unix the monitor then holds the lock of a
//! deleted file, and on Windows finds the file gone. Either way it makes
//! and locks its file again (`hold_with`), so a sweep never deletes the
//! files of a monitor that is starting.

use climon2_core::monitor_status::FOLDER;
use climon2_platform::{
    home_lock::{self, Held, Taken},
    key_storage::KeyStore,
};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// This monitor's status file, and the lock that says it runs.
#[derive(Debug)]
pub(crate) struct Own {
    store: KeyStore,
    name: String,
    /// Held until the monitor ends: removed then, if it ends cleanly.
    held: Option<Held>,
}

impl Own {
    /// The status file of a monitor starting now in the home whose links
    /// folder is `links`: the stale files there are deleted first, then
    /// the monitor holds a lock of its own, making the folder owner-only
    /// when it is missing, named `name`: its instance ID.
    pub(crate) fn start(links: &Path, name: String) -> io::Result<Self> {
        let store = KeyStore::open(&links.join(FOLDER))?;
        sweep(&store)?;
        let held = hold(&store, &name)?;
        Ok(Self {
            store,
            name,
            held: Some(held),
        })
    }

    /// Replaces this monitor's status file with `contents`.
    pub(crate) fn write(&self, contents: &[u8]) -> io::Result<()> {
        self.store.store(&file(&self.name), contents)
    }
}

impl Drop for Own {
    /// The monitor ends cleanly: its status file goes, then its lock.
    fn drop(&mut self) {
        let _ = fs::remove_file(self.store.directory().join(file(&self.name)));
        if let Some(held) = self.held.take() {
            let _ = held.remove(&lock(&self.store, &self.name));
        }
    }
}

/// Deletes the files of every monitor whose files `store` keeps that does
/// not run.
fn sweep(store: &KeyStore) -> io::Result<()> {
    for (name, files) in monitors(store)? {
        swept(store, &name, &files)?;
    }
    Ok(())
}

/// How many times a starting monitor makes and locks its file before it
/// gives up: each is lost only to a sweep that came between making its
/// lock file and locking it.
const ATTEMPTS: usize = 8;

/// The lock of the status file of the monitor named `name` in `store`,
/// held.
fn hold(store: &KeyStore, name: &str) -> io::Result<Held> {
    hold_with(store, name, |_| {})
}

/// [`hold`], with `between` run on each lock file once it is made and
/// before it is locked: the instant a sweep can take it for a stale one.
fn hold_with(store: &KeyStore, name: &str, mut between: impl FnMut(&Path)) -> io::Result<Held> {
    for _ in 0..ATTEMPTS {
        if let Some(held) = attempt(&lock(store, name), &mut between)? {
            return Ok(held);
        }
    }
    Err(io::Error::other("no status lock could be held"))
}

/// The lock of the file at `path`, made, then locked once `between` ran:
/// none when another holds it, or when the file was deleted meanwhile, so
/// that the lock held is not that of the file `path` names.
fn attempt(path: &Path, between: &mut impl FnMut(&Path)) -> io::Result<Option<Held>> {
    let opened = home_lock::open(path)?;
    between(path);
    let Some(held) = taken(opened.take())? else {
        return Ok(None);
    };
    Ok(held.names(path)?.then_some(held))
}

/// The lock an attempt took: none when another holds it or, on Windows,
/// its file was deleted before it was tried.
fn taken(taken: io::Result<Taken>) -> io::Result<Option<Held>> {
    match taken {
        Ok(Taken::Held(held)) => Ok(Some(held)),
        Ok(Taken::Busy(_)) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Every monitor's files in `store`, by the name they share:
/// `<name>.lock`, `<name>.json` and `.<name>.json.<random>.tmp`.
fn monitors(store: &KeyStore) -> io::Result<BTreeMap<String, Vec<PathBuf>>> {
    let mut monitors = BTreeMap::<_, Vec<_>>::new();
    for entry in fs::read_dir(store.directory())? {
        let path = entry?.path();
        let file_name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = file_name.trim_start_matches('.');
        let name = name.split_once('.').map_or(name, |(name, _)| name);
        monitors.entry(name.to_owned()).or_default().push(path);
    }
    Ok(monitors)
}

/// Deletes the files `files` of the monitor named `name` in `store` if it
/// does not run: if its lock is free. They are deleted while this sweep
/// holds that lock, so that no monitor holds it meanwhile, its lock file
/// last.
fn swept(store: &KeyStore, name: &str, files: &[PathBuf]) -> io::Result<()> {
    let lock = lock(store, name);
    let Taken::Held(held) = home_lock::take(&lock)? else {
        return Ok(());
    };
    for path in files.iter().filter(|path| **path != lock) {
        let _ = fs::remove_file(path);
    }
    let _ = held.remove(&lock);
    Ok(())
}

/// The lock of the monitor named `name`.
fn lock(store: &KeyStore, name: &str) -> PathBuf {
    store.directory().join(format!("{name}.lock"))
}

/// The status file of the monitor named `name`.
fn file(name: &str) -> String {
    format!("{name}.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A monitor instance ID, a new one each call.
    fn instance() -> String {
        static NEXT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("{next:032x}")
    }

    /// A home's links folder, in a folder of its own.
    fn links() -> (tempfile::TempDir, PathBuf) {
        let directory = tempfile::tempdir().unwrap();
        let links = directory.path().join("links");
        KeyStore::open(&links).unwrap();
        (directory, links)
    }

    /// The names of the files in the status folder of `links`, sorted.
    fn names(links: &Path) -> Vec<String> {
        let entries = fs::read_dir(links.join(FOLDER)).unwrap();
        let name = |entry: io::Result<fs::DirEntry>| {
            entry.unwrap().file_name().to_string_lossy().into_owned()
        };
        let mut names: Vec<_> = entries.map(name).collect();
        names.sort();
        names
    }

    /// The files of a monitor named `name` that was killed: its status
    /// file, its free lock and a temporary file a write cut short.
    fn killed(links: &Path, name: &str) {
        let store = KeyStore::open(&links.join(FOLDER)).unwrap();
        store.store(&file(name), b"{}").unwrap();
        drop(home_lock::take(&lock(&store, name)).unwrap());
        store
            .store(&format!(".{name}.json.0011.tmp"), b"cut")
            .unwrap();
    }

    /// #792: a monitor's file and lock are named by its instance ID; it
    /// writes the file, and once it ends cleanly neither is left.
    #[test]
    fn a_monitor_writes_its_own_file_and_leaves_nothing_when_it_ends() {
        let (_directory, links) = links();
        let own = Own::start(&links, instance()).unwrap();
        let name = own.name.clone();
        assert_eq!(names(&links), [format!("{name}.lock")]);
        own.write(b"written\n").unwrap();
        let path = links.join(FOLDER).join(file(&name));
        assert_eq!(fs::read(&path).unwrap(), b"written\n");
        assert_eq!(
            names(&links),
            [format!("{name}.json"), format!("{name}.lock")]
        );
        drop(own);
        assert_eq!(names(&links), Vec::<String>::new());
    }

    /// #792: a starting monitor deletes a killed monitor's files, and
    /// leaves a running one's alone, written or not.
    #[test]
    fn a_starting_monitor_deletes_the_stale_files_it_finds() {
        let (_directory, links) = links();
        let silent = Own::start(&links, instance()).unwrap();
        let writing = Own::start(&links, instance()).unwrap();
        writing.write(b"{}").unwrap();
        killed(&links, "00000000000000bb");
        assert_eq!(names(&links).len(), 6);
        let third = Own::start(&links, instance()).unwrap();
        let mut expected = vec![
            format!("{}.lock", silent.name),
            format!("{}.json", writing.name),
            format!("{}.lock", writing.name),
            format!("{}.lock", third.name),
        ];
        expected.sort();
        assert_eq!(names(&links), expected);
    }

    /// A stale monitor's file that cannot be deleted, here a folder where
    /// its status file would be, is left, and the start goes on.
    #[test]
    fn a_stale_file_that_cannot_be_deleted_is_left() {
        let (_directory, links) = links();
        let folder = links.join(FOLDER);
        KeyStore::open(&folder).unwrap();
        fs::create_dir(folder.join("00000000000000cc.json")).unwrap();
        let own = Own::start(&links, instance()).unwrap();
        assert!(names(&links).contains(&"00000000000000cc.json".to_owned()));
        drop(own);
        assert_eq!(names(&links), ["00000000000000cc.json"]);
    }

    /// A status folder that cannot be made fails the start.
    #[test]
    fn a_status_folder_that_cannot_be_made_fails_the_start() {
        let (_directory, links) = links();
        fs::write(links.join(FOLDER), "not a folder").unwrap();
        assert!(Own::start(&links, instance()).is_err());
    }

    /// A lock file that cannot be locked, here one replaced by a folder
    /// before it is locked, fails the start.
    #[test]
    fn a_status_lock_that_cannot_be_made_fails_the_start() {
        let (_directory, links) = links();
        let store = KeyStore::open(&links.join(FOLDER)).unwrap();
        let error = hold_with(&store, &instance(), |path| {
            let _ = fs::remove_file(path);
            let _ = fs::create_dir(path);
        });
        assert!(error.is_err(), "{error:?}");
    }

    /// #780, item 3 (#712, question 6): a sweep that runs while a starting
    /// monitor has made its lock file but not yet locked it takes that file
    /// for a stale one and deletes it. The starting monitor finds the lock
    /// it took no longer named by its path, or on Windows finds the file
    /// gone, and makes and locks its file again; its files then survive
    /// every sweep, while a killed monitor's are deleted.
    #[test]
    fn a_sweep_between_making_and_locking_spares_the_starting_monitor() {
        let (_directory, links) = links();
        killed(&links, "00000000000000ee");
        let store = KeyStore::open(&links.join(FOLDER)).unwrap();
        let mut swept_at = Vec::new();
        let name = "0123456789abcdef0123456789abcdef";
        let held = hold_with(&store, name, |path| {
            swept_at.push(path.to_owned());
            if swept_at.len() == 1 {
                sweep(&KeyStore::open(&links.join(FOLDER)).unwrap()).unwrap();
            }
        })
        .unwrap();
        assert_eq!(swept_at.len(), 2, "made and locked again: {swept_at:?}");
        assert!(held.names(&lock(&store, name)).unwrap());
        assert_eq!(names(&links), [format!("{name}.lock")]);
        sweep(&store).unwrap();
        assert_eq!(names(&links), [format!("{name}.lock")]);
    }

    /// A starting monitor whose lock a sweep holds tries again, and holds
    /// it once the sweep lets it go.
    #[test]
    fn a_starting_monitor_tries_again_while_its_lock_is_busy() {
        let (_directory, links) = links();
        let store = KeyStore::open(&links.join(FOLDER)).unwrap();
        let mut sweep = Vec::new();
        let name = instance();
        let held = hold_with(&store, &name, |path| {
            if sweep.is_empty() {
                sweep.push(home_lock::take(path).unwrap());
            } else {
                sweep.clear();
            }
        })
        .unwrap();
        assert!(held.names(&lock(&store, &name)).unwrap());
        assert!(sweep.is_empty(), "the lock was held at the first try");
    }

    /// A lock file gone before its lock was tried, as Windows tells it, is
    /// an attempt lost, and any other failure fails the start.
    #[test]
    fn a_lock_file_not_found_is_an_attempt_lost_and_any_other_failure_an_error() {
        let gone = io::Error::from(io::ErrorKind::NotFound);
        assert!(taken(Err(gone)).unwrap().is_none());
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        let error = taken(Err(denied)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }

    /// A starting monitor that holds no lock after every attempt fails to
    /// start, rather than trying for ever.
    #[test]
    fn a_monitor_that_never_holds_its_lock_fails_to_start() {
        let (_directory, links) = links();
        let store = KeyStore::open(&links.join(FOLDER)).unwrap();
        let mut held = Vec::new();
        let error = hold_with(&store, &instance(), |path| {
            held.push(home_lock::take(path).unwrap());
        })
        .unwrap_err();
        assert_eq!(error.to_string(), "no status lock could be held");
        assert_eq!(held.len(), ATTEMPTS);
    }
}
