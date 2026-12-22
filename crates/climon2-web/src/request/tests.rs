//! The request checks' tests: each check alone, and their order.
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

/// The web monitor's own build in these tests.
const BUILD: &str = "0123456789abcdef";

/// What the request `text` holds comes to: its first line and headers.
fn met(text: &str) -> Asked {
    let mut headers = [httparse::EMPTY_HEADER; 16];
    let mut parsed = httparse::Request::new(&mut headers);
    let status = parsed.parse(text.as_bytes()).expect("an HTTP request");
    assert!(status.is_complete(), "{text:?}");
    let request = Request {
        method: parsed.method.unwrap(),
        target: parsed.path.unwrap(),
        headers: parsed.headers,
    };
    super::asked(&request, PORT, SAMPLE, BUILD)
}

/// The answer to the request `text` holds, which is no `POST` that
/// waits for its body.
fn asked(text: &str) -> Answer {
    match met(text) {
        Asked::Answer(answer) => answer,
        Asked::Post(posting) => panic!("{text:?} waits for its body: {posting:?}"),
    }
}

/// The status of the answer to `method target` with the header lines
/// `headers`, each ended by CR LF: [`POSTING`] for a `POST` that
/// passed every check and waits for its body.
fn status(method: &str, target: &str, headers: &str) -> String {
    match met(&format!("{method} {target} HTTP/1.1\r\n{headers}\r\n")) {
        Asked::Answer(answer) => {
            let (status, _, _) = parts(&answer);
            status.strip_prefix("HTTP/1.1 ").unwrap().to_owned()
        }
        Asked::Post(_) => POSTING.to_owned(),
    }
}

/// Stands for the status of a `POST` that waits for its body.
const POSTING: &str = "its body is awaited";
const OTHER_BUILD: &str = "409 Conflict";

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
    let hosts =
        |value: &'static str| -> Vec<&'static [u8]> { forwarded_hosts(value.as_bytes()).collect() };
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
            "POST", "PUT", "DELETE", "OPTIONS", "PATCH", "TRACE", "CONNECT", "get", "Get", "GETS",
            "head",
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

/// The four `POST` paths of the web view protocol.
const PATHS: [&str; 4] = ["/pair", "/pair/status", "/passkey/challenge", "/passkey"];

/// What a request for `path` that passes every check of its headers
/// comes to, with this web monitor's build in its query or with no
/// query: the two pairing requests wait for their bodies when they
/// state the build and get the 409 when they do not; the socket and
/// the passkey requests are not built yet and get the 404.
fn passed(path: &str, build: bool) -> &'static str {
    match (path, build) {
        ("/pair" | "/pair/status", true) => POSTING,
        ("/pair" | "/pair/status", false) => OTHER_BUILD,
        _ => NOT_FOUND,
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

/// The four `POST` paths of the web view protocol, of which the two
/// of pairing with a code are built.
#[test]
fn the_posts_are_the_four_pairing_requests() {
    assert_eq!(POSTS.map(|(path, _)| path), PATHS);
    assert_eq!(
        POSTS.map(|(_, post)| post),
        [Some(Post::Pair), Some(Post::Status), None, None]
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
    for path in ["/pair", "/pair/status"] {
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
            Asked::Answer(answer) => panic!("{target} at {own}: {answer:?}"),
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
        let with =
            |own: &str, origin: &str| status(method, &target, &format!("{}{origin}", host(own)));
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
            NOT_FOUND,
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
    let Asked::Answer(answer) = super::asked(&request, PORT, SAMPLE, BUILD) else {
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
