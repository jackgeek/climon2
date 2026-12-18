//! #1259: what a start and a save do on Windows while another program, such
//! as a virus scanner, holds a saved file
//! (docs/for-humans/behaviour/monitor/saved-files.md, "Reading" and
//! "Writing"). Each retry runs on a clock its test moves.
#![cfg(windows)]

use climon2_monitor::saved::{self, Opened};
use climon2_platform::{key_storage::hook, patience::Patience};
use std::{
    fs::{self, File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Duration,
};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

const SAVED: &str = "version = 1 # mine\n";
const REST: Duration = Duration::from_millis(100);

fn file(folder: &tempfile::TempDir, name: &str) -> PathBuf {
    let path = folder.path().join(name);
    fs::write(&path, SAVED).unwrap();
    path
}

/// Another program's hold on the file at `path`, which lets others do no
/// more than `share`.
fn held(path: &Path, share: u32) -> File {
    let mut options = OpenOptions::new();
    options.read(true).share_mode(share).open(path).unwrap()
}

/// This thread's clock stands still, and `holder` lets go at the first rest.
fn lets_go(holder: File) {
    let mut holder = Some(holder);
    hook::stand_still(move |_| {
        drop(holder.take());
        REST
    });
}

fn add(opened: &Opened) -> std::io::Result<()> {
    let change = |text: &str| Some(format!("{text}x = 1\n"));
    opened.file.save(1, change, || unreachable!())
}

#[test]
fn a_start_waits_for_a_holder_and_reads_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "saved.toml");
    lets_go(held(&path, 0));
    let opened = saved::open(path, &mut Patience::default());
    assert_eq!(hook::now(), Some(REST));
    assert_eq!(opened.found.unwrap().unwrap().text, SAVED);
    assert!(!opened.file.unread());
}

/// Two files held for longer cost a start one second, and neither is
/// replaced by that run once its holder lets go.
#[test]
fn a_start_waits_one_second_for_all_its_files_and_never_replaces_them() {
    let folder = tempfile::tempdir().unwrap();
    let paths = ["one.toml", "two.toml"].map(|name| file(&folder, name));
    let holders = paths.each_ref().map(|path| held(path, 0));
    hook::stand_still(|_| REST);
    let mut patience = Patience::default();
    let opened = paths.clone().map(|path| saved::open(path, &mut patience));
    assert_eq!(hook::now(), Some(Duration::from_secs(1)));
    drop(holders);
    for (opened, path) in opened.iter().zip(&paths) {
        assert!(opened.file.unread());
        assert!(add(opened).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), SAVED);
    }
}

/// A save waits out a holder that refuses its read, and one that refuses
/// only the replace.
#[test]
fn a_save_waits_for_a_holder() {
    for share in [0, FILE_SHARE_READ] {
        let folder = tempfile::tempdir().unwrap();
        let path = file(&folder, "saved.toml");
        let opened = saved::open(path.clone(), &mut Patience::default());
        lets_go(held(&path, share));
        add(&opened).unwrap();
        assert_eq!(hook::now(), Some(REST), "{share}");
        let saved = fs::read_to_string(&path).unwrap();
        assert_eq!(saved, format!("{SAVED}x = 1\n"));
    }
}

/// A file held past the second is not replaced, and nothing is left beside
/// it: the save's read and its replace share that second.
#[test]
fn a_save_that_is_refused_for_a_second_leaves_the_file() {
    for share in [0, FILE_SHARE_READ] {
        let folder = tempfile::tempdir().unwrap();
        let path = file(&folder, "saved.toml");
        let opened = saved::open(path.clone(), &mut Patience::default());
        let holder = held(&path, share);
        hook::stand_still(|_| REST);
        add(&opened).unwrap_err();
        assert_eq!(hook::now(), Some(Duration::from_secs(1)), "{share}");
        drop(holder);
        assert_eq!(fs::read_to_string(&path).unwrap(), SAVED);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}
