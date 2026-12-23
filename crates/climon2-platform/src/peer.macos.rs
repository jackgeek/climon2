//! Who is at the other end of a connection on macOS: the effective user
//! the kernel recorded when the connection was made, read with
//! `getpeereid`.

pub(super) use super::unix::{accept, authenticate};
use crate::runtime::SocketStream;
use std::{io, os::fd::AsRawFd};

pub(super) fn uid(stream: &SocketStream) -> io::Result<u32> {
    let mut uid = libc::uid_t::default();
    let mut gid = libc::gid_t::default();
    crate::syscall::checked(unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) })?;
    Ok(uid)
}

/// The process the kernel recorded at the other end, read with
/// `LOCAL_PEERPID`.
pub(super) fn process(stream: &SocketStream) -> io::Result<Option<u32>> {
    let mut pid = libc::pid_t::default();
    let mut length = size_of::<libc::pid_t>() as libc::socklen_t;
    crate::syscall::checked(unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &mut length,
        )
    })?;
    Ok(u32::try_from(pid).ok())
}
