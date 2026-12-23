//! The peer check Linux and macOS share: a connection is authenticated when
//! the user at its other end is this process's effective user. The kernel
//! says who that is, through `super::os::uid`.

use crate::runtime::{SocketListener, SocketStream};
use crate::unix::effective_uid;
use std::io;

/// Return only authenticated streams; rejected streams close before hello.
pub(super) fn accept(listener: &SocketListener) -> io::Result<SocketStream> {
    let (stream, _) = listener.accept()?;
    authenticate(&stream)?;
    Ok(stream)
}

/// Refuses `stream` unless the user at its other end is this process's
/// effective user. A test build whose test says so refuses every stream
/// (`peer.hook.rs`).
pub(super) fn authenticate(stream: &SocketStream) -> io::Result<()> {
    #[cfg(feature = "test-hooks")]
    super::hook::refusal()?;
    authenticate_uid(stream, effective_uid())
}

/// Refuses `stream` unless the user at its other end is `expected`.
fn authenticate_uid(stream: &SocketStream, expected: u32) -> io::Result<()> {
    if super::os::uid(stream)? != expected {
        return Err(super::mismatch());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{authenticate_uid, effective_uid};
    use crate::runtime::{self, SocketStream};
    use std::io;

    /// Both ends of one connection through a bound socket, the accepted end
    /// first, each end held by this process.
    fn connection() -> (SocketStream, SocketStream) {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("socket");
        let listener = runtime::bind(&path).expect("a bound socket");
        let client = SocketStream::connect(&path).expect("a connection");
        let (server, _) = listener.accept().expect("the connection, unchecked");
        (server, client)
    }

    #[test]
    fn the_kernel_reports_this_processs_user_at_either_end() {
        let (server, client) = connection();

        assert_eq!(super::super::os::uid(&server).unwrap(), effective_uid());
        assert_eq!(super::super::os::uid(&client).unwrap(), effective_uid());
    }

    /// #1357: with both ends held here, the process at either end is
    /// this one.
    #[test]
    fn the_kernel_reports_this_process_at_either_end() {
        let (server, client) = connection();

        assert_eq!(
            super::super::os::process(&server).unwrap(),
            Some(std::process::id())
        );
        assert_eq!(
            super::super::os::process(&client).unwrap(),
            Some(std::process::id())
        );
    }

    #[test]
    fn a_stream_accept_returns_has_this_processs_user_at_its_other_end() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("socket");
        let listener = runtime::bind(&path).expect("a bound socket");
        let _client = SocketStream::connect(&path).expect("a connection");

        let accepted = super::accept(&listener).unwrap();

        assert_eq!(super::super::os::uid(&accepted).unwrap(), effective_uid());
    }

    #[test]
    fn the_user_expected_at_the_other_end_is_admitted() {
        let (server, client) = connection();

        authenticate_uid(&server, effective_uid()).unwrap();
        authenticate_uid(&client, effective_uid()).unwrap();
    }

    #[test]
    fn any_other_user_at_the_other_end_is_refused_with_permission_denied() {
        let (server, client) = connection();

        assert!(authenticate_uid(&server, effective_uid() + 1).is_err());
        for stream in [&server, &client] {
            for other in [effective_uid() + 1, effective_uid().wrapping_sub(1)] {
                let error = authenticate_uid(stream, other).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
                assert_eq!(error.to_string(), "peer UID mismatch");
            }
        }
    }
}
