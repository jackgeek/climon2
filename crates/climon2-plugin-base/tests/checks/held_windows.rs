//! Whether another process has a handle of this one's: what the Windows
//! tests of what a program inherits ask, here and in `climon2-plugin-host`,
//! which includes this file by its path.
use std::{
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr,
};
use windows_sys::Win32::{
    Foundation::{
        CompareObjectHandles, DUPLICATE_SAME_ACCESS, DuplicateHandle, FALSE, HANDLE,
        HANDLE_FLAG_INHERIT, SetHandleInformation,
    },
    System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE},
};

/// The most handles of a process that [`holds`] looks at, by far more than
/// a stand-in has. A handle's number is a multiple of four.
const MOST_HANDLES: usize = 16_384;

/// Lets every program this process starts inherit `handle`, unless its
/// start says otherwise.
pub fn inheritable(handle: RawHandle) {
    // The handle is open.
    let made = unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
    assert_ne!(made, FALSE, "{}", io::Error::last_os_error());
}

/// Whether the process `pid` has a handle to the very object that `held` of
/// this process is one to: an inherited or a copied one, not another
/// opening of the same file.
pub fn holds(pid: u32, held: RawHandle) -> bool {
    // Opening by PID has no preconditions.
    let raw = unsafe { OpenProcess(PROCESS_DUP_HANDLE, FALSE, pid) };
    assert!(!raw.is_null(), "{}", io::Error::last_os_error());
    // A new handle nothing else owns.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    (1..=MOST_HANDLES).any(|number| {
        let mut copy: HANDLE = ptr::null_mut();
        // The process is open for copying handles; the call writes one.
        let copied = unsafe {
            DuplicateHandle(
                process.as_raw_handle(),
                (number * 4) as HANDLE,
                GetCurrentProcess(),
                &mut copy,
                0,
                FALSE,
                DUPLICATE_SAME_ACCESS,
            )
        };
        if copied == FALSE {
            return false;
        }
        // A new handle nothing else owns.
        let copy = unsafe { OwnedHandle::from_raw_handle(copy) };
        // Both handles are open.
        unsafe { CompareObjectHandles(copy.as_raw_handle(), held) != FALSE }
    })
}
