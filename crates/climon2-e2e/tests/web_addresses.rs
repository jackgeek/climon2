//! #1351 (spec #1300): the web monitor at public addresses, at the Web
//! layer: the packaged web monitor started by `c2 web` with addresses
//! listed in `web.addresses`, the packaged `c2 web pair` in a terminal,
//! the browser stand-in, and the transport stand-in
//! (`climon2_transport_stand_in`), a local HTTPS front. The scenarios are
//! rows of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`): WREQ-02 (the public
//! address cases), WREQ-05 and WSIGN-12.
//!
//! Every expectation is written here from those rows, the web view
//! protocol's HTTP paths page and resolution #235, never taken from the
//! code under test. A row states what is promised and what is refused.
//! Nothing here is more than a request a browser or a transport sends.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    browser::{Request, Visitor},
    browser_pairing::Browser,
    browser_signin::{Answering, NOT_PAIRED},
    web::WebMonitor,
};
use climon2_transport_stand_in::{Forwarded, Header, Headers, Transport};
use nix::sys::signal::Signal;
use support::{
    Package,
    library::archive,
    web::{listing, pair_at, paired, started, stopped_clock},
};

const OK: &str = "200 OK";
const REDIRECT: &str = "307 Temporary Redirect";
const WRONG_ADDRESS: &str = "421 Misdirected Request";
const FORBIDDEN: &str = "403 Forbidden";

/// The one line of the 421.
const NOT_SERVED_HERE: &str = "climon2: the web monitor is not served at this address. To serve \
    it here, add the address to the web.addresses setting.\n";

/// The host name each front in these tests answers for.
const NAME: &str = "web.climon2.example";

/// A web monitor that lists the public addresses `listed`. Its clock
/// stands still, so that nothing it bounds in time runs out because a
/// machine is slow. A release archive has no such clock and keeps the
/// system's; nothing here moves the clock.
fn listing_web(package: &Package, listed: &[String]) -> WebMonitor {
    if archive() {
        started(package, &listing(listed))
    } else {
        stopped_clock(package, &listing(listed)).0
    }
}

/// A web monitor that lists the public address of each of `transports`,
/// which carry to it.
fn behind(package: &Package, transports: &[&Transport]) -> WebMonitor {
    let listed: Vec<String> = transports.iter().map(|one| one.address()).collect();
    let web = listing_web(package, &listed);
    for transport in transports {
        transport.forward_to(web.addresses()[0]);
    }
    web
}

/// WREQ-02 (R4-5, A20-21), the public address cases: each listed public
/// address is served, exactly as it is listed. An unlisted name, and a
/// listed name with another port, with its port written out or in
/// another case, get the 421 and its one fixed line, which repeats
/// nothing from the request. `localhost` is served and the numeric
/// addresses are redirected to it as before. The web monitor never
/// learns an address from a request: asked again after every other
/// request, each is answered as it was.
#[test]
fn wreq_02_each_listed_public_address_is_served_and_no_other_name() {
    let package = Package::new();
    let listed = [
        "https://web.example.com".to_owned(),
        "https://tunnel.example.net:8443".to_owned(),
    ];
    let web = listing_web(&package, &listed);
    let visitor = Visitor::at(web.addresses()[0]);
    let port = web.port();
    let local = format!("localhost:{port}");
    let mut cases: Vec<(Request, &str)> = Vec::new();
    for host in [
        "web.example.com",
        "tunnel.example.net:8443",
        &local,
        "localhost",
    ] {
        cases.push((Request::new("GET", "/").host(host), OK));
        cases.push((Request::new("HEAD", "/").host(host), OK));
    }
    for host in ["127.0.0.1".to_owned(), format!("[::1]:{port}")] {
        cases.push((Request::new("GET", "/nothing").host(&host), REDIRECT));
    }
    for host in [
        "unlisted.example.org".to_owned(),
        "example.com".to_owned(),
        "x.web.example.com".to_owned(),
        "web.example.com.".to_owned(),
        "WEB.example.com".to_owned(),
        "web.example.com:443".to_owned(),
        "web.example.com:8443".to_owned(),
        format!("web.example.com:{port}"),
        "tunnel.example.net".to_owned(),
        "tunnel.example.net:443".to_owned(),
        "tunnel.example.net:8444".to_owned(),
        format!("tunnel.example.net:{port}"),
        "web.example.com, tunnel.example.net:8443".to_owned(),
    ] {
        for (method, target) in [("GET", "/"), ("HEAD", "/"), ("POST", "/pair")] {
            cases.push((Request::new(method, target).host(&host), WRONG_ADDRESS));
        }
    }
    // A listed address named twice, and beside another.
    let twice = Request::new("GET", "/").host("web.example.com");
    cases.push((twice.host("web.example.com"), WRONG_ADDRESS));
    let beside = Request::new("GET", "/").host("web.example.com");
    cases.push((beside.host(&local), WRONG_ADDRESS));
    // A page at a public address is that address over HTTPS.
    let post = |host: &str, origin: &str| {
        Request::new("POST", "/pair")
            .host(host)
            .origin(origin)
            .header("Content-Length: 0")
    };
    for (host, origin) in [
        ("web.example.com", "http://web.example.com"),
        ("web.example.com", "https://web.example.com:443"),
        ("web.example.com", "https://tunnel.example.net:8443"),
        ("web.example.com", "https://x.web.example.com"),
        ("tunnel.example.net:8443", "https://tunnel.example.net"),
        (&local, "https://web.example.com"),
        ("web.example.com", &format!("http://{local}")),
    ] {
        cases.push((post(host, origin), FORBIDDEN));
    }
    let root = format!("http://{local}/");
    for round in 0..2 {
        for (request, expected) in &cases {
            let answer = visitor.ask(request);
            assert_eq!(
                answer.status,
                *expected,
                "round {round}: {}",
                request.shown()
            );
            if *expected == WRONG_ADDRESS && request.method != "HEAD" {
                assert_eq!(answer.text(), NOT_SERVED_HERE, "{}", request.shown());
            }
            let location = (*expected == REDIRECT).then_some(root.as_str());
            assert_eq!(answer.header("Location"), location, "{}", request.shown());
        }
    }
    assert!(!NOT_SERVED_HERE.contains("example"));
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// The close a browser gets when it answers the challenge of the socket
/// it opened, rightly, with the key it holds.
fn close_code_of_sign_in(browser: &Browser) -> Option<u16> {
    let mut socket = browser.socket();
    let nonce = socket.challenge();
    socket.say(&browser.answer(&socket, &nonce, Answering::Rightly));
    socket.closed().close_code()
}

/// The status of the page, of a pairing request and of a request for
/// the socket, each as a browser at `https://<host>` sends it through
/// `door`.
fn statuses(door: std::net::SocketAddr, host: &str, build: &str) -> [String; 3] {
    let visitor = Visitor::at(door);
    let origin = format!("https://{host}");
    let page = Request::new("GET", "/").host(host);
    let pair = Request::new("POST", &format!("/pair?build={build}"))
        .host(host)
        .origin(&origin)
        .header("Content-Length: 2")
        .body(b"{}");
    let socket = climon2_test_term::browser_signin::opening_from(&origin, build);
    [page, pair, socket].map(|request| visitor.ask(&request).status)
}

/// WREQ-05 (R9): through a transport with both header options set to
/// unchanged, the web monitor works at the listed address: the page is
/// served, a browser is paired at that address and signs in there.
/// Through the default rewriting every request is refused with the 421,
/// and no rule is loosened for a transport that rewrites: one that
/// rewrites one header alone has its page's requests refused, and a
/// browser that reached the web monitor through one that rewrites both
/// and says nothing of it is paired at no public address and signs in at
/// none.
#[test]
fn wreq_05_unchanged_headers_work_and_rewritten_headers_are_refused() {
    let package = Package::new();
    let unchanged = Transport::open(NAME, Headers::UNCHANGED);
    let rewriting = Transport::open(NAME, Headers::REWRITTEN);
    let host_alone = Transport::open(
        NAME,
        Headers {
            host: Header::Rewritten,
            ..Headers::PASSED
        },
    );
    let origin_alone = Transport::open(
        NAME,
        Headers {
            origin: Header::Rewritten,
            ..Headers::PASSED
        },
    );
    let silent = Transport::open(
        NAME,
        Headers {
            forwarded_host: Forwarded::Passed,
            ..Headers::REWRITTEN
        },
    );
    let all = [&unchanged, &rewriting, &host_alone, &origin_alone, &silent];
    let web = behind(&package, &all);
    let local = format!("http://localhost:{}", web.port());

    // Unchanged: the page, a pairing at the listed address, a sign-in.
    let browser = Browser::open_public(unchanged.door(), &unchanged.host());
    assert_eq!(browser.origin(), unchanged.address());
    pair_at(&package, &browser, "Phone", &unchanged.address());
    assert!(browser.sign_in().is_open_and_quiet(), "it signs in there");
    let entries = paired(&package);
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0]["address"], unchanged.address());
    let build = browser.build();

    // The default rewriting: every request is refused, with the one line.
    let refused = [WRONG_ADDRESS; 3].map(str::to_owned);
    assert_eq!(
        statuses(rewriting.door(), &rewriting.host(), build),
        refused
    );
    let page = Request::new("GET", "/").host(&rewriting.host());
    let answer = Visitor::at(rewriting.door()).ask(&page);
    assert_eq!(answer.text(), NOT_SERVED_HERE);

    // One header rewritten alone: the page's own requests are refused.
    let page_only = [OK, FORBIDDEN, FORBIDDEN].map(str::to_owned);
    for transport in [&host_alone, &origin_alone] {
        let got = statuses(transport.door(), &transport.host(), build);
        assert_eq!(got, page_only, "{}", transport.address());
    }

    // Both rewritten, and nothing said of it: the web monitor takes the
    // browser to be at `localhost`, shows that address for approval, and
    // pairs it there and at no public address. The browser, whose page is
    // at the public address, signs in at none.
    let lost = Browser::open_public(silent.door(), &silent.host());
    pair_at(&package, &lost, "Tablet", &local);
    assert_eq!(close_code_of_sign_in(&lost), Some(NOT_PAIRED));
    let entries = paired(&package);
    let addresses: Vec<_> = entries.iter().map(|one| one["address"].clone()).collect();
    assert_eq!(addresses, [unchanged.address(), local], "{entries:?}");

    // The browser that was paired through unchanged headers still signs
    // in, and at its own address alone.
    assert!(browser.sign_in().is_open_and_quiet());
    let elsewhere = browser.carried_to_public(silent.door(), &silent.host());
    assert_eq!(close_code_of_sign_in(&elsewhere), Some(NOT_PAIRED));
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// WSIGN-12 (P12): one browser opens `localhost` and then a public
/// address, and is paired at both. They are two paired browsers with one
/// entry each, and each signs in at its own address. Neither key works
/// at the other address.
#[test]
fn wsign_12_a_browser_at_two_addresses_is_two_paired_browsers() {
    let package = Package::new();
    let transport = Transport::open(NAME, Headers::UNCHANGED);
    let web = behind(&package, &[&transport]);
    let listener = web.addresses()[0];
    let (door, host) = (transport.door(), transport.host());

    let local = Browser::open(listener);
    pair_at(&package, &local, "Laptop", &local.origin());
    let public = Browser::open_public(door, &host);
    pair_at(&package, &public, "Laptop", &transport.address());
    assert_ne!(local.public_key(), public.public_key());

    let entries = paired(&package);
    let listed: Vec<_> = entries
        .iter()
        .map(|one| (one["address"].clone(), one["key"].clone()))
        .collect();
    let expected = [&local, &public].map(|one| (one.origin().into(), one.key_text().into()));
    assert_eq!(listed, expected, "{entries:?}");

    assert!(local.sign_in().is_open_and_quiet());
    assert!(public.sign_in().is_open_and_quiet());

    // Each key at the other address: refused as any unknown key is.
    let carried = local.carried_to_public(door, &host);
    assert_eq!(close_code_of_sign_in(&carried), Some(NOT_PAIRED));
    let carried = public.carried_to_local(listener);
    assert_eq!(close_code_of_sign_in(&carried), Some(NOT_PAIRED));
    // A key signs for the address it was paired at while it is at the
    // other: refused too.
    for (carried, own) in [
        (local.carried_to_public(door, &host), &local),
        (public.carried_to_local(listener), &public),
    ] {
        let mut socket = carried.socket();
        let nonce = socket.challenge();
        let home = own.socket();
        socket.say(&own.answer(&home, &nonce, Answering::Rightly));
        assert_eq!(socket.closed().close_code(), Some(NOT_PAIRED));
    }

    // Nothing changed: two entries, and each still signs in at its own.
    assert_eq!(paired(&package), entries);
    assert!(local.sign_in().is_open_and_quiet());
    assert!(public.sign_in().is_open_and_quiet());
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}
