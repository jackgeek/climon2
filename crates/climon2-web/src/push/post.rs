//! The one request that hands a notification to a push service
//! ([RFC 8030](https://www.rfc-editor.org/rfc/rfc8030), section 5; N31),
//! and the seam through which it leaves the machine.
//!
//! Outside its sealed body a request says the same of every session: the
//! subscription's own address, how long the push service may hold it, its
//! urgency and the token that names this web monitor. It never carries a
//! `Topic` header.
//!
//! A [`Carrier`] takes a request to the push service and brings back the
//! status of the answer. The carrier of a shipped web monitor speaks TLS;
//! it comes with a later change, and until then a shipped web monitor has
//! none and sends nothing. There is no carrier that speaks plain HTTP to
//! a push service.
use std::io::{self, Read};

/// How many seconds a push service may hold a notification that it cannot
/// deliver yet: one hour (N31, C20).
pub(crate) const HOLD_SECONDS: u32 = 60 * 60;
/// The most bytes of an answer's first line and headers that are read.
const ANSWER_MOST: usize = 8 * 1024;
/// The most headers of an answer.
const HEADERS_MOST: usize = 64;

/// Where a subscription's notifications are sent: an `https` address of a
/// push service, checked when it is read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Endpoint {
    /// The host, and its port when the address names one.
    authority: String,
    /// The path and the query, from the first `/`.
    path: String,
}

impl Endpoint {
    /// The most bytes of an address.
    const MOST: usize = 2048;
    /// The most bytes of a host name.
    const HOST_MOST: usize = 253;

    /// The address `text` holds: `https://`, a host name in lower case,
    /// a port if any, and a path of visible ASCII characters. None for
    /// anything else, such as another scheme or an address with a user
    /// name in it.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let rest = text
            .strip_prefix("https://")
            .filter(|_| text.len() <= Self::MOST)?;
        let (authority, _) = rest.split_once('/')?;
        let path = &rest[authority.len()..];
        let (host, port) = authority.split_once(':').unwrap_or((authority, "0"));
        let named =
            |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-".contains(&byte);
        let host_fits =
            !host.is_empty() && host.len() <= Self::HOST_MOST && host.bytes().all(named);
        let port_fits =
            port.bytes().all(|byte| byte.is_ascii_digit()) && port.parse::<u16>().is_ok();
        let path_fits = path.bytes().all(|byte| byte.is_ascii_graphic());
        (host_fits && port_fits && path_fits).then(|| Self {
            authority: authority.to_owned(),
            path: path.to_owned(),
        })
    }

    /// The push service's origin, which a token is made for.
    pub(crate) fn origin(&self) -> String {
        format!("https://{}", self.authority)
    }
}

/// One notification on its way to a push service.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Post {
    pub(crate) endpoint: Endpoint,
    /// The token that names this web monitor.
    pub(crate) authorization: String,
    /// The notification, sealed.
    pub(crate) body: Vec<u8>,
}

impl Post {
    /// The headers of the request, in the order they are sent.
    pub(crate) fn headers(&self) -> Vec<(&'static str, String)> {
        vec![
            ("Host", self.endpoint.authority.clone()),
            ("Authorization", self.authorization.clone()),
            ("Content-Encoding", "aes128gcm".to_owned()),
            ("Content-Type", "application/octet-stream".to_owned()),
            ("Content-Length", self.body.len().to_string()),
            ("TTL", HOLD_SECONDS.to_string()),
            ("Urgency", "high".to_owned()),
            ("Connection", "close".to_owned()),
        ]
    }

    /// The whole request as HTTP/1.1.
    pub(crate) fn bytes(&self) -> Vec<u8> {
        let mut head = format!("POST {} HTTP/1.1\r\n", self.endpoint.path);
        for (name, value) in self.headers() {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        let mut bytes = head.into_bytes();
        bytes.extend_from_slice(&self.body);
        bytes
    }
}

/// The status of the answer that `answer` gives: its first line and
/// headers are read, by `httparse`, and nothing after them. An answer
/// that ends early, is no HTTP or is too long is an error.
pub(crate) fn status(mut answer: impl Read) -> io::Result<u16> {
    let mut read = Vec::new();
    let mut buffer = [u8::default(); 1024];
    loop {
        let mut headers = [httparse::EMPTY_HEADER; HEADERS_MOST];
        let mut response = httparse::Response::new(&mut headers);
        let parsed = response.parse(&read).map_err(io::Error::other)?;
        if let (true, Some(status)) = (parsed.is_complete(), response.code) {
            return Ok(status);
        }
        let count = answer.read(&mut buffer)?;
        read.extend_from_slice(&buffer[..count]);
        if count == 0 || read.len() > ANSWER_MOST {
            return Err(io::Error::other("the push service gave no whole answer"));
        }
    }
}

/// What takes a request to a push service.
pub(crate) trait Carrier: Send {
    /// Sends `post` to the push service its address names, following no
    /// redirect. The status of the answer.
    fn carry(&mut self, post: &Post) -> io::Result<u16>;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn post() -> Post {
        Post {
            endpoint: Endpoint::read(
                "https://push.example.net/push/JzLQ3raZJfFBR0aqvOMsLrt54w4rJUsV",
            )
            .unwrap(),
            authorization: "vapid t=token, k=key".to_owned(),
            body: vec![1, 2, 3, 0, 255],
        }
    }

    /// N31, C20: the request asks for one hour and high urgency, says how
    /// the body is encoded, and has no `Topic` and no header beyond these.
    #[test]
    fn wpush_02_a_request_asks_for_an_hour_and_carries_no_topic() {
        let bytes = post().bytes();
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
        assert_eq!(HOLD_SECONDS, 3600);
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

    #[test]
    fn an_endpoint_is_an_https_address_with_a_plain_host_name() {
        let read =
            |text: &str| Endpoint::read(text).map(|endpoint| (endpoint.origin(), endpoint.path));
        let both = |origin: &str, path: &str| Some((origin.to_owned(), path.to_owned()));
        assert_eq!(
            read("https://fcm.googleapis.com/fcm/send/a_b-c:d?e=f"),
            both("https://fcm.googleapis.com", "/fcm/send/a_b-c:d?e=f")
        );
        assert_eq!(
            read("https://web.push.apple.com:443/Q"),
            both("https://web.push.apple.com:443", "/Q")
        );
        assert_eq!(read("https://a/"), both("https://a", "/"));
        assert_eq!(read("https://a:65535/"), both("https://a:65535", "/"));
        for refused in [
            "http://push.example.net/a",
            "https://push.example.net",
            "https:///a",
            "https://user@push.example.net/a",
            "https://user:secret@push.example.net/a",
            "https://Push.example.net/a",
            "https://push.example.net:/a x",
            "https://push.example.net:65536/a",
            "https://push.example.net:1:2/a",
            "https://push.example.net:+1/a",
            "https://[::1]/a",
            "https://push.example.net/a b",
            "https://push.example.net/a\r\nTopic: x",
            "https://push.example.net/é",
            "https://push_example.net/a",
            "wss://push.example.net/a",
            "",
        ] {
            assert_eq!(Endpoint::read(refused), None, "{refused}");
        }
        let host = "a".repeat(253);
        assert!(Endpoint::read(&format!("https://{host}/")).is_some());
        assert!(Endpoint::read(&format!("https://{host}a/")).is_none());
        let fits = format!("https://a/{}", "x".repeat(2048 - 10));
        assert_eq!(fits.len(), 2048);
        assert!(Endpoint::read(&fits).is_some());
        assert!(Endpoint::read(&format!("{fits}x")).is_none());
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
        let whole = |text: &str| status(text.as_bytes());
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
