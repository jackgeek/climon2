#![cfg(any(target_os = "macos", target_os = "linux"))]

use climon2_platform::{peer, private, runtime};
use std::{
    fs,
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::UnixStream,
    },
};

fn directory() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(".rt")
        .tempdir_in(runtime::temp_root())
        .unwrap()
}

#[test]
fn issue18_private_directory_refuses_symlink_file_and_permissive_mode_without_repair() {
    let root = directory();
    let private = root.path().join("private");
    private::private_directory(&private).unwrap();
    assert_eq!(
        fs::metadata(&private).unwrap().permissions().mode() & 0o777,
        0o700
    );
    private::private_directory(&private).unwrap();
    fs::set_permissions(&private, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(private::private_directory(&private).is_err());
    assert_eq!(
        fs::metadata(&private).unwrap().permissions().mode() & 0o777,
        0o750
    );
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&private, &link).unwrap();
    assert!(private::private_directory(&link).is_err());
    let file = root.path().join("file");
    fs::write(&file, b"").unwrap();
    assert!(private::private_directory(&file).is_err());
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

#[test]
fn issue18_private_directory_refuses_existing_root_owned_directory_without_repair() {
    let path = std::path::Path::new("/usr");
    let before = fs::symlink_metadata(path).unwrap();
    assert!(before.is_dir());
    assert_eq!(before.uid(), 0);
    assert_ne!(before.uid(), peer::effective_uid());

    let error = private::private_directory(path).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(error.to_string().contains("wrong owner"));

    let after = fs::symlink_metadata(path).unwrap();
    assert_eq!(
        (
            after.dev(),
            after.ino(),
            after.uid(),
            after.gid(),
            after.mode()
        ),
        (
            before.dev(),
            before.ino(),
            before.uid(),
            before.gid(),
            before.mode()
        )
    );
}

/// #311: session metadata is published through a file only its user can
/// use, created fresh and never through a symlink.
#[test]
fn issue311_a_private_file_is_new_owner_only_and_never_a_symlink() {
    let directory = directory();
    let path = directory.path().join("metadata.publishing");
    let file = private::create_private_file(&path).unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(
        private::create_private_file(&path).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    let link = directory.path().join("link");
    std::os::unix::fs::symlink(directory.path().join("absent"), &link).unwrap();
    assert!(private::create_private_file(&link).is_err());
    assert!(!directory.path().join("absent").exists());
}

/// #312: a new file is created with the umask applied, unlike a private
/// file, and never over an existing file.
#[test]
fn issue312_a_new_file_keeps_the_umask_and_never_replaces_a_file() {
    let directory = directory();
    let path = directory.path().join("instance.log");
    let file = private::create_new_file(&path).unwrap();
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
    assert_eq!(
        private::create_new_file(&path).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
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
