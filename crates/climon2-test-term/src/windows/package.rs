//! The installed product that the Windows end-to-end tests run (#321).
//!
//! It comes from the release zip named by `CLIMON2_E2E_ARCHIVE`, as the
//! Windows Test job builds it, or else from this build's binaries in the
//! same layout. It writes the `current` file the launcher reads itself;
//! installing with `install.ps1` is the Windows Archive job's (#329).
use super::ConPty;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The installed product: `c2.exe`, `current` and the version folder, from
/// the release zip or from this build.
pub struct Package {
    _root: tempfile::TempDir,
    pub folder: PathBuf,
}

impl Default for Package {
    fn default() -> Self {
        Self::new()
    }
}

impl Package {
    /// # Panics
    ///
    /// When the zip cannot be unpacked, or a program is not built.
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let folder = match env::var_os("CLIMON2_E2E_ARCHIVE") {
            Some(archive) => extracted(Path::new(&archive), root.path()),
            None => built(root.path()),
        };
        assert!(folder.join(VERSION).join("climon2-cli.exe").is_file());
        fs::write(folder.join("current"), format!("{VERSION}\n")).unwrap();
        Self {
            _root: root,
            folder,
        }
    }

    pub fn launcher(&self) -> PathBuf {
        self.folder.join("c2.exe")
    }

    /// The version folder.
    pub fn version(&self) -> PathBuf {
        self.folder.join(VERSION)
    }

    /// Installs a release `version` beside this one, as a release archive
    /// lays one out: a version folder of this release's files, with
    /// `daemon` and `library` in place of its session daemon and its client
    /// library. `current` still names the release that it named.
    ///
    /// # Panics
    ///
    /// When a file cannot be copied.
    pub fn install_beside(&self, version: &str, daemon: &Path, library: &Path) {
        let folder = self.folder.join(version);
        fs::create_dir_all(&folder).unwrap();
        for entry in fs::read_dir(self.version()).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_owned();
            let source = match name.to_str() {
                Some("climon2-daemon.exe") => daemon,
                Some("climon2_client.dll") => library,
                _ => &path,
            };
            fs::copy(source, folder.join(&name)).unwrap();
        }
    }

    /// Makes `version` the current version, as an installer does: a new
    /// `current` renamed over the old one.
    ///
    /// # Panics
    ///
    /// When it cannot be written.
    pub fn make_current(&self, version: &str) {
        let staged = self.folder.join("current.new");
        fs::write(&staged, format!("{version}\n")).unwrap();
        fs::rename(staged, self.folder.join("current")).unwrap();
    }
}

/// The zip's one folder, unpacked into `root` with Windows' own `tar`.
fn extracted(archive: &Path, root: &Path) -> PathBuf {
    assert!(
        archive.is_absolute(),
        "CLIMON2_E2E_ARCHIVE must be absolute: {}",
        archive.display()
    );
    let tar = Path::new(&env::var_os("SystemRoot").unwrap()).join(r"System32\tar.exe");
    let status = Command::new(tar)
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(root)
        .status()
        .unwrap();
    assert!(status.success(), "cannot unpack {}", archive.display());
    let folder = root.join(format!("climon2-{VERSION}-windows-x86_64-msvc"));
    assert!(
        folder.is_dir(),
        "{} holds no {}",
        archive.display(),
        folder.display()
    );
    folder
}

/// The release layout from this build's binaries and the pinned ConPTY.
fn built(root: &Path) -> PathBuf {
    // The test binary is in Cargo's `deps`, and the programs are beside it.
    let test = env::current_exe().unwrap();
    let programs = test.parent().and_then(Path::parent).unwrap();
    let version = root.join(VERSION);
    fs::create_dir_all(&version).unwrap();
    let launcher = programs.join("c2.exe");
    let conpty = ConPty::pinned().unwrap().folder();
    // `cargo test` leaves the client library in deps.
    let shipped = [
        programs.join("climon2-cli.exe"),
        programs.join("climon2-daemon.exe"),
        programs.join("climon2-client.exe"),
        programs.join("climon2-monitor.exe"),
        programs.join("climon2-relay.exe"),
        programs.join("climon2-web.exe"),
        programs.join("deps").join("climon2_client.dll"),
        conpty.join("conpty.dll"),
        conpty.join("OpenConsole.exe"),
    ];
    for file in [&launcher].into_iter().chain(&shipped) {
        assert!(
            file.is_file(),
            "missing {}; build the programs first (cargo test -p climon2-launcher \
             -p climon2-cli -p climon2-daemon -p climon2-client -p climon2-monitor-tui \
             -p climon2-relay -p climon2-web)",
            file.display()
        );
    }
    place(&launcher, &root.join("c2.exe"));
    for file in shipped {
        place(&file, &version.join(file.file_name().unwrap()));
    }
    root.to_owned()
}

/// Puts a built file into a test install as a hard link, so Windows Defender
/// scans it once, not on each install's first launch, which under the coverage
/// build pushed daemon start-up past its five-second deadline. A copy where a
/// link cannot be made, such as across volumes.
fn place(from: &Path, to: &Path) {
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to).unwrap();
    }
}
