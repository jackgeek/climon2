//! macOS's notifier: a pipe.

pub use super::unix::{Waker, wait_raised, watch_raised};

use crate::syscall::checked;
use std::{
    io,
    os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd, RawFd},
};

/// A pollable descriptor the library raises and clears: the read end of a
/// close-on-exec, nonblocking pipe, readable while it holds a byte. The
/// notification descriptor and an instance's waker are both one, as on
/// Linux.
pub struct Notifier {
    reader: OwnedFd,
    writer: OwnedFd,
}

impl Notifier {
    /// The descriptors one notifier holds: both ends of the pipe.
    pub const DESCRIPTORS: u32 = 2;

    /// A notifier that never blocks: both ends are nonblocking, so a full
    /// pipe (already readable) only fails a raise, and an empty one only
    /// fails a clear. Raising or clearing it again changes nothing.
    pub fn new() -> io::Result<Self> {
        let (reader, writer) = io::pipe()?;
        let notifier = Self {
            reader: reader.into(),
            writer: writer.into(),
        };
        for descriptor in [notifier.reader.as_raw_fd(), notifier.writer.as_raw_fd()] {
            nonblocking(descriptor)?;
        }
        Ok(notifier)
    }

    /// A waker: raised by any thread, as often as it likes, and cleared by
    /// its one waiter.
    pub fn waker() -> io::Result<Self> {
        Self::new()
    }

    pub fn descriptor(&self) -> RawFd {
        self.reader.as_raw_fd()
    }

    /// Raises the descriptor, or clears it.
    pub fn set(&self, readable: bool) {
        if readable {
            self.raise();
        } else {
            self.clear();
        }
    }

    /// Writes a byte, making the descriptor readable.
    pub fn raise(&self) {
        let byte = [u8::MAX];
        // SAFETY: the buffer holds the one byte written.
        unsafe { libc::write(self.writer.as_raw_fd(), byte.as_ptr().cast(), byte.len()) };
    }

    /// Reads back everything written, clearing the descriptor. A read that
    /// fills the buffer may have left more behind, so it reads again; one
    /// that does not, the empty pipe's failure among them, has emptied it.
    pub fn clear(&self) {
        let mut bytes = [u8::MAX; 64];
        // SAFETY: the buffer holds every byte read.
        while unsafe {
            libc::read(
                self.reader.as_raw_fd(),
                bytes.as_mut_ptr().cast(),
                bytes.len(),
            )
        } == bytes.len() as isize
        {}
    }
}

/// The descriptor a wait watches: the pipe's read end.
impl AsFd for Notifier {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.reader.as_fd()
    }
}

/// Makes `descriptor` nonblocking, setting that one flag and no other.
fn nonblocking(descriptor: RawFd) -> io::Result<()> {
    let on: libc::c_int = 1;
    // SAFETY: an open descriptor, and the one `int` FIONBIO reads.
    checked(unsafe { libc::ioctl(descriptor, libc::FIONBIO, &on) }).map(drop)
}
