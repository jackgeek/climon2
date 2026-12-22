//! The neutral halves of `saved_windows.rs` (#1259, #1626): what a start and
//! a save do with a saved file that is there but cannot be read
//! (docs/for-humans/behaviour/monitor/saved-files.md, "Reading" and
//! "Writing"). Nothing holds a file against a reader on Unix, so a folder
//! where the file should be is what cannot be read here. Waiting out a
//! holder, and the one second a start's files and a save's read and replace
//! share, are Windows facts: `climon2-platform`'s `patience` tests hold them.
//! Windows refuses a folder's read as it refuses a held file's, so there
//! `saved_windows.rs` holds these.
#![cfg(unix)]

use climon2_monitor::saved::{self, Opened, Unusable};
use climon2_platform::patience::Patience;
use std::{fs, path::PathBuf};

const SAVED: &str = "version = 1 # mine\n";

fn file(folder: &tempfile::TempDir, name: &str) -> PathBuf {
    let path = folder.path().join(name);
    fs::write(&path, SAVED).unwrap();
    path
}

/// A folder where a saved file should be: there, and not readable as one.
fn unreadable(folder: &tempfile::TempDir, name: &str) -> PathBuf {
    let path = folder.path().join(name);
    fs::create_dir(&path).unwrap();
    path
}

/// The folder at `path` gives way to the file a holder would have let go.
fn readable_again(path: &PathBuf) {
    fs::remove_dir(path).unwrap();
    fs::write(path, SAVED).unwrap();
}

fn add(opened: &Opened) -> std::io::Result<()> {
    let change = |text: &str| Some(format!("{text}x = 1\n"));
    opened.file.save(1, change, || unreachable!())
}

/// A start reads the file whole, through the patience it was given, and
/// does not mark it unread.
#[test]
fn a_start_reads_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "saved.toml");
    let opened = saved::open(path, &mut Patience::default());
    assert_eq!(opened.found.unwrap().unwrap().text, SAVED);
    assert!(!opened.file.unread());
}

/// Two files a start cannot read are unread, not missing, and that run
/// never replaces either: not once they can be read again, and not with a
/// fresh file.
#[test]
fn a_start_that_cannot_read_its_files_never_replaces_them() {
    let folder = tempfile::tempdir().unwrap();
    let paths = ["one.toml", "two.toml"].map(|name| unreadable(&folder, name));
    let mut patience = Patience::default();
    let opened = paths.clone().map(|path| saved::open(path, &mut patience));
    for (opened, path) in opened.iter().zip(&paths) {
        assert!(opened.file.unread());
        assert!(
            matches!(opened.found, Err(Unusable::Unread(_))),
            "{:?}",
            opened.found
        );
        readable_again(path);
        let refused = add(opened).unwrap_err();
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(
            refused.to_string(),
            format!("{name} could not be read when the monitor started")
        );
        assert_eq!(fs::read_to_string(path).unwrap(), SAVED);
    }
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
}

/// A save reads the file again and replaces it with its change made to
/// what it read then: another program's change since the start is kept.
#[test]
fn a_save_reads_the_file_again_and_replaces_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "saved.toml");
    let opened = saved::open(path.clone(), &mut Patience::default());
    let changed = format!("{SAVED}y = 2\n");
    fs::write(&path, &changed).unwrap();
    add(&opened).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!("{changed}x = 1\n")
    );
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

/// A save that cannot read the file fails, leaves what is there as it was
/// and writes nothing beside it.
#[test]
fn a_save_that_cannot_read_the_file_leaves_it() {
    let folder = tempfile::tempdir().unwrap();
    let path = file(&folder, "saved.toml");
    let opened = saved::open(path.clone(), &mut Patience::default());
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    fs::write(path.join("inside"), SAVED).unwrap();
    let refused = add(&opened).unwrap_err();
    assert!(
        refused.to_string().starts_with("cannot read saved.toml: "),
        "{refused}"
    );
    assert_eq!(fs::read_to_string(path.join("inside")).unwrap(), SAVED);
    assert_eq!(fs::read_dir(&path).unwrap().count(), 1);
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}
