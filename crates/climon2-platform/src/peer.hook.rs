//! A test hook, compiled only with `test-hooks`, which release builds never
//! enable (ADR 0004): a program whose test sets [`FOREIGN`] in its
//! environment takes the user at the other end of every connection for
//! another user, and refuses it as the peer check refuses one.
//!
//! A test cannot connect as a second user. With this it still proves that
//! a socket's connections pass through the peer check: a program that
//! accepted or connected without the check would go on. The hook only
//! refuses. Nothing here makes the check admit anyone.
//!
//! Linux and macOS read it (`peer.unix.rs`). Windows checks no connection,
//! so it has nothing to refuse with (`peer.windows.rs`).

use std::io;

/// A variable in a command's environment that says its test wants every
/// peer refused as another user's. Any value says so.
pub const FOREIGN: &str = "CLIMON2_PEER_FOREIGN";

/// The peer check's refusal, when this program's environment has
/// [`FOREIGN`].
pub fn refusal() -> io::Result<()> {
    refused(std::env::var_os(FOREIGN).is_some())
}

/// The refusal of a peer that is `foreign`.
fn refused(foreign: bool) -> io::Result<()> {
    if foreign {
        return Err(super::mismatch());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::refused;
    use std::io;

    #[test]
    fn a_foreign_peer_is_refused_as_another_user_is() {
        refused(false).unwrap();
        let error = refused(true).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(error.to_string(), "peer UID mismatch");
    }
}
