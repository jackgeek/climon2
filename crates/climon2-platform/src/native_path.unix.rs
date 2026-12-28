//! `CM1_NATIVE_UNIX` paths (native revision 1, `cm1_path`): the path's own
//! bytes, absolute, without NUL and shorter than `PATH_MAX`. Invalid UTF-8
//! is preserved both ways.
use climon2_core::native;
use std::{
    ffi::OsString,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

/// The longest path, in bytes with its NUL, the system accepts.
const PATH_MAX: usize = libc::PATH_MAX as usize;

pub(super) const ENCODING: u32 = native::NATIVE_UNIX;

/// What `decode` requires, as the library reports a refusal.
pub(super) const RULE: &str =
    "paths must be absolute native Unix paths without NUL, shorter than PATH_MAX";

/// The path's bytes, exactly.
pub(super) fn encode(path: &Path) -> Vec<u8> {
    path.as_os_str().as_bytes().to_vec()
}

/// Absolute native Unix bytes, copied byte for byte: invalid UTF-8 is
/// preserved; NUL and paths the system cannot open (`PATH_MAX` bytes or
/// more) are rejected.
pub(super) fn decode(bytes: &[u8]) -> Option<PathBuf> {
    let absolute = bytes.len() < PATH_MAX && bytes.first() == Some(&b'/') && !bytes.contains(&0);
    absolute.then(|| PathBuf::from(OsString::from_vec(bytes.to_vec())))
}
