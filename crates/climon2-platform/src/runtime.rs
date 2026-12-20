//! Private runtime directories and bounded AF_UNIX sockets (#18; Windows #316).
//! Whether the user chose the directory or climon2 names it is decided here;
//! where climon2 puts its own, the socket types and how a stale socket is
//! recognised are native.
use climon2_core::{SessionId, config::RuntimeSettings, layout::RuntimeLayout};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub use native::*;

#[cfg(any(target_os = "macos", target_os = "linux"))]
use unix as native;

#[cfg(windows)]
#[path = "runtime/windows.rs"]
mod native;

#[cfg(target_os = "linux")]
#[path = "runtime/linux.rs"]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::SocketFreshness;

#[cfg(target_os = "macos")]
#[path = "runtime/macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::SocketFreshness;

/// The most bytes a socket's path may have: the system's own limit (ADR
/// 0003).
const SOCKET_PATH_MAX: usize = native::SOCKET_PATH_MAX;

/// A runtime directory a user might choose, as an absolute path of this
/// platform's: `c2 config` shows it as `runtime.directory`'s example.
pub const EXAMPLE_DIRECTORY: &str = native::EXAMPLE_DIRECTORY;

pub fn canonical_home(path: &Path) -> io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(io::Error::other("climon2 home must be absolute"));
    }
    fs::create_dir_all(path)?;
    fs::canonicalize(path)
}

pub struct RuntimeDirectory(RuntimeLayout);

impl RuntimeDirectory {
    /// The directory every program that makes or uses sockets prepares: the
    /// one `settings` names, else climon2's own for `home` (#134). Each is
    /// created private when it is missing and refused, never repaired, when
    /// it is not a private directory of this user's.
    pub fn configured(home: &Path, settings: &RuntimeSettings) -> io::Result<Self> {
        match &settings.directory {
            Some(layout) => Self::chosen(layout),
            None => Self::prepare(home),
        }
    }

    /// The directory the user chose. The directory above it must exist:
    /// climon2 creates only the one it can answer for.
    fn chosen(layout: &RuntimeLayout) -> io::Result<Self> {
        crate::private::private_directory(layout.directory()).map_err(|error| {
            let directory = layout.directory().display();
            let refusal = format!("cannot use runtime.directory {directory}: {error}");
            io::Error::new(error.kind(), refusal)
        })?;
        Ok(Self(layout.clone()))
    }

    /// climon2's own directory for `home`, whatever `config.toml` says.
    /// `home` is the result of the invocation's single `canonical_home` call.
    pub fn prepare(home: &Path) -> io::Result<Self> {
        let (root, uid) = native::runtime_root()?;
        let layout = RuntimeLayout::new(&root, uid, home).map_err(io::Error::other)?;
        crate::private::private_directory(layout.directory())?;
        Ok(Self(layout))
    }

    pub fn path(&self) -> &Path {
        self.0.directory()
    }

    pub fn socket_path(&self, id: &SessionId) -> io::Result<PathBuf> {
        self.0
            .socket_path(id, SOCKET_PATH_MAX)
            .map_err(io::Error::other)
    }
}

/// Names the directory a test run keeps its temporary files in, which the
/// harness removes when the run ends however its tests ended (#978). Only a
/// test build reads it.
pub const TEST_TMP: &str = "CLIMON2_TEST_TMP";

/// The directory `given`, [`TEST_TMP`]'s value, names when it is absolute,
/// else `/tmp`.
#[cfg(all(feature = "test-hooks", unix))]
fn test_temp_root(given: Option<std::ffi::OsString>) -> PathBuf {
    given
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// A socket path the platform's budget admits, checked before binding.
fn within_budget(path: &Path) -> io::Result<()> {
    if path.as_os_str().as_encoded_bytes().len() > SOCKET_PATH_MAX {
        return Err(io::Error::other(format!(
            "socket path exceeds {SOCKET_PATH_MAX} bytes"
        )));
    }
    Ok(())
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix {
    use std::{
        fs, io,
        os::unix::{
            fs::FileTypeExt,
            net::{UnixListener, UnixStream},
        },
        path::{Path, PathBuf},
        sync::Mutex,
    };

    static UMASK: Mutex<()> = Mutex::new(());

    /// 103 bytes: the conservative limit of Linux and macOS.
    pub(super) const SOCKET_PATH_MAX: usize = 103;

    pub(super) const EXAMPLE_DIRECTORY: &str = "/home/you/.c2-run";

    pub type SocketListener = UnixListener;
    pub type SocketStream = UnixStream;

    /// A connected socket2 socket as this platform's stream.
    pub(crate) fn into_stream(socket: socket2::Socket) -> SocketStream {
        std::os::fd::OwnedFd::from(socket).into()
    }

    /// [`temp_root`] and the effective uid, which names the directory.
    pub(super) fn runtime_root() -> io::Result<(PathBuf, Option<u32>)> {
        Ok((temp_root(), Some(crate::peer::effective_uid())))
    }

    /// `/tmp`: short, so every socket path in it fits.
    #[cfg(not(feature = "test-hooks"))]
    fn temp_root() -> PathBuf {
        PathBuf::from("/tmp")
    }

    /// In a test build, the test run's own directory where the harness names
    /// one in [`TEST_TMP`](super::TEST_TMP), so a killed test's runtime
    /// directory goes when the run's does (#978); else `/tmp`.
    #[cfg(feature = "test-hooks")]
    pub fn temp_root() -> PathBuf {
        super::test_temp_root(std::env::var_os(super::TEST_TMP))
    }

    pub fn validate_stale_socket(path: &Path) -> io::Result<()> {
        match fs::symlink_metadata(path) {
            Ok(metadata) => require_socket(&metadata),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn require_socket(metadata: &fs::Metadata) -> io::Result<()> {
        if !metadata.file_type().is_socket() {
            return Err(io::Error::other("stale socket path is not a socket"));
        }
        Ok(())
    }

    /// The longest path, in bytes with its NUL, the system accepts.
    pub const PATH_MAX: usize = libc::PATH_MAX as usize;

    pub fn bind(path: &Path) -> io::Result<SocketListener> {
        super::within_budget(path)?;
        let _lock = UMASK
            .lock()
            .map_err(|_| io::Error::other("socket creation lock poisoned"))?;
        // umask is process-wide. The daemon binds before creating worker threads.
        let mask = Mask(unsafe { libc::umask(0o077) });
        let result = UnixListener::bind(path);
        drop(mask);
        result
    }

    struct Mask(libc::mode_t);

    impl Drop for Mask {
        fn drop(&mut self) {
            unsafe { libc::umask(self.0) };
        }
    }
}

#[cfg(all(test, feature = "test-hooks", unix))]
mod tests {
    use super::*;

    #[test]
    fn a_test_run_keeps_its_runtime_directories_in_the_directory_it_names() {
        assert_eq!(
            test_temp_root(Some("/tmp/c2-run".into())),
            Path::new("/tmp/c2-run")
        );
    }

    #[test]
    fn without_an_absolute_test_directory_the_root_is_tmp() {
        assert_eq!(test_temp_root(None), Path::new("/tmp"));
        assert_eq!(test_temp_root(Some("relative".into())), Path::new("/tmp"));
    }
}
