//! #1338 (spec #1300): what every message of a web view is held to, at
//! the Web layer: the packaged web monitor and browser stand-ins, with no
//! browser. The scenarios are WMSG-02 and WMSG-04 (#1390) of the web
//! monitor acceptance documents (`docs/for-humans/behaviour/web-monitor/`).
//! Every expectation is written here from those rows and the web view
//! protocol's Versions, Framing and Requests sections.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    browser::{Request, Visitor},
    browser_pairing::Browser,
    browser_signin::{Socket, VIOLATION, opening},
};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use support::{
    Package,
    web::{pair, quiet, shown_code, terminal, unhurried},
};

/// The most bytes of one message.
const MESSAGE_MOST: usize = 65_536;

/// The request `id` to set the preference `bell`, as text.
fn ask(id: &str) -> String {
    format!(r#"{{"type":"preference_set","id":{id},"name":"bell","value":true}}"#)
}

/// `message`, a JSON object, with spaces before its end until it is
/// `bytes` long. It says what it said.
fn padded(message: &str, bytes: usize) -> String {
    let body = message.strip_suffix('}').unwrap();
    format!("{body}{}}}", " ".repeat(bytes - message.len()))
}

/// The next message of the type `kind` that `view` is told. On a test
/// build the web monitor's clock stands still, so no ping comes. Against a
/// release archive one comes every 5 seconds and is answered as a page
/// answers it.
fn next(view: &mut Socket, kind: &str) -> Value {
    loop {
        let message = view.message();
        if message["type"] == kind {
            return message;
        }
        if message["type"] == "ping" {
            view.say("{\"type\":\"pong\"}");
        }
    }
}

/// WMSG-02 (B, M21, W4, L18): a message of 65,536 bytes is accepted. One
/// byte over, an unknown type, an unknown and a missing field, a value
/// out of range, invalid JSON and a request number that does not rise
/// each close that socket with 4007, and nothing of the message takes
/// effect: the preference it asks for is not set, no web view is told of
/// one, and no file is written. A web view of another browser and one of
/// the same browser stay and are told nothing. Every message that the web
/// monitor sends is within the limit: the stand-in refuses a longer one.
#[test]
fn wmsg_02_a_violation_closes_its_socket_with_4007_and_takes_no_effect() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let (laptop, phone) = (
        pair(&package, &web, "Laptop"),
        pair(&package, &web, "Phone"),
    );
    let (mut other, mut same) = (laptop.view(), phone.view());
    for view in [&mut other, &mut same] {
        assert_eq!(next(view, "preferences")["bell"], false);
        next(view, "pairing");
    }
    let file = package
        .isolation
        .climon2_home()
        .join("web-preferences.toml");

    let whole = ask("6");
    let with = |part: &str, other: &str| {
        assert!(whole.contains(part), "{part}");
        whole.replacen(part, other, 1)
    };
    let violations = [
        ("one byte over", padded(&whole, MESSAGE_MOST + 1)),
        ("an unknown type", with("preference_set", "preference_put")),
        ("an unknown field", with("}", r#","session":null}"#)),
        ("a missing field", with(r#","value":true"#, "")),
        ("a value out of range", with("true", r#""on""#)),
        ("a number out of range", ask("-1")),
        ("invalid JSON", with("}", "")),
    ];
    for (name, violation) in &violations {
        let mut wrong = phone.view();
        next(&mut wrong, "pairing");
        wrong.say(violation);
        assert_eq!(wrong.closed().close_code(), Some(VIOLATION), "{name}");
        assert!(quiet(&mut other), "{name}");
        assert!(quiet(&mut same), "{name}");
        assert!(!file.exists(), "{name}");
    }

    // A request number that does not rise: a request that changes nothing
    // has the number 5, and the next has 5 again or 4.
    for again in ["5", "4"] {
        let mut wrong = phone.view();
        next(&mut wrong, "pairing");
        wrong.say(&ask("5").replace("true", "false"));
        let result = json!({ "type": "result", "id": 5, "error": null });
        assert_eq!(next(&mut wrong, "result"), result);
        wrong.say(&ask(again));
        assert_eq!(wrong.closed().close_code(), Some(VIOLATION), "{again}");
        assert!(quiet(&mut other), "{again}");
        assert!(quiet(&mut same), "{again}");
    }

    // The same request at the limit is taken, and does what it says.
    let most = padded(&whole, MESSAGE_MOST);
    assert_eq!(most.len(), 65_536);
    let mut right = phone.view();
    next(&mut right, "pairing");
    right.say(&most);
    let result = json!({ "type": "result", "id": 6, "error": null });
    assert_eq!(next(&mut right, "result"), result);
    for view in [&mut right, &mut other, &mut same] {
        assert_eq!(next(view, "preferences")["bell"], true);
    }
    assert!(file.exists());
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    package.assert_clean();
}

/// The build of a page from before the web monitor was upgraded.
const OLDER: &str = "0123456789abcdef";

/// The one frame a page of another build gets: a close with code 4000 and
/// nothing more.
const OUT_OF_DATE: [u8; 4] = [0x88, 0x02, 0x0f, 0xa0];

/// The page of `browser` connects one build behind. The close is the first
/// thing it is sent, so it got no challenge.
fn connects_behind(browser: &Browser) {
    let request = opening(browser.local(), OLDER);
    let mut socket = Socket::open(browser.address(), browser.local(), &request)
        .unwrap_or_else(|answer| panic!("no socket: {}", answer.escape_ascii()));
    assert_eq!(socket.closed().bytes, OUT_OF_DATE);
}

/// The page of `browser` posts `body` to `path` one build behind.
fn posts_behind(browser: &Browser, path: &str, body: &Value) {
    let body = body.to_string();
    let request = Request::new("POST", &format!("{path}?build={OLDER}"))
        .host(browser.local())
        .origin(&format!("http://{}", browser.local()))
        .header("Content-Type: application/json")
        .header(&format!("Content-Length: {}", body.len()))
        .body(body.as_bytes());
    let answer = Visitor::at(browser.address()).ask(&request);
    assert_eq!(answer.status, "409 Conflict", "{path}");
}

/// WMSG-04 (A16, W1): a page one build behind has its socket closed with
/// 4000 before any challenge, though its browser is paired, and again when
/// it connects just after its reload. Its pairing requests get 409: the
/// code is not spent and the pairing under way is as it was. The page of
/// the web monitor's own build is served all the while. A release archive
/// runs it on the system's clock.
#[test]
fn wmsg_04_a_page_one_build_behind_is_told_before_any_challenge() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    connects_behind(&phone);
    connects_behind(&phone);
    assert!(phone.sign_in().is_open_and_quiet());

    let laptop = Browser::open(web.addresses()[0]);
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    let entered = json!({ "code": code, "key": laptop.key_text(), "name": "Laptop" });
    posts_behind(&laptop, "/pair", &entered);
    assert_eq!(laptop.enter(&code, "Laptop")["result"], "waiting");
    let asked = json!({ "key": laptop.key_text() });
    posts_behind(&laptop, "/pair/status", &asked);
    assert_eq!(laptop.status(), "waiting");

    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    assert_eq!(command.wait_exit().expect("the command ends"), 125);
    package.assert_clean();
}
