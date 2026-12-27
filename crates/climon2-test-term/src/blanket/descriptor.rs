//! The blanket permissions check on Windows (ADR 0013; acceptance, "Blanket
//! checks"): `links/` and each file in it hold the private descriptor,
//! owned by the user's SID with a protected DACL of one ACE, that SID with
//! full control, inherited by a folder's children. The descriptor is read
//! here independently of the product's own check, which is what it tests.
//!
//! Both the expected and the found descriptor are written by the same
//! conversion, which spells a well-known SID by its alias (`LA` for the
//! built-in Administrator, which CI runs as).

use std::{
    ffi::c_void,
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, HANDLE, LocalFree},
    Security::{
        Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
            ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
            SE_FILE_OBJECT,
        },
        DACL_SECURITY_INFORMATION, GetTokenInformation, OWNER_SECURITY_INFORMATION, TOKEN_QUERY,
        TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        READ_CONTROL,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

/// The parts of a descriptor the check reads.
const OWNER_AND_DACL: u32 = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;

/// What a checked path is, which decides its ACE's inheritance.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// `links/`: its ACE is inherited by what is created in it.
    Folder,
    /// A file in `links/`: its ACE has no inheritance flags.
    File,
}

impl Kind {
    fn inheritance(self) -> &'static str {
        match self {
            Self::Folder => "OICI",
            Self::File => "",
        }
    }
}

/// Asserts that `path` itself, never a link's target, holds the private
/// descriptor for its kind.
pub(super) fn assert_private(path: &Path, kind: Kind) {
    let found = found(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let wanted = private(kind).expect("the private descriptor");
    assert_eq!(
        found,
        wanted,
        "{} does not hold the private descriptor",
        path.display()
    );
}

/// The owner and DACL `path` itself holds, in SDDL.
pub(crate) fn found(path: &Path) -> io::Result<String> {
    let file = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    sddl(&security_of(&file)?)
}

/// The private descriptor for `kind`, in SDDL as the conversion writes it.
pub(crate) fn private(kind: Kind) -> io::Result<String> {
    sddl(&descriptor(&private_sddl(kind)?)?)
}

/// The access list that a private folder gives what is made in it without a
/// descriptor of its own, as a socket is, in SDDL: the user's full control,
/// marked as inherited.
pub(crate) fn inherited() -> io::Result<String> {
    sddl(&descriptor(&format!("D:(A;ID;FA;;;{})", user_sid()?))?)
}

/// The access list alone of `sddl`, an owner and an access list.
pub(crate) fn access_list(sddl: &str) -> &str {
    sddl.find("D:").map_or("", |at| &sddl[at..])
}

/// The private descriptor for `kind` as the product spells it (ADR 0003).
fn private_sddl(kind: Kind) -> io::Result<String> {
    let user = user_sid()?;
    Ok(format!("O:{user}D:P(A;{};FA;;;{user})", kind.inheritance()))
}

/// The owner and DACL `file` holds.
fn security_of(file: &File) -> io::Result<Local> {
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

/// A descriptor built from `text` in SDDL.
fn descriptor(text: &str) -> io::Result<Local> {
    let text: Vec<u16> = std::ffi::OsStr::new(text)
        .encode_wide()
        .chain([0])
        .collect();
    let mut descriptor = ptr::null_mut();
    // The text is NUL-terminated; the descriptor is allocated for this call to free.
    check(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
        )
    })?;
    Ok(Local(descriptor))
}

/// The owner and DACL of `descriptor`, in SDDL.
fn sddl(descriptor: &Local) -> io::Result<String> {
    let mut text = ptr::null_mut();
    // The descriptor is valid; the text is allocated for this call to free.
    check(unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.0,
            SDDL_REVISION_1,
            OWNER_AND_DACL,
            &mut text,
            ptr::null_mut(),
        )
    })?;
    Ok(Local(text.cast()).text())
}

/// The process token's user SID, in SDDL.
fn user_sid() -> io::Result<String> {
    let mut token: HANDLE = ptr::null_mut();
    // The current-process pseudo-handle needs no closing; the token does.
    check(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) })?;
    // OpenProcessToken returned a new handle this call owns.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    // A TOKEN_USER and the largest SID fit, aligned for the structure.
    let mut buffer = [0u64; 16];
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
struct Local(*mut c_void);

impl Local {
    /// The NUL-terminated UTF-16 text this memory holds.
    fn text(&self) -> String {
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

/// A BOOL result: zero is failure, read from the thread's last error.
fn check(result: windows_sys::core::BOOL) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Creates `path` with the private descriptor for `kind`, as the product
/// creates it: a folder, or a file holding `contents`; for the tests of the
/// check.
#[cfg(test)]
pub(crate) fn create_private(path: &Path, kind: Kind, contents: &[u8]) {
    use std::io::Write;
    use windows_sys::Win32::{
        Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Security::SECURITY_ATTRIBUTES,
        Storage::FileSystem::{CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL},
    };
    let built = descriptor(&private_sddl(kind).unwrap()).unwrap();
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: built.0,
        bInheritHandle: 0,
    };
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    match kind {
        // The name is NUL-terminated and the attributes outlive the call.
        Kind::Folder => check(unsafe { CreateDirectoryW(name.as_ptr(), &attributes) }).unwrap(),
        Kind::File => {
            // As above; the handle is new and owned by the file made from it.
            let handle = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    &attributes,
                    CREATE_NEW,
                    FILE_ATTRIBUTE_NORMAL,
                    ptr::null_mut(),
                )
            };
            assert_ne!(handle, INVALID_HANDLE_VALUE, "{}", path.display());
            let mut file = unsafe { File::from_raw_handle(handle) };
            file.write_all(contents).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fails(path: &Path, kind: Kind) -> String {
        let failure =
            std::panic::catch_unwind(|| assert_private(path, kind)).expect_err("the check fails");
        failure
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default()
    }

    #[test]
    fn a_private_folder_and_file_pass() {
        let root = tempfile::tempdir().unwrap();
        let (folder, file) = (root.path().join("links"), root.path().join("relays.json"));
        create_private(&folder, Kind::Folder, b"");
        create_private(&file, Kind::File, b"{}");
        assert_private(&folder, Kind::Folder);
        assert_private(&file, Kind::File);
        assert_eq!(fs::read(&file).unwrap(), b"{}");
    }

    #[test]
    fn an_inherited_descriptor_fails() {
        let root = tempfile::tempdir().unwrap();
        let (folder, file) = (root.path().join("links"), root.path().join("relays.json"));
        fs::create_dir(&folder).unwrap();
        fs::write(&file, "{}").unwrap();
        let failure = fails(&folder, Kind::Folder);
        assert!(
            failure.contains("does not hold the private descriptor"),
            "{failure}"
        );
        assert!(fails(&file, Kind::File).contains("does not hold the private descriptor"));
    }

    #[test]
    fn a_folder_descriptor_on_a_file_fails_and_the_other_way_round() {
        let root = tempfile::tempdir().unwrap();
        let (folder, file) = (root.path().join("links"), root.path().join("relays.json"));
        create_private(&folder, Kind::Folder, b"");
        create_private(&file, Kind::File, b"{}");
        assert!(fails(&folder, Kind::File).contains("does not hold"));
        assert!(fails(&file, Kind::Folder).contains("does not hold"));
    }

    #[test]
    fn a_missing_path_fails_naming_it() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("links");
        assert!(fails(&missing, Kind::Folder).contains(&missing.display().to_string()));
    }

    #[test]
    fn the_private_descriptor_names_the_user_as_owner_and_only_ace() {
        let wanted = private(Kind::Folder).unwrap();
        assert!(wanted.starts_with("O:"), "{wanted}");
        assert!(wanted.contains("D:P(A;OICI;FA;;;"), "{wanted}");
        let file = private(Kind::File).unwrap();
        assert!(file.contains("D:P(A;;FA;;;"), "{file}");
    }
}
