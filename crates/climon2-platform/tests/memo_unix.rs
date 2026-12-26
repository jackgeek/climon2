//! The memo seam on macOS and Linux (spec #1300; resolution #915, item 9):
//! what a program remembers reaches the program a command runs, and no
//! other; it is nowhere but in memory, and the environment names only a
//! descriptor; it is taken once, whole and in order; what does not fit is
//! left out by whole parts; and a value that names anything else is
//! refused and leaves what it named alone.
#![cfg(unix)]

use climon2_platform::memo::{self, MOST, Memo, PART_MOST, VARIABLE};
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

fn pair(name: &str, value: &str) -> (OsString, OsString) {
    (OsString::from(name), OsString::from(value))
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

/// A program restarted for an upgrade finds the memo in its environment,
/// the last one set winning, by the variable's exact name; any other
/// program finds none.
#[test]
fn the_memo_is_the_last_value_of_its_variable() {
    let _alone = alone();
    let environment = [
        pair(VARIABLE, "first"),
        pair("PATH", "bin"),
        pair(VARIABLE, "second"),
        pair("climon2_web_memo", "another name"),
    ];
    assert_eq!(memo::handed(&environment), Some(&OsString::from("second")));
    assert_eq!(memo::handed(&environment[..1]), Some(&environment[0].1));
    assert_eq!(memo::handed(&environment[1..2]), None);
    assert_eq!(memo::handed(&environment[3..]), None);
    assert_eq!(memo::handed(&[]), None);
}

/// A memo passed is taken whole, its parts in order, and once: nothing of
/// it is left, and the descriptor that held it is closed.
#[test]
fn a_memo_passed_is_taken_whole_and_once() {
    let _alone = alone();
    let value = passed(holding(&[b"one\n", b"", b"two\n"]));
    assert_eq!(Memo::take(&value).unwrap(), b"one\ntwo\n");
    assert!(!open(number(&value)), "nothing of it is left");
    assert_eq!(Memo::take(&passed(holding(&[]))).unwrap(), b"");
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

/// Parts are held whole and in order for as long as there is room for the
/// next: a memo holds `MOST` bytes at most, and says how many parts it
/// holds.
#[test]
fn what_does_not_fit_is_left_out_by_whole_parts() {
    let _alone = alone();
    let part = |number: usize| vec![b'a' + (number % 26) as u8; PART_MOST];
    let whole = MOST / PART_MOST;
    let parts: Vec<_> = (0..whole + 3).map(part).collect();
    let parts: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    let (memo, held) = Memo::holding(&parts).unwrap();
    assert_eq!(held, whole);
    assert_eq!(Memo::take(&passed(memo)).unwrap(), parts[..whole].concat());

    // A part that would pass the bound is left out with all behind it,
    // though a later, smaller one would fit.
    let short = vec![b'z'; PART_MOST - 1];
    let mut parts = parts[..whole - 1].to_vec();
    parts.extend([&short[..], b"xx", b"x"]);
    let (memo, held) = Memo::holding(&parts).unwrap();
    assert_eq!(held, whole, "a byte short of `MOST`");
    let taken = Memo::take(&passed(memo)).unwrap();
    assert_eq!(taken.len(), MOST - 1);
    assert_eq!(taken, parts[..whole].concat());
}

/// A part over `PART_MOST` bytes is refused, whatever else there is.
#[test]
fn a_part_that_is_too_long_is_refused() {
    let _alone = alone();
    let long = vec![b'a'; PART_MOST + 1];
    let error = Memo::holding(&[b"a", &long]).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        error.to_string(),
        "a part of a memo has 513 bytes, and may have 512"
    );
    assert!(Memo::holding(&[&long[..PART_MOST]]).is_ok());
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
