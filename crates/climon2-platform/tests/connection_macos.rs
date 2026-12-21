//! The `connection` seam's macOS part: `quiet` sets `SO_NOSIGPIPE`, and
//! reports the system's refusal.
#![cfg(target_os = "macos")]

use climon2_platform::{connection, runtime::SocketStream};
use std::{
    fs::File,
    os::unix::{
        io::{FromRawFd, IntoRawFd},
        net::UnixStream,
    },
};

/// #312: a descriptor that is not a socket cannot be made quiet, and says
/// why.
#[test]
fn issue312_quiet_reports_a_descriptor_that_is_not_a_socket() {
    let directory = tempfile::tempdir().unwrap();
    let file = File::create(directory.path().join("plain")).unwrap();
    // SAFETY: the descriptor is open, and from here only the stream owns it.
    let not_a_socket = unsafe { UnixStream::from_raw_fd(file.into_raw_fd()) };
    let not_a_socket = SocketStream::from(not_a_socket);
    let error = connection::quiet(&not_a_socket).unwrap_err();
    assert_eq!(error.raw_os_error(), Some(libc::ENOTSOCK));
}
