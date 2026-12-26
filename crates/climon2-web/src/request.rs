//! The checks every request passes before it is answered, in the agreed
//! order (web view protocol, HTTP paths, Refusals). The first that fails
//! gives the request its one fixed refusal, and nothing after it is done:
//!
//! 1. **The address** (421). Exactly one `Host` header, naming
//!    `localhost`, alone or with a port, or exactly a public address
//!    that the `web.addresses` setting lists. A forwarded host header
//!    (`X-Forwarded-Host`, `X-Original-Host`, or a `host` in `Forwarded`)
//!    must say the same as `Host`: it can refuse a request and never admit
//!    one. A `GET` or `HEAD` whose `Host` is `127.0.0.1` or `[::1]` is
//!    redirected to the root of `localhost` on the web monitor's own port,
//!    whatever it asked for.
//! 2. **The path** (404). The method and path must be on the closed list:
//!    a file of the page, the socket, or one of the pairing requests. A
//!    request for the script of a worker that is not the web monitor's
//!    own is answered whatever its path, with a worker that removes
//!    itself ([`remover`]).
//! 3. **The origin** (403), on the socket and on every `POST`. Exactly
//!    one `Origin` header, naming the scheme, host and port the request
//!    was sent to: `http://` and what `Host` says at `localhost`,
//!    `https://` and what `Host` says at a public address.
//! 4. **The body** (413). A `POST` declares at most 16 KiB, and any other
//!    request none. A request that declares its body in a way this web
//!    monitor does not read is refused the same way.
//! 5. **The build** (409), on a `POST` that is built. Its query must be
//!    `build=` and this web monitor's own build, so a page of another
//!    version learns that it is out of date.
//!
//! Every comparison is of the bytes as sent: no name is folded to one
//! case, decoded, shortened or completed. The web monitor never learns an
//! address from a request, and a refusal repeats nothing from one.
//!
//! A `POST` that passed all of these is answered once its body has
//! arrived (`Site::post` in `site.rs`). A request for the socket that
//! passed the first four must be a WebSocket upgrade, or it gets the 400.
//! An upgrade is always accepted: a page of another build learns that it
//! is out of date from the socket's close code, which a page can read,
//! where it could not read a status ([`crate::visitors`]).
mod host;
mod opening;
mod remover;
use crate::{
    answers::{self, Answer, Refusal},
    page::{Accepts, File},
    refused::Reason,
};
pub(crate) use host::Addresses;
use host::{Host, Kind, forwarded_hosts};

/// The most bytes of a pairing or passkey request's body (resolution
/// #1134, item 29).
pub(crate) const BODY_MOST: usize = 16 * 1024;

/// The paths that answer a `POST`, each with its request.
const POSTS: [(&str, Post); 4] = [
    ("/pair", Post::Pair),
    ("/pair/status", Post::Status),
    ("/passkey/challenge", Post::Challenge),
    ("/passkey", Post::Passkey),
];

/// A `POST` that this web monitor answers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Post {
    /// `POST /pair`: a new browser enters a pairing code.
    Pair,
    /// `POST /pair/status`: it asks whether the pairing was approved.
    Status,
    /// `POST /passkey/challenge`: a new browser asks for the challenge
    /// of a pairing with a passkey.
    Challenge,
    /// `POST /passkey`: it returns the challenge with the passkey that
    /// was used for it.
    Passkey,
}

/// A `POST` that passed every check of its first line and headers, and is
/// answered once its body has arrived.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Posting {
    pub(crate) post: Post,
    /// The address the request came to, as the browser names it, such as
    /// `http://localhost:7280` or `https://web.example.com`: what its
    /// `Host` named, which its `Origin` was held to.
    pub(crate) address: String,
    /// The bytes of body it declared, [`BODY_MOST`] at most.
    pub(crate) length: usize,
}

/// A request for the socket that passed every check: a WebSocket upgrade
/// from the web monitor's own page.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Opening {
    /// The address the request came to, as the browser names it: what a
    /// browser that signs in on this socket must have been paired at.
    pub(crate) address: String,
    /// The `Sec-WebSocket-Accept` that answers the request.
    pub(crate) accept: String,
    /// Whether the page that asks states this web monitor's build.
    pub(crate) current: bool,
}

/// What a request whose first line and headers are whole comes to.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Asked {
    /// Its answer.
    Answer(Answer),
    /// The refusal of the first check it failed, and what that is counted
    /// as.
    Refused(Reason, Answer),
    /// A `POST` that waits for its body.
    Post(Posting),
    /// The socket, which opens once the upgrade is answered.
    Socket(Opening),
}

/// A request whose first line and headers are whole.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Request<'a> {
    /// The minor version of HTTP/1 it speaks.
    pub(crate) minor: u8,
    pub(crate) method: &'a str,
    /// The request's target as it was sent.
    pub(crate) target: &'a str,
    pub(crate) headers: &'a [httparse::Header<'a>],
}

/// What `request` comes to at the web monitor that is served at
/// `addresses`, serves `files` and has the build `build`.
pub(crate) fn asked(
    request: &Request<'_>,
    addresses: &Addresses,
    files: &'static [File],
    build: &str,
) -> Asked {
    let whole = request.method != "HEAD";
    match request.checked(addresses, files, build) {
        Ok(served) => served.asked(request, addresses.port(), whole),
        Err(refusal) => Asked::Refused(refusal.reason, refusal.answer(whole)),
    }
}

/// What a request that passed every check is answered with.
#[derive(Debug)]
enum Served {
    File(&'static File),
    /// The redirect to `localhost`.
    Redirect,
    /// What its body asks for.
    Post(Posting),
    /// The socket.
    Socket(Opening),
}

impl Served {
    /// What `request`, which passed every check, comes to at the web
    /// monitor on `port`: an answer, `whole` or its headers alone, or
    /// what a visitor does next.
    fn asked(self, request: &Request<'_>, port: u16, whole: bool) -> Asked {
        match self {
            Self::File(file) => Asked::Answer(file.answer(request.accepts(), whole)),
            Self::Redirect => Asked::Answer(answers::redirect(port, whole)),
            Self::Post(posting) => Asked::Post(posting),
            Self::Socket(opening) => Asked::Socket(opening),
        }
    }
}

/// An entry of the closed list.
#[derive(Clone, Copy, Debug)]
enum Route {
    File(&'static File),
    Socket,
    /// A `POST`, with the request of its path.
    Post(Post),
}

impl Route {
    /// Whether a request for it must come from the web monitor's own page.
    fn origin_checked(self) -> bool {
        match self {
            Self::File(_) => false,
            Self::Socket | Self::Post(_) => true,
        }
    }

    /// The most bytes of body a request for it may declare.
    fn body_most(self) -> usize {
        match self {
            Self::Post(_) => BODY_MOST,
            Self::File(_) | Self::Socket => 0,
        }
    }
}

/// The length `value` states: decimal digits alone.
fn length(value: &[u8]) -> Option<usize> {
    let digits = std::str::from_utf8(value).ok()?;
    let plain = digits.bytes().all(|byte| byte.is_ascii_digit());
    digits.parse().ok().filter(|_| plain)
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
    fn checked(
        &self,
        addresses: &Addresses,
        files: &'static [File],
        build: &str,
    ) -> Result<Served, &'static Refusal> {
        let host = self.address(addresses).ok_or(&Refusal::ADDRESS)?;
        if host.kind == Kind::Numeric {
            return self.redirected();
        }
        let route = self.route(files).ok_or(&Refusal::PATH)?;
        let length = self.admitted(route, host)?;
        self.served(route, host, length, build)
    }

    /// What a request for `route` that passed the checks of its origin and
    /// its body is answered with.
    fn served(
        &self,
        route: Route,
        host: Host<'_>,
        length: usize,
        build: &str,
    ) -> Result<Served, &'static Refusal> {
        match route {
            Route::File(file) => Ok(Served::File(file)),
            Route::Post(post) => self.posting(post, host, length, build),
            Route::Socket => self.opening(host, build),
        }
    }

    /// The checks of a request for `route`, sent to `host`, that come
    /// after its path: its origin, then its body. Gives the length of the
    /// body it declares.
    fn admitted(&self, route: Route, host: Host<'_>) -> Result<usize, &'static Refusal> {
        if route.origin_checked() && !self.sent_by_own_page(host) {
            return Err(&Refusal::ORIGIN);
        }
        let length = self.body().filter(|length| *length <= route.body_most());
        length.ok_or(&Refusal::BODY)
    }

    /// The `POST` of `post` to `host`, with `length` bytes of body to
    /// come, when it states this web monitor's `build` and nothing else
    /// in its query.
    fn posting(
        &self,
        post: Post,
        host: Host<'_>,
        length: usize,
        build: &str,
    ) -> Result<Served, &'static Refusal> {
        if !self.states(build) {
            return Err(&Refusal::BUILD);
        }
        Ok(Served::Post(Posting {
            post,
            address: host.address(),
            length,
        }))
    }

    /// Whether the request's query is `build=` and `build`, and nothing
    /// else.
    fn states(&self, build: &str) -> bool {
        let stated = self.target.split_once('?').map(|(_, query)| query);
        stated.and_then(|query| query.strip_prefix("build=")) == Some(build)
    }

    /// The address the request was sent to, when it is one of
    /// `addresses` and every forwarded host header says the same.
    fn address(&self, addresses: &Addresses) -> Option<Host<'a>> {
        let host = addresses.host(self.one("Host")?)?;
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

    /// What the request is for: the worker that removes itself, for a
    /// request for a foreign worker's script, whatever its path; and
    /// otherwise the entry of the closed list that its method and target
    /// name.
    fn route(&self, files: &'static [File]) -> Option<Route> {
        if self.for_foreign_worker() {
            return Some(Route::File(&remover::WORKER));
        }
        self.listed(files)
    }

    /// The entry of the closed list that the method and target name. A
    /// file's path is the whole target; the socket and a `POST` may have
    /// a query after their path.
    fn listed(&self, files: &'static [File]) -> Option<Route> {
        let path = self
            .target
            .split_once('?')
            .map_or(self.target, |(path, _)| path);
        let file = || files.iter().find(|file| file.path == self.target);
        match self.method {
            "GET" if path == "/socket" => Some(Route::Socket),
            "GET" | "HEAD" => file().map(Route::File),
            "POST" => POSTS
                .iter()
                .find(|(posted, _)| *posted == path)
                .map(|(_, post)| Route::Post(*post)),
            _ => None,
        }
    }

    /// Whether the request's one `Origin` header names the address it was
    /// sent to, `host`, as a page loaded from there names itself: over
    /// plain HTTP at `localhost`, and over HTTPS at a public address.
    fn sent_by_own_page(&self, host: Host<'_>) -> bool {
        self.one("Origin") == Some(host.address().as_bytes())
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
pub(crate) mod tests {
    // Every expectation is written from the web view protocol's HTTP
    // paths page and resolutions #235 (items 4 to 7 and 12), #1014 (items
    // 18 to 21) and #1134 (item 29).
    use super::*;
    use crate::answers::tests::parts;
    use climon2_core::config::web::Origin;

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
        File {
            path: "/notify/worker.js",
            kind: "text/javascript; charset=utf-8",
            plain: WORKER,
            brotli: None,
            gzip: None,
        },
    ];

    /// The notification worker's script in these tests.
    pub(crate) const WORKER: &[u8] = b"// the notification worker";

    /// The web monitor's own port in these tests.
    pub(crate) const PORT: u16 = 7280;

    /// The web monitor's own build in these tests.
    pub(crate) const BUILD: &str = "0123456789abcdef";

    /// What the request `text` holds comes to: its first line and headers.
    pub(crate) fn met(text: &str) -> Asked {
        let mut headers = [httparse::EMPTY_HEADER; 16];
        let mut parsed = httparse::Request::new(&mut headers);
        let status = parsed.parse(text.as_bytes()).expect("an HTTP request");
        assert!(status.is_complete(), "{text:?}");
        let request = Request {
            minor: parsed.version.unwrap(),
            method: parsed.method.unwrap(),
            target: parsed.path.unwrap(),
            headers: parsed.headers,
        };
        super::asked(&request, &served(), SAMPLE, BUILD)
    }

    /// The public addresses the web monitor of these tests lists: one on
    /// the port HTTPS means when none is named, and one on another.
    pub(crate) const LISTED: [&str; 2] =
        ["https://web.example.com", "https://tunnel.example.net:8443"];

    /// The addresses the web monitor of these tests is served at:
    /// `localhost` on [`PORT`] and each of [`LISTED`].
    pub(crate) fn served() -> Addresses {
        let listed = LISTED.map(|origin| Origin::parse(origin).expect("an origin"));
        Addresses::new(PORT, &listed)
    }

    /// The answer to the request `text` holds, which is no `POST` that
    /// waits for its body.
    pub(crate) fn asked(text: &str) -> Answer {
        match met(text) {
            Asked::Answer(answer) | Asked::Refused(_, answer) => answer,
            Asked::Post(posting) => panic!("{text:?} waits for its body: {posting:?}"),
            Asked::Socket(opening) => panic!("{text:?} opens the socket: {opening:?}"),
        }
    }

    /// The status of the answer to `method target` with the header lines
    /// `headers`, each ended by CR LF: [`POSTING`] for a `POST` that
    /// passed every check and waits for its body.
    pub(crate) fn status(method: &str, target: &str, headers: &str) -> String {
        match met(&format!("{method} {target} HTTP/1.1\r\n{headers}\r\n")) {
            Asked::Answer(answer) | Asked::Refused(_, answer) => {
                let (status, _, _) = parts(&answer);
                status.strip_prefix("HTTP/1.1 ").unwrap().to_owned()
            }
            Asked::Post(_) => POSTING.to_owned(),
            Asked::Socket(_) => OPENING.to_owned(),
        }
    }

    /// Stands for the status of a request that opens the socket.
    pub(crate) const OPENING: &str = "the socket opens";
    /// The status of a request for the socket that is no WebSocket
    /// upgrade, and of a `POST` whose body is not the object its path
    /// expects.
    const NOT_EXPECTED: &str = "400 Bad Request";
    /// Stands for the status of a `POST` that waits for its body.
    const POSTING: &str = "its body is awaited";
    const OTHER_BUILD: &str = "409 Conflict";

    pub(crate) const OK: &str = "200 OK";
    pub(crate) const REDIRECT: &str = "307 Temporary Redirect";
    pub(crate) const WRONG_ADDRESS: &str = "421 Misdirected Request";
    pub(crate) const NOT_FOUND: &str = "404 Not Found";
    pub(crate) const FORBIDDEN: &str = "403 Forbidden";
    pub(crate) const TOO_LARGE: &str = "413 Content Too Large";

    pub(crate) fn host(value: &str) -> String {
        format!("Host: {value}\r\n")
    }

    /// R12, A18 and A19: only the closed list answers. A file is served for
    /// `GET` and `HEAD` at its exact path; every other method and path gets
    /// the one fixed 404, a preflight request included.
    #[test]
    fn only_the_closed_list_answers() {
        let font = "/assets/font.0123456789abcdef.woff2";
        let local = host("localhost:7280");
        for path in ["/", font, "/notify/worker.js"] {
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
            "/notify",
            "/notify/",
            "/notify/worker.js/",
            "/notify/worker.js?",
            "/notify/worker.js.map",
            "/notify/other.js",
            "/Notify/worker.js",
            "/worker.js",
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

    /// The four `POST` paths of the web view protocol.
    const PATHS: [&str; 4] = ["/pair", "/pair/status", "/passkey/challenge", "/passkey"];

    /// What a request for `path` that passes every check of its headers
    /// comes to, with this web monitor's build in its query or with no
    /// query: a pairing or passkey request waits for its body when it
    /// states the build and gets the 409 when it does not; the socket,
    /// asked for with no upgrade, gets the 400.
    fn passed(path: &str, build: bool) -> &'static str {
        match (path, build) {
            ("/socket", _) => NOT_EXPECTED,
            (_, true) => POSTING,
            (_, false) => OTHER_BUILD,
        }
    }

    /// The socket and every `POST`, each with this web monitor's build in
    /// its query and without a query, and what one that passes comes to.
    fn listed() -> Vec<(&'static str, String, &'static str)> {
        let routes = [("GET", "/socket")]
            .into_iter()
            .chain(PATHS.map(|path| ("POST", path)));
        routes
            .flat_map(|(method, path)| {
                [
                    (method, path.to_owned(), passed(path, false)),
                    (method, format!("{path}?build={BUILD}"), passed(path, true)),
                ]
            })
            .collect()
    }

    /// The four `POST` paths of the web view protocol, each with its
    /// own request.
    #[test]
    fn the_posts_are_the_four_pairing_requests() {
        assert_eq!(POSTS.map(|(path, _)| path), PATHS);
        assert_eq!(
            POSTS.map(|(_, post)| post),
            [Post::Pair, Post::Status, Post::Challenge, Post::Passkey]
        );
        assert_eq!(listed().len(), 10);
    }

    /// W1: a pairing request states this web monitor's build, and nothing
    /// else, in its query. A missing, another, a longer or a differently
    /// written build gets the 409, after the checks of the origin and the
    /// body.
    #[test]
    fn a_pairing_request_states_this_web_monitors_build() {
        let headers = format!(
            "{}Origin: http://localhost:7280\r\n",
            host("localhost:7280")
        );
        for path in PATHS {
            let with = |query: &str| status("POST", &format!("{path}{query}"), &headers);
            assert_eq!(with("?build=0123456789abcdef"), POSTING);
            for other in [
                "",
                "?",
                "?build",
                "?build=",
                "?build=0123456789abcdee",
                "?build=0123456789abcde",
                "?build=0123456789abcdef0",
                "?build=0123456789ABCDEF",
                "?Build=0123456789abcdef",
                "?build=0123456789abcdef&x=1",
                "?x=1&build=0123456789abcdef",
                "?build=0123456789abcdef&build=0123456789abcdef",
                "?build=%30123456789abcdef",
                "??build=0123456789abcdef",
            ] {
                assert_eq!(with(other), OTHER_BUILD, "{path}{other}");
            }
            // The origin and the body are checked first.
            let target = format!("{path}?build=x");
            assert_eq!(status("POST", &target, &host("localhost:7280")), FORBIDDEN);
            let large = format!("{headers}Content-Length: 16385\r\n");
            assert_eq!(status("POST", &target, &large), TOO_LARGE);
        }
    }

    /// A pairing request that passed every check waits for its body, and
    /// carries what its answer needs: which request it is, the address it
    /// came to as its `Host` named it, and the length it declared.
    #[test]
    fn a_pairing_request_that_passed_waits_for_its_body() {
        let posting = |target: &str, own: &str, rest: &str| {
            let headers = format!("{}Origin: http://{own}\r\n{rest}", host(own));
            match met(&format!("POST {target} HTTP/1.1\r\n{headers}\r\n")) {
                Asked::Post(posting) => posting,
                other => panic!("{target} at {own}: {other:?}"),
            }
        };
        let pair = posting(
            "/pair?build=0123456789abcdef",
            "localhost:7280",
            "Content-Length: 120\r\n",
        );
        let expected = Posting {
            post: Post::Pair,
            address: "http://localhost:7280".to_owned(),
            length: 120,
        };
        assert_eq!(pair, expected);
        let status = posting("/pair/status?build=0123456789abcdef", "localhost", "");
        let expected = Posting {
            post: Post::Status,
            address: "http://localhost".to_owned(),
            length: 0,
        };
        assert_eq!(status, expected);
        let most = posting(
            "/pair?build=0123456789abcdef",
            "localhost:9",
            "Content-Length: 16384\r\n",
        );
        assert_eq!(
            (most.length, most.address.as_str()),
            (16384, "http://localhost:9")
        );
    }

    /// R6: on the socket and on every `POST`, exactly one `Origin` that names
    /// the scheme, host and port of `Host` passes. A missing one, `null`, a
    /// repeated one and any other value get the 403. One that passes goes
    /// on to what its route comes to ([`passed`]).
    #[test]
    fn the_socket_and_every_post_need_the_matching_origin() {
        for (method, target, passing) in listed() {
            let with = |own: &str, origin: &str| {
                status(method, &target, &format!("{}{origin}", host(own)))
            };
            for (own, origin) in [
                ("localhost:7280", "Origin: http://localhost:7280\r\n"),
                ("localhost:7280", "origin: http://localhost:7280\r\n"),
                ("localhost", "Origin: http://localhost\r\n"),
                ("localhost:9", "ORIGIN: http://localhost:9\r\n"),
            ] {
                assert_eq!(with(own, origin), passing, "{method} {target} {origin:?}");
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
    /// the origin, then the body, then the build.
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
            ("POST", "/pair", format!("{local}{origin}"), OTHER_BUILD),
            (
                "POST",
                "/pair?build=0123456789abcdef",
                format!("{local}{origin}"),
                POSTING,
            ),
            (
                "POST",
                "/passkey?build=0123456789abcdef",
                format!("{local}{origin}"),
                POSTING,
            ),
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

    /// D5: each refusal is counted as the check that failed, and a request
    /// that is answered or goes on is counted as nothing.
    #[test]
    fn each_refusal_is_counted_as_the_check_that_failed() {
        let origin = "Origin: http://localhost\r\n";
        let local = host("localhost");
        let counted = |method: &str, target: &str, headers: &str| match met(&format!(
            "{method} {target} HTTP/1.1\r\n{headers}\r\n"
        )) {
            Asked::Refused(reason, _) => Some(reason),
            _ => None,
        };
        let other = host("example.com");
        assert_eq!(counted("GET", "/", &other), Some(Reason::Address));
        let numeric = host("127.0.0.1");
        assert_eq!(counted("POST", "/pair", &numeric), Some(Reason::Address));
        assert_eq!(counted("GET", "/nothing", &local), Some(Reason::Path));
        assert_eq!(counted("POST", "/pair", &local), Some(Reason::Origin));
        let sized = format!("{local}Content-Length: 1\r\n");
        assert_eq!(counted("GET", "/", &sized), Some(Reason::Body));
        let own = format!("{local}{origin}");
        assert_eq!(counted("POST", "/pair", &own), Some(Reason::Build));
        let socket = "/socket?build=0123456789abcdef";
        assert_eq!(counted("GET", socket, &own), Some(Reason::Request));
        assert_eq!(counted("GET", "/", &local), None);
        assert_eq!(counted("GET", "/", &numeric), None);
        let pairing = "/pair?build=0123456789abcdef";
        assert_eq!(counted("POST", pairing, &own), None);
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
        for path in PATHS {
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
                    passed(path, false),
                    "{path} {passing:?}"
                );
                let stated = format!("{path}?build={BUILD}");
                assert_eq!(
                    declared("POST", &stated, passing),
                    passed(path, true),
                    "{stated} {passing:?}"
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
            let unbodied = if target == "/" { OK } else { NOT_EXPECTED };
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
            minor: 1,
            method: "GET",
            target: "/",
            headers: parsed.headers,
        };
        let Asked::Answer(answer) = super::asked(&request, &served(), SAMPLE, BUILD) else {
            panic!("a file is answered at once");
        };
        assert_eq!(answer.body, gzip);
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
