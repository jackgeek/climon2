//! The home lock seam's contract suite (#499): one holder at a time, a
//! later taker told what the holder wrote, and a lock that goes when its
//! holder lets go. The operating system lets go for a holder that dies.
//! `support/key_files.rs` says what owner-only means on each platform;
//! every expectation here is the same on all of them.

#[path = "support/key_files.rs"]
mod key_files;

use climon2_platform::home_lock::{self, Taken};
use key_files::{assert_owner_only_file, file_link, write_behind_the_lock};
use std::{fs, io, path::PathBuf};

/// A lock file's path inside a fresh folder, with the process creating
/// files as permissively as a umask allows.
fn folder() -> (tempfile::TempDir, PathBuf) {
    key_files::permissive();
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("relay.lock");
    (folder, path)
}

fn held(taken: io::Result<Taken>) -> home_lock::Held {
    match taken.expect("the lock file opens") {
        Taken::Held(held) => held,
        Taken::Busy(note) => panic!("the lock is held, noted {note:?}"),
    }
}

fn busy(taken: io::Result<Taken>) -> String {
    match taken.expect("the lock file opens") {
        Taken::Busy(note) => note,
        Taken::Held(_) => panic!("a second holder took the lock"),
    }
}

#[test]
fn the_first_taker_holds_the_lock_in_an_owner_only_file() {
    let (_folder, path) = folder();
    let _held = held(home_lock::take(&path));
    assert_owner_only_file(&path);
}

#[test]
fn a_second_taker_is_told_what_the_holder_noted() {
    let (_folder, path) = folder();
    let mut first = held(home_lock::take(&path));
    assert_eq!(busy(home_lock::take(&path)), "");
    first.note("pid 41, listening on 127.0.0.1:7222").unwrap();
    assert_eq!(
        busy(home_lock::take(&path)),
        "pid 41, listening on 127.0.0.1:7222"
    );
    // A shorter note replaces a longer one whole.
    first.note("pid 41").unwrap();
    assert_eq!(busy(home_lock::take(&path)), "pid 41");
    // An empty note leaves nothing of the one it replaces.
    first.note("").unwrap();
    assert_eq!(busy(home_lock::take(&path)), "");
}

#[test]
fn the_lock_is_free_once_its_holder_lets_go() {
    let (_folder, path) = folder();
    let mut first = held(home_lock::take(&path));
    first.note("the first holder").unwrap();
    drop(first);
    let _second = held(home_lock::take(&path));
    // The last holder's note is gone with it.
    assert_eq!(busy(home_lock::take(&path)), "");
    assert_eq!(fs::read(&path).unwrap(), b"");
}

#[test]
fn a_lock_file_is_never_opened_through_a_link() {
    let (folder, path) = folder();
    let elsewhere = folder.path().join("elsewhere");
    fs::write(&elsewhere, b"kept").unwrap();
    file_link(&elsewhere, &path);
    assert!(home_lock::take(&path).is_err());
    assert_eq!(fs::read(&elsewhere).unwrap(), b"kept");
}

#[test]
fn a_lock_in_a_missing_folder_is_an_error() {
    let (folder, _) = folder();
    let error = home_lock::take(&folder.path().join("missing/relay.lock")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

/// A note is one line of text: what a later taker reads back is exactly it.
#[test]
fn a_note_that_is_not_text_reads_as_no_note() {
    let (_folder, path) = folder();
    let _first = held(home_lock::take(&path));
    if !write_behind_the_lock(&path, &[0xff, 0xfe]) {
        // Only the holder can write its note here.
        return;
    }
    assert_eq!(busy(home_lock::take(&path)), "");
}
