//! macOS keeps a live socket's and its directory's timestamps as they are:
//! its refresh does nothing (`runtime.macos.rs`).
#![cfg(target_os = "macos")]
use climon2_platform::runtime;
use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// When `path` was last modified.
fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn a_refresh_leaves_the_socket_and_its_directory_as_they_were() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("live.sock");
    let _listener = runtime::bind(&path).unwrap();
    let old = filetime::FileTime::from_unix_time(1, 0);
    filetime::set_symlink_file_times(&path, old, old).unwrap();
    filetime::set_file_times(root.path(), old, old).unwrap();
    let mut freshness = runtime::SocketFreshness::new(&path, Duration::ZERO);
    freshness.refresh(Duration::from_secs(7200)).unwrap();
    for path in [&path, &root.path().to_path_buf()] {
        assert_eq!(modified(path), UNIX_EPOCH + Duration::from_secs(1));
    }
    fs::remove_file(&path).unwrap();
    freshness.refresh(Duration::from_secs(14_400)).unwrap();
}
