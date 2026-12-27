//! #1331 (spec #1300): what the packaged web monitor answers a visitor,
//! at the Web layer: `c2 web` in a test home, real programs, real
//! sockets, no browser. The scenarios are rows of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`):
//! WREQ-02 (the `localhost` cases), WREQ-03, WREQ-08, WREQ-09 and WLIM-05.
//!
//! Every request is sent by the browser stand-in
//! (`climon2_test_term::browser`), which checks each answer with its own
//! code: the fixed headers, the exact content type, and that no header
//! is there that must never be. Every expectation is written here from
//! the rows, the web view protocol's HTTP paths page and resolutions
//! #235, #1014 and #1134, never taken from the code under test.
//!
//! A row states what is defended and what must be seen. Nothing here is
//! more than a request a browser, a proxy or a mistyped address could
//! send.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser::{Answer, Request, Visitor},
    browser_pairing,
    web::WebMonitor,
};
use std::collections::{BTreeMap, BTreeSet};
use support::{Package, web::started};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

const OK: &str = "200 OK";
const REDIRECT: &str = "307 Temporary Redirect";
const WRONG_ADDRESS: &str = "421 Misdirected Request";
const NOT_FOUND: &str = "404 Not Found";
const FORBIDDEN: &str = "403 Forbidden";
const BODY_REFUSED: &str = "413 Content Too Large";
const HEADERS_REFUSED: &str = "431 Request Header Fields Too Large";
const OTHER_BUILD: &str = "409 Conflict";
const NOT_THE_OBJECT: &str = "400 Bad Request";

/// The body of each refusal and of the redirect: one fixed line each.
fn fixed_line(status: &str) -> &'static str {
    match status {
        REDIRECT => "Redirecting to localhost\n",
        WRONG_ADDRESS => {
            "climon2: the web monitor is not served at this address. To serve it here, add the \
             address to the web.addresses setting.\n"
        }
        NOT_FOUND => "Not found\n",
        FORBIDDEN => "Forbidden\n",
        BODY_REFUSED => "Request body too large or not allowed\n",
        HEADERS_REFUSED => "Request headers too large\n",
        OTHER_BUILD => "This page is from another version of climon2. Reload it.\n",
        NOT_THE_OBJECT => "Bad request\n",
        other => panic!("{other} has no fixed line"),
    }
}

/// The four `POST` paths of the web view protocol, and the socket: where
/// a request must come from the web monitor's own page.
const POSTS: [&str; 4] = ["/pair", "/pair/status", "/passkey/challenge", "/passkey"];

/// What a request for `target` gets once it has passed the checks of its
/// address, its path, its origin and its body, when it states no build or
/// one that is not the web monitor's. The two pairing requests (#1332)
/// and the two passkey requests (#1362) say that the page is of another
/// build. The socket is built (#1333), and a request for it that is no
/// WebSocket upgrade, as every one here, is not what its path expects:
/// the 400.
fn passed(target: &str) -> &'static str {
    match target.split('?').next().unwrap_or(target) {
        "/socket" => NOT_THE_OBJECT,
        _ => OTHER_BUILD,
    }
}

/// A request and the status its answer must have.
type Case = (Request, &'static str);

/// A running web monitor and a visitor at each of its listeners.
struct Served {
    package: Package,
    web: WebMonitor,
}

impl Served {
    fn start() -> Self {
        let package = Package::new();
        let web = started(&package, "");
        Self { package, web }
    }

    fn visitors(&self) -> Vec<Visitor> {
        self.web.addresses().into_iter().map(Visitor::at).collect()
    }

    /// The build that the web monitor's page states.
    fn build(&self) -> String {
        let page = self.visitors()[0].ask(&Request::new("GET", "/").host(&self.local()));
        let build = browser_pairing::stated_build(page.text()).expect("the page states a build");
        build.to_owned()
    }

    /// `localhost` at the web monitor's port, as a browser names it.
    fn local(&self) -> String {
        format!("localhost:{}", self.web.port())
    }

    /// Sends each case from each listener's visitor and holds the answer
    /// to the case's status, and a refusal or redirect to its fixed
    /// line. Returns every answer with its request.
    fn hold(&self, cases: &[Case]) -> Vec<(Request, Answer)> {
        let mut answers = Vec::new();
        for visitor in self.visitors() {
            for (request, status) in cases {
                let answer = visitor.ask(request);
                assert_eq!(answer.status, *status, "{}", request.shown());
                if *status != OK && request.method != "HEAD" {
                    assert_eq!(answer.text(), fixed_line(status), "{}", request.shown());
                }
                answers.push((request.clone(), answer));
            }
        }
        answers
    }

    fn stop(self) {
        self.web.stopped();
        self.package.isolation.assert_clean();
    }
}

/// Every path under `/assets/` that `text` names.
fn assets_named(text: &str) -> BTreeSet<String> {
    let starts = text.match_indices("/assets/");
    starts
        .map(|(start, _)| {
            let rest = &text[start..];
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || "/.-_".contains(c)))
                .unwrap_or(rest.len());
            rest[..end].to_owned()
        })
        .collect()
}

/// The one path of the notification worker's script (web view protocol,
/// HTTP paths). Nothing of the page names it: the page's script registers
/// it when notifications are turned on.
const WORKER: &str = "/notify/worker.js";

/// The path of every file of the page, found as a browser finds them:
/// the document, the manifest, and each file those and the stylesheet
/// name; and the notification worker's script.
fn page_paths(served: &Served) -> BTreeSet<String> {
    let visitor = served.visitors()[0];
    let get = |path: &str| {
        let answer = visitor.ask(&Request::new("GET", path).host(&served.local()));
        assert_eq!(answer.status, OK, "{path}");
        String::from_utf8_lossy(&answer.answer.body).into_owned()
    };
    let manifest = "/manifest.webmanifest";
    let mut paths = assets_named(&get("/"));
    paths.extend(assets_named(&get(manifest)));
    let sheets: Vec<_> = paths
        .iter()
        .filter(|path| path.ends_with(".css"))
        .cloned()
        .collect();
    for sheet in sheets {
        paths.extend(assets_named(&get(&sheet)));
    }
    paths.extend(["/".to_owned(), manifest.to_owned(), WORKER.to_owned()]);
    assert_eq!(paths.len(), 10, "{paths:?}");
    paths
}

/// WREQ-02's requests, the `localhost` cases: `Host` is `localhost` on
/// the web monitor's port, on another port and on none; each numeric
/// loopback address; and names and forms that are neither.
fn wreq_02_cases(served: &Served) -> Vec<Case> {
    let port = served.web.port();
    let mut cases = Vec::new();
    for host in [
        served.local(),
        "localhost".to_owned(),
        "localhost:1".to_owned(),
        "localhost:65535".to_owned(),
    ] {
        cases.push((Request::new("GET", "/").host(&host), OK));
        cases.push((Request::new("HEAD", "/").host(&host), OK));
    }
    for host in [
        "127.0.0.1".to_owned(),
        format!("127.0.0.1:{port}"),
        "[::1]".to_owned(),
        format!("[::1]:{port}"),
        "127.0.0.1:1".to_owned(),
    ] {
        for target in [
            "/",
            "/nothing",
            "/manifest.webmanifest",
            "/socket?build=x",
            "/pair",
        ] {
            cases.push((Request::new("GET", target).host(&host), REDIRECT));
            cases.push((Request::new("HEAD", target).host(&host), REDIRECT));
        }
        // Only a read is redirected: nothing else is served there.
        let post = Request::new("POST", "/pair").host(&host);
        cases.push((post.origin(&format!("http://{host}")), WRONG_ADDRESS));
    }
    for host in [
        "web.example.com".to_owned(),
        format!("web.example.com:{port}"),
        "localhost.example.com".to_owned(),
        format!("other.localhost:{port}"),
        format!("LOCALHOST:{port}"),
        "localhost.".to_owned(),
        "localhost:".to_owned(),
        "localhost:0".to_owned(),
        "localhost:65536".to_owned(),
        format!("localhost:{port}:{port}"),
        format!("localhost:{port}, localhost:{port}"),
        "127.0.0.2".to_owned(),
        "0.0.0.0".to_owned(),
        "[::]".to_owned(),
        "::1".to_owned(),
        String::new(),
    ] {
        for (method, target) in [
            ("GET", "/"),
            ("HEAD", "/"),
            ("GET", "/nothing"),
            ("POST", "/pair"),
        ] {
            cases.push((Request::new(method, target).host(&host), WRONG_ADDRESS));
        }
    }
    // Missing, and repeated.
    cases.push((Request::new("GET", "/"), WRONG_ADDRESS));
    let local = served.local();
    cases.push((
        Request::new("GET", "/").host(&local).host(&local),
        WRONG_ADDRESS,
    ));
    cases.push((
        Request::new("GET", "/")
            .host(&local)
            .host("web.example.com"),
        WRONG_ADDRESS,
    ));
    cases.push((
        Request::new("GET", "/")
            .host("web.example.com")
            .host(&local),
        WRONG_ADDRESS,
    ));
    cases
}

/// WREQ-02 (R4-5, A20-21), the `localhost` cases: `localhost` on any port
/// is served. The two numeric addresses are redirected with 307 to the
/// root of `localhost` on the web monitor's own port, whatever path was
/// asked for. Anything else gets 421 and one fixed line naming climon2 and
/// `web.addresses`, which repeats nothing from the request. The web
/// monitor never learns an address from a request: asked again after
/// every other request, each address is answered as it was.
#[test]
fn wreq_02_localhost_is_served_the_numeric_addresses_redirected_and_the_rest_refused() {
    let served = Served::start();
    let root = format!("http://localhost:{}/", served.web.port());
    let cases = wreq_02_cases(&served);
    for round in 0..2 {
        for (request, answer) in served.hold(&cases) {
            let location = answer.header("Location");
            let expected = (answer.status == REDIRECT).then_some(root.as_str());
            assert_eq!(location, expected, "round {round}: {}", request.shown());
            let stored = answer.header("Cache-Control");
            assert_eq!(stored, Some("no-store"), "{}", request.shown());
        }
    }
    let line = fixed_line(WRONG_ADDRESS);
    assert!(line.contains("climon2") && line.contains("web.addresses"));
    assert_eq!(line.lines().count(), 1);
    assert!(!line.contains("example"));
    served.stop();
}

/// The headers of a request that passes every check on `target`.
fn own_page(request: Request, local: &str) -> Request {
    request.host(local).origin(&format!("http://{local}"))
}

/// The socket and each `POST`, with and without the query a page sends.
fn checked_routes() -> Vec<(&'static str, String)> {
    let mut routes = vec![
        ("GET", "/socket".to_owned()),
        ("GET", "/socket?build=0123456789abcdef".to_owned()),
    ];
    for path in POSTS {
        routes.push(("POST", path.to_owned()));
        routes.push(("POST", format!("{path}?build=0123456789abcdef")));
    }
    routes
}

/// WREQ-03's requests.
fn wreq_03_cases(served: &Served) -> Vec<Case> {
    let local = served.local();
    let port = served.web.port();
    let mut cases = Vec::new();
    for (method, target) in checked_routes() {
        let asked = || Request::new(method, &target).host(&local);
        cases.push((asked().origin(&format!("http://{local}")), passed(&target)));
        for origin in [
            format!("https://{local}"),
            format!("http://127.0.0.1:{port}"),
            format!("http://[::1]:{port}"),
            "http://localhost".to_owned(),
            format!("http://localhost:{}", port.wrapping_add(1).max(1)),
            format!("http://other.localhost:{port}"),
            format!("http://localhost.example.com:{port}"),
            "https://web.example.com".to_owned(),
            "https://other.example.com".to_owned(),
            format!("http://{local}/"),
            format!("http://{local}, http://{local}"),
            "null".to_owned(),
            String::new(),
        ] {
            cases.push((asked().origin(&origin), FORBIDDEN));
        }
        // None, and repeated.
        cases.push((asked(), FORBIDDEN));
        let twice = asked().origin(&format!("http://{local}"));
        cases.push((twice.origin(&format!("http://{local}")), FORBIDDEN));
        // Forwarded host headers that agree change nothing.
        for agreeing in [
            format!("X-Forwarded-Host: {local}"),
            format!("X-Original-Host: {local}"),
            format!("Forwarded: for=192.0.2.1;host={local};proto=http"),
        ] {
            let passing = own_page(Request::new(method, &target), &local);
            cases.push((passing.header(&agreeing), passed(&target)));
            cases.push((asked().header(&agreeing), FORBIDDEN));
        }
        // One that disagrees refuses a request that would have passed.
        for disagreeing in [
            "X-Forwarded-Host: web.example.com".to_owned(),
            "X-Forwarded-Host: localhost".to_owned(),
            "X-Original-Host: web.example.com".to_owned(),
            "Forwarded: host=web.example.com".to_owned(),
            format!("X-Forwarded-Host: {local}, web.example.com"),
        ] {
            let passing = own_page(Request::new(method, &target), &local);
            cases.push((passing.header(&disagreeing), WRONG_ADDRESS));
        }
        // None admits a request: not past the address, and not past the
        // origin.
        for forwarded in [
            format!("X-Forwarded-Host: {local}"),
            format!("X-Original-Host: {local}"),
            format!("Forwarded: host={local}"),
        ] {
            let elsewhere = Request::new(method, &target).host("web.example.com");
            let elsewhere = elsewhere.origin("https://web.example.com");
            cases.push((elsewhere.header(&forwarded), WRONG_ADDRESS));
            let foreign = asked().origin("https://web.example.com");
            cases.push((foreign.header(&forwarded), FORBIDDEN));
        }
    }
    cases
}

/// WREQ-03 (R6-7): on the socket and on each `POST`, only an `Origin`
/// that matches `Host` passes. One that differs in scheme, name or port,
/// a neighbouring name, `null`, none and a repeated one are 403, and a
/// body sent with one is not read: the refusal is the same with it. A
/// forwarded host header can refuse a request and can never admit one.
#[test]
fn wreq_03_only_a_matching_origin_passes_and_a_forwarded_host_only_refuses() {
    let served = Served::start();
    served.hold(&wreq_03_cases(&served));
    let local = served.local();
    let body = b"{\"code\":\"ABCD-EFGH\"}";
    for path in POSTS {
        let post = Request::new("POST", path).host(&local);
        let post = post
            .header(&format!("Content-Length: {}", body.len()))
            .body(body);
        let cases = [
            (post.clone().origin("https://web.example.com"), FORBIDDEN),
            (post.clone(), FORBIDDEN),
            (post.origin(&format!("http://{local}")), passed(path)),
        ];
        served.hold(&cases);
    }
    served.stop();
}

/// Methods a visitor may send, a preflight's included.
const METHODS: [&str; 10] = [
    "GET", "HEAD", "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "TRACE", "CONNECT", "get",
];

/// WREQ-08's requests: every path the web monitor serves with every
/// method, and paths and methods that are not on the list.
fn wreq_08_cases(served: &Served) -> Vec<Case> {
    let local = served.local();
    let mut cases = Vec::new();
    for path in page_paths(served) {
        for method in METHODS {
            let status = if ["GET", "HEAD"].contains(&method) {
                OK
            } else {
                NOT_FOUND
            };
            cases.push((Request::new(method, &path).host(&local), status));
            // From the page itself, too: a file answers no other method.
            cases.push((own_page(Request::new(method, &path), &local), status));
        }
        for changed in [
            format!("{path}?"),
            format!("{path}?build=1"),
            format!("{path}/"),
            format!("{path}%2f"),
            format!("/.{path}"),
            path.to_ascii_uppercase() + "x",
        ] {
            cases.push((Request::new("GET", &changed).host(&local), NOT_FOUND));
        }
    }
    for path in [
        "/index.html",
        "/assets/",
        "/assets/main.js",
        "/assets/main.js.map",
        "/notify",
        "/notify/",
        "/notify/index.html",
        "/notify/worker.js.map",
        "/notify/worker.ts",
        "/notify/other.js",
        "/worker.js",
        "/socket/",
        "/pair/code",
        "/status",
        "/sessions",
        "/browsers",
        "/version",
        "/favicon.ico",
        "/robots.txt",
        "/.well-known/security.txt",
        "*",
        "http://localhost/",
    ] {
        for method in METHODS {
            cases.push((own_page(Request::new(method, path), &local), NOT_FOUND));
        }
    }
    // The socket and the pairing requests answer one method each.
    for (method, target) in checked_routes() {
        for other in METHODS.iter().filter(|other| **other != method) {
            cases.push((own_page(Request::new(other, &target), &local), NOT_FOUND));
        }
    }
    // A cross-origin preflight request is refused as any unlisted method.
    for path in ["/", "/pair", "/socket", "/passkey", "*"] {
        let preflight = Request::new("OPTIONS", path).host(&local);
        let preflight = preflight.origin("https://other.example.com");
        let preflight = preflight.header("Access-Control-Request-Method: POST");
        let preflight = preflight.header("Access-Control-Request-Headers: content-type");
        cases.push((preflight, NOT_FOUND));
    }
    cases
}

/// WREQ-08 (R12, A18-19, A22): only the closed list answers, and
/// everything else gets one fixed 404, a cross-origin preflight request
/// included. So far the list that answers is the page's files and the
/// notification worker's script, for `GET` and `HEAD`: the socket and the
/// pairing requests are on it and not built yet. The worker's folder
/// holds no page and nothing else.
/// No refusal says anything of a session, a paired browser or the
/// machine: each is its one fixed line under headers from a closed list.
#[test]
fn wreq_08_only_the_closed_list_answers_and_everything_else_gets_the_one_404() {
    let served = Served::start();
    let answers = served.hold(&wreq_08_cases(&served));
    let found: Vec<_> = answers
        .iter()
        .filter(|(_, answer)| answer.status == OK)
        .collect();
    let listeners = served.visitors().len();
    // Each of the page's nine files and the notification worker's
    // script, by `GET` and by `HEAD`, with an `Origin` and without one.
    assert_eq!(found.len(), 10 * 2 * 2 * listeners);
    // What is not HTTP gets no answer at all.
    for visitor in served.visitors() {
        assert_eq!(visitor.send(b"\x16\x03\x01\x00\x05hello"), b"");
        assert_eq!(visitor.send(b"GET /\r\n\r\n"), b"");
    }
    served.stop();
}

/// A `GET /x` whose first line and headers are exactly `bytes` long.
fn sized(bytes: usize, local: &str) -> Request {
    let bare = Request::new("GET", "/").host(local).header("X-Fill: ");
    let fill = "a".repeat(bytes - bare.bytes().len());
    let request = Request::new("GET", "/")
        .host(local)
        .header(&format!("X-Fill: {fill}"));
    assert_eq!(request.bytes().len(), bytes);
    request
}

/// A `POST` from the page itself that declares and sends `bytes` of body.
fn posting(path: &str, bytes: usize, local: &str) -> Request {
    let post = own_page(Request::new("POST", path), local);
    post.header(&format!("Content-Length: {bytes}"))
        .body(&vec![b' '; bytes])
}

/// WLIM-05's requests at the caps.
fn wlim_05_cases(served: &Served) -> Vec<Case> {
    let local = served.local();
    let mut cases = vec![
        (sized(32 * 1024, &local), OK),
        (sized(32 * 1024 + 1, &local), HEADERS_REFUSED),
        (sized(64 * 1024, &local), HEADERS_REFUSED),
    ];
    let build = served.build();
    for path in POSTS {
        // A body within the cap is not refused for its size. A request
        // from the page of this build has its body read, all 16 KiB of
        // it, and is told that it is not the object expected.
        cases.push((posting(path, 16 * 1024, &local), passed(path)));
        let path = &format!("{path}?build={build}");
        cases.push((posting(path, 16 * 1024, &local), NOT_THE_OBJECT));
        cases.push((posting(path, 16 * 1024 + 1, &local), BODY_REFUSED));
        cases.push((posting(path, 1024 * 1024, &local), BODY_REFUSED));
        let chunked = own_page(Request::new("POST", path), &local);
        cases.push((
            chunked
                .header("Transfer-Encoding: chunked")
                .body(b"2\r\n{}\r\n0\r\n\r\n"),
            BODY_REFUSED,
        ));
        let twice = posting(path, 2, &local).header("Content-Length: 2");
        cases.push((twice, BODY_REFUSED));
    }
    // A body where none is allowed.
    for path in page_paths(served) {
        let bodied = Request::new("GET", &path).host(&local);
        cases.push((
            bodied.clone().header("Content-Length: 1").body(b"x"),
            BODY_REFUSED,
        ));
        cases.push((
            bodied.clone().header("Transfer-Encoding: chunked"),
            BODY_REFUSED,
        ));
        cases.push((bodied.header("Content-Length: 0"), OK));
    }
    let socket = own_page(Request::new("GET", "/socket"), &local);
    cases.push((socket.header("Content-Length: 1").body(b"x"), BODY_REFUSED));
    cases
}

/// WLIM-05 (M28-29): request headers of exactly 32 KiB are accepted and
/// one byte over is refused; a pairing body of 16 KiB is accepted and one
/// byte over is refused; a body where none is allowed is refused. No
/// request is refused for arriving too often: thousands of page loads in
/// a row each get the whole document.
#[test]
fn wlim_05_exactly_the_cap_is_accepted_one_over_is_refused_and_none_for_arriving_too_often() {
    let served = Served::start();
    served.hold(&wlim_05_cases(&served));
    let visitor = served.visitors()[0];
    let load = Request::new("GET", "/").host(&served.local());
    let first = visitor.ask(&load);
    assert_eq!(first.status, OK);
    assert!(
        first.text().starts_with("<!doctype html>"),
        "{}",
        first.text()
    );
    for load_number in 0..3000 {
        let answer = visitor.ask(&load);
        assert_eq!(answer, first, "page load {load_number}");
    }
    served.stop();
}

/// WREQ-09 (A7, A11-13, A23): every answer of WREQ-02, 03 and 08, errors
/// and redirects included, and those of WLIM-05, carries the exact
/// content security policy and every fixed header, with an exact content
/// type, and none carries a header that lets another site read it,
/// `Server` or `Strict-Transport-Security`. The stand-in makes those
/// checks on every answer it reads; this holds that every kind of answer
/// was among them, sent whole and a few bytes at a time. The notification
/// worker's script is among them: it is never stored, and its answer
/// grants it no wider scope than its own folder (A23), whether or not the
/// request is marked as one for a worker's script.
#[test]
fn wreq_09_every_answer_carries_the_fixed_headers_and_none_that_must_never_be_sent() {
    let served = Served::start();
    let mut cases = wreq_02_cases(&served);
    cases.extend(wreq_03_cases(&served));
    cases.extend(wreq_08_cases(&served));
    cases.extend(wlim_05_cases(&served));
    let answers = served.hold(&cases);
    let mut kinds: BTreeMap<(String, bool), BTreeSet<String>> = BTreeMap::new();
    for (request, answer) in &answers {
        let kind = answer.header("Content-Type").expect("checked").to_owned();
        let whole = request.method != "HEAD";
        kinds
            .entry((answer.status.clone(), whole))
            .or_default()
            .insert(kind);
    }
    let plain = BTreeSet::from(["text/plain; charset=utf-8".to_owned()]);
    let files: BTreeSet<_> = [
        "text/html; charset=utf-8",
        "text/javascript; charset=utf-8",
        "text/css; charset=utf-8",
        "application/manifest+json",
        "font/woff2",
        "image/png",
    ]
    .map(str::to_owned)
    .into();
    let expected: BTreeMap<_, _> = [
        (OK, true, &files),
        (OK, false, &files),
        (REDIRECT, true, &plain),
        (REDIRECT, false, &plain),
        (WRONG_ADDRESS, true, &plain),
        (WRONG_ADDRESS, false, &plain),
        (NOT_FOUND, true, &plain),
        (NOT_FOUND, false, &plain),
        (FORBIDDEN, true, &plain),
        (OTHER_BUILD, true, &plain),
        (NOT_THE_OBJECT, true, &plain),
        (BODY_REFUSED, true, &plain),
        (HEADERS_REFUSED, true, &plain),
    ]
    .into_iter()
    .map(|(status, whole, kinds)| ((status.to_owned(), whole), kinds.clone()))
    .collect();
    assert_eq!(kinds, expected);
    let unmarked = Request::new("GET", WORKER).host(&served.local());
    let marked = unmarked.clone().header("Service-Worker: script");
    let worker = served.visitors()[0].ask(&unmarked);
    assert_eq!(worker.status, OK);
    assert_eq!(worker.header("Cache-Control"), Some("no-store"));
    assert_eq!(worker.header("Service-Worker-Allowed"), None);
    assert!(
        worker
            .text()
            .starts_with("/*! climon2's notification worker"),
        "{}",
        worker.text()
    );
    assert_eq!(served.visitors()[0].ask(&marked), worker);
    assert!(answers.iter().any(|(_, answer)| *answer == worker));
    // The same answers to a slow visitor, whose request arrives a few
    // bytes at a time.
    let visitor = served.visitors()[0];
    let mut slow = BTreeSet::new();
    for (request, answer) in answers
        .iter()
        .filter(|(request, _)| request.bytes().len() < 400)
    {
        if slow.insert((answer.status.clone(), request.method.clone())) {
            assert_eq!(
                &visitor.ask_slowly(request, 3),
                answer,
                "{}",
                request.shown()
            );
        }
    }
    assert!(slow.len() >= 9, "{slow:?}");
    served.stop();
}
