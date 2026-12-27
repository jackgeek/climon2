//! The private folder on Linux and macOS.
#![cfg(unix)]
use climon2_plugin_base::Folder;
use std::os::unix::fs::PermissionsExt;

#[test]
fn a_folder_is_its_users_alone() {
    let folder = Folder::new().unwrap();
    let mode = folder.path().metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o700);
}
