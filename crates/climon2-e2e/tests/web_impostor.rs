//! #1366 (spec #1300): other sites and impostors, at the Web layer: the
//! packaged web monitor, real programs, real sockets and no browser. The
//! scenarios are rows of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`): WREQ-04, WREQ-16 and
//! WSIGN-02, which are evidence for the threat model's THR-06 and THR-19.
//!
//! The other party is the impostor stand-in
//! (`climon2_test_term::impostor`). As a hostile site it says what a page
//! of another address can have the user's paired browser send. As a
//! program at the web monitor's address, while that one is stopped, it
//! keeps everything a paired browser sends it. Every expectation is
//! written here from the rows, the web view protocol and resolutions
//! #235, #236 and #1014, never taken from the code under test.
//!
//! A row states what is defended and what must be seen. Nothing here is
//! more than a browser sends when a page asks it to.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    browser::{Request, Visitor},
    browser_pairing::Browser,
    browser_signin::{self, Answering, HELLO, NOT_PAIRED, Socket},
    impostor::{Impostor, NONCE, Site},
    web::WebMonitor,
};
use nix::sys::signal::Signal;
use support::{
    Package,
    web::{
        listing, next, pair, pairings, quiet, shown_code, terminal, unhurried, unhurried_command,
    },
};

const OK: &str = "200 OK";
const REDIRECT: &str = "307 Temporary Redirect";
const WRONG_ADDRESS: &str = "421 Misdirected Request";
const NOT_FOUND: &str = "404 Not Found";
const FORBIDDEN: &str = "403 Forbidden";

/// The last of the state messages a web view is told at first.
const LAST_AT_FIRST: &str = "pairing";

/// `localhost` at the web monitor's port, as a browser names it.
fn local(web: &WebMonitor) -> String {
    format!("localhost:{}", web.port())
}

/// WREQ-04 (R8): a page of another site, shown by the user's paired
/// browser, has that browser ask the web monitor. The browser names the
/// page's own address, and the web monitor gave it nothing to add that
/// says who the user is. So the site reads no answer, opens no signed-in
/// connection and changes nothing: a pairing code that is outstanding
/// stays so, and the paired browser's web view is not disturbed.
#[test]
fn wreq_04_another_site_reads_no_answer_opens_no_connection_and_changes_nothing() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let host = local(&web);
    let browser = pair(&package, &web, "Phone");
    // Its web view, which has read everything it is told at first.
    let mut view = browser.view();
    while next(&mut view)["type"] != LAST_AT_FIRST {}
    assert!(quiet(&mut view));
    let before = pairings(&package);
    assert_eq!(before.len(), 1);

    // A pairing waits for its code, which the hostile site has learned.
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    let newcomer = Browser::open(web.addresses()[0]);
    let entered =
        serde_json::json!({ "code": code, "key": newcomer.key_text(), "name": "Site" }).to_string();
    let asked_after = serde_json::json!({ "key": browser.key_text() }).to_string();

    // Another origin, and neighbouring ones: the same host on another
    // port or scheme, a name below it and one that only begins like it,
    // and a page whose address a browser does not name.
    let port = web.port();
    let sites = [
        format!("http://127.0.0.1:{}", port + 1),
        format!("http://localhost:{}", port + 1),
        "http://localhost".to_owned(),
        format!("https://localhost:{port}"),
        format!("http://site.localhost:{port}"),
        format!("http://localhost.example.com:{port}"),
        "http://hostile.example.com".to_owned(),
        "null".to_owned(),
    ];
    for visitor in web.addresses().into_iter().map(Visitor::at) {
        for site in sites.iter().map(|origin| Site::at(origin)) {
            let origin = site.origin();
            // A file of the page is answered to anyone. The answer names
            // nobody who may read it, so a browser keeps it from a page
            // of another address, and gives the browser nothing to send
            // again by itself.
            for target in ["/", "/manifest.webmanifest"] {
                let answer = visitor.ask(&site.reads(&host, target));
                assert_eq!(answer.status, OK, "{origin} reads {target}");
                assert_eq!(
                    answer.header("Cross-Origin-Resource-Policy"),
                    Some("same-origin"),
                    "{origin} reads {target}"
                );
                for (name, _) in &answer.answer.headers {
                    let name = name.to_ascii_lowercase();
                    assert!(!name.starts_with("access-control-"), "{origin}: {name}");
                    assert!(
                        !["set-cookie", "www-authenticate"].contains(&name.as_str()),
                        "{origin}: {name}"
                    );
                }
            }
            // The socket does not open, a build stated or not.
            for build in [browser.build(), ""] {
                let refused = visitor.ask(&site.opens_socket(&host, build));
                assert_eq!(refused.status, FORBIDDEN, "{origin} opens the socket");
                assert_eq!(refused.text(), "Forbidden\n");
            }
            // A cookie or a password that the site makes up proves nothing.
            let made_up = site
                .opens_socket(&host, browser.build())
                .header(&format!("Cookie: browser={}", browser.browser_id()))
                .header(&format!("Authorization: Bearer {}", browser.key_text()));
            assert_eq!(visitor.ask(&made_up).status, FORBIDDEN, "{origin}");
            // Nothing it posts is read: not as the text a browser sends
            // without asking, and not as JSON, which a browser asks about
            // first and is told nothing of.
            for (path, body) in [("/pair", &entered), ("/pair/status", &asked_after)] {
                for kind in ["text/plain", "application/json"] {
                    let post = site.posts(&host, path, browser.build(), kind, body);
                    let refused = visitor.ask(&post);
                    assert_eq!(refused.status, FORBIDDEN, "{origin} posts {kind} to {path}");
                    assert_eq!(refused.text(), "Forbidden\n");
                }
                let first = visitor.ask(&site.asks_first(&host, path));
                assert_eq!(first.status, NOT_FOUND, "{origin} asks first for {path}");
                assert_eq!(first.text(), "Not found\n");
            }
        }
    }

    // Nothing changed. No browser was paired, and the web view was told
    // nothing and is still held.
    assert_eq!(pairings(&package), before);
    assert!(quiet(&mut view));
    // The code was neither taken nor counted against: the browser it was
    // meant for enters it, and now waits for approval.
    assert_eq!(newcomer.enter(&code, "Tablet")["result"], "waiting");
    command.wait_for_text("[> Cancel <]").expect("the dialog");
    assert_eq!(pairings(&package), before);

    drop(command);
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    package.isolation.assert_clean();
}

/// The worker that removes itself, written out by hand from the web view
/// protocol's HTTP paths page.
const REMOVER: &str = "\
// climon2: this worker is not the web monitor's own. It removes itself and
// reloads its pages.
self.addEventListener(\"install\", () => self.skipWaiting());
self.addEventListener(\"activate\", (event) => {
  event.waitUntil(
    (async () => {
      const pages = await self.clients.matchAll({ type: \"window\" });
      await self.registration.unregister();
      for (const page of pages) {
        page.navigate(page.url).catch(() => {});
      }
    })(),
  );
});
";

/// WREQ-16 (A26-30), the web monitor's part: a browser that kept a
/// worker from a program that answered here before asks for that
/// worker's script, at whatever path it had. The web monitor answers
/// with a worker that removes itself and reloads its pages: never stored,
/// and with no wider scope. Its own worker's path is the one exception,
/// and a request that is not for a worker's script is answered as ever.
#[test]
fn wreq_16_a_request_for_a_foreign_workers_script_gets_a_worker_that_removes_itself() {
    let package = Package::new();
    let public = "web.example.com";
    let web = unhurried(&package, &listing(&[format!("https://{public}")]));
    let host = local(&web);
    let marked = |method: &str, target: &str, host: &str| {
        Request::new(method, target)
            .host(host)
            .header("Service-Worker: script")
    };

    for visitor in web.addresses().into_iter().map(Visitor::at) {
        for named in [host.as_str(), public] {
            for target in [
                "/",
                "/sw.js",
                "/worker.js",
                "/worker-keeps.js",
                "/notify/other.js",
                "/notify/worker.js?v=2",
                "/deep/below/service-worker.js",
                "/socket",
                "/pair",
            ] {
                let answer = visitor.ask(&marked("GET", target, named));
                assert_eq!(answer.status, OK, "{named}{target}");
                assert_eq!(
                    answer.header("Content-Type"),
                    Some("text/javascript; charset=utf-8"),
                    "{named}{target}"
                );
                assert_eq!(answer.header("Cache-Control"), Some("no-store"));
                assert_eq!(answer.header("Service-Worker-Allowed"), None);
                assert_eq!(answer.header("Content-Encoding"), None);
                assert_eq!(answer.text(), REMOVER, "{named}{target}");
            }
            // The web monitor's own worker's path is the one exception:
            // it is answered with the notification worker, as it is
            // without the mark.
            let own = visitor.ask(&marked("GET", "/notify/worker.js", named));
            assert_eq!(own.status, OK, "{named}");
            assert_ne!(own.text(), REMOVER, "{named}");
            assert!(own.text().contains("showNotification"), "{named}");
            assert_eq!(own.header("Service-Worker-Allowed"), None);
            let plain = Request::new("GET", "/notify/worker.js").host(named);
            assert_eq!(visitor.ask(&plain), own, "{named}");
            // Where the page was loaded from is not asked of such a
            // request: a browser names none.
            let named_origin = marked("GET", "/sw.js", named).origin("http://other.example.com");
            assert_eq!(visitor.ask(&named_origin).text(), REMOVER);
        }
        // Everything else is answered as it was: a request without the
        // mark or with another method, one for another address, and one
        // with a body.
        for (request, status) in [
            (Request::new("GET", "/sw.js").host(&host), NOT_FOUND),
            (marked("HEAD", "/sw.js", &host), NOT_FOUND),
            (marked("POST", "/sw.js", &host), NOT_FOUND),
            (
                Request::new("GET", "/sw.js")
                    .host(&host)
                    .header("Service-Worker: other"),
                NOT_FOUND,
            ),
            (
                marked("GET", "/sw.js", &format!("127.0.0.1:{}", web.port())),
                REDIRECT,
            ),
            (marked("GET", "/sw.js", "other.example.com"), WRONG_ADDRESS),
            (
                marked("GET", "/sw.js", &host)
                    .header("Content-Length: 1")
                    .body(b"x"),
                "413 Content Too Large",
            ),
        ] {
            assert_eq!(visitor.ask(&request).status, status, "{}", request.shown());
        }
        let page = visitor.ask(&Request::new("GET", "/").host(&host));
        assert_eq!(
            page.header("Content-Type"),
            Some("text/html; charset=utf-8")
        );
    }

    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    package.isolation.assert_clean();
}

/// Sends `message` as the answer to a new challenge of the web monitor
/// that `browser` was paired with, and returns the close code it gets.
fn presented(browser: &Browser, message: &str) -> Option<u16> {
    let mut socket = browser.socket();
    let challenge = socket.challenge();
    assert_ne!(challenge, impostors_nonce(), "the web monitor's own");
    socket.say(message);
    socket.closed().close_code()
}

/// The 32 bytes of the challenge the impostor stand-in sends.
fn impostors_nonce() -> Vec<u8> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.decode(NONCE).expect("base64url")
}

/// WSIGN-02 (P1-2, W6), evidence for THR-06: while the web monitor is
/// stopped, the impostor stand-in answers at its address and receives
/// everything a paired browser sends there: the request for the page, a
/// good answer to the challenge it chose, the `hello`, and the pairing
/// code the user then types. Presented to the real web monitor, all of
/// it signs in to nothing and pairs nothing, and the browser is paired
/// as before.
#[test]
fn wsign_02_what_an_impostor_received_signs_in_to_nothing_and_pairs_nothing() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let host = local(&web);
    let addresses = web.addresses();
    let browser = pair(&package, &web, "Phone");
    let before = pairings(&package);
    assert_eq!(before.len(), 1);
    // A pairing code that the user was shown before the web monitor
    // stopped.
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    drop(command);

    // The impostor answers where the web monitor did, and the paired
    // browser opens its page there: it cannot tell.
    let impostor = Impostor::answer_at(&addresses).expect("the web monitor's addresses are free");
    let page = Request::new("GET", "/").host(&host);
    assert!(!Visitor::at(addresses[0]).send(&page.bytes()).is_empty());
    let mut socket = browser.socket_at_another();
    let nonce = socket.challenge();
    assert_eq!(nonce, impostors_nonce());
    let sign_in = browser.answer(&socket, &nonce, Answering::Rightly);
    socket.say(&sign_in);
    socket.say(HELLO);
    // Told that it is not paired, the page asks for a pairing code, and
    // the user types the one they have.
    assert_eq!(socket.closed().close_code(), Some(NOT_PAIRED));
    assert!(!browser.enter_bytes(&code, "Phone").is_empty());
    let received = impostor.stop();

    // The impostor holds all of it, and what it holds is good: the
    // signature is the paired browser's, of the impostor's challenge at
    // this address.
    let build = browser.build();
    let asked: Vec<String> = received.iter().map(|one| one.asked()).collect();
    assert_eq!(
        asked,
        [
            "GET /".to_owned(),
            format!("GET /socket?build={build}"),
            format!("POST /pair?build={build}"),
        ]
    );
    assert_eq!(received[1].messages, [sign_in.as_str(), HELLO]);
    let said: serde_json::Value = serde_json::from_str(&sign_in).expect("JSON");
    let signed = browser_signin::signed_bytes(&nonce, &browser.public_key(), &browser.origin());
    assert!(browser_signin::signed_by(
        &browser.public_key(),
        said["signature"].as_str().expect("a signature"),
        &signed
    ));
    let entered: serde_json::Value = serde_json::from_slice(received[2].body()).expect("JSON");
    assert_eq!(entered["code"], code.as_str());
    assert_eq!(entered["key"], browser.key_text().as_str());

    // The real web monitor answers again.
    let web = WebMonitor::start(&package.isolation, &unhurried_command(&package, &["web"]))
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    assert_eq!(web.addresses(), addresses);
    let visitor = Visitor::at(addresses[0]);

    // It signs in to nothing: each message the impostor holds, and all
    // of them in the order they came, answer no challenge of the web
    // monitor's.
    for message in &received[1].messages {
        assert_eq!(presented(&browser, message), Some(NOT_PAIRED), "{message}");
    }
    let mut socket = browser.socket();
    socket.challenge();
    for message in &received[1].messages {
        let _ = socket.send(browser_signin::TEXT, message.as_bytes());
    }
    assert_eq!(socket.closed().close_code(), Some(NOT_PAIRED));
    // The request that opened the impostor's socket is the one that
    // opens the web monitor's, byte for byte: it carries nothing to
    // present.
    let opening = browser_signin::opening_from(&browser.origin(), build);
    assert_eq!(received[1].request, opening.bytes());
    assert!(Socket::open_from(addresses[0], &browser.origin(), &opening).is_ok());

    // It pairs nothing: the pairing request as it came, byte for byte,
    // and the code under a key of the impostor's own, are both refused
    // as any wrong code is.
    let again = visitor.send(&received[2].request);
    let again = String::from_utf8(again).expect("text");
    assert!(again.starts_with("HTTP/1.1 200 OK\r\n"), "{again}");
    assert!(
        again.ends_with("\r\n\r\n{\"result\":\"refused\"}"),
        "{again}"
    );
    let own = Browser::open(addresses[0]);
    assert_eq!(
        own.enter(&code, "Phone"),
        serde_json::json!({ "result": "refused" })
    );
    assert_eq!(own.status(), "ended");
    let mut socket = own.socket();
    let challenge = socket.challenge();
    socket.say(&own.answer(&socket, &challenge, Answering::Rightly));
    assert_eq!(socket.closed().close_code(), Some(NOT_PAIRED));
    assert_eq!(pairings(&package), before);

    // The browser is paired as before, and signs in.
    assert!(browser.sign_in().is_open_and_quiet());
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    package.isolation.assert_clean();
}
