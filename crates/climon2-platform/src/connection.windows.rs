//! Windows's socket sends (#318): Windows has no `SIGPIPE`, so a send to a
//! closed peer simply fails.
use crate::runtime::SocketStream;
use std::io::{self, Write};

pub(super) fn send(socket: &SocketStream, bytes: &[u8]) -> io::Result<usize> {
    // A socket's write is its send.
    { socket }.write(bytes)
}

/// Nothing to set up: no send raises a signal.
pub(super) fn quiet(_socket: &SocketStream) -> io::Result<()> {
    Ok(())
}
