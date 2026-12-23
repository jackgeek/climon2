//! How a test build reaches the push service stand-in (spec #1300,
//! Testing Decisions): compiled only with `test-hooks`, which release
//! builds never enable (ADR 0004), so a shipped web monitor has no code
//! that sends a notification without TLS.
//!
//! The variable `CLIMON2_WEB_PUSH_STAND_IN` names the stand-in's address,
//! which must be a loopback address. Every request then goes there as
//! plain HTTP, whatever push service its subscription names, and to no
//! other place. Without the variable a test build sends nothing either.
use super::post::{Carrier, Post, status};
use std::{
    io::{self, Write as _},
    net::{SocketAddr, TcpStream},
};

/// The variable that names the stand-in's address, as `127.0.0.1:4567`.
pub(super) const VARIABLE: &str = "CLIMON2_WEB_PUSH_STAND_IN";

/// The stand-in, at a loopback address.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct StandIn(SocketAddr);

impl StandIn {
    /// The stand-in at the address `text` holds. None when it holds no
    /// address with a port, or one that is not a loopback address.
    pub(super) fn at(text: &str) -> Option<Self> {
        let address: SocketAddr = text.parse().ok()?;
        address.ip().is_loopback().then_some(Self(address))
    }

    /// The stand-in that the variable names, if it names one.
    pub(super) fn named() -> Option<Self> {
        Self::at(&std::env::var(VARIABLE).ok()?)
    }
}

impl Carrier for StandIn {
    fn carry(&mut self, post: &Post) -> io::Result<u16> {
        let mut stream = TcpStream::connect(self.0)?;
        stream.write_all(&post.bytes())?;
        status(&mut stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::push::post::tests::post;
    use std::{io::Read as _, net::TcpListener, thread};

    /// Only a loopback address is a stand-in's: a test build sends to no
    /// other place either.
    #[test]
    fn only_a_loopback_address_is_a_stand_ins() {
        let at = |text: &str| StandIn::at(text).map(|stand_in| stand_in.0.to_string());
        assert_eq!(at("127.0.0.1:4567").as_deref(), Some("127.0.0.1:4567"));
        assert_eq!(at("127.8.9.1:1").as_deref(), Some("127.8.9.1:1"));
        assert_eq!(at("[::1]:4567").as_deref(), Some("[::1]:4567"));
        for refused in [
            "192.168.1.5:4567",
            "10.0.0.1:443",
            "0.0.0.0:4567",
            "[2001:db8::1]:443",
            "localhost:4567",
            "push.example.net:443",
            "127.0.0.1",
            "",
        ] {
            assert_eq!(at(refused), None, "{refused}");
        }
    }

    /// The whole request goes to the stand-in as it is, and the status of
    /// its answer comes back.
    #[test]
    fn a_request_goes_to_the_stand_in_whole_and_its_status_comes_back() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let expected = post().bytes();
        let length = expected.len();
        let answering = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = vec![u8::default(); length];
            stream.read_exact(&mut request).unwrap();
            stream.write_all(b"HTTP/1.1 201 Created\r\n\r\n").unwrap();
            request
        });
        let mut stand_in = StandIn::at(&address.to_string()).unwrap();
        assert_eq!(stand_in.carry(&post()).unwrap(), 201);
        assert_eq!(answering.join().unwrap(), expected);
        // Nothing listens there any more: an error, and no status.
        assert!(stand_in.carry(&post()).is_err());
    }
}
