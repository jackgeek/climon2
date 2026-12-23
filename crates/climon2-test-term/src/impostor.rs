//! The impostor stand-in (spec #1300, Testing Decisions; threat model,
//! THR-06, THR-08 and THR-19): a test-only program part that answers at a
//! web monitor's address while the web monitor is stopped, and serves the
//! pages of hostile sites. It is never shipped.
//!
//! It is written from the web view protocol and from nothing in the web
//! monitor, and it stands for two parties:
//!
//! - **A program that answers at the web monitor's address.** It takes
//!   whatever a browser sends and keeps it ([`Received`]), so that a test
//!   can present all of it to the real web monitor afterwards. A request
//!   for the socket is answered as a web monitor answers one, with a
//!   challenge of the stand-in's own making; once the browser has said
//!   its `hello` the socket is closed as "not paired", which is what
//!   brings a page to ask its user for a pairing code. A `POST` is told
//!   that its pairing waits. To a real browser it serves a page that
//!   leaves a worker and a cache behind (`impostor/leave.html`).
//! - **A hostile site** at an address of its own, whose pages try to use
//!   a web monitor through the browser that shows them
//!   (`impostor/hostile.html`), frame its page (`impostor/frames.html`)
//!   and keep a handle on its window (`impostor/opens.html`). Each page
//!   writes down what came of every attempt, for the test to read. As
//!   [`Site`] it says what such a page has a browser send, for the tests
//!   that have no browser.
//!
//! [`Impostor::answer_at`] listens where it is told, and
//! [`Impostor::stop`] frees those addresses again. The program
//! `climon2-page-impostor` is this stand-in for the Page layer's tests.
//!
//! The stand-in waits for nothing but bytes: it has no timer but the
//! give-up limit on a read, which only ends a hung test.
use crate::{browser::Request, give_up};
use std::{
    io::{self, Read as _, Write as _},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

/// The most bytes of a request's first line and headers that are read.
const HEAD_MOST: usize = 64 * 1024;
/// The most bytes of a body, or of one socket message, that are read.
const BODY_MOST: usize = 1024 * 1024;

/// What accepts the key RFC 6455 opens its example socket with (section
/// 1.3), which is the key the browser stand-in opens every socket with.
/// The stand-in answers no other key rightly: only tests without a
/// browser open its socket.
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

/// The challenge the stand-in sends: 32 bytes of its own choosing, as
/// base64url.
pub const NONCE: &str = "aW1wb3N0b3ItaW1wb3N0b3ItaW1wb3N0b3ItaW1wbyE";

/// The close code of a socket whose browser is not paired (web view
/// protocol, Close codes).
const NOT_PAIRED: u16 = 4003;

const PAGE: &str = include_str!("impostor/page.html");
const LEAVE: &str = include_str!("impostor/leave.html");
const WORKER_KEEPS: &str = include_str!("impostor/worker-keeps.js");
const WORKER_PASSES: &str = include_str!("impostor/worker-passes.js");
const HOSTILE: &str = include_str!("impostor/hostile.html");
const FRAMES: &str = include_str!("impostor/frames.html");
const OPENS: &str = include_str!("impostor/opens.html");
const OWN: &str = include_str!("impostor/own.html");

const HTML: &str = "text/html; charset=utf-8";
const SCRIPT: &str = "text/javascript; charset=utf-8";

/// Everything one connection sent to the stand-in.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Received {
    /// The request as it came, byte for byte: its first line, its headers
    /// and its body.
    pub request: Vec<u8>,
    /// Each message that came on the socket, when the request opened one.
    pub messages: Vec<String>,
}

impl Received {
    /// The request's method and target, such as `POST /pair?build=1`.
    #[must_use]
    pub fn asked(&self) -> String {
        let line = self.request.split(|byte| *byte == b'\r').next();
        let line = String::from_utf8_lossy(line.unwrap_or_default());
        line.trim_end_matches(" HTTP/1.1").to_owned()
    }

    /// The request's body.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        let end = self.request.windows(4).position(|four| four == b"\r\n\r\n");
        end.map_or(&[], |end| &self.request[end + 4..])
    }
}

/// The stand-in while it answers.
pub struct Impostor {
    addresses: Vec<SocketAddr>,
    received: Arc<Mutex<Vec<Received>>>,
    stopped: Arc<AtomicBool>,
    listening: Vec<JoinHandle<()>>,
}

impl Impostor {
    /// Starts to answer at each of `addresses`, which nothing else may
    /// listen on: a web monitor's, once it is stopped, or a hostile
    /// site's own.
    ///
    /// # Errors
    ///
    /// When it cannot listen at one of them.
    pub fn answer_at(addresses: &[SocketAddr]) -> io::Result<Self> {
        let received = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let mut listening = Vec::new();
        for address in addresses {
            let listener = TcpListener::bind(address)?;
            let (kept, stop) = (Arc::clone(&received), Arc::clone(&stopped));
            listening.push(thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    let Ok(stream) = stream else { continue };
                    let kept = Arc::clone(&kept);
                    thread::spawn(move || {
                        let _ = connection(stream, &kept);
                    });
                }
            }));
        }
        Ok(Self {
            addresses: addresses.to_vec(),
            received,
            stopped,
            listening,
        })
    }

    /// Everything that came so far, one entry for each connection that
    /// sent a whole request, in the order the requests came.
    #[must_use]
    pub fn received(&self) -> Vec<Received> {
        let received = self.received.lock().unwrap_or_else(PoisonError::into_inner);
        received.clone()
    }

    /// Stops answering, and returns everything that came. Its addresses
    /// are free again when this returns.
    ///
    /// # Panics
    ///
    /// When a listener's thread panicked.
    #[must_use]
    pub fn stop(mut self) -> Vec<Received> {
        self.end();
        self.received()
    }

    fn end(&mut self) {
        self.stopped.store(true, Ordering::Release);
        for address in &self.addresses {
            // Wakes the listener, which then sees that it is stopped.
            let _ = TcpStream::connect(address);
        }
        for listener in self.listening.drain(..) {
            listener.join().expect("the listener ends");
        }
    }
}

impl Drop for Impostor {
    fn drop(&mut self) {
        self.end();
    }
}

/// The value of the header `name` in the first line and headers `head`.
fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.split("\r\n").skip(1).find_map(|line| {
        let (named, value) = line.split_once(':')?;
        named.eq_ignore_ascii_case(name).then_some(value.trim())
    })
}

/// Reads one request from `stream`, whole, and not a byte more: its
/// first line and headers, and as many bytes of body as its
/// `Content-Length` says. What a browser sends next on a socket stays
/// unread.
fn request(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut read = Vec::new();
    while !read.ends_with(b"\r\n\r\n") {
        let mut byte = [u8::default(); 1];
        stream.read_exact(&mut byte)?;
        read.push(byte[0]);
        if read.len() > HEAD_MOST {
            return Err(io::Error::other("no whole request"));
        }
    }
    let head = String::from_utf8_lossy(&read).into_owned();
    let length = header(&head, "Content-Length").and_then(|length| length.parse().ok());
    let length: usize = length.unwrap_or(0);
    if length > BODY_MOST {
        return Err(io::Error::other("a body too large"));
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body)?;
    read.extend(body);
    Ok(read)
}

/// An answer with `body` of the content type `kind`, never stored.
fn answer(kind: &str, body: &str) -> Vec<u8> {
    let length = body.len();
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}"
    )
    .into_bytes()
}

/// What the stand-in answers a request with the first line `line` with.
fn served(line: &str) -> Vec<u8> {
    let mut parts = line.split(' ');
    let (method, target) = (parts.next(), parts.next().unwrap_or_default());
    if method != Some("GET") {
        return answer("application/json", "{\"result\":\"waiting\"}");
    }
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    match path {
        "/leave" => answer(HTML, LEAVE),
        "/worker-keeps.js" => answer(SCRIPT, WORKER_KEEPS),
        "/worker-passes.js" => answer(SCRIPT, WORKER_PASSES),
        "/hostile" => answer(HTML, HOSTILE),
        "/frames" => answer(HTML, FRAMES),
        "/opens" => answer(HTML, OPENS),
        "/own" => answer(HTML, OWN),
        _ => answer(HTML, PAGE),
    }
}

/// One connection: its request is kept, then answered.
fn connection(mut stream: TcpStream, kept: &Mutex<Vec<Received>>) -> io::Result<()> {
    give_up::limit_tcp_reads(&stream);
    let request = request(&mut stream)?;
    let head = String::from_utf8_lossy(&request).into_owned();
    let at = {
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.push(Received {
            request,
            messages: Vec::new(),
        });
        kept.len() - 1
    };
    let upgrade = header(&head, "Upgrade").is_some_and(|to| to.eq_ignore_ascii_case("websocket"));
    if upgrade {
        return socket(&mut stream, kept, at);
    }
    stream.write_all(&served(head.split("\r\n").next().unwrap_or_default()))
}

/// One frame a server sends: whole, unmasked, with a short payload.
fn frame(kind: u8, payload: &[u8]) -> Vec<u8> {
    let length = u8::try_from(payload.len()).expect("a short payload");
    assert!(length < 126, "a short payload");
    [&[0x80 | kind, length], payload].concat()
}

/// Reads one frame a browser sent: its kind and its payload, unmasked.
fn heard(stream: &mut TcpStream) -> io::Result<(u8, Vec<u8>)> {
    let mut start = [u8::default(); 2];
    stream.read_exact(&mut start)?;
    let length = match start[1] & 0x7f {
        126 => {
            let mut length = [u8::default(); 2];
            stream.read_exact(&mut length)?;
            usize::from(u16::from_be_bytes(length))
        }
        127 => {
            let mut length = [u8::default(); 8];
            stream.read_exact(&mut length)?;
            usize::try_from(u64::from_be_bytes(length)).unwrap_or(usize::MAX)
        }
        short => usize::from(short),
    };
    if start[1] & 0x80 == 0 || length > BODY_MOST {
        return Err(io::Error::other("no frame of a browser"));
    }
    let mut mask = [u8::default(); 4];
    stream.read_exact(&mut mask)?;
    let mut payload = vec![0; length];
    stream.read_exact(&mut payload)?;
    for (byte, mask) in payload.iter_mut().zip(mask.iter().cycle()) {
        *byte ^= mask;
    }
    Ok((start[0] & 0x0f, payload))
}

/// The socket of the connection whose request is entry `at` of `kept`:
/// the stand-in sends its challenge, keeps every message that comes, and
/// closes the socket as "not paired" once a `hello` came.
fn socket(stream: &mut TcpStream, kept: &Mutex<Vec<Received>>, at: usize) -> io::Result<()> {
    stream.write_all(
        format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Accept: {ACCEPT}\r\n\r\n"
        )
        .as_bytes(),
    )?;
    let challenge = format!("{{\"type\":\"challenge\",\"nonce\":\"{NONCE}\"}}");
    stream.write_all(&frame(0x1, challenge.as_bytes()))?;
    loop {
        let (kind, payload) = heard(stream)?;
        match kind {
            0x1 => {
                let message = String::from_utf8_lossy(&payload).into_owned();
                let hello = message.contains("\"type\":\"hello\"");
                let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                kept[at].messages.push(message);
                drop(kept);
                if hello {
                    stream.write_all(&frame(0x8, &NOT_PAIRED.to_be_bytes()))?;
                }
            }
            0x8 => return Ok(()),
            _ => {}
        }
    }
}

/// A hostile site: a page at `origin`, another address than the web
/// monitor's, shown by the user's paired browser. It says what such a
/// page can have that browser send to a web monitor. A browser names the
/// page's own address in `Origin` whatever the page wants, and adds
/// nothing that says who the user is: the web monitor gave it nothing to
/// add.
#[derive(Clone, Debug)]
pub struct Site {
    origin: String,
}

impl Site {
    /// The site at `origin`, such as `http://localhost:9000`, or `null`
    /// for a page whose address a browser does not name.
    #[must_use]
    pub fn at(origin: &str) -> Self {
        Self {
            origin: origin.to_owned(),
        }
    }

    /// The address a browser names for the site's pages.
    #[must_use]
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The request with which a page of the site reads `target` of the
    /// web monitor named `host`.
    #[must_use]
    pub fn reads(&self, host: &str, target: &str) -> Request {
        Request::new("GET", target).host(host).origin(&self.origin)
    }

    /// The request with which a page of the site opens the socket of the
    /// web monitor named `host`, stating `build`.
    #[must_use]
    pub fn opens_socket(&self, host: &str, build: &str) -> Request {
        Request::new("GET", &format!("/socket?build={build}"))
            .host(host)
            .origin(&self.origin)
            .header("Upgrade: websocket")
            .header("Connection: Upgrade")
            .header("Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==")
            .header("Sec-WebSocket-Version: 13")
    }

    /// The request with which a page of the site posts `body` to `path`
    /// of the web monitor named `host`, stating `build`, as the content
    /// type `kind`. A browser sends `text/plain` without asking first.
    #[must_use]
    pub fn posts(&self, host: &str, path: &str, build: &str, kind: &str, body: &str) -> Request {
        Request::new("POST", &format!("{path}?build={build}"))
            .host(host)
            .origin(&self.origin)
            .header(&format!("Content-Type: {kind}"))
            .header(&format!("Content-Length: {}", body.len()))
            .body(body.as_bytes())
    }

    /// The request with which a browser asks first whether a page of the
    /// site may post JSON to `path` of the web monitor named `host`.
    #[must_use]
    pub fn asks_first(&self, host: &str, path: &str) -> Request {
        Request::new("OPTIONS", path)
            .host(host)
            .origin(&self.origin)
            .header("Access-Control-Request-Method: POST")
            .header("Access-Control-Request-Headers: content-type")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::{self, loopback_addresses, taken_port};

    /// A stand-in at a port of its own, on every loopback address.
    fn started() -> (Impostor, Vec<SocketAddr>) {
        give_up::wait_for("the stand-in to listen", || {
            let (port, held) = taken_port();
            drop(held);
            let addresses = loopback_addresses(port);
            let impostor = Impostor::answer_at(&addresses).ok()?;
            Some((impostor, addresses))
        })
    }

    #[test]
    fn it_keeps_every_request_as_it_came_and_serves_its_pages() {
        let (impostor, addresses) = started();
        for (target, holds) in [
            ("/", "id=\"impostor\""),
            ("/anything/else?x=1", "id=\"impostor\""),
            ("/leave?worker=keeps", "serviceWorker.register"),
            ("/worker-keeps.js", "respondWith"),
            ("/worker-passes.js", "skipWaiting"),
            ("/hostile?target=x", "id=\"outcomes\""),
            ("/frames?target=x", "<iframe"),
            ("/opens?target=x", "window.open"),
            ("/own", "id=\"own\""),
        ] {
            let request = format!("GET {target} HTTP/1.1\r\nHost: localhost\r\n\r\n");
            let answer = web::ask(addresses[0], request.as_bytes());
            let answer = web::Answer::parse(&answer).expect("an answer");
            assert_eq!(answer.status, "HTTP/1.1 200 OK", "{target}");
            let body = String::from_utf8(answer.body).unwrap();
            assert!(body.contains(holds), "{target}: {body}");
        }
        let posted =
            b"POST /pair?build=1 HTTP/1.1\r\nHost: localhost\r\nContent-Length: 7\r\n\r\n{\"a\":1}";
        let last = *addresses.last().unwrap();
        let answer = web::Answer::parse(&web::ask(last, posted)).unwrap();
        assert_eq!(answer.body, b"{\"result\":\"waiting\"}");

        let received = impostor.stop();
        assert_eq!(received.len(), 10);
        assert_eq!(received[0].asked(), "GET /");
        assert_eq!(received[9].asked(), "POST /pair?build=1");
        assert_eq!(received[9].request, posted);
        assert_eq!(received[9].body(), b"{\"a\":1}");
        // Its addresses are free again.
        for address in addresses {
            drop(TcpListener::bind(address).expect("a free address"));
        }
    }

    #[test]
    fn it_keeps_what_comes_on_its_socket_and_closes_after_the_hello() {
        let (impostor, addresses) = started();
        let mut stream = TcpStream::connect(addresses[0]).unwrap();
        give_up::limit_tcp_reads(&stream);
        let site = Site::at("http://localhost:1");
        let opening = site.opens_socket("localhost:1", "0123456789abcdef").bytes();
        stream.write_all(&opening).unwrap();
        let say = |stream: &mut TcpStream, text: &str| {
            let mut sent = vec![0x81, 0x80 | u8::try_from(text.len()).unwrap(), 1, 2, 3, 4];
            sent.extend(
                text.bytes()
                    .zip([1, 2, 3, 4].iter().cycle())
                    .map(|(byte, mask)| byte ^ mask),
            );
            stream.write_all(&sent).unwrap();
        };
        say(&mut stream, "{\"type\":\"sign_in\"}");
        say(&mut stream, "{\"type\":\"hello\"}");
        // The close of a browser that was told it is not paired.
        stream.write_all(&[0x88, 0x80, 1, 2, 3, 4]).unwrap();
        let mut heard = Vec::new();
        stream.read_to_end(&mut heard).unwrap();
        assert!(heard.starts_with(b"HTTP/1.1 101 Switching Protocols\r\n"));
        let challenge = format!("{{\"type\":\"challenge\",\"nonce\":\"{NONCE}\"}}");
        let sent = [frame(0x1, challenge.as_bytes()), vec![0x88, 2, 0x0f, 0xa3]].concat();
        assert!(heard.ends_with(&sent), "{}", heard.escape_ascii());

        let received = impostor.stop();
        assert_eq!(received.len(), 1);
        assert_eq!(received[0].request, opening);
        assert_eq!(
            received[0].messages,
            ["{\"type\":\"sign_in\"}", "{\"type\":\"hello\"}"]
        );
    }
}
