//! The home lock seam's contract suite (#499): one holder at a time, a
//! later taker told what the holder wrote, and a lock that goes when its
//! holder lets go. The operating system lets go for a holder that dies.
//! `support/key_files.rs` says what owner-only means on each platform;
//! every expectation here is the same on all of them.
//!
//! No test here starts a program on Unix (#1727). A process forked while a
//! lock is held holds it too until it execs (`home_lock_unix.rs` shows it),
//! so a lock let go here could still be busy for a test that takes it again
//! while another test is starting a program. A Windows program inherits no
//! lock: the lock's handle is never inheritable.

#[allow(dead_code, reason = "only `received` is used here")]
#[path = "../../climon2-test-term/src/give_up.rs"]
mod give_up;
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

/// #513: a taker that waits gets the lock as soon as its holder lets go,
/// and not before; a holder that waited is a holder like any other.
#[test]
fn a_waiting_taker_holds_the_lock_once_its_holder_lets_go() {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread,
    };
    let (_folder, path) = folder();
    let first = held(home_lock::take(&path));
    let (taken, told) = mpsc::channel();
    let waiting = path.clone();
    // Set just before the holder lets go: a taker that has the lock while
    // this is still clear took it while it was held.
    let letting_go = Arc::new(AtomicBool::new(false));
    let let_go = Arc::clone(&letting_go);
    let waiter = thread::spawn(move || {
        let held = home_lock::wait(&waiting).unwrap();
        taken.send(let_go.load(Ordering::SeqCst)).unwrap();
        held
    });
    assert_eq!(busy(home_lock::take(&path)), "");
    letting_go.store(true, Ordering::SeqCst);
    drop(first);
    assert!(
        give_up::received("the lock, once it is free", &told),
        "it took the lock while it was held"
    );
    let _second = waiter.join().unwrap();
    assert_eq!(busy(home_lock::take(&path)), "");
    assert_owner_only_file(&path);
}

/// #513: waiting for a lock never opens it through a link, nor in a
/// missing folder.
#[test]
fn a_waiting_taker_never_opens_a_link_or_a_missing_folder() {
    let (folder, path) = folder();
    let elsewhere = folder.path().join("elsewhere");
    fs::write(&elsewhere, b"kept").unwrap();
    file_link(&elsewhere, &path);
    assert!(home_lock::wait(&path).is_err());
    assert_eq!(fs::read(&elsewhere).unwrap(), b"kept");
    let error = home_lock::wait(&folder.path().join("missing/relay.lock")).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

/// #712: taken in two steps, the lock is the one `take` gives: held once,
/// busy for the next taker, and on the file its path names.
#[test]
fn a_lock_opened_then_taken_is_held_on_the_file_its_path_names() {
    let (_folder, path) = folder();
    let opened = home_lock::open(&path).unwrap();
    assert!(path.is_file());
    let first = held(opened.take());
    assert!(first.names(&path).unwrap());
    busy(home_lock::open(&path).unwrap().take());
    drop(first);
    held(home_lock::take(&path));
}

/// #793: a lock is shared by any number at once and only while no one
/// holds it; while it is shared no one takes it, and its note stays.
#[test]
fn a_lock_is_shared_by_many_only_while_no_one_holds_it() {
    let (_folder, path) = folder();
    let mut holder = held(home_lock::take(&path));
    holder.note("pid 7").unwrap();
    assert!(home_lock::shared(&path).unwrap().is_none());
    drop(holder);
    let one = home_lock::shared(&path)
        .unwrap()
        .expect("shared once it was let go");
    let other = home_lock::shared(&path)
        .unwrap()
        .expect("shared by two at once");
    assert_eq!(busy(home_lock::take(&path)), "pid 7");
    drop((one, other));
    held(home_lock::take(&path));
}
