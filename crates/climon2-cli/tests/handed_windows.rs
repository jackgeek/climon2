//! #2156: the session programs the Windows suites steer through files read a
//! file that something else still has open. Each script runs in a `pwsh` of
//! its own, with no daemon or relay: what is tested is how it reads.
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::{HostSignal, Terminal, give_up};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use support::{
    handed::{refused, renamed_and_held, run},
    remote::{printing, shows, watching},
};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

/// `script` run on `work`; `None` where `pwsh` is missing locally.
fn session(work: &Path, script: &str) -> Option<Terminal> {
    run(work, script, &[work.to_str().unwrap()])
}

/// Has the session in `terminal` finish, which it does without an error.
fn finishes(work: &Path, terminal: &mut Terminal) {
    fs::write(work.join("finish"), "").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0, "{}", terminal.screen());
}

/// A handle with delete access, as a rename's own has, stops no reader: a
/// watched session shows the text and reports the state handed to it.
#[test]
fn a_watched_session_reads_files_still_open_with_delete_access() {
    let work = tempfile::tempdir().unwrap();
    let work = work.path();
    let Some(mut terminal) = session(work, &watching("Alpha")) else {
        return;
    };
    let _said = renamed_and_held(work, "Alpha.say", "LIVE-SAID");
    shows(&mut terminal, "LIVE-SAID");
    let _state = renamed_and_held(work, "Alpha.state", "blocked");
    let blocked = HostSignal::Osc7501(b"\x1b]7501;state=blocked\x1b\\".to_vec());
    let reported = terminal.wait_for_host_signals(|signals| signals.contains(&blocked));
    if let Err(error) = reported {
        panic!("{error}\n{}", terminal.screen());
    }
    finishes(work, &mut terminal);
}

/// The same for the file a copying session writes out.
#[test]
fn a_copying_session_reads_a_file_still_open_with_delete_access() {
    let work = tempfile::tempdir().unwrap();
    let work = work.path();
    let Some(mut terminal) = session(work, &printing("Alpha")) else {
        return;
    };
    let _copy = renamed_and_held(work, "Alpha.copy", "LIVE-COPIED");
    shows(&mut terminal, "LIVE-COPIED");
    finishes(work, &mut terminal);
}

/// A file another process keeps to itself, or lets others read but not
/// remove, is left for a later turn, and what a failed test prints names it.
/// Once it is let go the session takes it, once.
#[test]
fn a_file_held_without_sharing_is_named_and_read_once_it_is_let_go() {
    for share in [0, FILE_SHARE_READ] {
        let work = tempfile::tempdir().unwrap();
        let work = work.path();
        let Some(mut terminal) = session(work, &printing("Alpha")) else {
            return;
        };
        let path = work.join("Alpha.copy");
        let mut held = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(share)
            .open(&path)
            .unwrap();
        held.write_all(b"LIVE-COPIED\r\n").unwrap();
        // Windows' own message names the file too, by its long path, which
        // the temporary folder's may not be.
        let named = || refused(work).contains(r"\Alpha.copy'");
        let reached = give_up::poll_for(|| named().then_some(()));
        assert!(
            reached.is_some(),
            "shared {share}, never named: {:?}\n{}",
            refused(work),
            terminal.screen()
        );
        assert!(!terminal.screen().contains("LIVE-COPIED"));
        drop(held);
        shows(&mut terminal, "LIVE-COPIED");
        finishes(work, &mut terminal);
        assert_eq!(terminal.screen().matches("LIVE-COPIED").count(), 1);
        assert_eq!(refused(work), "");
    }
}

/// Only a sharing violation is tried again: here the name is a folder's.
#[test]
fn any_other_error_ends_the_session() {
    let work = tempfile::tempdir().unwrap();
    let work = work.path();
    fs::create_dir(work.join("Alpha.copy")).unwrap();
    let Some(mut terminal) = session(work, &printing("Alpha")) else {
        return;
    };
    assert_eq!(terminal.wait_exit().unwrap(), 1, "{}", terminal.screen());
    assert_eq!(refused(work), "");
}
