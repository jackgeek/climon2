//! The notifier's work that Linux and macOS share: a waker is one more
//! notifier, and a wait watches a notifier's descriptor like a socket's.
//! Each gives its notifier as `super::os::Notifier`.
use crate::waiting::{self, Interest, Watch};
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
    time::Duration,
};

/// A waker is one more notifier: the wait polls its descriptor like a
/// socket.
pub type Waker = super::os::Notifier;

impl super::os::Notifier {
    /// The slot of a wait that ends when the notifier is raised.
    pub fn watch(&self) -> Watch<'_> {
        Watch::new(self.as_fd(), Interest::Read)
    }
}

/// The slot of a wait that is ready while the notification descriptor
/// `descriptor` is readable.
///
/// # Safety
///
/// `descriptor` is a notification descriptor that stays open while the
/// slot is used.
pub unsafe fn watch_raised<'a>(descriptor: i32) -> Watch<'a> {
    // SAFETY: guaranteed by the caller.
    Watch::new(
        unsafe { BorrowedFd::borrow_raw(descriptor) },
        Interest::Read,
    )
}

/// Waits until the notification descriptor `descriptor` is readable or
/// `timeout` passes. A signal ends the wait early as `Interrupted`.
///
/// # Safety
///
/// `descriptor` is a notification descriptor that stays open for the
/// call.
pub unsafe fn wait_raised(descriptor: i32, timeout: Duration) -> io::Result<()> {
    // SAFETY: guaranteed by the caller.
    let descriptor = unsafe { BorrowedFd::borrow_raw(descriptor) };
    waiting::wait(&mut [Watch::new(descriptor, Interest::Read)], timeout).map(drop)
}
