//! What the Windows seams share of asking who owns a file and who may use it
//! (ADR 0013): `private` compares the answer with the private descriptor, and
//! `plugin_file` asks who may change the file (#2440).
use super::check;
use std::{
    ffi::c_void,
    fs::{File, OpenOptions},
    io,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, HANDLE, LocalFree},
    Security::{
        Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT},
        DACL_SECURITY_INFORMATION, GetTokenInformation, OWNER_SECURITY_INFORMATION, TOKEN_QUERY,
        TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        READ_CONTROL,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// The parts of a descriptor that say who owns a file and who may use it.
pub(crate) const OWNER_AND_DACL: u32 = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;

/// The name itself, never a link's target, so that all that is
/// asked of the handle is asked of one object.
pub(crate) fn open_itself(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

/// The owner and DACL `file` has.
pub(crate) fn security_of(file: &File) -> io::Result<Local> {
    let mut descriptor = ptr::null_mut();
    // The handle is open; the descriptor is allocated for this call to free.
    let status = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_AND_DACL,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &mut descriptor,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    Ok(Local(descriptor))
}

/// The process token's user SID, in SDDL.
pub(crate) fn user_sid() -> io::Result<String> {
    let mut token: HANDLE = ptr::null_mut();
    // The current-process pseudo-handle needs no closing; the token does.
    check(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
    // OpenProcessToken returned a new handle this call owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // A TOKEN_USER and the largest SID fit, aligned for the structure.
    let mut buffer = [0u64; 16];
    // Written by the call; its starting value is never read.
    let mut length = 0u32;
    // The buffer is writable for its whole stated size.
    check(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut length,
        )
    })?;
    // GetTokenInformation filled the buffer with a TOKEN_USER.
    let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    let mut text = ptr::null_mut();
    // The SID points into the buffer; the text is allocated for this call to free.
    check(unsafe { ConvertSidToStringSidW(sid, &mut text) })?;
    Ok(Local(text.cast()).text())
}

/// Memory the system allocated for the caller to release with `LocalFree`.
pub(crate) struct Local(pub(crate) *mut c_void);

impl Local {
    /// The NUL-terminated UTF-16 text this memory holds.
    pub(crate) fn text(&self) -> String {
        let start = self.0.cast::<u16>();
        // The system wrote a NUL-terminated string here.
        let length = (0..).take_while(|&i| unsafe { *start.add(i) } != 0).count();
        // Those `length` units are initialised and stay allocated while `self` lives.
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(start, length) })
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        // The pointer came from a system allocation not yet freed.
        unsafe { LocalFree(self.0) };
    }
}
