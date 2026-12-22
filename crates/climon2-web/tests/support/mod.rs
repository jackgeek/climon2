//! What the tests of the page's build share (`tests/bun.rs`,
//! `tests/page.rs`).
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub const BUN_PIN: &str = include_str!("../../../../pins/bun.txt");

pub fn sha256(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A folder of this test run's own, under Cargo's, empty at first.
pub fn scratch(name: &str) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("page-{name}"));
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// The pinned Bun, as the build script finds it.
pub fn pinned_bun() -> PathBuf {
    let fallback = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bun");
    crate::bun::pinned(BUN_PIN, |name| env::var_os(name), &fallback).expect("the pinned Bun")
}

/// What a cache folder holds: its entries' names.
pub fn held(cache: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(cache)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}
