//! Private runtime directories and bounded AF_UNIX sockets (#18; Windows #316).
//! Whether the user chose the directory or climon2 names it is decided here,
//! and so is the socket path's budget; the rest is the platform's:
//!
//! - Where climon2 puts its own directory: `/tmp` on Linux and macOS
//!   (`runtime.unix.rs`), named by the effective uid; `%LOCALAPPDATA%\c2` on
//!   Windows (`runtime.windows.rs`), which has no uid to name it by.
//! - How many bytes a socket's path may have: 103 on Linux and macOS, 107
//!   on Windows (ADR 0003).
//! - How a stale socket is recognised: by its file type on Linux and macOS,
//!   by its `IO_REPARSE_TAG_AF_UNIX` reparse tag on Windows, where std
//!   reports a socket file as a regular file.
//! - Whether a live socket's timestamps are refreshed: only on Linux, whose
//!   `/tmp` cleaners age files (`runtime.linux.rs`); macOS
//!   (`runtime.macos.rs`) and Windows leave them alone.
use climon2_core::{SessionId, config::RuntimeSettings, layout::RuntimeLayout};
use std::{
    fs,
    io::{self, Read, Write},
    net::Shutdown,
    ops::Sub,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The most bytes a socket's path may have: the system's own limit (ADR
/// 0003).
const SOCKET_PATH_MAX: usize = os::SOCKET_PATH_MAX;

/// A runtime directory a user might choose, as an absolute path of this
/// platform's: `c2 config` shows it as `runtime.directory`'s example.
pub const EXAMPLE_DIRECTORY: &str = os::EXAMPLE_DIRECTORY;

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
        let (root, uid) = os::runtime_root()?;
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

/// In a test build, where tests put what must have a short path, such as a
/// socket's folder: the test run's own directory where the harness names
/// one in [`TEST_TMP`], so it goes when the run's does (#978); else the
/// platform's temporary folder, `/tmp` on Linux and macOS and the system's
/// temporary folder on Windows. On Linux and macOS a test build also puts
/// climon2's own runtime directories here.
#[cfg(feature = "test-hooks")]
pub fn temp_root() -> PathBuf {
    test_temp_root(std::env::var_os(TEST_TMP))
}

/// The directory `given`, [`TEST_TMP`]'s value, names when it is absolute,
/// else the platform's temporary folder.
#[cfg(feature = "test-hooks")]
fn test_temp_root(given: Option<std::ffi::OsString>) -> PathBuf {
    given
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(os::temp_folder)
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

/// A listening socket at `path`, made private: on Linux and macOS with no
/// permission for group or others, on Windows inheriting its private
/// directory's descriptor. A path over the platform's budget is refused
/// before anything is made.
pub fn bind(path: &Path) -> io::Result<SocketListener> {
    within_budget(path)?;
    os::bind(path).map(SocketListener)
}

/// A missing path is no socket to remove; anything there but a socket is
/// refused, so clearing a stale session's socket removes nothing else.
pub fn validate_stale_socket(path: &Path) -> io::Result<()> {
    os::validate_stale_socket(path)
}

/// A connected stream socket.
#[derive(Debug)]
pub struct SocketStream(os::Stream);

impl SocketStream {
    /// A connection to the socket listening at `path`.
    pub fn connect(path: impl AsRef<Path>) -> io::Result<Self> {
        os::connect(path.as_ref()).map(Self)
    }

    /// As std's `UnixStream::set_nonblocking`: a read or write that would
    /// wait fails with `WouldBlock` instead.
    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.0.set_nonblocking(nonblocking)
    }

    /// As std's `UnixStream::set_read_timeout`.
    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        self.0.set_read_timeout(timeout)
    }

    /// As std's `UnixStream::shutdown`.
    pub fn shutdown(&self, how: Shutdown) -> io::Result<()> {
        self.0.shutdown(how)
    }

    /// Whether this nonblocking stream, which has nothing more to write, can
    /// be closed now and its peer still read everything written to it
    /// (#2224). On Linux and macOS it always can. Windows resets a socket
    /// that is closed with bytes unread, or that its peer writes to once it
    /// is closed, and discards what the peer had not read yet. So there each
    /// call ends this side, behind what it wrote, and discards some of what
    /// the peer sent, and the stream can be closed once the peer ended too.
    /// Ask again until it can, for as long as the caller can wait.
    pub fn may_close(&mut self) -> bool {
        os::may_close(&mut self.0)
    }
}

/// A connected socket2 socket as a [`SocketStream`].
pub(crate) fn into_stream(socket: socket2::Socket) -> SocketStream {
    SocketStream(os::into_stream(socket))
}

impl Read for SocketStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Read for &SocketStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        (&self.0).read(buffer)
    }
}

impl Write for SocketStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    /// A socket buffers nothing of its own to flush.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Write for &SocketStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&self.0).write(bytes)
    }

    /// A socket buffers nothing of its own to flush.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A bound, listening socket.
#[derive(Debug)]
pub struct SocketListener(os::Listener);

impl SocketListener {
    /// The next connection and its peer's address, unchecked, as std's
    /// `UnixListener::accept` gives them: `peer::accept` is the one that
    /// checks who connected.
    pub fn accept(&self) -> io::Result<(SocketStream, SocketAddress)> {
        let (stream, address) = self.0.accept()?;
        Ok((SocketStream(stream), SocketAddress(address)))
    }

    /// As std's `UnixListener::incoming`: [`accept`](Self::accept)'s
    /// streams, one by one, without end.
    pub fn incoming(&self) -> impl Iterator<Item = io::Result<SocketStream>> + '_ {
        std::iter::repeat_with(|| self.accept().map(|(stream, _)| stream))
    }

    /// As std's `UnixListener::set_nonblocking`: accept then fails with
    /// `WouldBlock` instead of waiting.
    pub fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        self.0.set_nonblocking(nonblocking)
    }
}

/// The address a connection to a [`SocketListener`] came from. A client's
/// socket is unnamed, so nothing reads it.
#[derive(Debug)]
pub struct SocketAddress(#[allow(dead_code, reason = "a client's socket is unnamed")] os::Address);

/// Keeps a live socket and its directory from looking abandoned to an
/// age-based cleaner of temporary files. On Linux a refresh an hour or more
/// after the last one sets the socket's and its directory's timestamps to
/// now, and fails if either is gone; macOS's and Windows's refreshes do
/// nothing and succeed. Times are readings of one clock the caller
/// chooses: the daemon's [`Instant`], or a test's own.
pub struct SocketFreshness<T = Instant>(os::SocketFreshness<T>);

impl<T: Copy + Sub<Output = Duration>> SocketFreshness<T> {
    pub fn new(socket: &Path, now: T) -> Self {
        Self(os::SocketFreshness::new(socket, now))
    }

    pub fn refresh(&mut self, now: T) -> io::Result<()> {
        self.0.refresh(now)
    }
}

#[cfg(target_os = "linux")]
#[path = "runtime.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "runtime.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "runtime.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "runtime.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
