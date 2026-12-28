//! Linux's `/tmp` cleaners age files, so a live socket and its directory
//! are refreshed hourly against them (`runtime.linux.rs`).
#![cfg(target_os = "linux")]
use climon2_platform::{peer, runtime};
use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// When `path` was last modified.
fn modified(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

/// The times are a clock of the test's own, an hour apart; "now" on disk
/// is a file the kernel dates as it makes it, just before the refresh.
#[test]
fn live_socket_and_directory_are_refreshed_before_tmp_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("live.sock");
    let _listener = runtime::bind(&path).unwrap();
    let old = filetime::FileTime::from_unix_time(1, 0);
    filetime::set_symlink_file_times(&path, old, old).unwrap();
    filetime::set_file_times(root.path(), old, old).unwrap();
    let now = Duration::ZERO;
    let mut freshness = runtime::SocketFreshness::new(&path, now);
    freshness.refresh(now + Duration::from_secs(3599)).unwrap();
    assert_eq!(modified(&path), UNIX_EPOCH + Duration::from_secs(1));
    let before = tempfile::NamedTempFile::new().unwrap();
    freshness.refresh(now + Duration::from_secs(3600)).unwrap();
    for path in [&path, &root.path().to_path_buf()] {
        assert!(modified(path) >= modified(before.path()));
    }
    let client = runtime::SocketStream::connect(&path).unwrap();
    peer::authenticate(&client).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(freshness.refresh(now + Duration::from_secs(7200)).is_err());
}
