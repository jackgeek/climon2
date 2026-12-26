//! The plugin file check on Windows (#2389): it has no form yet (#2440), so
//! a plugin that is installed is refused, never passed unchecked.
//! `seam_plugin_file.rs` holds what every platform promises.
#![cfg(windows)]

use climon2_platform::plugin_file::{Check, Refusal, Unchecked};
use std::fs;

#[test]
fn an_installed_plugin_is_refused_for_want_of_a_check() {
    let folder = tempfile::tempdir().unwrap();
    let executable = folder.path().join("climon2-transport-x.exe");
    let metadata = folder.path().join("climon2-transport-x.toml");
    fs::write(&executable, "never run").unwrap();
    fs::write(&metadata, "web = true").unwrap();
    let check = Check::real().run(&executable, &metadata);
    assert_eq!(check, Err(Refusal::Unchecked(Unchecked::NoForm)));
}
