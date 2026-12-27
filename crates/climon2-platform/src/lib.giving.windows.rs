//! How a process that restarts in place for an upgrade gives handles to the
//! program that takes its place (ADR 0013, decision 5; ADR 0025, decision
//! 6; #1763). Windows cannot replace a running process, so the old one
//! starts the new one and waits for it, and the new one takes the handles
//! from it. The hand-over (`handover.windows.rs`) and the memo
//! (`memo.windows.rs`) both go this way.
//!
//! No handle is ever made inheritable. The old process names itself, by its
//! process ID and its start time, and its handles, in a variable of the new
//! one's environment ([`Process::value`]). The new one opens that process
//! once it has proved to be the one named ([`Process::opened`]), and makes
//! its own copy of each handle ([`Giver::copied`]). Once a copy has proved
//! to be what it is named as, it closes the old process's handle
//! ([`Giver::closed`]).

use super::check;
use std::{
    ffi::OsStr,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, DuplicateHandle, FALSE, HANDLE},
    System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE},
};

/// The process that gives, as a value names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Process {
    pub(crate) id: u32,
    /// When it started, in microseconds since the Unix epoch.
    pub(crate) started: u64,
}

impl Process {
    /// This process.
    pub(crate) fn this() -> io::Result<Self> {
        let id = std::process::id();
        let started = crate::process::start_time(id)?;
        let started = started.ok_or_else(|| io::Error::other("this process has no start time"))?;
        Ok(Self { id, started })
    }

    /// What a variable names this process and its `handles` as: the process
    /// ID, the start time and the handles, a colon between each two and a
    /// comma between each two handles, every number in decimal.
    pub(crate) fn value(self, handles: &[usize]) -> String {
        let numbers: Vec<_> = handles.iter().map(usize::to_string).collect();
        format!("{}:{}:{}", self.id, self.started, numbers.join(","))
    }

    /// The process that `value` names, and what follows its second colon:
    /// the handles, further colons included.
    pub(crate) fn named(value: &OsStr) -> Option<(Self, &str)> {
        let fields: Vec<&str> = value.to_str()?.splitn(3, ':').collect();
        let [id, started, handles] = fields.try_into().ok()?;
        let process = Self {
            id: id.parse().ok()?,
            started: started.parse().ok()?,
        };
        Some((process, handles))
    }

    /// This process open for copying its handles, once it has proved to be
    /// the one that started then. While it stays open its process ID names
    /// no other. `variable` named it, and an error says so.
    pub(crate) fn opened(self, variable: &str) -> io::Result<Giver> {
        // Opening a process by PID has no memory-safety preconditions.
        let process = unsafe { OpenProcess(PROCESS_DUP_HANDLE, FALSE, self.id) };
        if process.is_null() {
            return Err(io::Error::last_os_error());
        }
        // OpenProcess returned a new handle this call owns.
        let process = unsafe { OwnedHandle::from_raw_handle(process) };
        if crate::process::start_time(self.id)? != Some(self.started) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "{variable} does not name a running program: process {}",
                    self.id
                ),
            ));
        }
        Ok(Giver(process))
    }
}

/// A handle's number: not zero.
pub(crate) fn handle_number(text: &str) -> Option<usize> {
    text.parse().ok().filter(|number| *number != 0)
}

/// The process that gives, open for copying its handles.
#[derive(Debug)]
pub(crate) struct Giver(OwnedHandle);

impl Giver {
    /// This process's own copy of `handle`, a handle of the giver's, which
    /// no program inherits.
    pub(crate) fn copied(&self, handle: usize) -> io::Result<OwnedHandle> {
        let mut copy: HANDLE = ptr::null_mut();
        // The giver is open for copying handles; the call writes one handle.
        // The access asked for is spelled `0u32`: a copy with the same access
        // ignores it, so any other value would be an equivalent mutant.
        check(unsafe {
            DuplicateHandle(
                self.0.as_raw_handle(),
                handle as RawHandle,
                GetCurrentProcess(),
                &mut copy,
                0u32,
                FALSE,
                DUPLICATE_SAME_ACCESS,
            )
        })?;
        // DuplicateHandle returned a new handle this call owns.
        Ok(unsafe { OwnedHandle::from_raw_handle(copy) })
    }

    /// Closes `handle`, a handle of the giver's, in the giver.
    pub(crate) fn closed(&self, handle: usize) -> io::Result<()> {
        // With no target process the call only closes the source handle. The
        // access asked for is spelled `0u32`: with no copy made it is
        // ignored, so any other value would be an equivalent mutant.
        check(unsafe {
            DuplicateHandle(
                self.0.as_raw_handle(),
                handle as RawHandle,
                ptr::null_mut(),
                ptr::null_mut(),
                0u32,
                FALSE,
                DUPLICATE_CLOSE_SOURCE,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, os::windows::io::IntoRawHandle};
    use windows_sys::Win32::Foundation::{
        GetHandleInformation, HANDLE_FLAG_INHERIT, SetHandleInformation,
    };

    /// Whether a program started later inherits the open `handle`.
    fn inherits(handle: RawHandle) -> bool {
        let mut flags = 0u32;
        // The handle is open; the call writes one u32.
        check(unsafe { GetHandleInformation(handle, &mut flags) }).unwrap();
        flags & HANDLE_FLAG_INHERIT != 0
    }

    /// A file this test opens, which no program inherits.
    fn opened() -> File {
        File::open(std::env::current_exe().unwrap()).unwrap()
    }

    #[test]
    fn a_value_is_the_process_its_start_and_the_handles_in_decimal() {
        let process = |id, started| Process { id, started };
        assert_eq!(process(5120, 17).value(&[1180, 2724]), "5120:17:1180,2724");
        assert_eq!(process(1, 2).value(&[4]), "1:2:4");
        let own = Process::this().unwrap();
        assert_eq!(own.id, std::process::id());
        let started = crate::process::start_time(own.id).unwrap();
        assert_eq!(Some(own.started), started);
    }

    /// A value has three fields; a colon past the second stays in the last,
    /// where no handle's number has one.
    #[test]
    fn a_value_has_three_fields_with_a_colon_between_each_two() {
        let named = |text: &'static str| {
            Process::named(OsStr::new(text)).map(|(one, rest)| (one.id, one.started, rest))
        };
        assert_eq!(named("7:9:4,8"), Some((7, 9, "4,8")));
        assert_eq!(named("7:9:"), Some((7, 9, "")));
        assert_eq!(named("7:9:4,8:1"), Some((7, 9, "4,8:1")));
        for refused in ["", "7:9", "::", "a:9:4", "7:b:4", "-7:9:4", ":9:4", "7::4"] {
            assert_eq!(named(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn a_handles_number_is_not_zero() {
        assert_eq!(handle_number("4"), Some(4));
        for refused in ["", "0", "a", "-4", " 4"] {
            assert_eq!(handle_number(refused), None, "{refused:?}");
        }
    }

    /// This process's own copy of a handle is a second handle on the same
    /// file that no program inherits, even when the first is inheritable;
    /// closing the first through its process leaves the copy open.
    /// `tests/handover_windows.rs` shows the first is closed.
    #[test]
    fn a_copy_is_inherited_by_no_program_and_outlives_the_handle_it_copies() {
        let handle = opened().into_raw_handle();
        // The handle is open; only its inheritance flag changes.
        check(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })
            .unwrap();
        let giver = Process::this().unwrap().opened("X").unwrap();
        let copy = giver.copied(handle as usize).unwrap();
        assert_ne!(copy.as_raw_handle(), handle);
        assert!(!inherits(copy.as_raw_handle()));
        giver.closed(handle as usize).unwrap();
        assert!(File::from(copy).metadata().is_ok());
        // A process holds at most 2^24 handles: none has this number.
        assert!(giver.copied(0x7FFF_FFFC).is_err());
        assert!(giver.closed(0x7FFF_FFFC).is_err());
    }

    /// A value whose start time is not its process's names no running
    /// program, and neither does one whose process does not exist.
    #[test]
    fn a_process_that_did_not_start_when_named_is_refused() {
        let own = Process::this().unwrap();
        assert!(own.opened("X").is_ok());
        for started in [own.started + 1, own.started - 1] {
            let error = Process { started, ..own }.opened("X").unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{error}");
            assert_eq!(
                error.to_string(),
                format!("X does not name a running program: process {}", own.id)
            );
        }
        // Process IDs are multiples of four: no process has this one.
        let nobody = Process {
            id: u32::MAX,
            ..own
        };
        assert!(nobody.opened("X").is_err());
    }
}
