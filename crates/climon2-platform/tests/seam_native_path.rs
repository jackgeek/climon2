//! The `native_path` seam's contract suite: a path crosses the native
//! client interface (`cm1_path`) in this platform's one encoding, and comes
//! back unchanged. What each platform's encoding is and refuses is in
//! `native_path_unix.rs` and `native_path_windows.rs`.

use climon2_core::native;
use climon2_platform::native_path::{self, ENCODING, NativePath, decode, encode, parse};
use std::{
    path::{Path, PathBuf},
    slice,
};

/// An absolute path on this platform.
fn absolute() -> PathBuf {
    std::env::temp_dir().join("climon2").join("home")
}

/// The bytes a `cm1_path` borrows.
fn borrowed(path: &native::Path) -> &[u8] {
    // SAFETY: a NativePath's cm1_path covers its own bytes while it lives.
    unsafe { slice::from_raw_parts(path.bytes.data, path.bytes.length as usize) }
}

#[test]
fn an_absolute_path_comes_back_unchanged() {
    let path = absolute();
    assert_eq!(decode(&encode(&path)), Some(path.clone()));
    assert_eq!(parse(ENCODING, &encode(&path)), Some(path));
}

#[test]
fn a_native_path_borrows_its_encoding_in_this_platforms_encoding() {
    let path = absolute();
    let encoded = NativePath::new(&path);
    let crossing = encoded.native();
    assert_eq!(crossing.encoding, ENCODING);
    assert_eq!(crossing.reserved, 0);
    assert_eq!(borrowed(&crossing), encode(&path));
    assert_eq!(parse(crossing.encoding, borrowed(&crossing)), Some(path));
}

#[test]
fn this_platforms_encoding_is_one_of_the_two_native_encodings() {
    assert!([native::NATIVE_UNIX, native::NATIVE_WINDOWS].contains(&ENCODING));
}

#[test]
fn every_other_encoding_is_refused() {
    let bytes = encode(&absolute());
    let others = [
        native::NATIVE_UNIX,
        native::NATIVE_WINDOWS,
        ENCODING + 1,
        0,
        u32::MAX,
    ];
    for encoding in others.into_iter().filter(|&encoding| encoding != ENCODING) {
        assert_eq!(parse(encoding, &bytes), None, "{encoding}");
    }
}

#[test]
fn empty_relative_and_nul_paths_are_refused() {
    assert_eq!(decode(&[]), None);
    assert_eq!(parse(ENCODING, &[]), None);
    assert_eq!(decode(&encode(Path::new("climon2"))), None);
    let mut nul = encode(&absolute());
    nul.extend(encode(Path::new("\0")));
    assert_eq!(decode(&nul), None);
}

#[test]
fn the_rule_is_worded() {
    assert!(native_path::RULE.starts_with("paths must be absolute native "));
}
