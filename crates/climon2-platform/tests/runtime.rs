#![cfg(any(target_os = "macos", target_os = "linux"))]

use climon2_platform::{peer, runtime};
use std::{
    fs,
    os::unix::{fs::PermissionsExt, net::UnixStream},
};

fn directory() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(".rt")
        .tempdir_in(runtime::temp_root())
        .unwrap()
}

#[test]
fn issue18_home_is_created_then_canonicalized_and_socket_is_private_and_authenticated() {
    let root = directory();
    let home = runtime::canonical_home(&root.path().join("home")).unwrap();
    assert!(home.is_absolute());
    let path = root.path().join("socket");
    let listener = runtime::bind(&path).unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let client = UnixStream::connect(&path).unwrap();
    let server = peer::accept(&listener).unwrap();
    peer::authenticate(&server).unwrap();
    assert_eq!(peer::uid(&server).unwrap(), peer::effective_uid());
    assert!(peer::authenticate_uid(&server, peer::effective_uid() + 1).is_err());
    drop(client);
    assert!(runtime::bind(&root.path().join("x".repeat(104))).is_err());
}

/// `bind` holds the system's limit, 103 bytes on Linux and macOS (ADR
/// 0003), for any path.
#[test]
fn bind_admits_a_103_byte_path_and_refuses_104_bytes() {
    let directory = directory();
    let prefix = directory.path().as_os_str().len() + 1;
    let path = |length: usize| directory.path().join("s".repeat(length - prefix));

    drop(runtime::bind(&path(103)).unwrap());
    let error = runtime::bind(&path(104)).err().unwrap();

    assert_eq!(error.to_string(), "socket path exceeds 103 bytes");
    assert!(!path(104).exists());
}

/// The folder `c2 config` shows as `runtime.directory`'s example is one the
/// loader accepts here.
#[test]
fn the_unix_example_folder_is_one_a_user_may_choose() {
    assert_eq!(runtime::EXAMPLE_DIRECTORY, "/home/you/.c2-run");
    let path = std::path::Path::new(runtime::EXAMPLE_DIRECTORY);
    climon2_core::layout::RuntimeLayout::chosen(path).unwrap();
}
