//! Each running monitor's status file (#712; spec #705, S3): every monitor
//! of a home writes the live state of its own links to an owner-only file
//! of its own in `links/status/`, `<name>.json`, and holds the lock on
//! `<name>.lock` beside it for as long as it runs. `<name>` is 16
//! hexadecimal digits the monitor draws at its start. The operating system
//! lets the lock go when the monitor ends, however it ends, so a file whose
//! lock is free is stale: `c2 monitor list` reads only the files of
//! monitors that run, and it and a starting monitor delete the stale files
//! they find, a temporary file a write cut short left among them.
//!
//! A known limit: on Unix the lock file is made before it is locked, so a
//! `list` that looks at that instant takes the starting monitor's files for
//! stale ones, and that monitor's states are not listed until it runs
//! again.

use climon2_core::pairing::{self, LinkStatus};
use climon2_platform::{
    home_lock::{self, Held, Taken},
    key_storage::KeyStore,
    randomness,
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
    /// when it is missing.
    pub(crate) fn start(links: &Path) -> io::Result<Self> {
        let store = KeyStore::open(&links.join(FOLDER))?;
        swept(&store)?;
        let (name, held) = hold(&store)?;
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

/// A name for a monitor starting now, and the lock of its status file in
/// `store`, held.
fn hold(store: &KeyStore) -> io::Result<(String, Held)> {
    let name = format!("{:016x}", randomness::u64()?);
    let held = held(home_lock::take(&lock(store, &name))?)?;
    Ok((name, held))
}

/// The lock just taken, or an error if another holds it.
fn held(taken: Taken) -> io::Result<Held> {
    match taken {
        Taken::Held(held) => Ok(held),
        Taken::Busy(_) => Err(io::Error::other("another monitor holds this status lock")),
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
/// runs: whether its lock is held. Its files are deleted when it is not.
fn running(store: &KeyStore, name: &str, files: &[PathBuf]) -> io::Result<bool> {
    let lock = lock(store, name);
    let Taken::Held(held) = home_lock::take(&lock)? else {
        return Ok(true);
    };
    drop(held);
    for path in files.iter().chain([&lock]) {
        let _ = fs::remove_file(path);
    }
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
        let mut own = Own::start(&links).unwrap();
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
        assert_eq!(name.len(), 16, "{name}");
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
        let damaged = Own::start(&links).unwrap();
        damaged
            .store
            .store(&file(&damaged.name), b"{broken")
            .unwrap();
        let mut other = Own::start(&links).unwrap();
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
        let silent = Own::start(&links).unwrap();
        let mut writing = Own::start(&links).unwrap();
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
        assert_eq!(live(&links).unwrap(), Vec::<Vec<LinkStatus>>::new());
        assert_eq!(names(&links), ["00000000000000cc.json"]);
    }

    /// CMD-04 (S3): a starting monitor deletes the stale files it finds,
    /// and leaves a running monitor's alone.
    #[test]
    fn cmd_04_a_starting_monitor_deletes_the_stale_files_it_finds() {
        let (_directory, links) = links();
        let first = Own::start(&links).unwrap();
        ended(&links, "00000000000000bb", &[status(1, "Linked")]);
        let second = Own::start(&links).unwrap();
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
        let mut own = Own::start(&links).unwrap();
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

    /// A status lock another holds is an error: its name is that of a
    /// monitor that runs.
    #[test]
    fn a_status_lock_another_holds_is_an_error() {
        let error = held(Taken::Busy(String::new())).unwrap_err();
        assert_eq!(error.to_string(), "another monitor holds this status lock");
    }
}
