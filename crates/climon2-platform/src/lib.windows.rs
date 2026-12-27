//! The process-start helpers every Windows seam shares: a thread attribute
//! list, a command line quoted as the C runtime parses it, a NUL-terminated
//! UTF-16 string, a failed call's error, a job that ends with its last
//! handle, the handles of a started process, and a process by its PID. `pty`,
//! `daemon`, `command`, `handover`, `process` and `plugin_process` reach them
//! as `crate::windows::…` (#1659). They are no seam's interface, so they stay
//! crate-private. `lib.security.windows.rs` holds what they share of asking
//! who may use a file.
use std::{
    ffi::OsStr,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr,
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_INVALID_PARAMETER, FALSE, WAIT_OBJECT_0},
        System::{
            JobObjects::{
                CreateJobObjectW, JOB_OBJECT_LIMIT, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{
                DeleteProcThreadAttributeList, InitializeProcThreadAttributeList,
                LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess, PROCESS_INFORMATION,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, UpdateProcThreadAttribute,
                WaitForSingleObject,
            },
        },
    },
    core::BOOL,
};

#[path = "lib.security.windows.rs"]
pub(crate) mod security;

/// A process thread attribute list of a fixed number of attributes.
pub(crate) struct Attributes {
    buffer: Vec<u64>,
}

impl Attributes {
    pub(crate) fn new(count: u32) -> io::Result<Self> {
        let mut size = usize::default();
        // Asks for the size only; this call fails by design.
        unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), count, 0u32, &mut size) };
        let mut attributes = Self {
            buffer: vec![u64::default(); size.div_ceil(8)],
        };
        // The buffer holds `size` bytes, aligned for the list.
        check(unsafe {
            InitializeProcThreadAttributeList(attributes.list(), count, 0u32, &mut size)
        })?;
        Ok(attributes)
    }

    pub(crate) fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.as_mut_ptr().cast()
    }

    /// `value` must point at `size` bytes that outlive every use of the list.
    pub(crate) fn update(
        &mut self,
        attribute: u32,
        value: *const std::ffi::c_void,
        size: usize,
    ) -> io::Result<()> {
        // As the caller guarantees.
        check(unsafe {
            UpdateProcThreadAttribute(
                self.list(),
                0u32,
                attribute as usize,
                value,
                size,
                ptr::null_mut(),
                ptr::null(),
            )
        })
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // The list was initialized in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// The command line for `argv`, NUL-terminated, each argument quoted as the
/// Microsoft C runtime parses it.
pub(crate) fn command_line(argv: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Vec<u16> {
    let mut line = Vec::new();
    for argument in argv {
        if !line.is_empty() {
            line.push(u16::from(b' '));
        }
        quote(argument.as_ref(), &mut line);
    }
    // The terminating NUL; spelled with its type so it is never mutated.
    line.push(0u16);
    line
}

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

fn quote(argument: &OsStr, line: &mut Vec<u16>) {
    let units: Vec<u16> = argument.encode_wide().collect();
    if plain(&units) {
        line.extend(units);
        return;
    }
    line.push(QUOTE);
    let mut backslashes = 0;
    for unit in units {
        backslashes = escaped(unit, backslashes, line);
    }
    line.extend(std::iter::repeat_n(BACKSLASH, 2 * backslashes));
    line.push(QUOTE);
}

/// Whether `units` needs no quotes: it is not empty and holds no space, tab,
/// newline, vertical tab or quote.
fn plain(units: &[u16]) -> bool {
    !units.is_empty()
        && !units
            .iter()
            .any(|&unit| matches!(unit, 0x20 | 0x09 | 0x0A | 0x0B | 0x22))
}

/// Adds `unit` inside quotes after `backslashes` held back; the backslashes
/// now held back. Backslashes before a quote double, and the quote is escaped.
fn escaped(unit: u16, backslashes: usize, line: &mut Vec<u16>) -> usize {
    if unit == BACKSLASH {
        return backslashes + 1;
    }
    let count = if unit == QUOTE {
        2 * backslashes + 1
    } else {
        backslashes
    };
    line.extend(std::iter::repeat_n(BACKSLASH, count));
    line.push(unit);
    0
}

/// `text` as a NUL-terminated UTF-16 string.
pub(crate) fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(Some(0u16)).collect()
}

pub(crate) fn check(result: BOOL) -> io::Result<()> {
    if result == FALSE {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The process `pid`, open to be asked about and waited for.
/// Only "no such process" (`ERROR_INVALID_PARAMETER`) means there is none.
pub(crate) fn open(pid: u32) -> io::Result<Option<OwnedHandle>> {
    // Opening a process by PID has no memory-safety preconditions.
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            FALSE,
            pid,
        )
    };
    if handle.is_null() {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER as i32) {
            return Ok(None);
        }
        return Err(error);
    }
    // OpenProcess returned a new handle this call owns.
    Ok(Some(unsafe { OwnedHandle::from_raw_handle(handle) }))
}

/// A process object outlives its process while anyone holds a handle to it.
pub(crate) fn exited(process: &OwnedHandle) -> bool {
    // The handle is open with SYNCHRONIZE; a zero timeout only looks. Spelled
    // `0u32`: a 1 ms timeout gives the same answer, an equivalent mutant.
    unsafe { WaitForSingleObject(process.as_raw_handle(), 0u32) == WAIT_OBJECT_0 }
}

/// A new job that ends whatever is left in it when its last handle closes,
/// with `limits` beside that. No program inherits the handle. Nothing in the
/// job may break away from it unless `limits` allow it.
pub(crate) fn kill_on_close_job(limits: JOB_OBJECT_LIMIT) -> io::Result<OwnedHandle> {
    // An anonymous job with default security.
    let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // `raw` is a new job handle that nothing else owns.
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut information = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    information.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | limits;
    // The call reads one JOBOBJECT_EXTENDED_LIMIT_INFORMATION of the size given.
    check(unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const information).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    })?;
    Ok(job)
}

/// The new process's handle, its first thread's and its PID.
pub(crate) fn started(information: PROCESS_INFORMATION) -> (OwnedHandle, OwnedHandle, u32) {
    // Both handles are new and owned by nothing else.
    unsafe {
        (
            OwnedHandle::from_raw_handle(information.hProcess),
            OwnedHandle::from_raw_handle(information.hThread),
            information.dwProcessId,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(argv: &[&str]) -> String {
        let mut line = command_line(argv);
        assert_eq!(line.pop(), Some(0));
        String::from_utf16(&line).unwrap()
    }

    #[test]
    fn arguments_are_quoted_as_the_c_runtime_parses_them() {
        assert_eq!(line(&["cmd.exe", "/d"]), "cmd.exe /d");
        assert_eq!(
            line(&[r"C:\Program Files\x.exe", ""]),
            r#""C:\Program Files\x.exe" """#
        );
        assert_eq!(line(&["a", r#"say "hi""#]), r#"a "say \"hi\"""#);
        assert_eq!(
            line(&["a", "tab\there", "nl\nx", "vt\x0bx"]),
            "a \"tab\there\" \"nl\nx\" \"vt\x0bx\""
        );
        assert_eq!(line(&["a", r#"\"q"#, r#"\\"r"#]), r#"a "\\\"q" "\\\\\"r""#);
        assert_eq!(
            line(&["a", r"dir\ x\", r"y z\\"]),
            r#"a "dir\ x\\" "y z\\\\""#
        );
        assert_eq!(line(&[r"plain\path"]), r"plain\path");
        assert_eq!(line(&[] as &[&str]), "");
    }

    #[test]
    fn a_failed_call_is_the_last_error() {
        assert!(check(1).is_ok());
        assert!(check(FALSE).is_err());
    }

    #[test]
    fn a_string_ends_with_one_nul() {
        assert_eq!(
            wide(OsStr::new("ab")),
            [u16::from(b'a'), u16::from(b'b'), 0]
        );
    }
}
