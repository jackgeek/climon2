//! The runtime directory and AF_UNIX sockets on Linux and macOS (#18):
//! climon2's own directory is in `/tmp`, named by the effective uid; a
//! socket is bound with no permission for group or others; a stale socket
//! is recognised by its file type.
use super::SocketStream;
use std::{
    fs, io,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd, RawFd},
        unix::{
            fs::FileTypeExt,
            net::{SocketAddr, UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::Mutex,
};

static UMASK: Mutex<()> = Mutex::new(());

/// 103 bytes: the conservative limit of Linux and macOS.
pub(super) const SOCKET_PATH_MAX: usize = 103;

pub(super) const EXAMPLE_DIRECTORY: &str = "/home/you/.c2-run";

pub(super) type Stream = UnixStream;
pub(super) type Listener = UnixListener;
pub(super) type Address = SocketAddr;

/// A connected socket2 socket as std's stream.
pub(super) fn into_stream(socket: socket2::Socket) -> Stream {
    OwnedFd::from(socket).into()
}

pub(super) fn connect(path: &Path) -> io::Result<Stream> {
    UnixStream::connect(path)
}

/// What a stream wrote stays its peer's to read once it is closed, whatever
/// either side had not read or writes later.
pub(super) fn may_close(_stream: &mut Stream) -> bool {
    true
}

/// [`root`] and the effective uid, which names the directory.
pub(super) fn runtime_root() -> io::Result<(PathBuf, Option<u32>)> {
    Ok((root(), Some(crate::unix::effective_uid())))
}

/// `/tmp`: short, so every socket path in it fits.
pub(super) fn temp_folder() -> PathBuf {
    PathBuf::from("/tmp")
}

/// Where climon2's own runtime directories go: [`temp_folder`].
#[cfg(not(feature = "test-hooks"))]
fn root() -> PathBuf {
    temp_folder()
}

/// In a test build, the test run's own directory where the harness names
/// one in [`TEST_TMP`](super::TEST_TMP), so a killed test's runtime
/// directory goes when the run's does (#978); else [`temp_folder`].
#[cfg(feature = "test-hooks")]
fn root() -> PathBuf {
    super::temp_root()
}

pub(super) fn validate_stale_socket(path: &Path) -> io::Result<()> {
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

pub(super) fn bind(path: &Path) -> io::Result<Listener> {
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

/// A std stream, such as one of `UnixStream::pair`'s.
impl From<UnixStream> for SocketStream {
    fn from(stream: UnixStream) -> Self {
        Self(stream)
    }
}

impl AsFd for super::SocketListener {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl AsFd for SocketStream {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl AsRawFd for SocketStream {
    fn as_raw_fd(&self) -> RawFd {
        self.0.as_raw_fd()
    }
}

#[cfg(all(test, feature = "test-hooks"))]
mod tests {
    use super::super::test_temp_root;
    use std::path::Path;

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
