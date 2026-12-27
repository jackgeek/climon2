//! The Windows form's facts, read from the file system (#2440). Each path is
//! opened once, as itself and never through a link, and everything asked of
//! it is asked of that one handle.
use super::{
    AccessFacts, AccessSource, Checked, Grant, Kind, Refusal, Sid, access, access_list::grants,
};
use crate::windows::{
    check as succeeded,
    security::{Local, open_itself, security_of, user_sid},
    wide,
};
use std::{fs, io, os::windows::fs::MetadataExt, path::Path, ptr, slice};
use windows_sys::{
    Wdk::Storage::FileSystem::RtlSetThreadPlaceholderCompatibilityMode,
    Win32::{
        Security::{
            ACL,
            Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW},
            GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, LookupAccountSidW,
        },
        Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
    },
    core::BOOL,
};

/// The Windows file system ignores the case of a name.
pub(super) const IGNORES_CASE: bool = true;

pub(super) fn check(executable: &Path, metadata: &Path) -> Result<Checked, Refusal> {
    access::check(&Real, executable, metadata)
}

/// The file system and this process's own user.
#[derive(Debug)]
struct Real;

impl AccessSource for Real {
    fn user(&self) -> io::Result<Sid> {
        user_sid().map(Sid)
    }

    fn facts(&self, path: &Path) -> io::Result<AccessFacts> {
        let _shown = Placeholders::shown();
        let file = open_itself(path)?;
        let metadata = file.metadata()?;
        let (owner, grants) = who(&security_of(&file)?)?;
        Ok(AccessFacts {
            kind: kind(&metadata),
            link: metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0,
            owner,
            grants,
        })
    }

    fn name(&self, account: &Sid) -> String {
        known_name(account).unwrap_or_else(|_| account.to_string())
    }
}

fn kind(metadata: &fs::Metadata) -> Kind {
    if metadata.is_dir() {
        Kind::Folder
    } else {
        Kind::File
    }
}

/// Shows this thread the placeholders that stand for files kept online as
/// the reparse points they are, until it is dropped. Windows otherwise shows
/// them to some programs as ordinary files.
struct Placeholders {
    before: i8,
}

/// `PHCM_EXPOSE_PLACEHOLDERS`.
const EXPOSE: i8 = 2;

impl Placeholders {
    fn shown() -> Self {
        // It changes only how this thread is shown files.
        let before = unsafe { RtlSetThreadPlaceholderCompatibilityMode(EXPOSE) };
        Self { before }
    }
}

impl Drop for Placeholders {
    fn drop(&mut self) {
        // As above, with the mode the thread had.
        unsafe { RtlSetThreadPlaceholderCompatibilityMode(self.before) };
    }
}

/// Who owns the file `security` is of, and what its access list grants.
fn who(security: &Local) -> io::Result<(Sid, Option<Vec<Grant>>)> {
    Ok((owner(security)?, access_list(security)?))
}

fn owner(security: &Local) -> io::Result<Sid> {
    // Whether the owner was given by default says nothing here.
    let (mut owner, mut defaulted) = (ptr::null_mut(), BOOL::default());
    // The descriptor is valid, and the owner points into it.
    succeeded(unsafe { GetSecurityDescriptorOwner(security.0, &mut owner, &mut defaulted) })?;
    let mut text = ptr::null_mut();
    // The text is allocated for this call to free. No owner is an error.
    succeeded(unsafe { ConvertSidToStringSidW(owner, &mut text) })?;
    Ok(Sid(Local(text.cast()).text()))
}

/// What the access list of `security` grants, or `None` when it has none.
fn access_list(security: &Local) -> io::Result<Option<Vec<Grant>>> {
    // An absent list leaves `list` null, so the two answers are never read.
    let mut list = ptr::null_mut::<ACL>();
    let (mut present, mut defaulted) = (BOOL::default(), BOOL::default());
    // The descriptor is valid, and the list points into it.
    succeeded(unsafe {
        GetSecurityDescriptorDacl(security.0, &mut present, &mut list, &mut defaulted)
    })?;
    if list.is_null() {
        return Ok(None);
    }
    // The list is `AclSize` bytes long, all of them in the descriptor.
    let list = unsafe { slice::from_raw_parts(list.cast::<u8>(), usize::from((*list).AclSize)) };
    let grants = grants(list).ok_or(io::ErrorKind::InvalidData)?;
    Ok(Some(grants))
}

/// The longest account and domain names Windows has, with their NUL.
const LONGEST_NAME: usize = 256;

/// The account's name, after the machine or domain it is of if it has one.
fn known_name(account: &Sid) -> io::Result<String> {
    let text = wide(account.0.as_ref());
    let mut sid = ptr::null_mut();
    // The text is NUL-terminated; the SID is allocated for this call to free.
    succeeded(unsafe { ConvertStringSidToSidW(text.as_ptr(), &mut sid) })?;
    let sid = Local(sid);
    let (mut name, mut domain) = ([0u16; LONGEST_NAME], [0u16; LONGEST_NAME]);
    let (mut name_length, mut domain_length) = (LONGEST_NAME as u32, LONGEST_NAME as u32);
    // Written by the call and never read.
    let mut kind = i32::default();
    // Each buffer is as long as its length says.
    succeeded(unsafe {
        LookupAccountSidW(
            ptr::null(),
            sid.0,
            name.as_mut_ptr(),
            &mut name_length,
            domain.as_mut_ptr(),
            &mut domain_length,
            &mut kind,
        )
    })?;
    // Each length is now that of its text, without the NUL.
    let name = String::from_utf16_lossy(&name[..name_length as usize]);
    let domain = String::from_utf16_lossy(&domain[..domain_length as usize]);
    Ok([domain, name]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\\"))
}
