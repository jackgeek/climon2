//! Link listeners on Unix: bound as the standard library binds them, and
//! watched with `poll`.

use crate::waiting::{Interest, Watch};
use std::{
    io,
    net::{SocketAddr, TcpListener},
    os::fd::AsFd,
};

/// A listener bound to `address` and listening.
pub(super) fn bind(address: SocketAddr) -> io::Result<TcpListener> {
    TcpListener::bind(address)
}

/// A wait slot that is ready when a connection arrives.
pub(super) fn watch(listener: &TcpListener) -> Watch<'_> {
    Watch::new(listener.as_fd(), Interest::Read)
}
