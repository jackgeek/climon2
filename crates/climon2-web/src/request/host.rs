//! The address a request names: the `Host` header, which must be the
//! web monitor's own, and the hosts a `Forwarded` header names, which can
//! only refuse a request.

/// The address a `Host` header names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Host<'a> {
    /// The header's value.
    pub(super) named: &'a str,
    /// Whether it is one of the two numeric loopback addresses.
    pub(super) numeric: bool,
}

impl<'a> Host<'a> {
    /// The address `value` names: `localhost`, `127.0.0.1` or `[::1]`,
    /// alone or with a port. None for anything else.
    pub(super) fn read(value: &'a [u8]) -> Option<Self> {
        let named = std::str::from_utf8(value).ok()?;
        let names = [("localhost", false), ("127.0.0.1", true), ("[::1]", true)];
        let numeric = names.into_iter().find_map(|(name, numeric)| {
            let rest = named.strip_prefix(name)?;
            let ported = rest.strip_prefix(':').is_some_and(is_port);
            (rest.is_empty() || ported).then_some(numeric)
        })?;
        Some(Self { named, numeric })
    }
}

/// Whether `text` is a port as a browser writes one: 1 to 65535 in
/// decimal digits, with no sign and no leading zero.
fn is_port(text: &str) -> bool {
    !text.starts_with('0')
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && text.parse::<u16>().is_ok()
}

/// The value of each `host` parameter in a `Forwarded` header's `value`.
/// It reads more as a parameter than the header's grammar does, never
/// less: what it finds can only refuse a request.
pub(super) fn forwarded_hosts(value: &[u8]) -> impl Iterator<Item = &[u8]> {
    let pairs = value.split(|byte| matches!(byte, b',' | b';'));
    pairs.filter_map(|pair| {
        let equals = pair.iter().position(|byte| *byte == b'=')?;
        let (name, value) = pair.split_at(equals);
        name.trim_ascii()
            .eq_ignore_ascii_case(b"host")
            .then(|| unquoted(value[1..].trim_ascii()))
    })
}

/// `value` without the quotation marks around it, when it has both.
fn unquoted(value: &[u8]) -> &[u8] {
    let inner = value.strip_prefix(b"\"");
    inner
        .and_then(|inner| inner.strip_suffix(b"\""))
        .unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::answers::{self, Refusal};
    use crate::request::tests::{OK, PORT, REDIRECT, WRONG_ADDRESS, asked, host, status};

    /// R5: `localhost`, alone or with any port a browser can write, is served.
    #[test]
    fn localhost_on_any_port_is_served() {
        for value in [
            "localhost",
            "localhost:7280",
            "localhost:1",
            "localhost:80",
            "localhost:65535",
        ] {
            assert_eq!(status("GET", "/", &host(value)), OK, "{value}");
        }
    }

    /// R4 and R5, A20: a request that names any other address, or names none
    /// or more than one, gets the 421, whatever else it asks for.
    #[test]
    fn any_other_host_is_refused_with_the_421() {
        for value in [
            "",
            "example.com",
            "example.com:7280",
            "localhost.",
            "localhost.example.com",
            "a.localhost",
            "xlocalhost",
            "localhostx",
            "LOCALHOST",
            "Localhost:7280",
            "localhost:",
            "localhost:0",
            "localhost:07280",
            "localhost:65536",
            "localhost:99999",
            "localhost:123456",
            "localhost:+80",
            "localhost:80a",
            "localhost:80:80",
            "localhost:80/",
            "localhost/",
            "localhost@example.com",
            "example.com@localhost",
            "http://localhost",
            "localhost, localhost",
            "localhost localhost",
            "127.0.0.2",
            "127.0.0.1.example.com",
            "127.1",
            "0.0.0.0",
            "[::]",
            "::1",
            "[::1",
            "[0:0:0:0:0:0:0:1]",
            "[::1]:",
            "[::1]:0",
            "127.0.0.1:65536",
        ] {
            for (method, target) in [("GET", "/"), ("GET", "/nothing"), ("POST", "/pair")] {
                let refused = status(method, target, &host(value));
                assert_eq!(refused, WRONG_ADDRESS, "{method} {target} at {value:?}");
            }
        }
        assert_eq!(status("GET", "/", ""), WRONG_ADDRESS);
        assert_eq!(status("GET", "/", "X-Host: localhost\r\n"), WRONG_ADDRESS);
        for repeated in [
            "Host: localhost\r\nHost: localhost\r\n",
            "Host: localhost\r\nhost: example.com\r\n",
            "Host: example.com\r\nHOST: localhost\r\n",
        ] {
            assert_eq!(status("GET", "/", repeated), WRONG_ADDRESS, "{repeated:?}");
        }
        assert_eq!(
            asked("GET / HTTP/1.0\r\n\r\n"),
            Refusal::ADDRESS.answer(true)
        );
    }

    /// A `Host` whose bytes are no text is refused as any other address.
    #[test]
    fn a_host_that_is_not_text_is_refused() {
        assert_eq!(Host::read(b"localhost\xff"), None);
        assert_eq!(Host::read(b"\xfflocalhost"), None);
        let read = Host::read(b"localhost:7280").unwrap();
        assert_eq!((read.named, read.numeric), ("localhost:7280", false));
        let read = Host::read(b"[::1]:7280").unwrap();
        assert_eq!((read.named, read.numeric), ("[::1]:7280", true));
    }

    /// R5, A21: a `GET` or a `HEAD` at `127.0.0.1` or `[::1]`, on any port, is
    /// redirected to the root of `localhost` on the web monitor's own port,
    /// whatever it asked for. Nothing else is served there.
    #[test]
    fn the_numeric_addresses_are_redirected_whatever_was_asked_for() {
        for value in [
            "127.0.0.1",
            "127.0.0.1:7280",
            "[::1]",
            "[::1]:9",
            "127.0.0.1:65535",
        ] {
            for target in [
                "/",
                "/nothing",
                "/socket?build=1",
                "/assets/x?to=//example.com",
                "*",
            ] {
                let headers = host(value);
                let got = asked(&format!("GET {target} HTTP/1.1\r\n{headers}\r\n"));
                assert_eq!(got, answers::redirect(PORT, true), "{target} at {value}");
                let headed = asked(&format!("HEAD {target} HTTP/1.1\r\n{headers}\r\n"));
                assert_eq!(
                    headed,
                    answers::redirect(PORT, false),
                    "{target} at {value}"
                );
            }
            for method in ["POST", "PUT", "DELETE", "OPTIONS", "PATCH", "get"] {
                for target in ["/", "/pair"] {
                    let refused = status(method, target, &host(value));
                    assert_eq!(refused, WRONG_ADDRESS, "{method} {target} at {value}");
                }
            }
        }
    }

    /// R7: a forwarded host header that says what `Host` says changes
    /// nothing. One that says anything else refuses the request, and none
    /// admits a request that `Host` does not.
    #[test]
    fn a_forwarded_host_can_refuse_a_request_and_never_admit_one() {
        let with =
            |own: &str, forwarded: &str| status("GET", "/", &format!("{}{forwarded}", host(own)));
        for agreeing in [
            "X-Forwarded-Host: localhost:7280\r\n",
            "x-forwarded-host: localhost:7280\r\n",
            "X-Original-Host: localhost:7280\r\n",
            "Forwarded: host=localhost:7280\r\n",
            "Forwarded: for=192.0.2.1;host=localhost:7280;proto=http\r\n",
            "Forwarded: for=192.0.2.1; Host = \"localhost:7280\"\r\n",
            "Forwarded: for=192.0.2.1, for=198.51.100.2\r\n",
            "Forwarded: hostile=example.com;by=host\r\n",
            "Forwarded: host\r\n",
            "X-Forwarded-Host: localhost:7280\r\nX-Original-Host: localhost:7280\r\n\
             Forwarded: host=localhost:7280, host=localhost:7280\r\n",
            "X-Forwarded-For: example.com\r\nX-Forwarded-Proto: https\r\n",
        ] {
            assert_eq!(with("localhost:7280", agreeing), OK, "{agreeing:?}");
        }
        for disagreeing in [
            "X-Forwarded-Host: example.com\r\n",
            "X-Forwarded-Host: localhost\r\n",
            "X-Forwarded-Host: localhost:7281\r\n",
            "X-Forwarded-Host: LOCALHOST:7280\r\n",
            "X-Forwarded-Host: localhost:7280, localhost:7280\r\n",
            "X-Forwarded-Host:\r\n",
            "X-Forwarded-Host: localhost:7280\r\nX-Forwarded-Host: example.com\r\n",
            "X-Original-Host: example.com\r\n",
            "X-Original-Host: localhost:7280\r\nx-original-host: example.com\r\n",
            "X-Forwarded-Host: localhost:7280\r\nX-Original-Host: example.com\r\n",
            "Forwarded: host=example.com\r\n",
            "Forwarded: HOST=example.com\r\n",
            "Forwarded: host=\r\n",
            "Forwarded: for=192.0.2.1;host=example.com\r\n",
            "Forwarded: for=192.0.2.1; host = \"example.com\"\r\n",
            "Forwarded: host=localhost:7280, for=192.0.2.1;host=example.com\r\n",
            "Forwarded: host=localhost:7280\r\nforwarded: host=example.com\r\n",
            "Forwarded: host=\"localhost:7280\r\n",
            "Forwarded: host=localhost:7280\"\r\n",
            "Forwarded: host==localhost:7280\r\n",
            "X-Forwarded-Host: localhost:7280\r\nForwarded: host=example.com\r\n",
        ] {
            assert_eq!(
                with("localhost:7280", disagreeing),
                WRONG_ADDRESS,
                "{disagreeing:?}"
            );
        }
        for admitting in [
            "X-Forwarded-Host: localhost\r\n",
            "X-Original-Host: localhost\r\n",
            "Forwarded: host=localhost\r\n",
            "X-Forwarded-Host: example.com\r\n",
        ] {
            assert_eq!(
                with("example.com", admitting),
                WRONG_ADDRESS,
                "{admitting:?}"
            );
        }
        assert_eq!(
            with("127.0.0.1", "X-Forwarded-Host: 127.0.0.1\r\n"),
            REDIRECT
        );
        assert_eq!(
            with("127.0.0.1", "X-Forwarded-Host: localhost\r\n"),
            WRONG_ADDRESS
        );
        assert_eq!(
            with("[::1]", "Forwarded: host=example.com\r\n"),
            WRONG_ADDRESS
        );
    }

    /// The `host` parameters of a `Forwarded` value, with or without their
    /// quotation marks.
    #[test]
    fn forwarded_hosts_are_read_from_every_element() {
        let hosts = |value: &'static str| -> Vec<&'static [u8]> {
            forwarded_hosts(value.as_bytes()).collect()
        };
        assert_eq!(hosts("for=a;host=b, host=\"c\";by=d"), [&b"b"[..], b"c"]);
        assert_eq!(hosts(" host = b "), [&b"b"[..]]);
        assert_eq!(hosts("host=\"b"), [&b"\"b"[..]]);
        assert_eq!(hosts("host=b\""), [&b"b\""[..]]);
        assert_eq!(hosts("host=\""), [&b"\""[..]]);
        assert_eq!(hosts("host=a=b"), [&b"a=b"[..]]);
        assert_eq!(hosts("for=a, ghost=b, hosts=c, host"), Vec::<&[u8]>::new());
        assert_eq!(hosts(""), Vec::<&[u8]>::new());
    }
}
