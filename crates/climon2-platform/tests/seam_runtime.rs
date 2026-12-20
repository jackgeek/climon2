//! The runtime seam's contract on every platform (#1625; ADR 0003): the
//! one folder limit `climon2-core` holds fits the system's real socket path
//! limit wherever climon2 runs.
use climon2_core::{
    config::RuntimeSettings,
    layout::{RUNTIME_DIRECTORY_MAX, RuntimeLayout},
};
use climon2_platform::runtime::{self, RuntimeDirectory};
use std::fs;

/// A chosen folder of the longest length the config rule accepts holds a
/// session's socket, which binds. The folder sits in the root climon2's
/// own runtime directories use, which the platform keeps short.
#[test]
fn a_chosen_folder_of_61_bytes_holds_a_session_socket_that_binds() {
    let parent = tempfile::tempdir().unwrap();
    let home = runtime::canonical_home(&parent.path().join("home")).unwrap();
    let own = RuntimeDirectory::prepare(&home).unwrap();
    let root = own.path().parent().unwrap();
    let name = format!("c2-{}-", std::process::id());
    let length = root.as_os_str().as_encoded_bytes().len() + 1 + name.len();
    let folder = root.join(format!(
        "{name}{}",
        "d".repeat(RUNTIME_DIRECTORY_MAX - length)
    ));
    assert_eq!(folder.as_os_str().as_encoded_bytes().len(), 61);

    let settings = RuntimeSettings {
        directory: Some(RuntimeLayout::chosen(&folder).unwrap()),
    };
    let directory = RuntimeDirectory::configured(&home, &settings).unwrap();
    let id = "550e8400-e29b-41d4-a716-446655440000".parse().unwrap();
    let socket = directory.socket_path(&id).unwrap();
    let listener = runtime::bind(&socket).unwrap();

    assert!(socket.exists());
    drop(listener);
    fs::remove_dir_all(&folder).unwrap();
    fs::remove_dir_all(own.path()).unwrap();
}
