//! macOS keeps the runtime directory's timestamps as they are: nothing
//! refreshes them. The rest is shared Unix code (`runtime.unix.rs`).
use std::{io, marker::PhantomData, path::Path};

#[cfg(feature = "test-hooks")]
pub(super) use super::unix::temp_folder;
pub(super) use super::unix::{
    Address, EXAMPLE_DIRECTORY, Listener, SOCKET_PATH_MAX, Stream, bind, connect, into_stream,
    may_close, runtime_root, validate_stale_socket,
};

pub(super) struct SocketFreshness<T>(PhantomData<T>);

impl<T> SocketFreshness<T> {
    pub(super) fn new(_socket: &Path, _now: T) -> Self {
        Self(PhantomData)
    }

    pub(super) fn refresh(&mut self, _now: T) -> io::Result<()> {
        Ok(())
    }
}
