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
//! none and sends nothing. No carrier speaks plain HTTP to a push
//! service, and a shipped web monitor holds no code that writes a request
//! as plain HTTP: that is the test build's alone (`stand_in`).
use std::io;

/// How many seconds a push service may hold a notification that it cannot
/// deliver yet: one hour (N31, C20).
pub(crate) const HOLD_SECONDS: u32 = 60 * 60;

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
        let fits = Self::is_host(host) && Self::is_port(port) && Self::is_path(path);
        fits.then(|| Self {
            authority: authority.to_owned(),
            path: path.to_owned(),
        })
    }

    /// Whether `host` is a host name: lower-case letters, digits, dots and
    /// hyphens, and not too many.
    fn is_host(host: &str) -> bool {
        let named =
            |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b".-".contains(&byte);
        !host.is_empty() && host.len() <= Self::HOST_MOST && host.bytes().all(named)
    }

    /// Whether `port` is a port: digits that make a number of 16 bits.
    fn is_port(port: &str) -> bool {
        port.bytes().all(|byte| byte.is_ascii_digit()) && port.parse::<u16>().is_ok()
    }

    /// Whether `path` is visible ASCII alone.
    fn is_path(path: &str) -> bool {
        path.bytes().all(|byte| byte.is_ascii_graphic())
    }

    /// The path and the query a request names.
    #[cfg_attr(
        not(feature = "test-hooks"),
        expect(dead_code, reason = "the carrier that speaks TLS sends it")
    )]
    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    /// The push host: the host name alone, which a record of a send names.
    pub(crate) fn host(&self) -> &str {
        let (host, _) = self
            .authority
            .split_once(':')
            .unwrap_or((&self.authority, ""));
        host
    }

    /// The whole address, as it was read.
    pub(crate) fn text(&self) -> String {
        format!("https://{}{}", self.authority, self.path)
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
    #[cfg_attr(
        not(feature = "test-hooks"),
        expect(dead_code, reason = "the carrier that speaks TLS sends them")
    )]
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
        let headers = post().headers();
        let expected = [
            ("Host", "push.example.net"),
            ("Authorization", "vapid t=token, k=key"),
            ("Content-Encoding", "aes128gcm"),
            ("Content-Type", "application/octet-stream"),
            ("Content-Length", "5"),
            ("TTL", "3600"),
            ("Urgency", "high"),
            ("Connection", "close"),
        ];
        let headers: Vec<_> = headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        assert_eq!(headers, expected);
        assert_eq!(HOLD_SECONDS, 3600);
        assert_eq!(
            post().endpoint.path(),
            "/push/JzLQ3raZJfFBR0aqvOMsLrt54w4rJUsV"
        );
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
}
