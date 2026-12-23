//! Pure layout rules. Paths documented as canonical must be canonicalized by
//! the caller; this module never touches the filesystem or repairs permissions.
use crate::{ContractError, SessionId, VersionName};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    env::consts::{DLL_PREFIX, DLL_SUFFIX},
    ffi::{OsStr, OsString},
    path::{Component, Path, PathBuf},
};

/// The monitor's preferences file's name in a climon2 home (#849).
pub const MONITOR_PREFERENCES: &str = "monitor-preferences.toml";
/// The web view preferences' file name in the climon2 home.
pub const WEB_PREFERENCES: &str = "web-preferences.toml";

/// The saved key bindings file's name in a climon2 home (#853).
pub const KEYBINDINGS: &str = "keybindings.toml";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Invocation {
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HomeLayout(PathBuf);

impl HomeLayout {
    pub fn resolve(
        override_value: Option<&OsStr>,
        user_home: &Path,
    ) -> Result<Self, ContractError> {
        let path = match override_value {
            Some(value) => PathBuf::from(value),
            None => user_home.join(".climon2"),
        };
        Self::at(&path)
    }

    /// The layout of a climon2 home an invocation has already resolved, such
    /// as its canonical home: the root is used as it is.
    pub fn at(root: &Path) -> Result<Self, ContractError> {
        absolute(root)?;
        Ok(Self(root.to_owned()))
    }

    pub fn root(&self) -> &Path {
        &self.0
    }

    pub fn config(&self) -> PathBuf {
        self.0.join("config.toml")
    }

    /// The monitor's preferences, kept apart from the configuration.
    pub fn monitor_preferences(&self) -> PathBuf {
        self.0.join(MONITOR_PREFERENCES)
    }

    /// The web view preferences, which every web view shares.
    pub fn web_preferences(&self) -> PathBuf {
        self.0.join(WEB_PREFERENCES)
    }

    /// The key bindings the monitor's key bindings screen saves.
    pub fn keybindings(&self) -> PathBuf {
        self.0.join(KEYBINDINGS)
    }

    pub fn sessions(&self) -> PathBuf {
        self.0.join("sessions")
    }

    pub fn metadata(&self, id: &SessionId) -> PathBuf {
        self.sessions().join(format!("{id}.pty"))
    }

    pub fn session_logs(&self, id: &SessionId) -> PathBuf {
        self.0.join("logs").join(id.as_str())
    }

    pub fn general_logs(&self) -> PathBuf {
        self.0.join("logs/general")
    }

    /// The owner-only folder that holds this home's monitor link records,
    /// keys and locks.
    pub fn links(&self) -> PathBuf {
        self.0.join("links")
    }

    /// The address this home's relay last listened on, beside its lock.
    pub fn relay_listen(&self) -> PathBuf {
        self.links().join("relay.listen")
    }

    /// The owner-only folder that holds this home's web monitor's files:
    /// its lock and its state file (spec #1300).
    pub fn web(&self) -> PathBuf {
        self.0.join("web")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VersionBinary {
    Cli,
    Daemon,
    Client,
    Monitor,
    Relay,
    Web,
}

impl VersionBinary {
    /// Each binary's name, in declaration order.
    const NAMES: [&'static str; 6] = [
        "climon2-cli",
        "climon2-daemon",
        "climon2-client",
        "climon2-monitor",
        "climon2-relay",
        "climon2-web",
    ];

    fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    /// The platform suffix of a canonical path to this binary.
    fn suffix(self, path: &Path) -> Result<&'static str, ContractError> {
        let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
        match name.strip_prefix(self.name()) {
            Some("") => Ok(""),
            Some(".exe") => Ok(".exe"),
            _ => Err(ContractError(format!(
                "expected canonical {} path",
                self.name()
            ))),
        }
    }
}

/// The client library's file name in every version folder: the name Cargo
/// gives `climon2-client`'s cdylib on this target, `libclimon2_client.dylib`
/// on macOS and `libclimon2_client.so` on Linux.
pub fn client_library_name() -> String {
    format!("{DLL_PREFIX}climon2_client{DLL_SUFFIX}")
}

/// A climon2 executable home: the absolute, canonical directory of an install
/// layout. It owns the path of each version's client library, as
/// [`ExecutableLayout`] owns those of its version binaries.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutableHome(PathBuf);

impl ExecutableHome {
    pub fn new(canonical: &Path) -> Result<Self, ContractError> {
        canonical_absolute(canonical)?;
        Ok(Self(canonical.to_owned()))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// `<home>/current`: the one line naming the current version (ADR 0002).
    pub fn current(&self) -> PathBuf {
        self.0.join("current")
    }

    /// `<home>/c2`, `c2.exe` on Windows: the launcher every version shares.
    pub fn launcher(&self) -> PathBuf {
        self.0.join(format!("c2{}", std::env::consts::EXE_SUFFIX))
    }

    /// `<home>/<version>/<library file>`: the version folder, not the file
    /// name, carries the release.
    pub fn client_library(&self, version: &VersionName) -> PathBuf {
        self.0.join(version.as_str()).join(client_library_name())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExecutableLayout {
    root: PathBuf,
    version: VersionName,
    suffix: &'static str,
}

impl ExecutableLayout {
    pub fn from_cli_path(canonical_cli: &Path) -> Result<Self, ContractError> {
        Self::from_binary_path(canonical_cli, VersionBinary::Cli)
    }

    /// The layout around any binary of a version folder, such as the monitor.
    pub fn from_binary_path(
        canonical: &Path,
        binary: VersionBinary,
    ) -> Result<Self, ContractError> {
        canonical_absolute(canonical)?;
        let suffix = binary.suffix(canonical)?;
        let (root, folder) = Self::home_and_version_folder(canonical)
            .ok_or_else(|| ContractError("invalid version folder".into()))?;
        Ok(Self {
            root: root.to_owned(),
            version: folder.parse()?,
            suffix,
        })
    }

    /// Version binaries live at `<home>/<version>/<binary>`.
    fn home_and_version_folder(binary: &Path) -> Option<(&Path, &str)> {
        let folder = binary.parent()?;
        let name = folder.file_name()?.to_str()?;
        Some((folder.parent()?, name))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The executable home this layout's binary lives in.
    pub fn home(&self) -> ExecutableHome {
        ExecutableHome(self.root.clone())
    }

    pub fn version(&self) -> &VersionName {
        &self.version
    }

    pub fn binary(&self, version: &VersionName, binary: VersionBinary) -> PathBuf {
        self.root
            .join(version.as_str())
            .join(format!("{}{}", binary.name(), self.suffix))
    }

    /// ADR 0001/#28: no additional flags; configuration travels via environment.
    pub fn client_invocation(
        &self,
        version: &VersionName,
        metadata: &Path,
    ) -> Result<Invocation, ContractError> {
        absolute(metadata)?;
        Ok(Invocation {
            program: self.binary(version, VersionBinary::Client),
            args: vec![
                "attach".into(),
                "--metadata".into(),
                metadata.as_os_str().to_owned(),
            ],
        })
    }
}

pub fn parse_current(contents: &str) -> Result<VersionName, ContractError> {
    contents
        .strip_suffix("\r\n")
        .or_else(|| contents.strip_suffix('\n'))
        .unwrap_or(contents)
        .parse()
}

/// SHA-256 input is the canonical home's exact native encoded bytes, never lossy
/// display text. A runtime name is local to the same machine and OS.
pub fn home_hash8(canonical_home_bytes: &[u8]) -> String {
    let hash = Sha256::digest(canonical_home_bytes);
    hash[..4].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The most bytes a chosen runtime directory's path may have, on every
/// platform: 103, the smallest system limit on a socket's path (Linux and
/// macOS), less the separator, session ID and `.sock` that follow it in a
/// session socket's path (ADR 0003).
pub const RUNTIME_DIRECTORY_MAX: usize = 61;

/// A runtime directory, by its path alone: whether what is there is safe to
/// use is the platform's to check.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct RuntimeLayout(PathBuf);

impl RuntimeLayout {
    /// The directory the user chose at `path` (#134), shared by every climon2
    /// home that names it: a socket is named by its session's ID alone. The
    /// path loses any trailing separator or `.`, which would have the system
    /// follow a link at the name instead of finding the link.
    pub fn chosen(path: &Path) -> Result<Self, ContractError> {
        if !path.is_absolute() {
            return Err(ContractError("must be an absolute path".into()));
        }
        if path.components().any(|part| part == Component::ParentDir) {
            return Err(ContractError("must not contain `..`".into()));
        }
        let directory: PathBuf = path.components().collect();
        if directory.as_os_str().as_encoded_bytes().len() > RUNTIME_DIRECTORY_MAX {
            return Err(ContractError(format!(
                "must be at most {RUNTIME_DIRECTORY_MAX} bytes, so that a session's socket \
                 fits the system's limit"
            )));
        }
        Ok(Self(directory))
    }

    /// Platform selects the runtime root; core supplies only naming and bounds.
    /// Unix names the directory `climon2-<uid>-<hash8>`; Windows, which has no
    /// numeric uid and a root of its own, names it `<hash8>`.
    pub fn new(
        runtime_root: &Path,
        uid: Option<u32>,
        canonical_home: &Path,
    ) -> Result<Self, ContractError> {
        absolute(runtime_root)?;
        canonical_absolute(canonical_home)?;
        let hash = home_hash8(canonical_home.as_os_str().as_encoded_bytes());
        let name = match uid {
            Some(uid) => format!("climon2-{uid}-{hash}"),
            None => hash,
        };
        Ok(Self(runtime_root.join(name)))
    }

    pub fn directory(&self) -> &Path {
        &self.0
    }

    pub fn socket_path(&self, id: &SessionId, max_bytes: usize) -> Result<PathBuf, ContractError> {
        let path = self.0.join(format!("{id}.sock"));
        if path.as_os_str().as_encoded_bytes().len() > max_bytes {
            return Err(ContractError("socket path exceeds platform limit".into()));
        }
        Ok(path)
    }
}

fn absolute(path: &Path) -> Result<(), ContractError> {
    if !path.is_absolute() {
        return Err(ContractError("path must be nonempty and absolute".into()));
    }
    Ok(())
}

fn canonical_absolute(path: &Path) -> Result<(), ContractError> {
    absolute(path)?;
    if path
        .components()
        .any(|part| matches!(part, Component::CurDir | Component::ParentDir))
    {
        return Err(ContractError("path must be canonical".into()));
    }
    Ok(())
}
