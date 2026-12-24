//! #1333 (spec #1300): a paired browser signs in on the socket, at the
//! Web layer: the packaged web monitor, the packaged `c2 web pair` in a
//! terminal, and a browser stand-in, with no browser. The scenario is
//! WSIGN-01 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`), with the ticket's own
//! bound: a connection has 10 seconds to sign in. Every expectation is
//! written here from that row and the protocol's sign-in page. The
//! stand-in opens the socket, frames its messages and composes the bytes
//! it signs with its own code (`climon2_test_term::browser_signin`).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    browser_pairing::Browser,
    browser_signin::{Answering, Frame, HELLO, Heard, NOT_PAIRED, Socket},
    web::WebMonitor,
};
use nix::sys::signal::Signal;
use support::{
    Package,
    library::archive,
    web::{c2, pair, stopped_clock, unhurried},
};

/// The one frame every refused answer gets: a close with code 4003 and
/// nothing more.
const REFUSAL: [u8; 4] = [0x88, 0x02, 0x0f, 0xa3];

/// Sends `answer` on `socket` and returns the close it gets, after which
/// the web monitor ended the connection.
fn refused(mut socket: Socket, answer: &str) -> Frame {
    socket.say(answer);
    socket.closed()
}

/// WSIGN-01 (P2, P12, W6, L28): each connection has its own challenge,
/// only a good signature of that challenge signs in, and every other
/// answer gets the same close, code 4003, which does not say what was
/// wrong. A pairing survives a restart of the web monitor. A release archive
/// runs all of it on the system's clock.
#[test]
fn wsign_01_only_a_good_signature_of_its_own_challenge_signs_in() {
    let package = Package::new();
    // A web view has 10 seconds for its `hello`, which none here says.
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let stranger = Browser::open(web.addresses()[0]);

    // Two connections of the one paired browser: two challenges.
    let mut first = browser.socket();
    let mut second = browser.socket();
    let (one, two) = (first.challenge(), second.challenge());
    assert_ne!(one, two, "each connection has its own challenge");

    let mut refusals = Vec::new();
    // A signature made for the other connection.
    let answer = browser.answer(&second, &one, Answering::Rightly);
    refusals.push(("for the other connection", refused(second, &answer)));
    // One made for another address, a damaged one and an empty one.
    for (what, answering) in [
        ("for another address", Answering::AnotherAddress),
        ("damaged", Answering::Damaged),
        ("empty", Answering::Empty),
    ] {
        let mut socket = browser.socket();
        let nonce = socket.challenge();
        let answer = browser.answer(&socket, &nonce, answering);
        refusals.push((what, refused(socket, &answer)));
    }
    // A good signature by a key that is not paired.
    let mut socket = stranger.socket();
    let nonce = socket.challenge();
    let answer = stranger.answer(&socket, &nonce, Answering::Rightly);
    refusals.push(("by an unknown key", refused(socket, &answer)));
    // A good signature by a browser that is paired at another address
    // than the one it is at.
    let mut socket = browser.socket_at("localhost:1");
    let nonce = socket.challenge();
    let answer = browser.answer(&socket, &nonce, Answering::Rightly);
    refusals.push(("paired at another address", refused(socket, &answer)));
    // A message that is no answer at all.
    let mut socket = browser.socket();
    socket.challenge();
    refusals.push(("no answer", refused(socket, "{\"type\":\"hello\"}")));

    for (what, close) in &refusals {
        assert_eq!(close.close_code(), Some(NOT_PAIRED), "{what}");
        assert_eq!(close.bytes, REFUSAL, "{what}");
    }

    // The good signature signs in, on the connection whose challenge was
    // also answered elsewhere: the web monitor holds the socket open and
    // has sent nothing since the challenge.
    let answer = browser.answer(&first, &one, Answering::Rightly);
    first.say(&answer);
    assert!(first.is_open_and_quiet(), "the paired browser signs in");
    // A browser signs in as often as it connects.
    let mut again = browser.sign_in();
    assert!(again.is_open_and_quiet());
    assert!(first.is_open_and_quiet());

    // Neither the key nor a signature is in the log.
    let log = web.log();
    let said: serde_json::Value = serde_json::from_str(&answer).expect("JSON");
    for secret in ["key", "signature"] {
        let secret = said[secret].as_str().expect("text");
        assert!(!log.contains(secret), "{log}");
    }

    // The pairing survives a restart, and nothing else does: the old
    // connections are gone, and the browser signs in again.
    web.stop(Signal::SIGTERM);
    // 4002: the web monitor stopped (WLIFE-02).
    assert_eq!(first.closed().close_code(), Some(4002));
    let web = WebMonitor::start(&package.isolation, &c2(&package, &["web"]))
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    assert!(browser.sign_in().is_open_and_quiet());
    let mut socket = stranger.socket();
    let nonce = socket.challenge();
    let unknown = stranger.answer(&socket, &nonce, Answering::Rightly);
    assert_eq!(refused(socket, &unknown).bytes, REFUSAL);
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// #1333: a connection has 10 seconds to sign in, on the test's clock.
/// An answer a millisecond before signs in. At 10 seconds the web monitor
/// has ended the connection, with no close code: being late says nothing
/// of a pairing. A connection that signed in is not ended. A release
/// archive has no clock to move, so this does not run against one.
#[test]
fn a_connection_has_10_seconds_to_sign_in_and_not_a_millisecond_less() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");

    // Accepted at 0, answered at 9,999 ms.
    let mut early = browser.socket();
    let nonce = early.challenge();
    web.move_clock(&clock, 9_999);
    early.say(&browser.answer(&early, &nonce, Answering::Rightly));
    assert!(early.is_open_and_quiet(), "a millisecond before 10 seconds");
    early.say(HELLO);
    let first = [
        "setup",
        "monitor",
        "sessions",
        "selection",
        "preferences",
        "browsers",
        "pairing",
    ];
    assert_eq!(first.map(|_| early.message()["type"].clone()), first);

    // Accepted at 9,999 ms: ended at 19,999 ms, and not at 19,998.
    let mut late = browser.socket();
    late.challenge();
    web.move_clock(&clock, 19_998);
    assert!(late.is_open_and_quiet(), "still a millisecond to go");
    web.move_clock(&clock, 19_999);
    assert_eq!(late.hear(), Heard::Ended, "at 10 seconds");

    // The connection that signed in is still there, and is pinged.
    assert_eq!(early.message()["type"], "ping");
    assert!(early.is_open_and_quiet());
    assert!(browser.sign_in().is_open_and_quiet());
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}
