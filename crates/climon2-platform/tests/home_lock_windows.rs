//! Spec #488, WLNK-07 (Contract; ADR 0013): the relay's home lock on Windows.
//! While one process holds it, a second taker is refused and told the
//! holder's note, and a child the holder started does not hold it. Once the
//! holder ends, by `TerminateProcess` too, the next taker has it at once.
#![cfg(windows)]

use climon2_platform::home_lock::{self, Taken};
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::Duration,
};

/// Set in the processes this test starts: what each one is.
const ROLE: &str = "CLIMON2_TEST_HOME_LOCK_ROLE";
const LOCK: &str = "CLIMON2_TEST_HOME_LOCK_PATH";
const TEST: &str = "wlnk07_only_the_holder_has_the_lock_until_it_is_terminated";

/// Starts this test binary again as `role`, on the lock at `path`.
fn start(role: &str, path: &Path) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args([TEST, "--exact", "--nocapture", "--test-threads=1"])
        .env(ROLE, role)
        .env(LOCK, path)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

/// What `child` prints after `prefix`, on the first line holding it.
fn line(child: &mut Child, prefix: &str) -> String {
    let mut lines = BufReader::new(child.stdout.as_mut().unwrap()).lines();
    lines
        // libtest's own `test <name> ... ` may share the line.
        .find_map(|line| {
            line.unwrap()
                .split_once(prefix)
                .map(|(_, rest)| rest.to_string())
        })
        .unwrap_or_else(|| panic!("no {prefix:?} line"))
}

fn take(path: &Path) -> Taken {
    home_lock::take(path).expect("the lock file opens")
}

/// The holder: takes the lock, notes its process, starts a child of its
/// own, reports both, and waits to be ended.
fn hold(path: &Path) -> ! {
    let Taken::Held(mut held) = take(path) else {
        panic!("the holder could not take the lock")
    };
    held.note(&format!("pid {}", std::process::id())).unwrap();
    let mut child = start("child", path);
    let child_busy = line(&mut child, "child busy: ");
    println!(
        "holding: {} {child_busy} {}",
        std::process::id(),
        child.id()
    );
    loop {
        thread::sleep(Duration::from_secs(60));
    }
}

/// The holder's child: tries the lock, reports what it found, and waits.
fn child(path: &Path) -> ! {
    let found = match take(path) {
        Taken::Held(_) => "held".to_string(),
        Taken::Busy(note) => note,
    };
    println!("child busy: {}", found.replace(' ', "_"));
    loop {
        thread::sleep(Duration::from_secs(60));
    }
}

/// ADR 0013: a lock file made by hand, with the descriptor its folder
/// passes on instead of the private one, is refused as a key file is.
#[test]
fn a_lock_file_without_the_private_descriptor_is_refused_and_kept() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("relay.lock");
    std::fs::write(&path, "pid 7").unwrap();

    let error = home_lock::take(&path).expect_err("the file is refused");

    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(
        error
            .to_string()
            .contains("not exactly the private owner and DACL"),
        "{error}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"pid 7");
}

/// A folder where the lock file belongs is an error, not a lock.
#[test]
fn a_folder_where_the_lock_file_belongs_is_an_error() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("relay.lock");
    std::fs::create_dir(&path).unwrap();

    assert!(home_lock::take(&path).is_err());
    assert!(path.is_dir());
}

#[test]
fn wlnk07_only_the_holder_has_the_lock_until_it_is_terminated() {
    if let (Ok(role), Some(path)) = (std::env::var(ROLE), std::env::var_os(LOCK)) {
        let path = PathBuf::from(path);
        match role.as_str() {
            "holder" => hold(&path),
            _ => child(&path),
        }
    }
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("relay.lock");
    let mut holder = start("holder", &path);
    let report = line(&mut holder, "holding: ");
    let [holder_pid, child_saw, child_pid]: [&str; 3] =
        report.split(' ').collect::<Vec<_>>().try_into().unwrap();

    // A second relay is refused and told who holds the home.
    let Taken::Busy(note) = take(&path) else {
        panic!("a second taker took the held lock")
    };
    assert_eq!(note, format!("pid {holder_pid}"));
    // The holder's child was refused too: it does not hold the lock.
    assert_eq!(child_saw, format!("pid_{holder_pid}"));

    holder.kill().unwrap(); // TerminateProcess
    holder.wait().unwrap();

    // The child still runs, and the lock is free at once.
    let taken = take(&path);
    let _ = Command::new("taskkill.exe")
        .args(["/F", "/PID", child_pid])
        .output();
    let Taken::Held(_held) = taken else {
        panic!("the lock outlived its terminated holder")
    };
}
