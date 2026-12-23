//! The request that opens the socket: whether it is a WebSocket upgrade.
use super::{Host, Opening, Request, Served};
use crate::{answers::Refusal, socket};

impl Request<'_> {
    /// The socket that a request to `host` opens, when it is a WebSocket
    /// upgrade: it has each of the headers of one exactly once, and
    /// `tungstenite` accepts them.
    pub(super) fn opening(&self, host: Host<'_>, build: &str) -> Result<Served, &'static Refusal> {
        let mut values = [&b""[..]; 4];
        for (value, name) in values.iter_mut().zip(socket::UPGRADE_HEADERS) {
            *value = self.one(name).ok_or(&Refusal::OBJECT)?;
        }
        let accept = socket::accept(self.minor, values).ok_or(&Refusal::OBJECT)?;
        Ok(Served::Socket(Opening {
            address: host.address(),
            accept,
            current: self.states(build),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::refused::Reason;
    use crate::request::{
        Asked,
        tests::{
            BUILD, FORBIDDEN, NOT_FOUND, OPENING, TOO_LARGE, WRONG_ADDRESS, asked, host, met,
            status,
        },
    };

    /// The headers of a WebSocket upgrade as a browser sends them, with the
    /// key of RFC 6455's own example.
    const UPGRADE: &str = "Upgrade: websocket\r\nConnection: Upgrade\r\n\
        Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n";
    /// What RFC 6455 says answers that key.
    const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

    /// What a `GET` of `target` at `host` from the page there comes to, with
    /// the header lines `headers`.
    fn socket(target: &str, at: &str, headers: &str) -> Asked {
        let origin = format!("Origin: http://{at}\r\n");
        met(&format!(
            "GET {target} HTTP/1.1\r\n{}{origin}{headers}\r\n",
            host(at)
        ))
    }

    /// A WebSocket upgrade from the web monitor's own page opens the socket:
    /// its answer is the one RFC 6455 gives for its key, and it is held to
    /// the address its request came to, whatever port that names. A page of
    /// another build, or one that states none, is accepted too, and is known
    /// as such: it is told on the socket, where a page can read it.
    #[test]
    fn an_upgrade_from_the_own_page_opens_the_socket() {
        let opening = |address: &str, current| {
            Asked::Socket(Opening {
                address: format!("http://{address}"),
                accept: ACCEPT.to_owned(),
                current,
            })
        };
        let own = format!("/socket?build={BUILD}");
        for at in ["localhost:7280", "localhost", "localhost:9000"] {
            assert_eq!(socket(&own, at, UPGRADE), opening(at, true), "{at}");
        }
        for other in [
            "/socket".to_owned(),
            "/socket?".to_owned(),
            "/socket?build=".to_owned(),
            "/socket?build=0123456789abcdee".to_owned(),
            format!("/socket?build={BUILD}&x=1"),
            format!("/socket?x=1&build={BUILD}"),
            format!("/socket?build={BUILD}0"),
        ] {
            let at = "localhost:7280";
            assert_eq!(socket(&other, at, UPGRADE), opening(at, false), "{other}");
        }
        // As browsers write the headers: any case, and `Upgrade` among other
        // things the connection is asked for.
        let written = UPGRADE
            .replace("Upgrade: websocket", "upgrade: WebSocket")
            .replace("Connection: Upgrade", "Connection: keep-alive, Upgrade");
        assert_eq!(
            socket(&own, "localhost", &written),
            opening("localhost", true)
        );
    }

    /// P12 at a public address: an upgrade from the page there opens the
    /// socket, held to that address over HTTPS, which is what a browser
    /// that signs in on it must have been paired at.
    #[test]
    fn an_upgrade_at_a_public_address_is_held_to_that_address() {
        let own = format!("/socket?build={BUILD}");
        for at in ["web.example.com", "tunnel.example.net:8443"] {
            let headers = format!("{}Origin: https://{at}\r\n{UPGRADE}", host(at));
            let opened = met(&format!("GET {own} HTTP/1.1\r\n{headers}\r\n"));
            let expected = Asked::Socket(Opening {
                address: format!("https://{at}"),
                accept: ACCEPT.to_owned(),
                current: true,
            });
            assert_eq!(opened, expected, "{at}");
            assert_eq!(status("GET", &own, &socket_headers(at)), FORBIDDEN, "{at}");
        }
    }

    /// The headers of an upgrade at `at` from a page that names itself
    /// over plain HTTP.
    fn socket_headers(at: &str) -> String {
        format!("{}Origin: http://{at}\r\n{UPGRADE}", host(at))
    }

    /// A request for the socket that is no WebSocket upgrade gets the 400:
    /// one that lacks a header of the upgrade or has it twice, names another
    /// protocol or version, has a key that is not 16 bytes, or speaks
    /// HTTP/1.0. The earlier checks still come first.
    #[test]
    fn a_request_for_the_socket_that_is_no_upgrade_gets_the_400() {
        let own = format!("/socket?build={BUILD}");
        let bad = |headers: &str| match socket(&own, "localhost", headers) {
            Asked::Refused(Reason::Request, answer) => answer == Refusal::OBJECT.answer(true),
            _ => false,
        };
        assert!(!bad(UPGRADE));
        assert!(bad(""));
        for line in UPGRADE.split_inclusive("\r\n") {
            assert!(bad(&UPGRADE.replace(line, "")), "without {line:?}");
            assert!(bad(&format!("{UPGRADE}{line}")), "with two of {line:?}");
        }
        for (from, to) in [
            ("Upgrade: websocket", "Upgrade: h2c"),
            ("Upgrade: websocket", "Upgrade: websocket, h2c"),
            ("Connection: Upgrade", "Connection: close"),
            ("Connection: Upgrade", "Connection: Upgraded"),
            ("Version: 13", "Version: 8"),
            ("Version: 13", "Version: 13, 8"),
            ("dGhlIHNhbXBsZSBub25jZQ==", "dGhlIHNhbXBsZSBub25jZQ"),
            ("dGhlIHNhbXBsZSBub25jZQ==", "dGhlIHNhbXBsZSBub25jZSE="),
            ("dGhlIHNhbXBsZSBub25jZQ==", "!GhlIHNhbXBsZSBub25jZQ=="),
            ("dGhlIHNhbXBsZSBub25jZQ==", "\u{e9}GhlIHNhbXBsZSBub25jZQ="),
        ] {
            assert!(bad(&UPGRADE.replace(from, to)), "{to}");
        }
        let old = format!(
            "GET {own} HTTP/1.0\r\nHost: localhost\r\nOrigin: http://localhost\r\n{UPGRADE}\r\n"
        );
        assert_eq!(asked(&old), Refusal::OBJECT.answer(true));
        // The address, the origin and the body are checked before it.
        let upgrade = |headers: &str| status("GET", &own, &format!("{headers}{UPGRADE}"));
        assert_eq!(upgrade(&host("example.com")), WRONG_ADDRESS);
        assert_eq!(upgrade(&host("localhost")), FORBIDDEN);
        let other = format!("{}Origin: http://localhost:1\r\n", host("localhost"));
        assert_eq!(upgrade(&other), FORBIDDEN);
        let own_page = format!("{}Origin: http://localhost\r\n", host("localhost"));
        assert_eq!(
            upgrade(&format!("{own_page}Content-Length: 1\r\n")),
            TOO_LARGE
        );
        assert_eq!(upgrade(&own_page), OPENING);
        assert_eq!(
            status("HEAD", &own, &format!("{own_page}{UPGRADE}")),
            NOT_FOUND
        );
        assert_eq!(
            status("POST", &own, &format!("{own_page}{UPGRADE}")),
            NOT_FOUND
        );
    }
}
