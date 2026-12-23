//! The peer seam on Windows (#1357; ADR 0003, "Windows I/O and
//! transport"): its sockets report nobody at the other end, so no process
//! is named there, as no user is.
#![cfg(windows)]

use climon2_platform::{
    peer,
    runtime::{self, SocketStream},
};

#[test]
fn no_process_is_named_at_the_other_end() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("socket");
    let listener = runtime::bind(&path).unwrap();
    let client = SocketStream::connect(&path).unwrap();
    let accepted = peer::accept(&listener).unwrap();

    assert_eq!(peer::process(&client).unwrap(), None);
    assert_eq!(peer::process(&accepted).unwrap(), None);
}
