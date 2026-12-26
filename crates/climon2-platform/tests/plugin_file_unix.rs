//! The plugin file check on Unix (#2389): PLG-03's mode, directory and
//! symlink cases on real files. `seam_plugin_file.rs` holds the cases over
//! supplied facts, another user's files among them.
#![cfg(unix)]

use climon2_platform::plugin_file::{Check, File, How, Part, Refusal};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
};

/// A plugin that passes, in a folder of its own, and a second folder for
/// what a link leads to. Every mode is set, whatever the umask.
struct Installed {
    root: tempfile::TempDir,
}

impl Installed {
    fn new() -> Self {
        let installed = Self {
            root: tempfile::tempdir().unwrap(),
        };
        for folder in [installed.plugins(), installed.elsewhere()] {
            fs::create_dir(&folder).unwrap();
            mode(&folder, 0o755);
        }
        make(&installed.executable(), 0o755);
        make(&installed.metadata(), 0o644);
        installed
    }

    fn plugins(&self) -> PathBuf {
        self.root.path().join("plugins")
    }

    fn elsewhere(&self) -> PathBuf {
        self.root.path().join("elsewhere")
    }

    fn executable(&self) -> PathBuf {
        self.plugins().join("climon2-transport-x")
    }

    fn metadata(&self) -> PathBuf {
        self.plugins().join("climon2-transport-x.toml")
    }

    fn file(&self, file: File) -> PathBuf {
        match file {
            File::Executable => self.executable(),
            File::Metadata => self.metadata(),
        }
    }

    /// Replaces `file` with a link to a new file in the second folder.
    fn link(&self, file: File) -> PathBuf {
        let target = self.elsewhere().join("target");
        make(&target, 0o755);
        fs::remove_file(self.file(file)).unwrap();
        symlink(&target, self.file(file)).unwrap();
        target
    }

    fn check(&self) -> Result<(), Refusal> {
        Check::real().run(&self.executable(), &self.metadata())
    }
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn make(path: &Path, bits: u32) {
    fs::write(path, "never run").unwrap();
    mode(path, bits);
}

const FILES: [(File, Part); 2] = [
    (File::Executable, Part::Executable),
    (File::Metadata, Part::Metadata),
];

/// PLG-03: files their user owns and alone may write pass, and the check
/// changes nothing.
#[test]
fn plg_03_a_plugin_its_user_installed_passes() {
    let installed = Installed::new();
    assert_eq!(installed.check(), Ok(()));
    for (path, expected) in [
        (installed.plugins(), 0o755),
        (installed.executable(), 0o755),
        (installed.metadata(), 0o644),
    ] {
        let mode = fs::metadata(path).unwrap().permissions().mode();
        assert_eq!(mode & 0o7777, expected);
    }
}

/// PLG-03: each file missing in turn.
#[test]
fn plg_03_a_missing_file_is_missing() {
    for (file, _) in FILES {
        let installed = Installed::new();
        fs::remove_file(installed.file(file)).unwrap();
        assert_eq!(installed.check(), Err(Refusal::Missing(file)), "{file:?}");
    }
    let installed = Installed::new();
    fs::remove_dir_all(installed.plugins()).unwrap();
    let missing = Err(Refusal::Missing(File::Executable));
    assert_eq!(installed.check(), missing);
}

/// PLG-03: each file a directory in turn, and an executable with no
/// execute bit.
#[test]
fn plg_03_a_directory_or_a_file_that_cannot_run_is_not_regular() {
    for (file, _) in FILES {
        let installed = Installed::new();
        fs::remove_file(installed.file(file)).unwrap();
        fs::create_dir(installed.file(file)).unwrap();
        mode(&installed.file(file), 0o755);
        let refused = Err(Refusal::NotRegular(file));
        assert_eq!(installed.check(), refused, "{file:?}");
    }
    let installed = Installed::new();
    mode(&installed.executable(), 0o644);
    let refused = Err(Refusal::NotRegular(File::Executable));
    assert_eq!(installed.check(), refused);
}

/// PLG-03: each file and the folder group-writable and world-writable in
/// turn.
#[test]
fn plg_03_a_part_group_or_others_may_write_is_refused() {
    for bits in [0o775, 0o757] {
        for (file, part) in FILES {
            let installed = Installed::new();
            mode(&installed.file(file), bits);
            let refused = Err(Refusal::Replaceable(part, How::Writable));
            assert_eq!(installed.check(), refused, "{file:?} {bits:o}");
        }
        let installed = Installed::new();
        mode(&installed.plugins(), bits);
        let refused = Err(Refusal::Replaceable(Part::Folder, How::Writable));
        assert_eq!(installed.check(), refused, "{bits:o}");
    }
}

/// PLG-03: a link to a file that passes passes, and one to a file that
/// fails, or in a folder that fails, is refused for what its target is.
#[test]
fn plg_03_a_links_target_is_what_is_checked() {
    for (file, part) in FILES {
        let installed = Installed::new();
        let target = installed.link(file);
        assert_eq!(installed.check(), Ok(()), "{file:?}");

        mode(&target, 0o775);
        let refused = Err(Refusal::Replaceable(part, How::Writable));
        assert_eq!(installed.check(), refused, "{file:?}");

        mode(&target, 0o755);
        mode(&installed.elsewhere(), 0o777);
        let refused = Err(Refusal::Replaceable(Part::Folder, How::Writable));
        assert_eq!(installed.check(), refused, "{file:?}");

        mode(&installed.elsewhere(), 0o755);
        fs::remove_file(&target).unwrap();
        fs::create_dir(&target).unwrap();
        let refused = Err(Refusal::NotRegular(file));
        assert_eq!(installed.check(), refused, "{file:?}");

        fs::remove_dir(&target).unwrap();
        assert_eq!(installed.check(), Err(Refusal::Missing(file)), "{file:?}");
    }
}

/// A link through a second link is resolved to the end.
#[test]
fn a_chain_of_links_is_resolved_to_its_end() {
    let installed = Installed::new();
    let target = installed.link(File::Executable);
    let middle = installed.elsewhere().join("middle");
    symlink(&target, &middle).unwrap();
    fs::remove_file(installed.executable()).unwrap();
    symlink(&middle, installed.executable()).unwrap();
    assert_eq!(installed.check(), Ok(()));
    mode(&target, 0o757);
    let refused = Err(Refusal::Replaceable(Part::Executable, How::Writable));
    assert_eq!(installed.check(), refused);
}

/// What is neither a file nor a folder is not regular: here a socket.
#[test]
fn a_socket_is_not_a_regular_file() {
    let installed = Installed::new();
    fs::remove_file(installed.metadata()).unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(installed.metadata()).unwrap();
    mode(&installed.metadata(), 0o644);
    let refused = Err(Refusal::NotRegular(File::Metadata));
    assert_eq!(installed.check(), refused);
}
