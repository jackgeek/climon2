//! One request to a web monitor, and its answer taken apart.
use crate::give_up;
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
};

/// Connects to `address`, sends `request` and reads the answer until the
/// other side ends the connection. A connection it reset sent no more.
///
/// # Panics
///
/// When nothing listens at `address`, or the answer does not end within
/// the give-up limit.
pub fn ask(address: SocketAddr, request: &[u8]) -> Vec<u8> {
    ask_in_pieces(address, request, request.len().max(1))
}

/// As [`ask`], with `request` written `piece` bytes at a time, each piece
/// sent on its own, as a slow client's arrives. Nothing waits between
/// the pieces.
///
/// # Panics
///
/// As [`ask`].
pub fn ask_in_pieces(address: SocketAddr, request: &[u8], piece: usize) -> Vec<u8> {
    let mut stream =
        TcpStream::connect(address).unwrap_or_else(|error| panic!("connect to {address}: {error}"));
    give_up::limit_tcp_reads(&stream);
    stream
        .set_nodelay(true)
        .unwrap_or_else(|error| panic!("send pieces to {address} at once: {error}"));
    // The other side may end the connection before it has read everything.
    let _ = request
        .chunks(piece)
        .try_for_each(|piece| stream.write_all(piece));
    let mut answer = Vec::new();
    match stream.read_to_end(&mut answer) {
        Err(error) if !ended(&error) => panic!("read the answer of {address}: {error}"),
        _ => answer,
    }
}

/// Whether a read that failed with `error` found the connection ended by the
/// other side. Windows calls it aborted when this side was still sending.
fn ended(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
    )
}

/// An HTTP answer, taken apart.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Answer {
    /// The first line, such as `HTTP/1.1 404 Not Found`.
    pub status: String,
    /// Each header's name and value, in order, as sent.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    /// The answer `bytes` hold: a first line and headers, each ended by
    /// CR LF, a blank line and the body. `None` for anything else.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let end = bytes.windows(4).position(|window| window == b"\r\n\r\n")?;
        let top = std::str::from_utf8(&bytes[..end]).ok()?;
        let mut lines = top.split("\r\n");
        let status = lines.next()?.to_owned();
        let headers = lines
            .map(|line| {
                let (name, value) = line.split_once(": ")?;
                Some((name.to_owned(), value.to_owned()))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            status,
            headers,
            body: bytes[end + 4..].to_vec(),
        })
    }

    /// The value of the one header named `name`, whatever its case.
    pub fn header(&self, name: &str) -> Option<&str> {
        let mut named = self
            .headers
            .iter()
            .filter(|(header, _)| header.eq_ignore_ascii_case(name));
        let (_, value) = named.next()?;
        named.next().is_none().then_some(value.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        net::{Ipv4Addr, TcpListener},
        thread,
    };

    #[test]
    fn an_answer_is_read_until_its_connection_ends() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 5];
            stream.read_exact(&mut request).unwrap();
            stream.write_all(b"answer to ").unwrap();
            stream.write_all(&request).unwrap();
        });
        assert_eq!(ask(address, b"hello"), b"answer to hello");
        server.join().unwrap();
    }

    #[test]
    fn an_answer_is_taken_apart_at_its_blank_line() {
        let answer = Answer::parse(
            b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nX-Twice: 1\r\nx-twice: 2\r\n\r\nNot found\n",
        )
        .unwrap();
        assert_eq!(answer.status, "HTTP/1.1 404 Not Found");
        assert_eq!(answer.headers.len(), 3);
        assert_eq!(answer.header("content-type"), Some("text/plain"));
        assert_eq!(answer.header("Server"), None);
        assert_eq!(answer.header("X-Twice"), None);
        assert_eq!(answer.body, b"Not found\n");
        let bare = Answer::parse(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
        assert_eq!((bare.headers.len(), bare.body.len()), (0, 0));
        for wrong in [
            &b""[..],
            b"HTTP/1.1 200 OK\r\n",
            b"HTTP/1.1 200 OK\r\nno colon\r\n\r\n",
        ] {
            assert_eq!(Answer::parse(wrong), None, "{}", wrong.escape_ascii());
        }
    }
}
