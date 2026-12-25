//! The addresses a web monitor is served at, and the address a request
//! names: the `Host` header, which must be one of them, and the hosts a
//! `Forwarded` header names, which can only refuse a request.
use crate::answers;
use climon2_core::config::web::Origin;

/// The addresses a web monitor is served at: `localhost`, and each
/// public address its settings list or its transport reported. They are
/// fixed when it starts, but that a transport may withdraw one of its own,
/// and nothing a request says adds one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Addresses {
    /// The web monitor's own port, which `localhost` is paired at.
    port: u16,
    /// Each listed public address as a `Host` header names it: the host
    /// name in lower case, and the port when it is not 443.
    public: Vec<String>,
}

/// What a public address is served over, and a page there names itself
/// with.
const SECURE: &str = "https://";

impl Addresses {
    /// `localhost` on `port`, and each of `listed`.
    pub(crate) fn new(port: u16, listed: &[Origin]) -> Self {
        Self {
            port,
            public: listed.iter().map(named).collect(),
        }
    }

    /// The web monitor's own port.
    pub(crate) fn port(&self) -> u16 {
        self.port
    }

    /// Whether `address` is one a browser can be paired at, written as a
    /// browser names it: `localhost` on the web monitor's own port over
    /// plain HTTP, or a listed public address over HTTPS.
    pub(crate) fn serves(&self, address: &str) -> bool {
        let listed = address.strip_prefix(SECURE);
        address == answers::localhost(self.port) || listed.is_some_and(|host| self.lists(host))
    }

    /// The public address `address` is not served any more.
    pub(crate) fn withdraws(&mut self, address: &Origin) {
        let gone = named(address);
        self.public.retain(|public| *public != gone);
    }

    /// Whether `address`, at which a web view signed in, is a public one
    /// that is not served any more.
    pub(crate) fn withdrew(&self, address: &str) -> bool {
        let public = address.strip_prefix(SECURE);
        public.is_some_and(|host| !self.lists(host))
    }

    /// Whether `host` is a listed public address, byte for byte.
    fn lists(&self, host: &str) -> bool {
        self.public.iter().any(|public| public == host)
    }

    /// The address `value`, a `Host` header's, names: `localhost`,
    /// `127.0.0.1` or `[::1]`, alone or with a port, or exactly a listed
    /// public address. None for anything else.
    pub(super) fn host<'a>(&self, value: &'a [u8]) -> Option<Host<'a>> {
        let named = std::str::from_utf8(value).ok()?;
        let kind = loopback(named).or_else(|| self.lists(named).then_some(Kind::Public))?;
        Some(Host { named, kind })
    }
}

/// The public address `origin` as a `Host` header names it.
fn named(origin: &Origin) -> String {
    origin.to_string().split_off(SECURE.len())
}

/// Which of a web monitor's addresses a `Host` header names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    /// `localhost`, which is served over plain HTTP.
    Local,
    /// One of the two numeric loopback addresses, which are redirected.
    Numeric,
    /// A listed public address, which a transport serves over HTTPS.
    Public,
}

/// The address a `Host` header names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Host<'a> {
    /// The header's value.
    pub(super) named: &'a str,
    pub(super) kind: Kind,
}

impl Host<'_> {
    /// The address as a browser names it, which is the `Origin` of a page
    /// loaded from it: `http://` at `localhost`, `https://` at a public
    /// address.
    pub(super) fn address(&self) -> String {
        let scheme = match self.kind {
            Kind::Public => SECURE,
            Kind::Local | Kind::Numeric => "http://",
        };
        format!("{scheme}{}", self.named)
    }
}

/// Which loopback address `named` is, alone or with a port: `localhost`,
/// or one of the two numeric ones. None for anything else.
fn loopback(named: &str) -> Option<Kind> {
    let names = [
        ("localhost", Kind::Local),
        ("127.0.0.1", Kind::Numeric),
        ("[::1]", Kind::Numeric),
    ];
    names.into_iter().find_map(|(name, kind)| {
        let rest = named.strip_prefix(name)?;
        let ported = rest.strip_prefix(':').is_some_and(is_port);
        (rest.is_empty() || ported).then_some(kind)
    })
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
    use crate::request::{
        Asked, Posting,
        tests::{
            BUILD, FORBIDDEN, LISTED, OK, PORT, REDIRECT, WRONG_ADDRESS, asked, host, met, served,
            status,
        },
    };

    /// R4 and R5: each listed public address is served at exactly the
    /// host and port it lists, and `localhost` beside it as before.
    #[test]
    fn each_listed_public_address_is_served() {
        for value in [
            "web.example.com",
            "tunnel.example.net:8443",
            "localhost",
            "localhost:7280",
        ] {
            assert_eq!(status("GET", "/", &host(value)), OK, "{value}");
            assert_eq!(status("HEAD", "/", &host(value)), OK, "{value}");
        }
        assert_eq!(status("GET", "/", &host("127.0.0.1")), REDIRECT);
        assert_eq!(
            asked("GET /x HTTP/1.1\r\nHost: [::1]:8443\r\n\r\n"),
            answers::redirect(PORT, true),
            "the redirect names localhost, whatever is listed"
        );
    }

    /// WLOSS-13 (L3): an address that is withdrawn is served no more, at
    /// its own port and no other, and the rest are as before. A web view's
    /// address was withdrawn only when it is a public one: `localhost`
    /// never is, at whatever port a browser reached it.
    #[test]
    fn wloss_13_a_withdrawn_address_is_served_no_more() {
        let all = ["a.example", "a.example:8443", "b.example"];
        let origins = all.map(|host| Origin::parse(&format!("https://{host}")).unwrap());
        let mut addresses = Addresses::new(PORT, &origins);
        let served =
            |addresses: &Addresses| all.map(|host| addresses.serves(&format!("https://{host}")));
        let withdrew =
            |addresses: &Addresses| all.map(|host| addresses.withdrew(&format!("https://{host}")));
        assert_eq!(
            (served(&addresses), withdrew(&addresses)),
            ([true; 3], [false; 3])
        );
        addresses.withdraws(&origins[0]);
        // Withdrawn twice is withdrawn.
        addresses.withdraws(&origins[0]);
        assert_eq!(served(&addresses), [false, true, true]);
        assert_eq!(withdrew(&addresses), [true, false, false]);
        assert!(addresses.host(b"a.example").is_none());
        assert!(addresses.host(b"b.example").is_some());
        for local in [answers::localhost(PORT), "http://localhost:1".to_owned()] {
            assert!(!addresses.withdrew(&local), "{local}");
        }
        assert!(addresses.serves(&answers::localhost(PORT)));
    }

    /// R5, A20: a name that is not listed, a listed name on another port
    /// or with its port written out or left off, and a listed name
    /// written any other way, all get the 421. Nothing is folded to one
    /// case, shortened or completed.
    #[test]
    fn a_public_address_is_served_only_as_it_is_listed() {
        for value in [
            "web.example.com:443",
            "web.example.com:8443",
            "web.example.com:7280",
            "web.example.com:",
            "web.example.com.",
            "Web.Example.com",
            "WEB.EXAMPLE.COM",
            "web.example.co",
            "eb.example.com",
            "web.example.comx",
            "x.web.example.com",
            "example.com",
            "web.example.com@example.org",
            "https://web.example.com",
            "web.example.com/",
            "tunnel.example.net",
            "tunnel.example.net:443",
            "tunnel.example.net:8444",
            "tunnel.example.net:08443",
            "tunnel.example.net:8443:8443",
            "Tunnel.example.net:8443",
            "unlisted.example.org",
            "web.example.com, tunnel.example.net:8443",
        ] {
            for (method, target) in [("GET", "/"), ("POST", "/pair"), ("GET", "/socket")] {
                let refused = status(method, target, &host(value));
                assert_eq!(refused, WRONG_ADDRESS, "{method} {target} at {value:?}");
            }
        }
        let twice = "Host: web.example.com\r\nHost: web.example.com\r\n";
        assert_eq!(status("GET", "/", twice), WRONG_ADDRESS);
    }

    /// The address of a host, as a page loaded from it names itself.
    #[test]
    fn a_public_address_is_named_over_https_and_localhost_over_http() {
        let served = served();
        let address = |value: &str| served.host(value.as_bytes()).map(|host| host.address());
        let public = served.host(b"web.example.com").unwrap();
        assert_eq!(
            (public.named, public.kind),
            ("web.example.com", Kind::Public)
        );
        assert_eq!(address("web.example.com").unwrap(), LISTED[0]);
        assert_eq!(address("tunnel.example.net:8443").unwrap(), LISTED[1]);
        assert_eq!(address("localhost:9").unwrap(), "http://localhost:9");
        assert_eq!(address("127.0.0.1").unwrap(), "http://127.0.0.1");
        assert_eq!(address("unlisted.example.org"), None);
    }

    /// R6 at a public address: a `POST` is from the web monitor's own
    /// page only when its `Origin` is that address over HTTPS, exactly.
    /// The request is then known by that address. `localhost` is held to
    /// plain HTTP as before, whatever is listed.
    #[test]
    fn the_origin_of_a_public_address_is_that_address_over_https() {
        let post = |at: &str, origin: &str| {
            let headers = format!("{}Origin: {origin}\r\n", host(at));
            met(&format!(
                "POST /pair?build={BUILD} HTTP/1.1\r\n{headers}\r\n"
            ))
        };
        for (at, origin) in [
            ("web.example.com", LISTED[0]),
            ("tunnel.example.net:8443", LISTED[1]),
            ("localhost:7280", "http://localhost:7280"),
        ] {
            let Asked::Post(Posting { address, .. }) = post(at, origin) else {
                panic!("{origin} at {at} is refused");
            };
            assert_eq!(address, origin);
        }
        for (at, origin) in [
            ("web.example.com", "http://web.example.com"),
            ("web.example.com", "https://web.example.com:443"),
            ("web.example.com", "https://web.example.com/"),
            ("web.example.com", "https://Web.example.com"),
            ("web.example.com", "https://x.web.example.com"),
            ("web.example.com", "https://example.com"),
            ("web.example.com", "web.example.com"),
            ("web.example.com", "null"),
            ("web.example.com", LISTED[1]),
            ("web.example.com", "http://localhost:7280"),
            ("tunnel.example.net:8443", "https://tunnel.example.net"),
            ("tunnel.example.net:8443", "http://tunnel.example.net:8443"),
            ("tunnel.example.net:8443", LISTED[0]),
            ("localhost:7280", "https://localhost:7280"),
            ("localhost:7280", LISTED[0]),
            ("localhost", LISTED[0]),
        ] {
            let headers = format!("{}Origin: {origin}\r\n", host(at));
            for (method, target) in [("POST", "/pair"), ("GET", "/socket")] {
                let refused = status(method, target, &headers);
                assert_eq!(refused, FORBIDDEN, "{method} {target} {origin} at {at}");
            }
        }
        assert_eq!(status("POST", "/pair", &host("web.example.com")), FORBIDDEN);
    }

    /// R7 at a public address: a forwarded host header that names the
    /// address `Host` names changes nothing, and one that names any other
    /// refuses the request, another address this web monitor is served at
    /// included.
    #[test]
    fn a_forwarded_host_must_name_the_public_address_host_names() {
        let with =
            |own: &str, forwarded: &str| status("GET", "/", &format!("{}{forwarded}", host(own)));
        for (own, agreeing) in [
            ("web.example.com", "X-Forwarded-Host: web.example.com\r\n"),
            ("web.example.com", "X-Original-Host: web.example.com\r\n"),
            ("web.example.com", "Forwarded: host=web.example.com\r\n"),
            (
                "tunnel.example.net:8443",
                "X-Forwarded-Host: tunnel.example.net:8443\r\n",
            ),
            (
                "web.example.com",
                "X-Forwarded-Proto: https\r\nX-Forwarded-For: 192.0.2.1\r\n",
            ),
        ] {
            assert_eq!(with(own, agreeing), OK, "{agreeing:?} at {own}");
        }
        for (own, disagreeing) in [
            ("localhost:7280", "X-Forwarded-Host: web.example.com\r\n"),
            ("localhost", "X-Original-Host: web.example.com\r\n"),
            ("localhost:7280", "Forwarded: host=web.example.com\r\n"),
            ("web.example.com", "X-Forwarded-Host: localhost:7280\r\n"),
            ("web.example.com", "X-Forwarded-Host: localhost\r\n"),
            (
                "web.example.com",
                "X-Forwarded-Host: tunnel.example.net:8443\r\n",
            ),
            (
                "web.example.com",
                "X-Forwarded-Host: web.example.com:443\r\n",
            ),
            ("web.example.com", "X-Forwarded-Host: Web.example.com\r\n"),
            ("web.example.com", "X-Original-Host: example.com\r\n"),
            ("web.example.com", "Forwarded: host=example.com\r\n"),
            (
                "tunnel.example.net:8443",
                "X-Forwarded-Host: tunnel.example.net\r\n",
            ),
            (
                "unlisted.example.org",
                "X-Forwarded-Host: web.example.com\r\n",
            ),
            ("unlisted.example.org", "Forwarded: host=localhost\r\n"),
        ] {
            let refused = with(own, disagreeing);
            assert_eq!(refused, WRONG_ADDRESS, "{disagreeing:?} at {own}");
        }
    }

    /// A browser is paired at `localhost` on the web monitor's own port
    /// over plain HTTP, or at a listed public address over HTTPS, written
    /// exactly as a browser names it. A web monitor that lists none is
    /// served at `localhost` alone.
    #[test]
    fn the_served_addresses_are_localhost_and_those_listed() {
        let served = served();
        assert_eq!(served.port(), PORT);
        for address in ["http://localhost:7280", LISTED[0], LISTED[1]] {
            assert!(served.serves(address), "{address}");
        }
        for address in [
            "http://localhost:7281",
            "http://localhost",
            "https://localhost:7280",
            "http://localhost:7280/",
            "http://127.0.0.1:7280",
            "http://web.example.com",
            "web.example.com",
            "https://web.example.com/",
            "https://web.example.com:443",
            "https://Web.example.com",
            "https://tunnel.example.net",
            "http://tunnel.example.net:8443",
            "https://unlisted.example.org",
            "https://localhost:7280",
            "https://",
            "",
        ] {
            assert!(!served.serves(address), "{address}");
        }
        let alone = Addresses::new(7281, &[]);
        assert!(alone.serves("http://localhost:7281"));
        assert!(!alone.serves("http://localhost:7280"));
        assert!(!alone.serves(LISTED[0]));
        assert_eq!(alone.host(b"web.example.com"), None);
        assert_eq!(alone.port(), 7281);
    }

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
        let served = served();
        assert_eq!(served.host(b"localhost\xff"), None);
        assert_eq!(served.host(b"\xfflocalhost"), None);
        assert_eq!(served.host(b"web.example.com\xff"), None);
        let read = served.host(b"localhost:7280").unwrap();
        assert_eq!((read.named, read.kind), ("localhost:7280", Kind::Local));
        let read = served.host(b"[::1]:7280").unwrap();
        assert_eq!((read.named, read.kind), ("[::1]:7280", Kind::Numeric));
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
