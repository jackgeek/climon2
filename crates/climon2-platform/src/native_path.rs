//! Paths as they cross the native client interface, `cm1_path` (native
//! revision 1). Each platform has one encoding and rejects every other.
//!
//! On Unix (`native_path.unix.rs`) a path crosses as its own bytes,
//! `CM1_NATIVE_UNIX`: absolute, without NUL, shorter than `PATH_MAX`, with
//! invalid UTF-8 kept. On Windows (`native_path.windows.rs`) it crosses as
//! UTF-16LE code units, `CM1_NATIVE_WINDOWS` (#318): an even number of
//! bytes naming an absolute drive-letter or UNC path, without NUL, at most
//! 32767 code units, with unpaired surrogates kept.
use climon2_core::native;
use std::path::{Path, PathBuf};

/// This platform's `cm1_path` encoding: `CM1_NATIVE_UNIX` on Unix,
/// `CM1_NATIVE_WINDOWS` on Windows.
pub const ENCODING: u32 = os::ENCODING;

/// What [`decode`] requires, in words, as the library reports a refusal.
/// Each platform words its own rule.
pub const RULE: &str = os::RULE;

/// `path` in this platform's [`ENCODING`]: its bytes exactly on Unix, its
/// UTF-16 code units little-endian on Windows.
pub fn encode(path: &Path) -> Vec<u8> {
    os::encode(path)
}

/// The path `bytes` name in this platform's [`ENCODING`], if they keep its
/// [`RULE`]: an absolute path without NUL, within the platform's longest.
pub fn decode(bytes: &[u8]) -> Option<PathBuf> {
    os::decode(bytes)
}

/// A path encoded for the native interface, owned while a `cm1_path`
/// borrows it.
pub struct NativePath(Vec<u8>);

impl NativePath {
    pub fn new(path: &Path) -> Self {
        Self(encode(path))
    }

    /// The `cm1_path` borrowing this encoding.
    pub fn native(&self) -> native::Path {
        native::Path {
            encoding: ENCODING,
            reserved: 0,
            bytes: native::Bytes {
                data: self.0.as_ptr(),
                length: self.0.len() as u64,
            },
        }
    }
}

/// The path a `cm1_path`'s `encoding` and nonempty `bytes` name, if they
/// keep this platform's rule.
pub fn parse(encoding: u32, bytes: &[u8]) -> Option<PathBuf> {
    (encoding == ENCODING).then(|| decode(bytes)).flatten()
}

#[cfg(unix)]
#[path = "native_path.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "native_path.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
