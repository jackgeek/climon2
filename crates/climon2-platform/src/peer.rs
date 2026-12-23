//! Authenticating a connection before any hello byte is read (ADR 0003):
//! is the user at the other end of a session socket the user this process
//! runs as?
//!
//! - Linux and macOS ask the kernel who connected, per connection, and
//!   refuse anyone but this process's effective user (`peer.unix.rs`). Linux
//!   reads `SO_PEERCRED` (`peer.linux.rs`); macOS calls `getpeereid`
//!   (`peer.macos.rs`).
//! - [`process`] names the process at the other end, where the system
//!   reports one (#1357).
//! - Windows checks nothing per connection (`peer.windows.rs`): its AF_UNIX
//!   sockets report no peer credentials. There the runtime directory's
//!   private descriptor is the only check: it keeps other users from the
//!   socket, and an administrator can bypass it (ADR 0003, "Windows I/O and
//!   transport").

use crate::runtime::{SocketListener, SocketStream};
use std::io;

/// The next connection to `listener`, already authenticated as
/// [`authenticate`] does. A connection that fails the check is closed
/// before any byte of it is read, and the error is returned in its place.
/// On Windows every connection passes.
pub fn accept(listener: &SocketListener) -> io::Result<SocketStream> {
    os::accept(listener)
}

/// Whether the other end of `stream` may be trusted as this user, for a
/// stream already accepted or connected. Call it before reading a hello
/// byte, and drop a stream it refuses.
///
/// On Linux and macOS it succeeds only when the kernel reports the other
/// end's user as this process's effective user: any other user is refused
/// with `PermissionDenied`, and a stream whose peer cannot be read fails
/// with the system's error. On Windows it always succeeds, since there is
/// nothing to compare: the private runtime directory already decided who
/// could reach the socket.
pub fn authenticate(stream: &SocketStream) -> io::Result<()> {
    os::authenticate(stream)
}

/// The process at the other end of `stream`, as the system recorded it:
/// for a connection to a listening socket, the process that listens there,
/// whether or not it has accepted the connection. It is the system's word
/// and not the peer's, so nothing the other end sends can change it.
///
/// Linux reads it with `SO_PEERCRED` and macOS with `LOCAL_PEERPID`. None
/// on Windows, whose sockets report nobody at the other end. A PID names a
/// process only while that process runs: `process::stop` takes its start
/// time as well.
pub fn process(stream: &SocketStream) -> io::Result<Option<u32>> {
    os::process(stream)
}

/// The refusal of a connection whose other end is another user's.
fn mismatch() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "peer UID mismatch")
}

#[cfg(feature = "test-hooks")]
#[path = "peer.hook.rs"]
pub mod hook;
#[cfg(target_os = "linux")]
#[path = "peer.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "peer.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "peer.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "peer.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
