//! The memo seam's contract suite (spec #1300; resolution #915, item 9;
//! #1438), the same on every platform: a new program finds the memo by
//! [`VARIABLE`], the last one set winning; a memo passed is taken once,
//! whole and in order, and neither the environment nor an argument holds any
//! of it; what does not fit is left out by whole parts; and a value that
//! names no memo is refused as invalid input. How each platform names and
//! holds it is in `memo_unix.rs` and `memo_windows.rs`.

use climon2_platform::memo::{self, MOST, Memo, PART_MOST, VARIABLE};
use std::{ffi::OsString, io, process::Command, sync::Mutex};

/// One test at a time: what one test closed is the number that the next one
/// another opens gets.
static ALONE: Mutex<()> = Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn pair(name: &str, value: &str) -> (OsString, OsString) {
    (OsString::from(name), OsString::from(value))
}

/// A memo of `parts`, all of which it holds.
fn holding(parts: &[&[u8]]) -> Memo {
    let (memo, held) = Memo::holding(parts).unwrap();
    assert_eq!(held, parts.len());
    memo
}

/// The value that names `memo`, passed to a program that is never run. It
/// is all that the program's environment and arguments say.
fn passed(memo: Memo) -> OsString {
    let mut command = Command::new("climon2-no-such-program");
    memo.pass(&mut command).unwrap();
    assert_eq!(command.get_args().count(), 0);
    let set: Vec<_> = command.get_envs().collect();
    let [(name, Some(value))] = set[..] else {
        panic!("one variable is set: {set:?}");
    };
    assert_eq!(name, VARIABLE);
    value.to_owned()
}

/// A program restarted for an upgrade finds the memo in its environment,
/// the last one set winning; any other program finds none.
#[test]
fn the_memo_is_the_last_value_of_its_variable() {
    let _alone = alone();
    let environment = [
        pair(VARIABLE, "first"),
        pair("PATH", "bin"),
        pair(VARIABLE, "second"),
    ];
    assert_eq!(memo::handed(&environment), Some(&OsString::from("second")));
    assert_eq!(memo::handed(&environment[..1]), Some(&environment[0].1));
    assert_eq!(memo::handed(&environment[1..2]), None);
    assert_eq!(memo::handed(&[]), None);
}

/// A memo passed is taken whole, its parts in order, and once: nothing of
/// it is left.
#[test]
fn a_memo_passed_is_taken_whole_and_once() {
    let _alone = alone();
    let value = passed(holding(&[b"one\n", b"", b"two\n"]));
    assert_eq!(Memo::take(&value).unwrap(), b"one\ntwo\n");
    assert!(Memo::take(&value).is_err(), "nothing of it is left");
    assert_eq!(Memo::take(&passed(holding(&[]))).unwrap(), b"");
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

/// A value that names no memo on any platform is refused as invalid input,
/// and the error names the variable.
#[test]
fn a_value_that_names_no_memo_is_refused() {
    for value in ["", "x", "-1", "3,4", " 3", "99999999999"] {
        let error = Memo::take(&OsString::from(value)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{value:?}");
        assert_eq!(
            error.to_string(),
            format!("{VARIABLE} does not name a memo: {value:?}")
        );
    }
}
