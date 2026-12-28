//! `CM1_NATIVE_UNIX` paths (native revision 1, `cm1_path`): a Unix path
//! crosses as its own bytes, absolute, without NUL and shorter than
//! `PATH_MAX`, with invalid UTF-8 kept.
#![cfg(unix)]

use climon2_core::native;
use climon2_platform::native_path::{ENCODING, NativePath, RULE, decode, encode, parse};
use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

/// The system's `PATH_MAX`: 4096 on Linux, 1024 on macOS.
const PATH_MAX: usize = libc::PATH_MAX as usize;

/// The absolute path of exactly `length` bytes.
fn of_length(length: usize) -> Vec<u8> {
    let mut bytes = vec![b'a'; length];
    bytes[0] = b'/';
    bytes
}

#[test]
fn the_encoding_is_native_unix() {
    assert_eq!(ENCODING, native::NATIVE_UNIX);
    assert_eq!(
        NativePath::new(Path::new("/")).native().encoding,
        native::NATIVE_UNIX
    );
}

#[test]
fn the_rule_names_the_unix_limits() {
    assert_eq!(
        RULE,
        "paths must be absolute native Unix paths without NUL, shorter than PATH_MAX"
    );
}

#[test]
fn a_path_crosses_as_its_own_bytes_with_invalid_utf8_kept() {
    let bytes = b"/tmp/climon2/\xff\xfe-home".to_vec();
    let path = PathBuf::from(OsStr::from_bytes(&bytes));
    assert_eq!(encode(&path), bytes);
    let decoded = decode(&bytes).unwrap();
    assert_eq!(decoded.as_os_str().as_bytes(), bytes.as_slice());
    assert_eq!(parse(native::NATIVE_UNIX, &bytes), Some(path));
}

#[test]
fn the_root_alone_is_absolute() {
    assert_eq!(decode(b"/"), Some(PathBuf::from("/")));
}

#[test]
fn relative_paths_and_nul_are_refused() {
    for bytes in [
        &b"tmp/climon2"[..],
        b"./climon2",
        b"~/climon2",
        b"/tmp/a\0b",
        b"\0",
    ] {
        assert_eq!(decode(bytes), None, "{:?}", OsStr::from_bytes(bytes));
    }
}

#[test]
fn a_path_is_shorter_than_path_max() {
    let longest = of_length(PATH_MAX - 1);
    assert_eq!(
        decode(&longest).map(|path| path.as_os_str().len()),
        Some(PATH_MAX - 1)
    );
    assert_eq!(decode(&of_length(PATH_MAX)), None);
    assert_eq!(decode(&of_length(PATH_MAX + 1)), None);
}

#[test]
fn a_windows_encoded_path_is_refused() {
    assert_eq!(parse(native::NATIVE_WINDOWS, b"/tmp/climon2"), None);
}
