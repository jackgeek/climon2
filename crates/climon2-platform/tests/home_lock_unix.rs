//! The home lock's difference on Unix (#712, #1633): a lock belongs to the
//! open file, and a file can be deleted, or another put in its place, while
//! it is open and locked. So the file a path names may not be the one
//! locked, and `Held::names` tells.
#![cfg(unix)]

use climon2_platform::home_lock::{self, Held, Taken};
use std::{
    fs,
    io::{self, Read, Write},
    os::{fd::AsRawFd, unix::process::CommandExt},
    path::PathBuf,
    process::Command,
    thread,
};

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

/// #1727: a process forked while a lock is held holds it too, until it
/// becomes another program: the lock belongs to the open file, and a fork
/// shares every open file, close-on-exec or not, up to its exec. So a lock
/// let go while another thread of the process is starting a program is
/// still busy until that program starts, and a test that lets a lock go and
/// takes it again belongs in a test binary that starts no program
/// (`seam_home_lock.rs`). Once the program has started, the lock is free:
/// nothing of it is inherited across exec.
#[test]
fn a_process_forked_while_a_lock_is_held_holds_it_until_it_execs() {
    let (_folder, path) = lock_file();
    let holder = held(home_lock::take(&path).unwrap());
    let (mut forked, forked_writer) = io::pipe().unwrap();
    let (go, mut go_writer) = io::pipe().unwrap();
    let (told, waited) = (forked_writer.as_raw_fd(), go.as_raw_fd());
    let mut command = Command::new("true");
    // SAFETY: the child only writes and reads a byte on two pipes it shares
    // with this process, which are async-signal-safe.
    unsafe {
        command.pre_exec(move || {
            let mut byte = [0u8];
            libc::write(told, byte.as_ptr().cast(), 1);
            libc::read(waited, byte.as_mut_ptr().cast(), 1);
            Ok(())
        });
    }
    climon2_platform::process::unix::before_fork();
    let starting = thread::spawn(move || command.status());
    forked.read_exact(&mut [0u8]).unwrap();

    drop(holder);
    let while_forked = home_lock::take(&path).unwrap();
    // Let the child exec before anything can fail, so none is left waiting.
    go_writer.write_all(b"x").unwrap();
    assert!(starting.join().unwrap().unwrap().success());
    assert!(
        matches!(while_forked, Taken::Busy(_)),
        "the forked process holds the lock until it execs"
    );
    drop((forked_writer, go));
    held(home_lock::take(&path).unwrap());
}
