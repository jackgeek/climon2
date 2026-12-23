//! Waiting on Unix: one `poll` over every slot, which watches any
//! descriptor.
use super::Interest;
use crate::runtime::{SocketListener, SocketStream};
use std::{
    io,
    marker::PhantomData,
    os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd},
    time::Duration,
};

const READ: libc::c_short = libc::POLLIN;
const WRITE: libc::c_short = libc::POLLOUT;
const READ_WRITE: libc::c_short = libc::POLLIN | libc::POLLOUT;

impl Interest {
    fn events(self) -> libc::c_short {
        match self {
            Self::Read => READ,
            Self::Write => WRITE,
            Self::ReadWrite => READ_WRITE,
        }
    }
}

/// A borrowed descriptor.
pub struct Watched<'a> {
    fd: RawFd,
    handle: PhantomData<BorrowedFd<'a>>,
}

impl<'a> Watched<'a> {
    pub fn stream(stream: &'a SocketStream) -> Self {
        Self::descriptor(stream.as_fd())
    }

    pub fn listener(listener: &'a SocketListener) -> Self {
        Self::descriptor(listener.as_fd())
    }

    /// A TCP listener or stream.
    pub fn socket(socket: &'a impl AsFd) -> Self {
        Self::descriptor(socket.as_fd())
    }

    fn descriptor(fd: BorrowedFd<'a>) -> Self {
        Self {
            fd: fd.as_raw_fd(),
            handle: PhantomData,
        }
    }
}

/// Any descriptor `poll` can watch.
impl<'a> From<BorrowedFd<'a>> for super::Watched<'a> {
    fn from(fd: BorrowedFd<'a>) -> Self {
        Self(Watched::descriptor(fd))
    }
}

/// Exactly a `pollfd`, so that a slice of slots is the array `poll` takes.
#[repr(transparent)]
pub struct Watch<'a> {
    entry: libc::pollfd,
    handle: PhantomData<BorrowedFd<'a>>,
}

impl<'a> Watch<'a> {
    pub fn new(watched: Watched<'a>, interest: Interest) -> Self {
        Self::entry(watched.fd, interest.events())
    }

    /// A slot `poll` ignores: a negative descriptor.
    pub fn idle() -> Self {
        Self::entry(-1, libc::c_short::default())
    }

    fn entry(fd: RawFd, events: libc::c_short) -> Self {
        Self {
            entry: libc::pollfd {
                fd,
                events,
                // Output-only.
                revents: libc::c_short::default(),
            },
            handle: PhantomData,
        }
    }

    pub fn ready(&self) -> bool {
        self.entry.revents != 0
    }

    pub fn readable(&self) -> bool {
        self.entry.revents & libc::POLLIN != 0
    }
}

pub fn wait(watches: &mut [super::Watch<'_>], timeout: Duration) -> io::Result<usize> {
    // SAFETY: a neutral Watch is exactly this file's Watch, which is exactly
    // a pollfd, and poll reads and updates exactly `watches`' entries for
    // the call's duration.
    let ready = unsafe {
        libc::poll(
            watches.as_mut_ptr().cast::<libc::pollfd>(),
            watches.len() as libc::nfds_t,
            milliseconds(timeout),
        )
    };
    crate::syscall::checked(ready).map(|ready| ready as usize)
}

/// `timeout` in the whole milliseconds `poll` takes, rounded up so that a
/// wait never ends before it, and saturating.
fn milliseconds(timeout: Duration) -> libc::c_int {
    libc::c_int::try_from(timeout.as_micros().div_ceil(1000)).unwrap_or(libc::c_int::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timeout_is_rounded_up_to_whole_milliseconds() {
        assert_eq!(milliseconds(Duration::ZERO), 0);
        assert_eq!(milliseconds(Duration::from_micros(1)), 1);
        assert_eq!(milliseconds(Duration::from_micros(1_000)), 1);
        assert_eq!(milliseconds(Duration::from_micros(1_001)), 2);
        assert_eq!(milliseconds(Duration::from_millis(30)), 30);
    }

    #[test]
    fn a_timeout_too_long_to_count_saturates() {
        let longest = Duration::from_millis(libc::c_int::MAX as u64);
        assert_eq!(milliseconds(longest), libc::c_int::MAX);
        assert_eq!(
            milliseconds(longest + Duration::from_millis(1)),
            libc::c_int::MAX
        );
        assert_eq!(milliseconds(Duration::MAX), libc::c_int::MAX);
    }

    /// An idle slot names no descriptor, which `poll` skips, so no open
    /// descriptor (standard output among them) can make it ready.
    #[test]
    fn an_idle_slot_names_no_descriptor() {
        let idle = Watch::idle();
        assert_eq!(idle.entry.fd, -1);
        assert_eq!(idle.entry.events, 0);
    }

    /// Each interest asks `poll` for its own events.
    #[test]
    fn each_interest_asks_for_its_events() {
        assert_eq!(Interest::Read.events(), libc::POLLIN);
        assert_eq!(Interest::Write.events(), libc::POLLOUT);
        assert_eq!(Interest::ReadWrite.events(), libc::POLLIN | libc::POLLOUT);
    }
}
