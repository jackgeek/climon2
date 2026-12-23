//! The client library's notifier: a handle it raises and clears, for its
//! notification descriptor (ADR 0008), and each instance's waker, which a
//! wait watches beside the instance's sockets. On Windows the session
//! daemon's wait watches a waker beside its own (`pty.windows.rs`, #1926).
//!
//! On Linux a notifier is one `eventfd` (`notifier.linux.rs`); on macOS it
//! is a pipe, both of whose ends it holds (`notifier.macos.rs`). On Unix a
//! waker is one more notifier, and the waits on a notification descriptor
//! are shared Unix code (`notifier.unix.rs`). On Windows the notification
//! descriptor is an unnamed, non-inheritable manual-reset event, and the
//! waker is a loopback UDP socket, because only a socket wakes a `WSAPoll`
//! that also watches the instance's sockets (`notifier.windows.rs`).
use crate::waiting::Watch;
use std::{io, time::Duration};

/// A descriptor the library raises and clears, readable (on Windows,
/// signalled) from a raise until it is cleared, however often it was
/// raised. It never blocks: a redundant raise or clear changes nothing. It
/// is close-on-exec (on Windows, not inherited).
pub struct Notifier(os::Notifier);

impl Notifier {
    /// The descriptors one notifier holds, counted against the process's
    /// limit: 1 on Linux (the `eventfd`), 2 on macOS (both ends of the
    /// pipe), 1 on Windows (the event's handle).
    pub const DESCRIPTORS: u32 = os::Notifier::DESCRIPTORS;

    /// A new notifier, cleared.
    pub fn new() -> io::Result<Self> {
        os::Notifier::new().map(Self)
    }

    /// A new waker, cleared.
    pub fn waker() -> io::Result<Waker> {
        os::Notifier::waker().map(Waker)
    }

    /// The notification descriptor, the number the library hands its
    /// embedder. On Unix it is the descriptor a `poll` watches. On Windows
    /// it is the event's handle truncated to 32 bits, which the caller
    /// sign-extends back (ADR 0008).
    pub fn descriptor(&self) -> i32 {
        self.0.descriptor()
    }

    /// Raises the notifier when `readable`, or clears it.
    pub fn set(&self, readable: bool) {
        self.0.set(readable);
    }

    /// The slot of a wait that is ready while the notifier is raised.
    pub fn watch(&self) -> Watch<'_> {
        self.0.watch()
    }
}

/// An instance's waker: raised by any thread, as often as it likes, and
/// cleared by its one waiter. Its wait slot is ready from a raise until it
/// is cleared. It never blocks: a raise of a full waker and a clear of an
/// empty one only fail inside, and change nothing.
pub struct Waker(os::Waker);

impl Waker {
    /// The descriptors one waker holds, counted against the process's
    /// limit: as many as a notifier on Unix, where it is one; 1 on Windows
    /// (the socket).
    pub const DESCRIPTORS: u32 = os::Waker::DESCRIPTORS;

    /// The slot of a wait that ends when the waker is raised.
    pub fn watch(&self) -> Watch<'_> {
        self.0.watch()
    }

    /// Raises the waker.
    pub fn raise(&self) {
        self.0.raise();
    }

    /// Clears the waker, however often it was raised.
    pub fn clear(&self) {
        self.0.clear();
    }
}

/// The slot of a wait that is ready while the notification descriptor
/// `descriptor` is raised.
///
/// # Safety
///
/// `descriptor` is a notification descriptor that stays open while the
/// slot is used.
pub unsafe fn watch_raised<'a>(descriptor: i32) -> Watch<'a> {
    // SAFETY: guaranteed by the caller.
    unsafe { os::watch_raised(descriptor) }
}

/// Waits until the notification descriptor `descriptor` is raised or
/// `timeout` passes. On Unix a signal ends the wait early as
/// `Interrupted`. On Windows the wait counts whole milliseconds, can end up
/// to a clock tick early, which only makes the caller look again, and a
/// timeout too long to count waits forever.
///
/// # Safety
///
/// `descriptor` is a notification descriptor that stays open for the call.
pub unsafe fn wait_raised(descriptor: i32, timeout: Duration) -> io::Result<()> {
    // SAFETY: guaranteed by the caller.
    unsafe { os::wait_raised(descriptor, timeout) }
}

#[cfg(target_os = "linux")]
#[path = "notifier.linux.rs"]
mod linux;
#[cfg(unix)]
#[path = "notifier.unix.rs"]
mod unix;
#[cfg(target_os = "linux")]
use linux as os;
#[cfg(target_os = "macos")]
#[path = "notifier.macos.rs"]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;
#[cfg(windows)]
#[path = "notifier.windows.rs"]
mod windows;
#[cfg(windows)]
use windows as os;
