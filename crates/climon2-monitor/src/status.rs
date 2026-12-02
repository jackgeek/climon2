//! Each running monitor's status file (#712; spec #705, S3): every monitor
//! of a home writes the live state of its own links to an owner-only file
//! of its own in `links/status/`, `<name>.json`, and holds the lock on
//! `<name>.lock` beside it for as long as it runs. `<name>` is the
//! monitor's instance ID, 32 hexadecimal digits, so a status file matches
//! the relay's log line for that monitor. The operating system
//! lets the lock go when the monitor ends, however it ends, so a file whose
//! lock is free is stale: `c2 monitor list` reads only the files of
//! monitors that run, and it and a starting monitor delete the stale files
//! they find, a temporary file a write cut short left among them.
//!
//! A sweep deletes a monitor's files only while it holds that monitor's
//! lock itself, so it never deletes a running monitor's. A monitor makes
//! its lock file before it locks it, and a sweep at that instant takes the
//! file for a stale one: on Unix the monitor then holds the lock of a
//! deleted file, and on Windows finds the file gone. Either way it makes
//! and locks its file again (`hold_with`). Should a later change keep the
//! ID across restarts, a restarted monitor takes over its own stale file,
//! since the sweep and the starter both try the lock first.

use climon2_core::pairing::{self, LinkStatus};
use climon2_platform::{
    home_lock::{self, Held, Taken},
    key_storage::KeyStore,
};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// The folder of the status files, in a home's `links/` folder.
pub(crate) const FOLDER: &str = "status";

/// This monitor's status file, and the lock that says it runs.
#[derive(Debug)]
pub(crate) struct Own {
    store: KeyStore,
    name: String,
    _held: Held,
    /// The states last written, once some are.
    written: Option<Vec<LinkStatus>>,
}

impl Own {
    /// The status file of a monitor starting now in the home whose links
    /// folder is `links`: the stale files there are deleted first, then
    /// the monitor holds a lock of its own, making the folder owner-only
    /// when it is missing, named `name`: its instance ID.
    pub(crate) fn start(links: &Path, name: String) -> io::Result<Self> {
        let store = KeyStore::open(&links.join(FOLDER))?;
        swept(&store)?;
        let held = hold(&store, &name)?;
        Ok(Self {
            store,
            name,
            _held: held,
            written: None,
        })
    }

    /// Writes `statuses` as this monitor's live link states, unless they
    /// are what it wrote last. States that could not be written are
    /// written at the next call.
    pub(crate) fn write(&mut self, statuses: Vec<LinkStatus>) {
        if self.written.as_ref() == Some(&statuses) {
            return;
        }
        match pairing::save_links_status(&self.store, &file(&self.name), &statuses) {
            Ok(()) => self.written = Some(statuses),
            Err(error) => tracing::warn!(%error, "links status not written"),
        }
    }
}

/// The live link states of every monitor that runs in the home whose
/// links folder is `links`, one list for each that has written its own;
/// the stale files found are deleted. A running monitor's damaged file is
/// skipped with a warning in the log. No status folder is made.
pub(crate) fn live(links: &Path) -> io::Result<Vec<Vec<LinkStatus>>> {
    let Some(store) = existing(links)? else {
        return Ok(Vec::new());
    };
    let running = swept(&store)?.into_iter();
    Ok(running.filter_map(|name| written(&store, &name)).collect())
}

/// What the running monitor named `name` wrote in `store`, if it wrote
/// anything that can be read: a file that cannot is skipped with a
/// warning.
fn written(store: &KeyStore, name: &str) -> Option<Vec<LinkStatus>> {
    pairing::load_links_status(store, &file(name)).unwrap_or_else(|error| {
        tracing::warn!(%error, monitor = name, "status file skipped");
        None
    })
}

/// The status folder of the home whose links folder is `links`, if it
/// has one.
fn existing(links: &Path) -> io::Result<Option<KeyStore>> {
    let folder = links.join(FOLDER);
    if !folder.exists() {
        return Ok(None);
    }
    KeyStore::open(&folder).map(Some)
}

/// The names of the monitors whose files `store` keeps that run; the
/// files of those that do not are deleted.
fn swept(store: &KeyStore) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for (name, files) in monitors(store)? {
        if running(store, &name, &files)? {
            names.push(name);
        }
    }
    Ok(names)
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

/// Whether the monitor whose files in `store` are `files`, named `name`,
/// runs: whether its lock is held. When it is not, its files are deleted
/// while this sweep holds its lock, so that no monitor holds it meanwhile,
/// its lock file last.
fn running(store: &KeyStore, name: &str, files: &[PathBuf]) -> io::Result<bool> {
    let lock = lock(store, name);
    let Taken::Held(held) = home_lock::take(&lock)? else {
        return Ok(true);
    };
    for path in files.iter().filter(|path| **path != lock) {
        let _ = fs::remove_file(path);
    }
    let _ = held.remove(&lock);
    Ok(false)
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
    use climon2_core::pairing::PublicKey;

    fn status(key: u8, state: &str) -> LinkStatus {
        LinkStatus {
            relay_public_key: PublicKey::new([key; 32]),
            state: state.to_owned(),
            release: Some(format!("1.0.{key}")),
            why: None,
        }
    }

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

    /// The files of a monitor named `name` that ended outright: its status
    /// file, its free lock and a temporary file a write cut short.
    fn ended(links: &Path, name: &str, statuses: &[LinkStatus]) {
        let store = KeyStore::open(&links.join(FOLDER)).unwrap();
        pairing::save_links_status(&store, &file(name), statuses).unwrap();
        drop(home_lock::take(&lock(&store, name)).unwrap());
        store
            .store(&format!(".{name}.json.0011.tmp"), b"cut")
            .unwrap();
    }

    /// CMD-04 (S3): a running monitor's states are read while it runs. Once
    /// it ends, its files are stale, and `list` reads none of them and
    /// deletes them.
    #[test]
    fn cmd_04_a_monitors_states_are_read_while_it_runs() {
        let (_directory, links) = links();
        let mut own = Own::start(&links, instance()).unwrap();
        own.write(vec![status(1, "Linked"), status(2, "Dialling")]);
        assert_eq!(
            live(&links).unwrap(),
            [vec![status(1, "Linked"), status(2, "Dialling")]]
        );
        let name = own.name.clone();
        assert_eq!(
            names(&links),
            [format!("{name}.json"), format!("{name}.lock")]
        );
        assert_eq!(name.len(), 32, "{name}");
        assert!(
            name.chars().all(|digit| digit.is_ascii_hexdigit()),
            "{name}"
        );

        drop(own);
        assert_eq!(live(&links).unwrap(), Vec::<Vec<LinkStatus>>::new());
        assert_eq!(names(&links), Vec::<String>::new());
    }

    /// CMD-04: a running monitor's damaged status file is skipped with a
    /// warning in the log, naming the monitor and the damage; the other
    /// running monitors' states are still read, and the file is kept.
    #[test]
    fn cmd_04_a_damaged_status_file_is_skipped_with_a_warning() {
        let (directory, links) = links();
        let damaged = Own::start(&links, instance()).unwrap();
        damaged
            .store
            .store(&file(&damaged.name), b"{broken")
            .unwrap();
        let mut other = Own::start(&links, instance()).unwrap();
        other.write(vec![status(1, "Linked")]);
        let log = climon2_platform::logging::LogFile::general(directory.path()).unwrap();
        let dispatch = log.dispatch(Some("info")).unwrap();
        let read = tracing::dispatcher::with_default(&dispatch, || live(&links).unwrap());
        assert_eq!(read, [vec![status(1, "Linked")]]);
        let written = fs::read_to_string(log.path()).unwrap();
        let warned = written
            .lines()
            .find(|line| line.contains("status file skipped"));
        let warned = warned.unwrap_or_else(|| {
            panic!(
                "no warning in:
{written}"
            )
        });
        assert!(warned.contains("WARN"), "{warned}");
        assert!(warned.contains(&damaged.name), "{warned}");
        assert!(warned.contains("damaged pairing file"), "{warned}");
        assert!(names(&links).contains(&file(&damaged.name)));
    }

    /// CMD-04 (S3): `list` deletes every file of a monitor that ended
    /// outright and leaves a running monitor's alone, written or not.
    #[test]
    fn cmd_04_list_deletes_the_stale_files_it_finds() {
        let (_directory, links) = links();
        let silent = Own::start(&links, instance()).unwrap();
        let mut writing = Own::start(&links, instance()).unwrap();
        writing.write(vec![status(3, "On hold")]);
        ended(&links, "00000000000000aa", &[status(1, "Linked")]);
        let mut before = names(&links);
        assert_eq!(before.len(), 6, "{before:?}");

        assert_eq!(live(&links).unwrap(), [vec![status(3, "On hold")]]);
        before.retain(|name| !name.contains("00000000000000aa"));
        assert_eq!(names(&links), before);
        assert!(before.contains(&format!("{}.lock", silent.name)));
    }

    /// CMD-04 (S3): a stale monitor's files are never read, even one that
    /// cannot be deleted, here a folder where its status file would be.
    #[test]
    fn cmd_04_a_stale_monitors_files_are_never_read() {
        let (_directory, links) = links();
        let folder = links.join(FOLDER);
        KeyStore::open(&folder).unwrap();
        fs::create_dir(folder.join("00000000000000cc.json")).unwrap();
        let store = KeyStore::open(&folder).unwrap();
        assert_eq!(swept(&store).unwrap(), Vec::<String>::new());
        assert_eq!(live(&links).unwrap(), Vec::<Vec<LinkStatus>>::new());
        assert_eq!(names(&links), ["00000000000000cc.json"]);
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

    /// CMD-04 (S3): a starting monitor deletes the stale files it finds,
    /// and leaves a running monitor's alone.
    #[test]
    fn cmd_04_a_starting_monitor_deletes_the_stale_files_it_finds() {
        let (_directory, links) = links();
        let first = Own::start(&links, instance()).unwrap();
        ended(&links, "00000000000000bb", &[status(1, "Linked")]);
        let second = Own::start(&links, instance()).unwrap();
        let mut held = [first.name, second.name].map(|name| format!("{name}.lock"));
        held.sort();
        assert_eq!(names(&links), held);
    }

    /// CMD-04: with no status folder, no monitor runs, and none is made.
    #[test]
    fn cmd_04_no_status_folder_is_no_monitor_running() {
        let (_directory, links) = links();
        assert_eq!(live(&links).unwrap(), Vec::<Vec<LinkStatus>>::new());
        assert!(!links.join(FOLDER).exists());
    }

    /// The states last written are not written again, and states that
    /// could not be written are written at the next call.
    #[test]
    fn states_are_written_when_they_change_until_written() {
        let (_directory, links) = links();
        let mut own = Own::start(&links, instance()).unwrap();
        let path = links.join(FOLDER).join(file(&own.name));
        own.write(vec![status(1, "Linked")]);
        fs::remove_file(&path).unwrap();
        own.write(vec![status(1, "Linked")]);
        assert!(!path.exists(), "the same states were written again");

        let name = std::mem::replace(&mut own.name, "not/a name".to_owned());
        own.write(vec![status(1, "Link lost")]);
        assert_eq!(own.written, Some(vec![status(1, "Linked")]));
        own.name = name;
        own.write(vec![status(1, "Link lost")]);
        assert_eq!(live(&links).unwrap(), [vec![status(1, "Link lost")]]);
    }

    /// CMD-04 (S3; #712, question 6): a sweep that runs while a starting
    /// monitor has made its lock file but not yet locked it takes that file
    /// for a stale one and deletes it. The starting monitor finds the lock
    /// it took no longer named by its path, or on Windows finds the file
    /// gone, and makes and locks its file again; that monitor's files then
    /// survive every sweep, while a truly stale monitor's are deleted.
    #[test]
    fn cmd_04_a_sweep_between_making_and_locking_spares_the_starting_monitor() {
        let (_directory, links) = links();
        ended(&links, "00000000000000ee", &[status(9, "Linked")]);
        let store = KeyStore::open(&links.join(FOLDER)).unwrap();
        let mut swept_at = Vec::new();
        let name = "0123456789abcdef0123456789abcdef";
        let held = hold_with(&store, name, |path| {
            swept_at.push(path.to_owned());
            if swept_at.len() == 1 {
                assert_eq!(live(&links).unwrap(), Vec::<Vec<LinkStatus>>::new());
            }
        })
        .unwrap();
        assert_eq!(swept_at.len(), 2, "made and locked again: {swept_at:?}");
        assert!(held.names(&lock(&store, name)).unwrap());
        assert_eq!(names(&links), [format!("{name}.lock")]);

        let mut own = Own {
            store,
            name: name.to_owned(),
            _held: held,
            written: None,
        };
        own.write(vec![status(1, "Linked")]);
        assert_eq!(live(&links).unwrap(), [vec![status(1, "Linked")]]);
        assert_eq!(
            names(&links),
            [format!("{name}.json"), format!("{name}.lock")]
        );
    }

    /// CMD-04 (S3): a starting monitor whose lock a sweep holds tries
    /// again, and holds it once the sweep lets it go.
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

    /// A starting monitor that holds no lock after every attempt fails to
    /// start, rather than drawing names for ever.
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
