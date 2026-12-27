//! The memo seam on macOS and Linux (spec #1300; resolution #915, item 9):
//! what a program remembers reaches the program a command runs, and no
//! other; the environment names only a descriptor, which is closed once the
//! memo is taken; and a value that names anything else is refused and leaves
//! what it named alone. What is the same on every platform is in
//! `seam_memo.rs`.
#![cfg(unix)]

use climon2_platform::memo::{self, MOST, Memo, VARIABLE};
use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read, Write},
    os::fd::{AsRawFd, FromRawFd, IntoRawFd, RawFd},
    process::{Command, Stdio},
    sync::Mutex,
};

/// One test at a time: a process forked to start a program shares every
/// descriptor open then until it execs, and a descriptor that one test
/// closed is the next one another opens.
static ALONE: Mutex<()> = Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What `command`'s environment names the memo as.
fn named(command: &Command) -> OsString {
    let (_, value) = command
        .get_envs()
        .find(|(name, _)| *name == VARIABLE)
        .expect("the memo is named");
    value.unwrap().to_owned()
}

fn number(value: &OsString) -> RawFd {
    value.to_str().unwrap().parse().unwrap()
}

fn closes_on_exec(descriptor: RawFd) -> bool {
    // SAFETY: F_GETFD only reads the descriptor's flags.
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
    assert_ne!(flags, -1, "descriptor {descriptor} is open");
    flags & libc::FD_CLOEXEC != 0
}

fn open(descriptor: RawFd) -> bool {
    // SAFETY: F_GETFD only reads the descriptor's flags.
    unsafe { libc::fcntl(descriptor, libc::F_GETFD) != -1 }
}

/// A memo of `parts`, all of which it holds.
fn holding(parts: &[&[u8]]) -> Memo {
    let (memo, held) = Memo::holding(parts).unwrap();
    assert_eq!(held, parts.len());
    memo
}

/// The value that names `memo`, passed to a program that is never run.
fn passed(memo: Memo) -> OsString {
    let mut command = Command::new("climon2-no-such-program");
    memo.pass(&mut command).unwrap();
    named(&command)
}

/// The environment names a descriptor and nothing of what the memo holds.
#[test]
fn the_environment_names_only_a_descriptor() {
    let _alone = alone();
    let mut command = Command::new("climon2-no-such-program");
    holding(&[b"remembered"]).pass(&mut command).unwrap();
    let set: Vec<_> = command.get_envs().collect();
    assert_eq!(set.len(), 1, "{set:?}");
    let value = named(&command);
    assert!(number(&value) > 2, "{value:?}");
    assert_eq!(command.get_args().count(), 0);
    assert_eq!(Memo::take(&value).unwrap(), b"remembered");
    assert!(!open(number(&value)), "nothing of it is left");
}

/// The variable is found by its exact name.
#[test]
fn the_variable_is_found_by_its_exact_name() {
    let pair = |name: &str| (OsString::from(name), OsString::from("value"));
    let other = pair("climon2_web_memo");
    assert_eq!(memo::handed(std::slice::from_ref(&other)), None);
    let environment = [pair(VARIABLE), other];
    assert_eq!(memo::handed(&environment), Some(&environment[0].1));
}

/// The program a command runs can read the memo, and a program that
/// another command runs meanwhile cannot: the descriptor closes on every
/// other exec.
#[test]
fn only_the_program_its_command_runs_gets_the_memo() {
    let _alone = alone();
    let read = "cat /dev/fd/$CLIMON2_WEB_MEMO";
    let mut command = Command::new("/bin/sh");
    command.args(["-c", read]).stderr(Stdio::null());
    holding(&[b"remembered"]).pass(&mut command).unwrap();
    let descriptor = number(&named(&command));
    assert!(closes_on_exec(descriptor), "until its command runs");

    let mut other = Command::new("/bin/sh");
    other.args(["-c", read]).stderr(Stdio::null());
    other.env(VARIABLE, descriptor.to_string());
    let other = other.output().unwrap();
    assert!(!other.status.success(), "another program read it");
    assert_eq!(other.stdout, b"");

    let output = command.output().unwrap();
    assert_eq!(output.stdout, b"remembered");
    assert!(closes_on_exec(descriptor), "in this process it still does");
    // SAFETY: `pass` gave the descriptor up; nothing in this process owns it.
    drop(unsafe { File::from_raw_fd(descriptor) });
}

/// A pipe of the test's own, as a memo is held: its reading end's number
/// as the value names it, and its writing end.
fn pipe() -> (OsString, io::PipeWriter) {
    let (reader, writer) = io::pipe().unwrap();
    (OsString::from(reader.into_raw_fd().to_string()), writer)
}

/// A memo that somebody could still write to is taken as far as it is
/// written, and waited for no longer.
#[test]
fn a_memo_that_is_still_written_to_is_not_waited_for() {
    let _alone = alone();
    let (value, mut writer) = pipe();
    writer.write_all(b"so far").unwrap();
    assert_eq!(Memo::take(&value).unwrap(), b"so far");
    assert!(!open(number(&value)));
    let (value, _writer) = pipe();
    assert_eq!(Memo::take(&value).unwrap(), b"");
}

/// A memo of more than `MOST` bytes is refused, and one of exactly `MOST`
/// is taken.
#[test]
fn a_memo_over_the_bound_is_refused() {
    let _alone = alone();
    for (bytes, taken) in [(MOST, true), (MOST + 1, false)] {
        let (value, mut writer) = pipe();
        writer.write_all(&vec![b'a'; bytes]).unwrap();
        drop(writer);
        let memo = Memo::take(&value);
        assert_eq!(memo.as_ref().ok().map(Vec::len), taken.then_some(MOST));
        if let Err(error) = memo {
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(
                error.to_string(),
                format!("{VARIABLE} names more than a memo holds")
            );
        }
        assert!(!open(number(&value)), "it is closed either way");
    }
}

/// A value that names no descriptor above standard error's, or one that is
/// no memo, is refused as invalid input; what it named is left open and
/// untouched.
#[test]
fn a_value_that_names_no_memo_is_refused() {
    let _alone = alone();
    for value in ["", "x", "2", "-1", "3,4", " 3", "99999999999"] {
        let error = Memo::take(&OsString::from(value)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{value:?}");
        assert_eq!(
            error.to_string(),
            format!("{VARIABLE} does not name a memo: {value:?}")
        );
    }
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(b"no memo").unwrap();
    let value = OsString::from(file.as_raw_fd().to_string());
    let error = Memo::take(&value).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        error.to_string(),
        format!("{VARIABLE} does not name a memo: {value:?}")
    );
    let mut held = String::new();
    io::Seek::rewind(&mut file).unwrap();
    file.read_to_string(&mut held).unwrap();
    assert_eq!(held, "no memo", "it is open and untouched");
}
