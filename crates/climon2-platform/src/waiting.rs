//! Waiting for readiness over a set of handles: the one wait every tick loop
//! and deadline shares (ADR 0003, Windows I/O and transport).
//!
//! On Unix one `poll` watches every slot (`waiting.unix.rs`). On Windows
//! `WSAPoll` watches sockets and `WaitForMultipleObjects` watches waitable
//! handles such as events, and one wait watches one kind or the other,
//! never both (`waiting.windows.rs`).
use crate::runtime::{SocketListener, SocketStream};
use std::{
    io,
    net::{TcpListener, TcpStream},
    time::Duration,
};

/// What a wait wants from one handle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Interest {
    Read,
    Write,
    ReadWrite,
}

/// A handle a slot of a wait watches: a connected or listening socket, as
/// every platform names it, or a handle of the platform's own, which only platform files
/// can name and convert (a descriptor on Unix; a socket, or a waitable
/// handle such as an event, on Windows).
pub struct Watched<'a>(os::Watched<'a>);

impl<'a> From<&'a SocketStream> for Watched<'a> {
    fn from(stream: &'a SocketStream) -> Self {
        Self(os::Watched::stream(stream))
    }
}

/// A listening socket is ready, and readable, while a connection waits to
/// be accepted.
impl<'a> From<&'a SocketListener> for Watched<'a> {
    fn from(listener: &'a SocketListener) -> Self {
        Self(os::Watched::listener(listener))
    }
}

impl<'a> From<&'a TcpListener> for Watched<'a> {
    fn from(listener: &'a TcpListener) -> Self {
        Self(os::Watched::socket(listener))
    }
}

impl<'a> From<&'a TcpStream> for Watched<'a> {
    fn from(stream: &'a TcpStream) -> Self {
        Self(os::Watched::socket(stream))
    }
}

/// One slot of a wait: a borrowed handle and what is wanted from it, or an
/// idle slot that keeps its place and is never ready.
#[repr(transparent)]
pub struct Watch<'a>(os::Watch<'a>);

impl<'a> Watch<'a> {
    /// A slot that watches `handle` for `interest`. On Windows a waitable
    /// handle is ready, and readable, while it is signalled, whatever the
    /// interest, and waiting never resets it.
    pub fn new(handle: impl Into<Watched<'a>>, interest: Interest) -> Self {
        Self(os::Watch::new(handle.into().0, interest))
    }

    /// A slot the wait ignores.
    pub fn idle() -> Self {
        Self(os::Watch::idle())
    }

    /// The last wait reported anything for this slot: what was wanted, a
    /// hang-up or an error, or a signalled handle. A slot no wait has
    /// watched yet is not ready.
    pub fn ready(&self) -> bool {
        self.0.ready()
    }

    /// The last wait reported this slot readable, or its handle signalled.
    pub fn readable(&self) -> bool {
        self.0.readable()
    }
}

/// Waits until a watched handle is ready or `timeout` passes, and returns
/// how many are ready. A wait with nothing to watch only lets the timeout
/// pass. Every failure, an interrupting signal included, is the caller's to
/// judge.
///
/// On Unix the timeout is rounded up to whole milliseconds, saturating. On
/// Windows a wait that the system ends early with nothing ready waits again
/// until the timeout has truly passed; one wait cannot watch both sockets
/// and waitable handles (`InvalidInput`), and with more than 64 waitable
/// handles it sleeps on the first 64, though one beyond them already
/// signalled ends it at once.
pub fn wait(watches: &mut [Watch<'_>], timeout: Duration) -> io::Result<usize> {
    os::wait(watches, timeout)
}

#[cfg(unix)]
#[path = "waiting.unix.rs"]
mod unix;
#[cfg(unix)]
use unix as os;
#[cfg(windows)]
#[path = "waiting.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
