//! Linux's `/tmp` cleaners age files, so a live socket and its directory
//! are refreshed hourly; the rest is shared Unix code (`runtime.unix.rs`).
use std::{
    io,
    ops::Sub,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(feature = "test-hooks")]
pub(super) use super::unix::temp_folder;
pub(super) use super::unix::{
    Address, EXAMPLE_DIRECTORY, Listener, SOCKET_PATH_MAX, Stream, bind, connect, into_stream,
    may_close, runtime_root, validate_stale_socket,
};

pub(super) struct SocketFreshness<T> {
    socket: PathBuf,
    refreshed: T,
}

impl<T: Copy + Sub<Output = Duration>> SocketFreshness<T> {
    pub(super) fn new(socket: &Path, now: T) -> Self {
        Self {
            socket: socket.to_path_buf(),
            refreshed: now,
        }
    }

    /// Conservatively refresh timestamps for age-based runtime cleanup policies.
    pub(super) fn refresh(&mut self, now: T) -> io::Result<()> {
        if now - self.refreshed < Duration::from_secs(3600) {
            return Ok(());
        }
        refresh_path(&self.socket)?;
        let parent = self
            .socket
            .parent()
            .ok_or_else(|| io::Error::other("socket has no parent directory"))?;
        refresh_path(parent)?;
        self.refreshed = now;
        Ok(())
    }
}

fn refresh_path(path: &Path) -> io::Result<()> {
    let path =
        std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).map_err(io::Error::other)?;
    if unsafe {
        libc::utimensat(
            libc::AT_FDCWD,
            path.as_ptr(),
            std::ptr::null(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } == -1
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
