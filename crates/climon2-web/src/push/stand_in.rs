//! How a test build reaches the push service stand-in (spec #1300,
//! Testing Decisions): compiled only with `test-hooks`, which release
//! builds never enable (ADR 0004), so a shipped web monitor has no code
//! that sends a notification without TLS.
//!
//! The variable `CLIMON2_WEB_PUSH_STAND_IN` names the stand-in's address,
//! which must be a loopback address. Every request then goes there as
//! plain HTTP, whatever push service its subscription names, and to no
//! other place. Without the variable a test build sends nothing either.
use super::post::{Carrier, Post};
use std::{
    io::{self, Read, Write as _},
    net::{SocketAddr, TcpStream},
};

/// The most bytes of an answer's first line and headers that are read.
const ANSWER_MOST: usize = 8 * 1024;
/// The most headers of an answer.
const HEADERS_MOST: usize = 64;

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

/// The whole of `post` as HTTP/1.1.
fn bytes(post: &Post) -> Vec<u8> {
    let mut head = format!("POST {} HTTP/1.1\r\n", post.endpoint.path());
    for (name, value) in post.headers() {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let mut bytes = head.into_bytes();
    bytes.extend_from_slice(&post.body);
    bytes
}

/// The status that the beginning `read` of an answer gives, once its
/// first line and headers are whole. `httparse` reads them.
fn whole(read: &[u8]) -> io::Result<Option<u16>> {
    let mut headers = [httparse::EMPTY_HEADER; HEADERS_MOST];
    let mut response = httparse::Response::new(&mut headers);
    let parsed = response.parse(read).map_err(io::Error::other)?;
    Ok(response.code.filter(|_| parsed.is_complete()))
}

/// The status of the answer that `answer` gives: its first line and
/// headers are read, and nothing after them. An answer that ends early,
/// is no HTTP or is too long is an error.
fn status(answer: &mut dyn Read) -> io::Result<u16> {
    let mut read = Vec::new();
    loop {
        if let Some(status) = more(answer, &mut read)? {
            return Ok(status);
        }
    }
}

/// Reads more of `answer` onto `read`, and gives the status once the
/// answer's beginning is whole. An answer that has ended, or that is
/// longer than an answer's beginning may be, is an error.
fn more(answer: &mut dyn Read, read: &mut Vec<u8>) -> io::Result<Option<u16>> {
    let mut buffer = [u8::default(); 1024];
    let count = answer.read(&mut buffer)?;
    read.extend_from_slice(&buffer[..count]);
    if count == 0 || read.len() > ANSWER_MOST {
        return Err(io::Error::other("the push service gave no whole answer"));
    }
    whole(read)
}

impl Carrier for StandIn {
    fn carry(&mut self, post: &Post) -> io::Result<u16> {
        let mut stream = TcpStream::connect(self.0)?;
        stream.write_all(&bytes(post))?;
        status(&mut stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::push::post::tests::post;
    use std::{net::TcpListener, thread};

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
        let expected = bytes(&post());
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

    /// N31, C20: the request asks for one hour and high urgency, says how
    /// the body is encoded, and has no `Topic` and no header beyond these.
    #[test]
    fn wpush_02_a_request_is_written_whole_with_its_headers_and_no_topic() {
        let bytes = bytes(&post());
        let head = "POST /push/JzLQ3raZJfFBR0aqvOMsLrt54w4rJUsV HTTP/1.1\r\n\
            Host: push.example.net\r\n\
            Authorization: vapid t=token, k=key\r\n\
            Content-Encoding: aes128gcm\r\n\
            Content-Type: application/octet-stream\r\n\
            Content-Length: 5\r\n\
            TTL: 3600\r\n\
            Urgency: high\r\n\
            Connection: close\r\n\
            \r\n";
        assert_eq!(&bytes[..head.len()], head.as_bytes());
        assert_eq!(&bytes[head.len()..], [1, 2, 3, 0, 255]);
        // What `httparse` reads back is the same request.
        let mut headers = [httparse::EMPTY_HEADER; 16];
        let mut request = httparse::Request::new(&mut headers);
        assert_eq!(
            request.parse(&bytes).unwrap(),
            httparse::Status::Complete(head.len())
        );
        assert_eq!(request.method, Some("POST"));
        assert!(
            request
                .headers
                .iter()
                .all(|header| !header.name.eq_ignore_ascii_case("topic"))
        );
        assert_eq!(request.headers.len(), 8);
    }

    /// Reads that give `parts` one at a time.
    struct Parts(Vec<Vec<u8>>);

    impl Read for Parts {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                return Ok(0);
            }
            let part = self.0.remove(0);
            buffer[..part.len()].copy_from_slice(&part);
            Ok(part.len())
        }
    }

    #[test]
    fn the_status_of_an_answer_is_read_from_its_first_line() {
        let whole = |text: &str| status(&mut text.as_bytes());
        assert_eq!(
            whole("HTTP/1.1 201 Created\r\nLocation: https://a/b\r\n\r\n").unwrap(),
            201
        );
        assert_eq!(
            whole("HTTP/1.1 410 Gone\r\n\r\nrest that nobody reads").unwrap(),
            410
        );
        // It comes in pieces, and nothing is read after its end.
        let parts = Parts(vec![
            b"HTTP/1.1 4".to_vec(),
            b"29 Slow\r\n".to_vec(),
            b"\r\n".to_vec(),
            b"x".to_vec(),
        ]);
        let mut parts = parts;
        assert_eq!(status(&mut parts).unwrap(), 429);
        assert_eq!(parts.0, [b"x".to_vec()]);
        for broken in [
            "",
            "HTTP/1.1 201 Created\r\n",
            "HTTP/1.1 201",
            "nonsense\r\n\r\n",
        ] {
            assert!(whole(broken).is_err(), "{broken}");
        }
        assert_eq!(
            whole("HTTP/1.1 201 Created\r\n").unwrap_err().to_string(),
            "the push service gave no whole answer"
        );
        // An answer whose headers never end is given up at 8 KiB.
        let filler = format!("X: {}\r\n", "y".repeat(1000));
        let mut endless = Parts(vec![b"HTTP/1.1 201 Created\r\n".to_vec()]);
        endless
            .0
            .extend((0..20).map(|_| filler.clone().into_bytes()));
        assert!(status(&mut endless).is_err());
        assert_eq!(endless.0.len(), 20 - 9, "nothing is read once 8 KiB were");
        // One that ends within it is read.
        let mut fits = Parts(vec![b"HTTP/1.1 201 Created\r\n".to_vec()]);
        fits.0.extend((0..8).map(|_| filler.clone().into_bytes()));
        fits.0.push(b"\r\n".to_vec());
        assert_eq!(status(&mut fits).unwrap(), 201);
    }
}
