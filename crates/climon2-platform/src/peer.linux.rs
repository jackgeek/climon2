//! Who is at the other end of a connection on Linux: the credentials the
//! kernel recorded when the connection was made, read with `SO_PEERCRED`.

pub(super) use super::unix::{accept, authenticate};
use crate::runtime::SocketStream;
use std::{io, os::fd::AsRawFd};

pub(super) fn uid(stream: &SocketStream) -> io::Result<u32> {
    let mut credentials = std::mem::MaybeUninit::<libc::ucred>::uninit();
    let mut length = size_of::<libc::ucred>() as libc::socklen_t;
    crate::syscall::checked(unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            credentials.as_mut_ptr().cast(),
            &mut length,
        )
    })?;
    if length as usize != size_of::<libc::ucred>() {
        return Err(io::Error::other("incomplete peer credentials"));
    }
    Ok(unsafe { credentials.assume_init() }.uid)
}
