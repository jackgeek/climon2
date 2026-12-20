//! The home lock's difference on Unix (#712, #1633): a lock belongs to the
//! open file, and a file can be deleted, or another put in its place, while
//! it is open and locked. So the file a path names may not be the one
//! locked, and `Held::names` tells.
#![cfg(unix)]

use climon2_platform::home_lock::{self, Held, Taken};
use std::{fs, path::PathBuf};

/// A lock file's path inside a fresh folder.
fn lock_file() -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("relay.lock");
    (folder, path)
}

fn held(taken: Taken) -> Held {
    let Taken::Held(held) = taken else {
        panic!("the lock was busy");
    };
    held
}

/// #712: a lock file deleted, or replaced, between the two steps is locked,
/// but its path no longer names it.
#[test]
fn a_lock_file_deleted_before_it_is_locked_is_not_named() {
    let (_folder, path) = lock_file();
    let opened = home_lock::open(&path).unwrap();
    fs::remove_file(&path).unwrap();
    let held = held(opened.take().unwrap());
    assert!(!held.names(&path).unwrap());
    let _other = home_lock::take(&path).unwrap();
    assert!(!held.names(&path).unwrap());
}

/// A held lock file can be deleted, and another taker then holds a new
/// file by the same name, which is not the one the first holder locked.
#[test]
fn a_held_lock_file_can_be_deleted_and_replaced() {
    let (_folder, path) = lock_file();
    let first = held(home_lock::take(&path).unwrap());
    assert!(first.names(&path).unwrap());
    fs::remove_file(&path).unwrap();
    assert!(!first.names(&path).unwrap());
    let second = held(home_lock::take(&path).unwrap());
    assert!(second.names(&path).unwrap());
    assert!(!first.names(&path).unwrap());
}
