//! The memo seam on Windows (#1438; spec #1300, resolution #915, item 9;
//! ADR 0025, decision 6): the environment names the process that gives the
//! memo and its handle; the program that process starts and waits for takes
//! it, after which the giver holds nothing of it; no program inherits the
//! handle, so no other one can read the memo; and a value that names
//! anything else is refused and leaves what it named alone. What is the same
//! on every platform is in `seam_memo.rs`.
#![cfg(windows)]

use climon2_platform::memo::{self, MOST, Memo, VARIABLE};
use std::{
    env,
    ffi::OsString,
    io::{self, Read, Write},
    os::windows::io::{AsRawHandle, IntoRawHandle, RawHandle},
    process::{Command, Stdio},
    sync::Mutex,
};
use windows_sys::Win32::Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT};

/// Set in a copy of this binary that plays the new program.
const PART: &str = "CLIMON2_TEST_MEMO_PART";

/// One test at a time: a handle that one test closed is the next one
/// another opens.
static ALONE: Mutex<()> = Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The flags of this process's `handle`, if it is open.
fn flags(handle: usize) -> Option<u32> {
    let mut flags = 0u32;
    // The call writes one u32, and refuses a handle that is not open.
    let open = unsafe { GetHandleInformation(handle as RawHandle, &mut flags) };
    (open != 0).then_some(flags)
}

/// What names this process and `handles` in a memo's value.
fn value_of(handles: &str) -> OsString {
    let own = std::process::id();
    let started = climon2_platform::process::start_time(own).unwrap().unwrap();
    format!("{own}:{started}:{handles}").into()
}

/// A memo of `part`, given up to the program `command` runs: its value and
/// this process's handle on it.
fn passed(part: &[u8], command: &mut Command) -> (OsString, usize) {
    let (memo, held) = Memo::holding(&[part]).unwrap();
    assert_eq!(held, 1);
    memo.pass(command).unwrap();
    let (_, value) = command
        .get_envs()
        .find(|(name, _)| *name == VARIABLE)
        .expect("the memo is named");
    let value = value.unwrap().to_owned();
    let handle = value.to_str().unwrap().rsplit(':').next().unwrap();
    let handle = handle.parse().unwrap();
    assert_eq!(value, value_of(&format!("{handle}")));
    (value, handle)
}

/// WLIFE-03-W: the program that is started with the memo in its environment
/// takes it from this process, which holds nothing of it any longer while it
/// still runs. No program could inherit the handle.
#[test]
fn wlife_03_w_the_program_that_is_started_takes_the_memo_from_the_one_that_waits() {
    let name = "wlife_03_w_the_program_that_is_started_takes_the_memo_from_the_one_that_waits";
    if env::var_os(PART).is_some() {
        let taken = Memo::take(&env::var_os(VARIABLE).unwrap()).unwrap();
        assert_eq!(taken, b"remembered");
        io::stderr().write_all(b"taken").unwrap();
        // The line that ends this program is never sent before this
        // process has looked at its handle.
        let mut line = String::new();
        io::stdin().read_line(&mut line).unwrap();
        return;
    }
    let _alone = alone();
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args(climon2_test_term::fixture_args(name))
        .env(PART, "new")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let (value, handle) = passed(b"remembered", &mut command);
    let inherited = flags(handle).expect("it is open until it is taken") & HANDLE_FLAG_INHERIT;
    assert_eq!(inherited, 0, "{value:?}");

    let mut new = command.spawn().unwrap();
    let mut said = [0; 5];
    let read = new.stderr.as_mut().unwrap().read_exact(&mut said);
    read.expect("the new program takes the memo");
    assert_eq!(&said, b"taken");
    assert_eq!(flags(handle), None, "this process holds it still");
    new.stdin.take().unwrap().write_all(b"done\n").unwrap();
    assert!(new.wait().unwrap().success());
}

/// The variable is found whatever the case of its name, the last one set
/// winning.
#[test]
fn the_variable_is_found_in_any_case() {
    let pair = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
    let environment = [pair(VARIABLE, "first"), pair("climon2_web_memo", "second")];
    assert_eq!(memo::handed(&environment), Some(&environment[1].1));
}

/// A pipe of the test's own, as a memo is held: its value, its handle and
/// its writing end.
fn pipe() -> (OsString, usize, io::PipeWriter) {
    let (reader, writer) = io::pipe().unwrap();
    let handle = reader.into_raw_handle() as usize;
    (value_of(&handle.to_string()), handle, writer)
}

/// A memo that somebody could still write to is taken as far as it is
/// written, and waited for no longer.
#[test]
fn a_memo_that_is_still_written_to_is_not_waited_for() {
    let _alone = alone();
    let (value, handle, mut writer) = pipe();
    writer.write_all(b"so far").unwrap();
    assert_eq!(Memo::take(&value).unwrap(), b"so far");
    assert_eq!(flags(handle), None);
    let (value, _, _writer) = pipe();
    assert_eq!(Memo::take(&value).unwrap(), b"");
}

/// A memo of more than `MOST` bytes is refused, and one of exactly `MOST`
/// is taken. It is closed either way.
#[test]
fn a_memo_over_the_bound_is_refused() {
    let _alone = alone();
    for (bytes, taken) in [(MOST, true), (MOST + 1, false)] {
        let (value, handle, mut writer) = pipe();
        // A pipe may have less room than this, so a thread writes it: it
        // ends once the memo is taken and the pipe with it.
        let write = std::thread::spawn(move || writer.write_all(&vec![b'a'; bytes]));
        while waiting(handle) < bytes && !write.is_finished() {
            std::thread::yield_now();
        }
        let memo = Memo::take(&value);
        assert_eq!(memo.as_ref().ok().map(Vec::len), taken.then_some(MOST));
        if let Err(error) = memo {
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(
                error.to_string(),
                format!("{VARIABLE} names more than a memo holds")
            );
        }
        assert_eq!(flags(handle), None, "it is closed either way");
        let _ = write.join().unwrap();
    }
}

/// How many bytes wait in this process's pipe `handle`.
fn waiting(handle: usize) -> usize {
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;
    let mut waiting = 0;
    let null = std::ptr::null_mut();
    // The handle is open; the call writes one u32 and copies nothing.
    let looked = unsafe {
        PeekNamedPipe(
            handle as RawHandle,
            null,
            0,
            null.cast(),
            &mut waiting,
            null.cast(),
        )
    };
    assert_ne!(looked, 0, "{}", io::Error::last_os_error());
    waiting as usize
}

/// A value that names a file, a handle that is not open, more than one
/// handle or a process that did not start when it says is refused as invalid
/// input. What it named is left open and untouched.
#[test]
fn a_value_that_names_something_else_is_refused_and_leaves_it_open() {
    let _alone = alone();
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(b"no memo").unwrap();
    let file_handle = file.as_raw_handle() as usize;
    let (memo, handle, mut writer) = pipe();
    writer.write_all(b"kept").unwrap();
    // A process holds at most 2^24 handles: none has the last number.
    for handles in [
        file_handle.to_string(),
        format!("{handle},{file_handle}"),
        format!("{handle}:1"),
        "0".to_owned(),
        0x7FFF_FFFC_u32.to_string(),
    ] {
        let value = value_of(&handles);
        let error = Memo::take(&value).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{value:?}");
        assert_eq!(
            error.to_string(),
            format!("{VARIABLE} does not name a memo: {value:?}")
        );
    }
    let own = std::process::id();
    let earlier = OsString::from(format!("{own}:1:{handle}"));
    let error = Memo::take(&earlier).map_err(|error| (error.kind(), error.to_string()));
    let why = format!("{VARIABLE} does not name a running program: process {own}");
    assert_eq!(error, Err((io::ErrorKind::InvalidInput, why)));

    assert_eq!(Memo::take(&memo).unwrap(), b"kept", "it was untouched");
    let mut held = String::new();
    io::Seek::rewind(&mut file).unwrap();
    file.read_to_string(&mut held).unwrap();
    assert_eq!(held, "no memo", "it is open and untouched");
}
