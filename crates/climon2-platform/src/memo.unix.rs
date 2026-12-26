//! The memo on macOS and Linux (spec #1300; resolution #915, item 9): it is
//! held in a pipe that nobody writes to any more, so it is in memory only
//! and gone once it is read. The program replaces itself by exec, so the
//! descriptor that reads the pipe stays open across it, at the same number,
//! and the value names that number. In this process the descriptor closes
//! on exec while the memo is held and after it is passed, so no other
//! program this process starts can read it. The command itself opens it
//! across exec, as its last step before it becomes the program. The limit
//! is the hand-over's (`handover.unix.rs`): from that step until the exec a
//! moment later, a program that another thread starts would get it too.
//!
//! A part is written whole or not at all: no part is longer than the system
//! writes to a pipe in one piece ([`PART_MOST`] is POSIX's least), and the
//! pipe is never waited on, so a system that gives a pipe less room than
//! [`MOST`] only makes the memo hold less.

use super::{MOST, PART_MOST, VARIABLE};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, PipeReader, PipeWriter, Read, Write},
    mem::ManuallyDrop,
    os::{
        fd::{AsRawFd, FromRawFd, IntoRawFd, RawFd},
        unix::{fs::FileTypeExt, process::CommandExt},
    },
    process::Command,
};

/// The end of the pipe that reads what is held.
#[derive(Debug)]
pub(super) struct Memo(PipeReader);

/// A memo that holds the first of `parts`, and how many. The end that
/// writes closes here, so whoever reads the memo finds its end.
pub(super) fn holding(parts: &[&[u8]]) -> io::Result<(Memo, usize)> {
    let (reader, writer) = io::pipe()?;
    let held = filled(&writer, parts)?;
    Ok((Memo(reader), held))
}

/// Writes the first of `parts` to `writer`, each whole, until one would
/// pass [`MOST`] bytes or the pipe takes no more. How many it wrote.
pub(super) fn filled(writer: &PipeWriter, parts: &[&[u8]]) -> io::Result<usize> {
    never_waiting(writer.as_raw_fd())?;
    let mut room = MOST;
    for (held, part) in parts.iter().enumerate() {
        if !taken(writer, part, room)? {
            return Ok(held);
        }
        room -= part.len();
    }
    Ok(parts.len())
}

/// Whether `part` was written to `writer`, which has `room` for so many
/// bytes more. A part that is longer than a part may be is refused.
fn taken(writer: &PipeWriter, part: &[u8], room: usize) -> io::Result<bool> {
    if part.len() > PART_MOST {
        return Err(too_long(part.len()));
    }
    Ok(part.len() <= room && written(writer, part)?)
}

/// The refusal of a part of `length` bytes.
fn too_long(length: usize) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("a part of a memo has {length} bytes, and may have {PART_MOST}"),
    )
}

/// Whether `part` was written to `writer`: not when the pipe has no room
/// for all of it, and then nothing of it was.
fn written(mut writer: &PipeWriter, part: &[u8]) -> io::Result<bool> {
    match writer.write(part) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(false),
        Err(error) => Err(error),
    }
}

/// Gives the memo up to the program `command` runs, and to no other:
/// `command`'s environment names its descriptor, and `command` opens that
/// across exec as its last step before it becomes the program. Until then
/// it still closes on exec in this process.
pub(super) fn pass(memo: Memo, command: &mut Command) -> io::Result<()> {
    let descriptor = memo.0.into_raw_fd();
    command.env(VARIABLE, descriptor.to_string());
    // SAFETY: after a fork the hook only sets a descriptor's flags with
    // `fcntl`, which is async-signal-safe, and reads a number this process
    // stored before it; it allocates nothing and takes no lock.
    unsafe { command.pre_exec(move || open_across_exec(descriptor)) };
    Ok(())
}

/// The bytes of the memo `value` names, which is closed by it. A value
/// that names no pipe is an error, and leaves what it named open and
/// untouched.
pub(super) fn take(value: &OsStr) -> io::Result<Vec<u8>> {
    let refused = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{VARIABLE} does not name a memo: {value:?}"),
        )
    };
    let descriptor = descriptor(value).ok_or_else(refused)?;
    // SAFETY: the descriptor stays unowned, so open, until it has proved to
    // be a pipe: the program that restarted gave it up, by `pass`, to this
    // process.
    let named = ManuallyDrop::new(unsafe { File::from_raw_fd(descriptor) });
    if !named
        .metadata()
        .is_ok_and(|held| held.file_type().is_fifo())
    {
        return Err(refused());
    }
    read(ManuallyDrop::into_inner(named))
}

/// Everything `memo` holds now, which is waited for no longer: a pipe that
/// somebody can still write to has no end.
fn read(memo: File) -> io::Result<Vec<u8>> {
    never_waiting(memo.as_raw_fd())?;
    let mut bytes = Vec::new();
    let read = memo.take(MOST as u64 + 1).read_to_end(&mut bytes);
    match read {
        Err(error) if error.kind() != io::ErrorKind::WouldBlock => return Err(error),
        _ => {}
    }
    if bytes.len() > MOST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{VARIABLE} names more than a memo holds"),
        ));
    }
    Ok(bytes)
}

/// Whether `name` is [`VARIABLE`]'s: exactly, as Unix names variables.
pub(super) fn names_variable(name: &OsStr) -> bool {
    name == VARIABLE
}

/// The descriptor in `value`: one number above standard error's.
fn descriptor(value: &OsStr) -> Option<RawFd> {
    let number: RawFd = value.to_str()?.parse().ok()?;
    (number > 2).then_some(number)
}

/// Opens `descriptor` across exec, in the process about to become the
/// program it is passed to.
fn open_across_exec(descriptor: RawFd) -> io::Result<()> {
    // SAFETY: F_SETFD only sets the descriptor's flags.
    crate::syscall::checked(unsafe { libc::fcntl(descriptor, libc::F_SETFD, 0) }).map(|_| ())
}

/// No read and no write of `descriptor` waits from now on.
fn never_waiting(descriptor: RawFd) -> io::Result<()> {
    // SAFETY: F_GETFL only reads the status flags of the open file.
    let flags = crate::syscall::checked(unsafe { libc::fcntl(descriptor, libc::F_GETFL) })?;
    // SAFETY: F_SETFL only sets the status flags of the open file.
    crate::syscall::checked(unsafe {
        libc::fcntl(descriptor, libc::F_SETFL, flags | libc::O_NONBLOCK)
    })
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pipe that takes no more holds none of the parts it is given, and
    /// nothing of one: what it holds is what it held before.
    #[test]
    fn a_pipe_with_no_room_holds_no_part() {
        let (mut reader, writer) = io::pipe().unwrap();
        never_waiting(writer.as_raw_fd()).unwrap();
        let mut before = 0;
        while written(&writer, &[b'f'; PART_MOST]).unwrap() {
            before += PART_MOST;
        }
        assert!(before > 0);
        assert_eq!(filled(&writer, &[&[b'x'; PART_MOST], b"y"]).unwrap(), 0);
        drop(writer);
        let mut held = Vec::new();
        reader.read_to_end(&mut held).unwrap();
        assert_eq!(held, vec![b'f'; before]);
    }

    /// A value names one descriptor above standard error's, in decimal.
    #[test]
    fn a_value_names_one_descriptor_above_standard_error() {
        let named = |text: &str| descriptor(OsStr::new(text));
        assert_eq!(named("3"), Some(3));
        assert_eq!(named("17"), Some(17));
        for refused in ["", "2", "0", "-4", "3,4", "x", "3 "] {
            assert_eq!(named(refused), None, "{refused:?}");
        }
        use std::os::unix::ffi::OsStrExt;
        assert_eq!(descriptor(OsStr::from_bytes(b"3\xff")), None);
    }

    /// A failure to write that is not for want of room is a failure.
    #[test]
    fn a_write_that_fails_otherwise_is_a_failure() {
        let (reader, writer) = io::pipe().unwrap();
        // Nobody reads the pipe any more. The signal for that is ignored
        // in a test program, as in every Rust program.
        drop(reader);
        let error = filled(&writer, &[b"a"]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    }
}
