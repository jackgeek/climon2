//! The runtime directory and its sockets on Linux and macOS (#18): their
//! modes, owners and the 103-byte path limit, and the folder
//! `config.toml` chooses, which gets every check climon2's own gets
//! (#134). `runtime_linux.rs` has Linux's refresh against tmp cleanup,
//! `runtime_macos.rs` macOS's lack of one, and `runtime_windows.rs` the
//! Windows half.
#![cfg(unix)]

#[path = "../../climon2-test-term/src/fixture.rs"]
mod fixture;
#[path = "support/user.rs"]
mod user;

use climon2_core::{SessionId, config::RuntimeSettings, layout::RuntimeLayout};
use climon2_platform::{
    peer,
    runtime::{self, RuntimeDirectory},
};
use std::{
    fs, io,
    os::unix::{
        fs::{PermissionsExt, symlink},
        net::UnixStream,
    },
    path::{Path, PathBuf},
    process::Command,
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

/// A place for homes and chosen folders, short enough for a socket's path.
struct Place(tempfile::TempDir);

impl Place {
    fn new() -> Self {
        let directory = tempfile::Builder::new()
            .prefix("c2-")
            .tempdir_in(runtime::temp_root())
            .unwrap();
        Self(directory)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn home(&self, name: &str) -> PathBuf {
        runtime::canonical_home(&self.at(name)).unwrap()
    }

    /// The folder `name`, prepared as `config.toml` naming it asks.
    fn prepared(&self, name: &str) -> io::Result<RuntimeDirectory> {
        RuntimeDirectory::configured(&self.home("home"), &choosing(&self.at(name)))
    }

    /// Why the folder `name` is refused, and the kind of the refusal.
    fn refusal(&self, name: &str) -> (io::ErrorKind, String) {
        let error = self.prepared(name).err().expect("a refusal");
        (error.kind(), error.to_string())
    }
}

/// The settings of a `config.toml` that names `path`.
fn choosing(path: &Path) -> RuntimeSettings {
    RuntimeSettings {
        directory: Some(RuntimeLayout::chosen(path).unwrap()),
    }
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn a_missing_folder_is_created_private_and_used_again() {
    let place = Place::new();
    let directory = place.prepared("run").unwrap();
    assert_eq!(directory.path(), place.at("run"));
    assert_eq!(mode(&place.at("run")), 0o700);
    let id = "12345678-1234-4234-8234-123456789abc".parse().unwrap();
    let socket = directory.socket_path(&id).unwrap();
    assert_eq!(
        socket,
        place.at("run/12345678-1234-4234-8234-123456789abc.sock")
    );
    let _listener = runtime::bind(&socket).unwrap();
    // As at the next start: the folder and the socket in it stay.
    place.prepared("run").unwrap();
    runtime::SocketStream::connect(&socket).unwrap();
}

#[test]
fn only_the_settings_choose_the_folder() {
    let place = Place::new();
    let home = place.home("home");
    let own = RuntimeDirectory::configured(&home, &RuntimeSettings::default()).unwrap();
    assert_eq!(own.path(), RuntimeDirectory::prepare(&home).unwrap().path());
    fs::remove_dir(own.path()).unwrap();
    place.prepared("run").unwrap();
    assert!(!own.path().exists(), "only the chosen folder is made");
}

/// Anything but a private folder of the user's is refused and left exactly
/// as it was.
#[test]
fn a_folder_others_could_use_is_refused_and_never_repaired() {
    let place = Place::new();
    let run = place.at("run");
    fs::create_dir(&run).unwrap();
    for open in [0o710, 0o701, 0o740, 0o704, 0o720, 0o702, 0o755, 0o1777] {
        set_mode(&run, open);
        assert_eq!(
            place.refusal("run"),
            (
                io::ErrorKind::PermissionDenied,
                format!(
                    "cannot use runtime.directory {0}: unsafe runtime directory {0}: \
                     group or other permissions",
                    run.display()
                )
            )
        );
        assert_eq!(mode(&run), open);
    }
}

#[test]
fn another_users_folder_is_refused() {
    // The superuser's own folder is private to nobody here, but it passes
    // the owner check when the tests run as the superuser.
    let directory = choosing(Path::new("/usr"));
    let place = Place::new();
    let error = RuntimeDirectory::configured(&place.home("home"), &directory)
        .err()
        .unwrap();
    let problem = match user::effective_uid() {
        0 => "group or other permissions",
        _ => "wrong owner",
    };
    assert_eq!(
        error.to_string(),
        format!("cannot use runtime.directory /usr: unsafe runtime directory /usr: {problem}")
    );
}

/// A link is refused however the setting spells it, even one to a private
/// folder, and so is a file.
#[test]
fn a_link_or_a_file_in_the_folders_place_is_refused() {
    let place = Place::new();
    fs::create_dir(place.at("private")).unwrap();
    set_mode(&place.at("private"), 0o700);
    symlink(place.at("private"), place.at("link")).unwrap();
    symlink(place.at("nowhere"), place.at("dangling")).unwrap();
    fs::write(place.at("file"), "kept").unwrap();
    for spelled in ["link", "link/", "link/.", "dangling", "dangling/", "file"] {
        let (kind, refusal) = place.refusal(spelled);
        assert_eq!(kind, io::ErrorKind::PermissionDenied, "{spelled}");
        assert!(refusal.ends_with(": not a real directory"), "{refusal}");
    }
    assert!(!place.at("nowhere").exists());
    assert_eq!(fs::read_dir(place.at("private")).unwrap().count(), 0);
    assert_eq!(fs::read_to_string(place.at("file")).unwrap(), "kept");
}

/// climon2 makes the folder itself and none above it: it could not say who
/// may change those.
#[test]
fn a_folder_whose_parent_is_missing_is_refused_by_name() {
    let place = Place::new();
    let (kind, refusal) = place.refusal("none/run");
    assert_eq!(kind, io::ErrorKind::NotFound);
    let named = format!(
        "cannot use runtime.directory {}: ",
        place.at("none/run").display()
    );
    assert!(refusal.starts_with(&named), "{refusal}");
    assert!(!place.at("none").exists());
}

/// #18: each canonical home gets a private production /tmp runtime and authenticated socket.
#[test]
fn production_runtime_isolates_homes_and_authenticates_real_sockets() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let first_home = runtime::canonical_home(first.path()).unwrap();
    let second_home = runtime::canonical_home(second.path()).unwrap();
    let first_runtime = runtime::RuntimeDirectory::prepare(&first_home).unwrap();
    let second_runtime = runtime::RuntimeDirectory::prepare(&second_home).unwrap();
    assert_ne!(first_runtime.path(), second_runtime.path());
    // `/tmp`, or the test run's own directory when the harness names one.
    let root = runtime::temp_root();
    assert_eq!(first_runtime.path().parent(), Some(root.as_path()));
    assert!(
        first_runtime
            .path()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with(&format!("climon2-{}-", user::effective_uid()))
    );
    assert_eq!(
        fs::symlink_metadata(first_runtime.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    let id: SessionId = "12345678-1234-4234-8234-123456789abc".parse().unwrap();
    let path = first_runtime.socket_path(&id).unwrap();
    assert_eq!(
        path.file_name().unwrap(),
        "12345678-1234-4234-8234-123456789abc.sock"
    );
    assert!(path.as_os_str().as_encoded_bytes().len() <= 103);
    let listener = runtime::bind(&path).unwrap();
    let client = runtime::SocketStream::connect(&path).unwrap();
    let accepted = peer::accept(&listener).unwrap();
    peer::authenticate(&client).unwrap();
    drop((accepted, client, listener));
    fs::remove_file(path).unwrap();
    assert_eq!(first_runtime.path().read_dir().unwrap().count(), 0);
    assert!(
        second_runtime.path().exists(),
        "runtime directories are never removed"
    );
    // The product leaves them, so the test removes its own.
    for runtime in [first_runtime, second_runtime] {
        fs::remove_dir(runtime.path()).unwrap();
    }
}

/// A link is no socket, even a link to one, so it is never removed as one.
#[test]
fn a_link_to_a_socket_is_refused_as_a_stale_socket() {
    let root = directory();
    let socket = root.path().join("s");
    let _listener = runtime::bind(&socket).unwrap();
    let link = root.path().join("link");
    symlink(&socket, &link).unwrap();

    let error = runtime::validate_stale_socket(&link).unwrap_err();
    assert_eq!(error.to_string(), "stale socket path is not a socket");
}

/// Sets the umask to 022, binds a socket and prints the umask after. The
/// umask is the process's, so this runs alone in a process of its own.
#[test]
#[ignore = "owned subprocess fixture"]
fn umask_fixture() {
    let root = directory();
    // SAFETY: umask only sets the mask and returns the old one.
    unsafe { libc::umask(0o022) };
    drop(runtime::bind(&root.path().join("s")).unwrap());
    // SAFETY: as above.
    let after = unsafe { libc::umask(0o022) };
    println!("\numask {after:o}");
}

/// Binding makes its socket private with a umask of its own and then puts
/// the process's back, so files made later keep the user's permissions.
#[test]
fn binding_puts_the_process_umask_back() {
    let output = Command::new(std::env::current_exe().unwrap())
        .args(fixture::fixture_args("umask_fixture"))
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success(), "{text}");
    let after = text.lines().find_map(|line| line.strip_prefix("umask "));
    assert_eq!(after, Some("22"), "{text}");
}

/// #2224: a stream may be closed at once, whatever its peer does: nothing it
/// wrote is lost, as `seam_runtime.rs` shows, so no caller waits for a peer
/// that keeps its end open.
#[test]
fn a_stream_may_be_closed_though_its_peer_stays() {
    let directory = directory();
    let path = directory.path().join("s");
    let listener = runtime::bind(&path).unwrap();
    let peer = UnixStream::connect(&path).unwrap();
    let (mut stream, _) = listener.accept().unwrap();
    assert!(stream.may_close());
    drop(peer);
}
