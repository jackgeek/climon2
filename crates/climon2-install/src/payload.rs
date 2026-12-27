use crate::{PLUGINS, metadata_files, metadata_source};
use climon2_core::{VersionName, layout::client_library_name};
use std::io;
use std::path::{Path, PathBuf};

/// The launcher's file name, in a release archive and an executable home:
/// the one command users type (#303).
pub const LAUNCHER: &str = "c2";

/// The executables a release places in its version folder, before its
/// plugins.
const COMPANIONS: [&str; 5] = [
    "climon2-cli",
    "climon2-daemon",
    "climon2-client",
    "climon2-monitor",
    "climon2-relay",
];

/// Every file a release places in its version folder, in installation order:
/// the executables, its transport plugins last, then the client library, then
/// the plugins' metadata files.
pub fn version_files() -> Vec<String> {
    COMPANIONS
        .into_iter()
        .chain(PLUGINS)
        .map(str::to_owned)
        .chain([client_library_name()])
        .chain(metadata_files())
        .collect()
}

/// Where Cargo leaves a version-folder file that it builds: it uplifts
/// binaries into its output directory, but leaves a dependency's cdylib in `deps/`.
pub fn cargo_output(directory: &Path, name: &str) -> PathBuf {
    if name == client_library_name() {
        directory.join("deps").join(name)
    } else {
        directory.join(name)
    }
}

/// Sources are read in place, preserving instrumented binaries without Cargo builds.
#[derive(Debug)]
pub struct Payload {
    version: VersionName,
    pub(crate) launcher: PathBuf,
    /// Each version-folder file's name and source, in installation order.
    pub(crate) companions: Vec<(String, PathBuf)>,
}

impl Payload {
    /// Locate the packaged release beside this executable, resolving symlinks.
    pub fn beside_installer() -> io::Result<Self> {
        let executable = std::env::current_exe()?.canonicalize()?;
        let directory = executable.parent().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "installer has no parent directory",
            )
        })?;
        Self::from_directory(directory, env!("CARGO_PKG_VERSION"))
    }

    /// Read the release archive's `c2` and `<version>/` files.
    pub fn from_directory(directory: &Path, version: &str) -> io::Result<Self> {
        Self::from_paths(version, directory.join(LAUNCHER), |name| {
            directory.join(version).join(name)
        })
    }

    /// Build a test/coverage layout from Cargo output siblings, without rebuilding.
    /// Cargo builds no metadata file: each is in its plugin's package under
    /// `packages`, the workspace's `crates` folder. A mutation worker's
    /// workspace holds links to the files it does not change, so the file a
    /// link there leads to is taken. A release's own files are never links.
    pub fn from_siblings(directory: &Path, packages: &Path, version: &str) -> io::Result<Self> {
        Self::from_paths(
            version,
            directory.join(LAUNCHER),
            |name| match metadata_source(packages, name) {
                Some(source) => source.canonicalize().unwrap_or(source),
                None => cargo_output(directory, name),
            },
        )
    }

    fn from_paths(
        version: &str,
        launcher: PathBuf,
        source: impl Fn(&str) -> PathBuf,
    ) -> io::Result<Self> {
        let version = version
            .parse()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let companions = version_files()
            .into_iter()
            .map(|name| {
                let path = source(&name);
                (name, path)
            })
            .collect();
        let payload = Self {
            version,
            launcher,
            companions,
        };
        payload.validate()?;
        Ok(payload)
    }

    pub fn version(&self) -> &VersionName {
        &self.version
    }

    pub(crate) fn validate(&self) -> io::Result<()> {
        validate_file(&self.launcher, EXECUTABLE)?;
        for (name, path) in &self.companions {
            validate_file(path, mode(name))?;
        }
        Ok(())
    }
}

/// The permissions of an installed executable or library, and of an
/// installed file that is only read. Nobody but the owner may write either:
/// climon2 runs no plugin that another account could have replaced.
pub(crate) const EXECUTABLE: u32 = 0o755;
const READ_ONLY: u32 = 0o644;

/// The permissions the version-folder file `name` is installed with.
pub(crate) fn mode(name: &str) -> u32 {
    if metadata_files().any(|metadata| metadata == name) {
        READ_ONLY
    } else {
        EXECUTABLE
    }
}

/// Fails unless `path` is a regular file, one that runs where `mode` does.
fn validate_file(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| io::Error::new(error.kind(), format!("payload {path:?}: {error}")))?;
    let runs = metadata.permissions().mode() & 0o111 != 0;
    if !metadata.is_file() || (mode == EXECUTABLE && !runs) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("payload {path:?} is not a regular file, or not executable"),
        ));
    }
    Ok(())
}
