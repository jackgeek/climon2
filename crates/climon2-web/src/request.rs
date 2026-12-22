//! The checks every request passes before it is answered, in the agreed
//! order (web view protocol, HTTP paths, Refusals). The first that fails
//! gives the request its one fixed refusal, and nothing after it is done:
//!
//! 1. **The address** (421). Exactly one `Host` header, naming
//!    `localhost`, alone or with a port. A forwarded host header
//!    (`X-Forwarded-Host`, `X-Original-Host`, or a `host` in `Forwarded`)
//!    must say the same as `Host`: it can refuse a request and never admit
//!    one. A `GET` or `HEAD` whose `Host` is `127.0.0.1` or `[::1]` is
//!    redirected to the root of `localhost` on the web monitor's own port,
//!    whatever it asked for.
//! 2. **The path** (404). The method and path must be on the closed list:
//!    a file of the page, the socket, or one of the pairing requests.
//! 3. **The origin** (403), on the socket and on every `POST`. Exactly
//!    one `Origin` header, naming the scheme, host and port the request
//!    was sent to.
//! 4. **The body** (413). A `POST` declares at most 16 KiB, and any other
//!    request none. A request that declares its body in a way this web
//!    monitor does not read is refused the same way.
//!
//! Every comparison is of the bytes as sent: no name is folded to one
//! case, decoded, shortened or completed. The web monitor never learns an
//! address from a request, and a refusal repeats nothing from one.
//!
//! The socket and the pairing requests are on the list and are not built
//! yet: one that passes every check gets the 404 until its ticket builds
//! it ([#1332](https://github.com/jackgeek/climon2/issues/1332),
//! [#1333](https://github.com/jackgeek/climon2/issues/1333)).
use crate::{
    answers::{self, Answer, Refusal},
    page::{Accepts, File},
};

/// The most bytes of a pairing or passkey request's body (resolution
/// #1134, item 29).
pub(crate) const BODY_MOST: usize = 16 * 1024;

/// The paths that answer a `POST`.
const POSTS: [&str; 4] = ["/pair", "/pair/status", "/passkey/challenge", "/passkey"];

/// A request whose first line and headers are whole.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Request<'a> {
    pub(crate) method: &'a str,
    /// The request's target as it was sent.
    pub(crate) target: &'a str,
    pub(crate) headers: &'a [httparse::Header<'a>],
}

/// The answer to `request` from the web monitor that listens on `port`
/// and serves `files`.
pub(crate) fn answer(request: &Request<'_>, port: u16, files: &'static [File]) -> Answer {
    let whole = request.method != "HEAD";
    match request.checked(files) {
        Ok(Served::File(file)) => file.answer(request.accepts(), whole),
        Ok(Served::Redirect) => answers::redirect(port, whole),
        Err(refusal) => refusal.answer(whole),
    }
}

/// What a request that passed every check is answered with.
#[derive(Debug)]
enum Served {
    File(&'static File),
    /// The redirect to `localhost`.
    Redirect,
}

/// An entry of the closed list.
#[derive(Clone, Copy, Debug)]
enum Route {
    File(&'static File),
    Socket,
    Post,
}

impl Route {
    /// Whether a request for it must come from the web monitor's own page.
    fn origin_checked(self) -> bool {
        !matches!(self, Self::File(_))
    }

    /// What a request for it that passed every check is answered with.
    /// The socket and the pairing requests are on the list and not built
    /// yet.
    fn served(self) -> Result<Served, &'static Refusal> {
        match self {
            Self::File(file) => Ok(Served::File(file)),
            Self::Socket | Self::Post => Err(&Refusal::PATH),
        }
    }

    /// The most bytes of body a request for it may declare.
    fn body_most(self) -> usize {
        match self {
            Self::Post => BODY_MOST,
            Self::File(_) | Self::Socket => 0,
        }
    }
}

/// The address a `Host` header names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Host<'a> {
    /// The header's value.
    named: &'a str,
    /// Whether it is one of the two numeric loopback addresses.
    numeric: bool,
}

impl<'a> Host<'a> {
    /// The address `value` names: `localhost`, `127.0.0.1` or `[::1]`,
    /// alone or with a port. None for anything else.
    fn read(value: &'a [u8]) -> Option<Self> {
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

/// The length `value` states: decimal digits alone.
fn length(value: &[u8]) -> Option<usize> {
    let digits = std::str::from_utf8(value).ok()?;
    let plain = digits.bytes().all(|byte| byte.is_ascii_digit());
    digits.parse().ok().filter(|_| plain)
}

/// The value of each `host` parameter in a `Forwarded` header's `value`.
/// It reads more as a parameter than the header's grammar does, never
/// less: what it finds can only refuse a request.
fn forwarded_hosts(value: &[u8]) -> impl Iterator<Item = &[u8]> {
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

impl<'a> Request<'a> {
    /// The value of every header named `name`, whatever the name's case.
    fn all(&self, name: &'a str) -> impl Iterator<Item = &'a [u8]> + use<'a> {
        let named = self
            .headers
            .iter()
            .filter(move |header| header.name.eq_ignore_ascii_case(name));
        named.map(|header| header.value)
    }

    /// The value of the header named `name` when the request has exactly
    /// one. A header that is missing or repeated is none.
    fn one(&self, name: &'a str) -> Option<&'a [u8]> {
        let mut values = self.all(name);
        let first = values.next()?;
        values.next().is_none().then_some(first)
    }

    /// The compressed copies the request accepts.
    fn accepts(&self) -> Accepts {
        let mut accepts = Accepts::default();
        let codings = self.all("Accept-Encoding");
        for value in codings.filter_map(|value| std::str::from_utf8(value).ok()) {
            accepts.read(value);
        }
        accepts
    }

    /// Passes the request through every check in order, and gives what it
    /// is answered with or the refusal of the first check that failed.
    fn checked(&self, files: &'static [File]) -> Result<Served, &'static Refusal> {
        let host = self.address().ok_or(&Refusal::ADDRESS)?;
        if host.numeric {
            return self.redirected();
        }
        let route = self.route(files).ok_or(&Refusal::PATH)?;
        self.admitted(route, host)?;
        route.served()
    }

    /// The checks of a request for `route`, sent to `host`, that come
    /// after its path: its origin, then its body.
    fn admitted(&self, route: Route, host: Host<'_>) -> Result<(), &'static Refusal> {
        if route.origin_checked() && !self.sent_by_own_page(host) {
            return Err(&Refusal::ORIGIN);
        }
        if self.body().is_none_or(|length| length > route.body_most()) {
            return Err(&Refusal::BODY);
        }
        Ok(())
    }

    /// The address the request was sent to, when it is one this web
    /// monitor knows and every forwarded host header says the same.
    fn address(&self) -> Option<Host<'a>> {
        let host = Host::read(self.one("Host")?)?;
        let same = |value: &[u8]| value == host.named.as_bytes();
        let agreed = self.all("X-Forwarded-Host").all(same)
            && self.all("X-Original-Host").all(same)
            && self
                .all("Forwarded")
                .all(|value| forwarded_hosts(value).all(same));
        agreed.then_some(host)
    }

    /// A request to a numeric loopback address: a `GET` or a `HEAD` is
    /// redirected, and nothing else is served there.
    fn redirected(&self) -> Result<Served, &'static Refusal> {
        if matches!(self.method, "GET" | "HEAD") {
            Ok(Served::Redirect)
        } else {
            Err(&Refusal::ADDRESS)
        }
    }

    /// The entry of the closed list that the method and target name. A
    /// file's path is the whole target; the socket and a `POST` may have
    /// a query after their path.
    fn route(&self, files: &'static [File]) -> Option<Route> {
        let path = self
            .target
            .split_once('?')
            .map_or(self.target, |(path, _)| path);
        let file = || files.iter().find(|file| file.path == self.target);
        match self.method {
            "GET" if path == "/socket" => Some(Route::Socket),
            "GET" | "HEAD" => file().map(Route::File),
            "POST" if POSTS.contains(&path) => Some(Route::Post),
            _ => None,
        }
    }

    /// Whether the request's one `Origin` header names the address it was
    /// sent to, `host`, over plain HTTP, which is how `localhost` is
    /// served.
    fn sent_by_own_page(&self, host: Host<'_>) -> bool {
        let own = format!("http://{}", host.named);
        self.one("Origin") == Some(own.as_bytes())
    }

    /// The length of the body the request declares: none declared is 0.
    /// None when it declares one this web monitor does not read: a
    /// `Transfer-Encoding`, or a `Content-Length` that is repeated or is
    /// not a plain number.
    fn body(&self) -> Option<usize> {
        if self.all("Transfer-Encoding").next().is_some() {
            return None;
        }
        let mut lengths = self.all("Content-Length");
        let Some(first) = lengths.next() else {
            return Some(0);
        };
        length(first).filter(|_| lengths.next().is_none())
    }
}

#[cfg(test)]
mod tests {
    // The request checks, one decision at a time. Every expectation is
    // written from the web view protocol's HTTP paths page and resolutions
    // #235 (items 4 to 7 and 12), #1014 (items 18 to 21) and #1134 (item 29).
    use super::*;
    use crate::answers::tests::parts;

    static SAMPLE: &[File] = &[
        File {
            path: "/",
            kind: "text/html; charset=utf-8",
            plain: b"<!doctype html>",
            brotli: Some(b"brotli"),
            gzip: Some(b"gzip, longer"),
        },
        File {
            path: "/assets/font.0123456789abcdef.woff2",
            kind: "font/woff2",
            plain: b"a font",
            brotli: None,
            gzip: None,
        },
    ];

    /// The web monitor's own port in these tests.
    const PORT: u16 = 7280;

    /// The answer to the request `text` holds: its first line and headers.
    fn asked(text: &str) -> Answer {
        let mut headers = [httparse::EMPTY_HEADER; 16];
        let mut parsed = httparse::Request::new(&mut headers);
        let status = parsed.parse(text.as_bytes()).expect("an HTTP request");
        assert!(status.is_complete(), "{text:?}");
        let request = Request {
            method: parsed.method.unwrap(),
            target: parsed.path.unwrap(),
            headers: parsed.headers,
        };
        answer(&request, PORT, SAMPLE)
    }

    /// The status of the answer to `method target` with the header lines
    /// `headers`, each ended by CR LF.
    fn status(method: &str, target: &str, headers: &str) -> String {
        let answer = asked(&format!("{method} {target} HTTP/1.1\r\n{headers}\r\n"));
        let (status, _, _) = parts(&answer);
        status.strip_prefix("HTTP/1.1 ").unwrap().to_owned()
    }

    const OK: &str = "200 OK";
    const REDIRECT: &str = "307 Temporary Redirect";
    const WRONG_ADDRESS: &str = "421 Misdirected Request";
    const NOT_FOUND: &str = "404 Not Found";
    const FORBIDDEN: &str = "403 Forbidden";
    const TOO_LARGE: &str = "413 Content Too Large";

    fn host(value: &str) -> String {
        format!("Host: {value}\r\n")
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

    /// R12, A18 and A19: only the closed list answers. A file is served for
    /// `GET` and `HEAD` at its exact path; every other method and path gets
    /// the one fixed 404, a preflight request included.
    #[test]
    fn only_the_closed_list_answers() {
        let font = "/assets/font.0123456789abcdef.woff2";
        let local = host("localhost:7280");
        for path in ["/", font] {
            let got = asked(&format!("GET {path} HTTP/1.1\r\n{local}\r\n"));
            let file = SAMPLE.iter().find(|file| file.path == path).unwrap();
            assert_eq!(got, file.answer(Accepts::default(), true), "{path}");
            let headed = asked(&format!("HEAD {path} HTTP/1.1\r\n{local}\r\n"));
            assert_eq!(headed, file.answer(Accepts::default(), false), "{path}");
            for method in [
                "POST", "PUT", "DELETE", "OPTIONS", "PATCH", "TRACE", "CONNECT", "get", "Get",
                "GETS", "head",
            ] {
                let refused = asked(&format!("{method} {path} HTTP/1.1\r\n{local}\r\n"));
                assert_eq!(refused, Refusal::PATH.answer(true), "{method} {path}");
            }
        }
        for path in [
            "//",
            "/?",
            "/?build=1",
            "/#",
            "/index.html",
            "/assets",
            "/assets/",
            "/assets/font.woff2",
            "/assets/font.0123456789abcdef.woff2/",
            "/assets/font.0123456789abcdef.woff2?",
            "/assets/font.0123456789abcdef.woff2.br",
            "/assets/../",
            "/assets/%66ont.0123456789abcdef.woff2",
            "/ASSETS/font.0123456789abcdef.woff2",
            "assets/font.0123456789abcdef.woff2",
            "http://localhost:7280/",
            "*",
            "/notify/worker.js",
            "/pair",
            "/pair/status",
            "/passkey",
            "/Socket",
            "/socket/",
            "/socket/x",
            "/socketx",
            "/.well-known/security.txt",
            "/favicon.ico",
            "/robots.txt",
        ] {
            let refused = asked(&format!("GET {path} HTTP/1.1\r\n{local}\r\n"));
            assert_eq!(refused, Refusal::PATH.answer(true), "GET {path}");
            let headed = asked(&format!("HEAD {path} HTTP/1.1\r\n{local}\r\n"));
            assert_eq!(headed, Refusal::PATH.answer(false), "HEAD {path}");
        }
        assert_eq!(status("HEAD", "/socket", &local), NOT_FOUND);
        let preflight = "Origin: https://other.example\r\nAccess-Control-Request-Method: POST\r\n";
        for path in ["/", "/pair", "/socket", "*"] {
            let headers = format!("{local}{preflight}");
            assert_eq!(status("OPTIONS", path, &headers), NOT_FOUND, "{path}");
        }
        for path in [
            "/",
            "/socket",
            "/pair/",
            "/pair/x",
            "/PAIR",
            "/passkey/x",
            "/pairx",
        ] {
            let headers = format!("{local}Origin: http://localhost:7280\r\n");
            assert_eq!(status("POST", path, &headers), NOT_FOUND, "POST {path}");
        }
    }

    /// The routes that are on the list and not built yet, each with a query
    /// and without one.
    fn unbuilt() -> Vec<(&'static str, String)> {
        let mut routes = vec![("GET", "/socket".to_owned())];
        for path in POSTS {
            routes.push(("POST", path.to_owned()));
        }
        let queried: Vec<_> = routes
            .iter()
            .map(|(method, path)| (*method, format!("{path}?build=0123456789abcdef")))
            .collect();
        routes.extend(queried);
        routes
    }

    /// The four `POST` paths of the web view protocol.
    #[test]
    fn the_posts_are_the_four_pairing_requests() {
        assert_eq!(
            POSTS,
            ["/pair", "/pair/status", "/passkey/challenge", "/passkey"]
        );
        assert_eq!(unbuilt().len(), 10);
    }

    /// R6: on the socket and on every `POST`, exactly one `Origin` that names
    /// the scheme, host and port of `Host` passes. A missing one, `null`, a
    /// repeated one and any other value get the 403. The socket and the
    /// pairing requests are not built yet, so one that passes gets the 404.
    #[test]
    fn the_socket_and_every_post_need_the_matching_origin() {
        for (method, target) in unbuilt() {
            let with = |own: &str, origin: &str| {
                status(method, &target, &format!("{}{origin}", host(own)))
            };
            for (own, origin) in [
                ("localhost:7280", "Origin: http://localhost:7280\r\n"),
                ("localhost:7280", "origin: http://localhost:7280\r\n"),
                ("localhost", "Origin: http://localhost\r\n"),
                ("localhost:9", "ORIGIN: http://localhost:9\r\n"),
            ] {
                assert_eq!(with(own, origin), NOT_FOUND, "{method} {target} {origin:?}");
            }
            for origin in [
                "",
                "Origin: null\r\n",
                "Origin:\r\n",
                "Origin: https://localhost:7280\r\n",
                "Origin: ws://localhost:7280\r\n",
                "Origin: HTTP://localhost:7280\r\n",
                "Origin: http://localhost\r\n",
                "Origin: http://localhost:7281\r\n",
                "Origin: http://localhost:72800\r\n",
                "Origin: http://localhost:7280/\r\n",
                "Origin: http://localhost:7280 \tx\r\n",
                "Origin: localhost:7280\r\n",
                "Origin: //localhost:7280\r\n",
                "Origin: http://LOCALHOST:7280\r\n",
                "Origin: http://127.0.0.1:7280\r\n",
                "Origin: http://[::1]:7280\r\n",
                "Origin: http://a.localhost:7280\r\n",
                "Origin: http://localhost.example.com:7280\r\n",
                "Origin: http://example.com\r\n",
                "Origin: http://localhost:7280.example.com\r\n",
                "Origin: http://localhost:7280@example.com\r\n",
                "Origin: http://example.com@localhost:7280\r\n",
                "Origin: http://localhost:7280, http://localhost:7280\r\n",
                "Origin: http://localhost:7280\r\nOrigin: http://localhost:7280\r\n",
                "Origin: http://localhost:7280\r\norigin: http://example.com\r\n",
                "Origin: http://example.com\r\nOrigin: http://localhost:7280\r\n",
                "Referer: http://localhost:7280/\r\n",
                "X-Origin: http://localhost:7280\r\n",
            ] {
                let refused = with("localhost:7280", origin);
                assert_eq!(refused, FORBIDDEN, "{method} {target} {origin:?}");
            }
            assert_eq!(
                with("localhost", "Origin: http://localhost:80\r\n"),
                FORBIDDEN
            );
            assert_eq!(
                with("localhost:80", "Origin: http://localhost\r\n"),
                FORBIDDEN
            );
        }
    }

    /// A file of the page is served whatever `Origin` its request has: the
    /// fixed headers, not this check, keep another site from reading it.
    #[test]
    fn a_file_is_served_whatever_the_origin() {
        for origin in ["", "Origin: null\r\n", "Origin: https://other.example\r\n"] {
            let headers = format!("{}{origin}", host("localhost"));
            assert_eq!(status("GET", "/", &headers), OK, "{origin:?}");
        }
    }

    /// The checks come in the agreed order: the address, then the path, then
    /// the origin, then the body.
    #[test]
    fn the_first_check_that_fails_refuses_the_request() {
        let large = "Content-Length: 16385\r\n";
        let origin = "Origin: http://localhost\r\n";
        let other = "Origin: http://example.com\r\n";
        let local = host("localhost");
        for (method, target, headers, expected) in [
            (
                "POST",
                "/nothing",
                format!("{}{other}{large}", host("example.com")),
                WRONG_ADDRESS,
            ),
            (
                "POST",
                "/nothing",
                format!("{local}{other}{large}"),
                NOT_FOUND,
            ),
            ("POST", "/pair", format!("{local}{other}{large}"), FORBIDDEN),
            (
                "POST",
                "/pair",
                format!("{local}{origin}{large}"),
                TOO_LARGE,
            ),
            ("POST", "/pair", format!("{local}{origin}"), NOT_FOUND),
            (
                "GET",
                "/socket",
                format!("{local}{other}Content-Length: 1\r\n"),
                FORBIDDEN,
            ),
            (
                "GET",
                "/socket",
                format!("{local}{origin}Content-Length: 1\r\n"),
                TOO_LARGE,
            ),
            (
                "GET",
                "/nothing",
                format!("{local}Content-Length: 1\r\n"),
                NOT_FOUND,
            ),
            (
                "GET",
                "/",
                format!("{local}Content-Length: 1\r\n"),
                TOO_LARGE,
            ),
        ] {
            assert_eq!(
                status(method, target, &headers),
                expected,
                "{method} {target} {headers:?}"
            );
        }
    }

    /// M29: a pairing or passkey body of exactly 16 KiB passes and one byte
    /// more gets the 413. Any other request may declare no body at all. A
    /// body that is declared in a way this web monitor does not read is
    /// refused the same way.
    #[test]
    fn a_body_is_capped_at_16_kib_on_a_post_and_refused_elsewhere() {
        assert_eq!(BODY_MOST, 16 * 1024);
        let origin = "Origin: http://localhost\r\n";
        let declared = |method: &str, target: &str, body: &str| {
            status(
                method,
                target,
                &format!("{}{origin}{body}", host("localhost")),
            )
        };
        for path in POSTS {
            for passing in [
                "",
                "Content-Length: 0\r\n",
                "Content-Length: 2\r\n",
                "content-length: 16383\r\n",
                "Content-Length: 16384\r\n",
                "Content-Length: 0016384\r\n",
            ] {
                assert_eq!(
                    declared("POST", path, passing),
                    NOT_FOUND,
                    "{path} {passing:?}"
                );
            }
            for refused in [
                "Content-Length: 16385\r\n",
                "Content-Length: 1048576\r\n",
                "Content-Length: 18446744073709551615\r\n",
                "Content-Length: 18446744073709551616\r\n",
                "Content-Length: 99999999999999999999999999\r\n",
                "Content-Length:\r\n",
                "Content-Length: -1\r\n",
                "Content-Length: +2\r\n",
                "Content-Length: 2 2\r\n",
                "Content-Length: 2, 2\r\n",
                "Content-Length: 0x2\r\n",
                "Content-Length: 2.0\r\n",
                "Content-Length: two\r\n",
                "Content-Length: 2\r\nContent-Length: 2\r\n",
                "Content-Length: 2\r\ncontent-length: 3\r\n",
                "Transfer-Encoding: chunked\r\n",
                "transfer-encoding: identity\r\n",
                "Transfer-Encoding:\r\n",
                "Content-Length: 2\r\nTransfer-Encoding: chunked\r\n",
            ] {
                assert_eq!(
                    declared("POST", path, refused),
                    TOO_LARGE,
                    "{path} {refused:?}"
                );
            }
        }
        for (method, target) in [("GET", "/"), ("HEAD", "/"), ("GET", "/socket")] {
            let unbodied = if target == "/" { OK } else { NOT_FOUND };
            for passing in ["", "Content-Length: 0\r\n", "Content-Length: 000\r\n"] {
                assert_eq!(
                    declared(method, target, passing),
                    unbodied,
                    "{method} {target} {passing:?}"
                );
            }
            for refused in [
                "Content-Length: 1\r\n",
                "Content-Length: 16384\r\n",
                "Content-Length: x\r\n",
                "Content-Length: 0\r\nContent-Length: 0\r\n",
                "Transfer-Encoding: chunked\r\n",
            ] {
                assert_eq!(
                    declared(method, target, refused),
                    TOO_LARGE,
                    "{method} {target} {refused:?}"
                );
            }
        }
        assert_eq!(length(b"12\xff"), None);
    }

    /// The compressed copy a request gets is the one its `Accept-Encoding`
    /// headers accept, whatever the header's case and however many there
    /// are. A value that is not text accepts nothing.
    #[test]
    fn a_request_gets_the_copy_its_headers_accept() {
        let body = |headers: &str| {
            asked(&format!(
                "GET / HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n"
            ))
            .body
        };
        let file = &SAMPLE[0];
        let (brotli, gzip) = (file.brotli.unwrap(), file.gzip.unwrap());
        assert_eq!(body(""), file.plain);
        assert_eq!(
            body("Accept: br\r\nX-Accept-Encoding: gzip\r\n"),
            file.plain
        );
        assert_eq!(body("Accept-Encoding: gzip, deflate, br\r\n"), brotli);
        assert_eq!(body("accept-encoding: gzip\r\n"), gzip);
        assert_eq!(
            body("ACCEPT-ENCODING: gzip\r\nAccept-Encoding: br\r\n"),
            brotli
        );
        assert_eq!(
            body("Accept-Encoding: br\r\nAccept-Encoding: br;q=0\r\n"),
            file.plain
        );
        let mut headers = [httparse::EMPTY_HEADER; 4];
        let mut parsed = httparse::Request::new(&mut headers);
        let bytes = b"GET / HTTP/1.1\r\nHost: localhost\r\nAccept-Encoding: br\xff\r\n\
                      Accept-Encoding: gzip\r\n\r\n";
        parsed.parse(bytes).unwrap();
        let request = Request {
            method: "GET",
            target: "/",
            headers: parsed.headers,
        };
        assert_eq!(answer(&request, PORT, SAMPLE).body, gzip);
    }

    /// No refusal and no redirect repeats anything from its request: each is
    /// one of six fixed answers, whatever the request held.
    #[test]
    fn no_refusal_repeats_anything_from_the_request() {
        let marked = "X-Marker: zzyzx\r\nOrigin: http://zzyzx.example\r\nCookie: zzyzx=1\r\n";
        for (method, target, own) in [
            ("GET", "/zzyzx", "localhost"),
            ("GET", "/zzyzx", "zzyzx.example"),
            ("GET", "/zzyzx?zzyzx", "127.0.0.1:1"),
            ("POST", "/pair?zzyzx", "localhost"),
            ("ZZYZX", "/", "localhost"),
        ] {
            let headers = format!("{}{marked}", host(own));
            let answer = asked(&format!("{method} {target} HTTP/1.1\r\n{headers}\r\n"));
            let sent = [&answer.head[..], answer.body]
                .concat()
                .to_ascii_lowercase();
            let found = sent.windows(5).any(|window| window == b"zzyzx");
            assert!(!found, "{method} {target} at {own}");
            assert!(!answer.head.starts_with(b"HTTP/1.1 200"));
        }
    }
}
