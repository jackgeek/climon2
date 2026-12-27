//! The memo on Windows (spec #1300, #1438; resolution #915, item 9; ADR
//! 0025, decision 6): it is held in a pipe that nobody writes to any more,
//! so it is in memory only and gone once it is read. Windows cannot replace
//! a running process, so the program that gives the memo starts the new one
//! and waits for it, and the new one takes the memo from it as it takes the
//! hand-over (`lib.giving.windows.rs`): the value names the process that
//! gives it and its handle on the pipe, the new program reads the pipe
//! through its own copy of that handle, and then closes the handle in the
//! process that gave it. The handle can never be inherited, so no program
//! that either process starts can read the memo.
//!
//! The limit is the hand-over's too: the program that gives the memo must
//! still run when it is taken.

use super::{MOST, PART_MOST, VARIABLE};
use crate::windows::{
    check,
    giving::{Giver, Process, handle_number},
};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle},
    process::Command,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_BROKEN_PIPE, HANDLE},
    System::Pipes::{CreatePipe, PeekNamedPipe},
};

/// The end of the pipe that reads what is held.
#[derive(Debug)]
pub(super) struct Memo(OwnedHandle);

/// A memo that holds the first of `parts`, and how many. The end that
/// writes closes here, so nothing is added to it later.
pub(super) fn holding(parts: &[&[u8]]) -> io::Result<(Memo, usize)> {
    let held = fitting(parts)?;
    let (reader, mut writer) = pipe()?;
    // The pipe has room for all of it, so the write waits for no reader.
    writer.write_all(&parts[..held].concat())?;
    Ok((Memo(reader), held))
}

/// How many of `parts` a memo has room for, each whole and in order. A
/// part that is longer than a part may be is refused.
fn fitting(parts: &[&[u8]]) -> io::Result<usize> {
    let mut room = MOST;
    for (held, part) in parts.iter().enumerate() {
        if part.len() > PART_MOST {
            return Err(super::too_long(part.len()));
        }
        if part.len() > room {
            return Ok(held);
        }
        room -= part.len();
    }
    Ok(parts.len())
}

/// A pipe with room for [`MOST`] bytes, neither end of which any program
/// inherits: the end that reads, and the one that writes.
fn pipe() -> io::Result<(OwnedHandle, File)> {
    let mut reader: HANDLE = ptr::null_mut();
    let mut writer: HANDLE = ptr::null_mut();
    // The call writes two handles; with no attributes neither can be
    // inherited.
    check(unsafe { CreatePipe(&mut reader, &mut writer, ptr::null(), MOST as u32) })?;
    // CreatePipe returned two new handles this call owns.
    let (reader, writer) = unsafe {
        (
            OwnedHandle::from_raw_handle(reader),
            OwnedHandle::from_raw_handle(writer),
        )
    };
    Ok((reader, File::from(writer)))
}

/// Gives the memo up to the program `command` runs, and to no other:
/// `command`'s environment names this process and its handle, for that
/// program to take. The handle stays open until it does, or until this
/// process ends.
pub(super) fn pass(memo: Memo, command: &mut Command) -> io::Result<()> {
    let own = Process::this()?;
    let handle = memo.0.into_raw_handle() as usize;
    command.env(VARIABLE, own.value(&[handle]));
    Ok(())
}

/// The bytes of the memo `value` names, taken from the process it names,
/// whose handle is closed by it. A value that names no pipe, or a process
/// that no longer runs, is an error, and leaves what it named open and
/// untouched.
pub(super) fn take(value: &OsStr) -> io::Result<Vec<u8>> {
    let (process, handle) = named(value).ok_or_else(|| super::no_memo(value))?;
    let giver = process.opened(VARIABLE)?;
    let (memo, waiting) = copied(&giver, handle).map_err(|_| super::no_memo(value))?;
    giver.closed(handle)?;
    read(memo, waiting)
}

/// This process's own copy of the pipe `handle` of `giver`'s, and how many
/// bytes wait in it. An error when it is no pipe, which `giver` keeps.
fn copied(giver: &Giver, handle: usize) -> io::Result<(File, usize)> {
    let memo = File::from(giver.copied(handle)?);
    let waiting = waiting(&memo)?;
    Ok((memo, waiting))
}

/// The process and the one handle that `value` names.
fn named(value: &OsStr) -> Option<(Process, usize)> {
    let (process, handle) = Process::named(value)?;
    Some((process, handle_number(handle)?))
}

/// How many bytes wait in the pipe `memo` now; none of them is taken. An
/// error when it is no pipe. A pipe that nobody can write to any more and
/// that holds nothing has none.
fn waiting(memo: &File) -> io::Result<usize> {
    let mut waiting = u32::default();
    // The handle is open; the call writes one u32 and copies nothing.
    let looked = check(unsafe {
        PeekNamedPipe(
            memo.as_raw_handle(),
            ptr::null_mut(),
            0u32,
            ptr::null_mut(),
            &mut waiting,
            ptr::null_mut(),
        )
    });
    match looked {
        Err(error) if error.raw_os_error() != Some(ERROR_BROKEN_PIPE as i32) => Err(error),
        _ => Ok(waiting as usize),
    }
}

/// The `waiting` bytes that `memo` holds, which is closed by it. More is
/// not waited for: somebody could still write to a pipe that is no memo.
fn read(mut memo: File, waiting: usize) -> io::Result<Vec<u8>> {
    if waiting > MOST {
        return Err(super::too_much());
    }
    let mut bytes = vec![u8::default(); waiting];
    memo.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Whether `name` is [`VARIABLE`]'s: in any case, as Windows names
/// variables.
pub(super) fn names_variable(name: &OsStr) -> bool {
    name.eq_ignore_ascii_case(VARIABLE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The variable is named in any case, and no other name is its.
    #[test]
    fn the_variable_is_named_in_any_case() {
        assert!(names_variable(OsStr::new(VARIABLE)));
        assert!(names_variable(OsStr::new("climon2_web_memo")));
        assert!(!names_variable(OsStr::new("CLIMON2_WEB_MEMO2")));
        assert!(!names_variable(OsStr::new("")));
    }

    /// A value names a process, its start and one handle.
    #[test]
    fn a_value_names_a_process_and_one_handle() {
        let named = |text: &str| {
            let (process, handle) = named(OsStr::new(text))?;
            Some((process.id, process.started, handle))
        };
        assert_eq!(named("7:9:4"), Some((7, 9, 4)));
        for refused in [
            "", "4", "7:4", "7:9:", "7:9:0", "7:9:4,8", "7:9:4:8", "x:9:4",
        ] {
            assert_eq!(named(refused), None, "{refused:?}");
        }
    }

    /// What waits in a pipe is counted while somebody may still write to it
    /// and after, and a pipe that ended holds nothing. A file is no pipe.
    #[test]
    fn what_waits_in_a_pipe_is_counted_and_not_taken() {
        let (reader, mut writer) = pipe().unwrap();
        let reader = File::from(reader);
        assert_eq!(waiting(&reader).unwrap(), 0);
        writer.write_all(b"abc").unwrap();
        assert_eq!(waiting(&reader).unwrap(), 3);
        drop(writer);
        assert_eq!(waiting(&reader).unwrap(), 3);
        assert_eq!(io::copy(&mut (&reader), &mut io::sink()).unwrap(), 3);
        assert_eq!(waiting(&reader).unwrap(), 0);
        let file = File::open(std::env::current_exe().unwrap()).unwrap();
        assert!(waiting(&file).is_err());
    }
}
