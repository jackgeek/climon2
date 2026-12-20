//! #134: the runtime directory `config.toml` chooses gets every check
//! climon2's own gets on Linux and macOS. `runtime_windows.rs` has the
//! Windows half.
#![cfg(unix)]
use climon2_core::{config::RuntimeSettings, layout::RuntimeLayout};
use climon2_platform::runtime::{self, RuntimeDirectory};
use std::{
    fs, io,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};

#[path = "support/user.rs"]
mod user;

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
