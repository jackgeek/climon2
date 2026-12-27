//! #1359 (spec #1300): a pairing that a paired browser starts, approves
//! and cancels in a web view, at the Web layer: the packaged web monitor
//! and browser stand-ins, real programs, no browser. The scenarios are
//! WSIGN-04 and WCON-01, for a pairing started in a web view, and WSIGN-08
//! of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is
//! written here from those rows, from the web view protocol's Pairing
//! another browser and from the pages of its messages, never taken from
//! the code under test: the stand-in reckons the check number from its
//! own key with its own code. Time passes only on the clock the test
//! moves.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser_pairing::Browser,
    browser_signin::{CLOSE, Heard, PONG_MESSAGE, Socket, VIOLATION},
    give_up,
    web::WebMonitor,
};
use serde_json::{Value, json};
use support::{
    Package,
    library::archive,
    web::{
        announced, listing, next, pair, pair_at, paired, quiet, stopped_clock, terminal, unhurried,
    },
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

/// The characters a pairing code is made of.
const ALPHABET: &str = "23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// What a web view is told of a pairing that ended with nobody paired.
const CANCELLED: &str = "No browser was paired: it was cancelled.";
const UNANSWERED: &str = "No browser was paired: nobody approved the browser within five minutes.";
const NONE_WAITS: &str = "No browser is waiting for approval here.";

/// The address the web monitor is served at, as a browser names it.
fn here(web: &WebMonitor) -> String {
    format!("http://localhost:{}", web.port())
}

fn none() -> Value {
    json!({ "type": "pairing", "pairing": null })
}

fn done(id: u64) -> Value {
    json!({ "type": "result", "id": id, "error": null })
}

/// A web view of `browser` that has read everything it is told first,
/// and its `pairing`, which comes last.
fn opened(browser: &Browser) -> (Socket, Value) {
    let mut view = browser.view();
    loop {
        let message = next(&mut view);
        if message["type"] == "pairing" {
            return (view, message);
        }
    }
}

/// A web view of `browser` that is shown no pairing.
fn idle(browser: &Browser) -> Socket {
    let (view, pairing) = opened(browser);
    assert_eq!(pairing, none());
    view
}

/// Starts a pairing in `view` as request `id`, and returns the code its
/// `pairing` shows: 8 characters of the alphabet, good for two minutes,
/// for the address the web monitor is served at.
fn start(view: &mut Socket, web: &WebMonitor, id: u64) -> String {
    let start = json!({ "type": "pairing_start", "id": id, "address": here(web) });
    view.say(&start.to_string());
    assert_eq!(next(view), done(id));
    let message = next(view);
    let pairing = &message["pairing"];
    let code = pairing["code"].as_str().expect("a code").to_owned();
    assert_eq!(code.len(), 8, "{code:?}");
    assert!(code.chars().all(|one| ALPHABET.contains(one)), "{code:?}");
    // The blanket check looks for it wherever the run wrote.
    climon2_test_term::blanket::web::pairing_code(&code);
    let expected = json!({ "type": "pairing", "pairing": {
        "state": "code", "address": here(web), "code": code, "expires_ms": 120_000,
    }});
    assert_eq!(message, expected);
    code
}

/// The `pairing` of a web view once `new` entered the code as `name`.
fn check(web: &WebMonitor, new: &Browser, name: &str) -> Value {
    json!({ "type": "pairing", "pairing": {
        "state": "check", "address": here(web), "check_number": new.check_number(),
        "suggested_name": name,
    }})
}

fn approve(view: &mut Socket, id: u64, name: &str) -> Value {
    let approve = json!({ "type": "pairing_approve", "id": id, "name": name });
    view.say(&approve.to_string());
    next(view)
}

fn notice(text: &str) -> Value {
    json!({ "type": "notice", "text": text })
}

/// The web view leaves, and the web monitor has let it go: it ended the
/// connection in a turn at the time its clock stands at.
fn leaves(mut view: Socket) {
    assert!(view.send(CLOSE, &1000_u16.to_be_bytes()));
    while view.hear() != Heard::Ended {}
}

/// What the web monitor's log holds once it has a record with `text`.
fn logged(web: &WebMonitor, text: &str) -> String {
    give_up::wait_for(&format!("a record with {text:?}"), || {
        Some(web.log()).filter(|log| log.contains(text))
    })
}

/// The names of the paired browsers in the home's file, in its order.
fn names(package: &Package) -> Vec<String> {
    let name = |browser: &Value| browser["name"].as_str().unwrap().to_owned();
    paired(package).iter().map(name).collect()
}

/// WSIGN-04 (P4-8, W7), for a pairing started in a web view: the code is
/// 8 characters of the alphabet. The new browser enters it in lower case
/// with a hyphen and is told whose approval it waits for. The web view
/// shows the same six-digit check number that the new browser reckons
/// from its own key, the name it gave itself and the address it used.
/// Entering the code admits nobody: only the approval does, under the
/// changed name and, the second time, under the suggested one. The new
/// browser then signs in and is told the sessions. A connection that did
/// not sign in starts nothing.
#[test]
fn wsign_04_a_paired_web_view_pairs_another_browser() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let laptop = pair(&package, &web, "Laptop");
    let mut view = idle(&laptop);

    for (id, approved, name) in [(1, "My phone", "My phone"), (3, "", "Safari, iPhone")] {
        let code = start(&mut view, &web, id);
        let phone = Browser::open(web.addresses()[0]);
        let typed = format!("{}-{}", &code[..4], &code[4..]).to_lowercase();
        let waiting = phone.enter(&typed, "Safari, iPhone");
        assert_eq!(
            waiting,
            json!({ "result": "waiting", "started_by": "Laptop" })
        );
        assert_eq!(next(&mut view), check(&web, &phone, "Safari, iPhone"));
        assert_eq!(phone.check_number().len(), 6);
        assert_eq!(phone.status(), "waiting");
        assert!(!names(&package).contains(&name.to_owned()), "not approved");

        assert_eq!(approve(&mut view, id + 1, approved), done(id + 1));
        assert_eq!(next(&mut view), none());
        // The pairing is announced (WSIGN-09).
        let paired = format!(
            "Paired \"{name}\" ({}) at {}, with a pairing code",
            phone.browser_id(),
            phone.origin()
        );
        announced(&mut view, &paired);
        assert!(quiet(&mut view));
        assert_eq!(phone.status(), "paired");
        assert_eq!(names(&package).last().map(String::as_str), Some(name));
        let (_, pairing) = opened(&phone);
        assert_eq!(
            pairing,
            none(),
            "it signs in, and has no pairing of its own"
        );
        let record = format!("browser paired browser=\"{name}\"");
        logged(&web, &record);
    }
    let log = web.log();
    let started = "pairing started address=";
    assert_eq!(log.matches(started).count(), 3, "{log}");
    assert_eq!(log.matches("by=\"Laptop\"").count(), 2, "{log}");

    // No sign-in, no pairing.
    let stranger = Browser::open(web.addresses()[0]);
    let mut socket = stranger.socket();
    socket.challenge();
    let start = json!({ "type": "pairing_start", "id": 1, "address": here(&web) });
    socket.say(&start.to_string());
    assert!(socket.closed().close_code().is_some());
    assert!(quiet(&mut view));
    assert_eq!(web.log().matches(started).count(), 3);
    assert_eq!(names(&package).len(), 3);
    web.stopped();
    package.isolation.assert_clean();
}

/// WCON-01 (stories 104 to 106), for a pairing started in a web view: it
/// is for the address the web view is at, `localhost` through a forward
/// from another local port here, which the web view shows. Its code is
/// refused as a wrong one at a public address, and pairs a browser at
/// `localhost` on the web monitor's own port. A pairing for an address
/// that is not served is refused as ever: the socket closes.
#[test]
fn wcon_01_a_web_views_code_is_good_only_at_its_own_address() {
    let package = Package::new();
    let web = unhurried(&package, &listing(&["https://one.example".to_owned()]));
    let door = web.addresses()[0];
    let laptop = Browser::open_forwarded(door, 9000);
    pair_at(&package, &laptop, "Laptop", &laptop.origin());
    let mut view = idle(&laptop);
    let start =
        |address: &str| json!({ "type": "pairing_start", "id": 1, "address": address }).to_string();
    view.say(&start(&laptop.origin()));
    assert_eq!(next(&mut view), done(1));
    let pairing = next(&mut view)["pairing"].clone();
    assert_eq!(pairing["address"], laptop.origin());
    let code = pairing["code"].as_str().expect("a code").to_owned();
    climon2_test_term::blanket::web::pairing_code(&code);

    let public = Browser::open_public(door, "one.example");
    let wrong = public.enter_bytes("", "Phone");
    assert_eq!(public.enter_bytes(&code, "Phone"), wrong);
    assert_eq!(public.status(), "ended");
    assert!(quiet(&mut view), "nobody waits for approval");
    let phone = Browser::open(door);
    assert_eq!(phone.enter(&code, "Phone")["result"], "waiting");
    assert_eq!(next(&mut view), check(&web, &phone, "Phone"));
    assert_eq!(approve(&mut view, 2, ""), done(2));
    assert_eq!(names(&package), ["Laptop", "Phone"]);
    let record = "wrong pairing code address=https://one.example\n";
    let log = logged(&web, record);
    assert_eq!(log.matches(record).count(), 2, "{log}");

    let started = log.matches("pairing started address=").count();
    for foreign in [
        "https://other.example",
        "https://localhost:9000",
        "http://127.0.0.1:9000",
    ] {
        let mut view = idle(&laptop);
        view.say(&start(foreign));
        assert_eq!(view.closed().close_code(), Some(VIOLATION), "{foreign}");
    }
    assert_eq!(
        web.log().matches("pairing started address=").count(),
        started
    );
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-04 (P4-8), for a pairing started in a web view: left unanswered,
/// it ends five minutes after the code was entered on the test's clock,
/// and not a millisecond before, though the web view was there all the
/// time. Nobody is paired, the code is refused, and both sides say that
/// the time ran out. An approval then finds nothing. A release archive
/// has no clock to move, so the scenario does not run against one.
#[test]
fn wsign_04_a_web_views_unanswered_pairing_ends_at_five_minutes() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let laptop = pair(&package, &web, "Laptop");
    let mut view = idle(&laptop);
    let code = start(&mut view, &web, 1);
    let phone = Browser::open(web.addresses()[0]);
    assert_eq!(phone.enter(&code, "Phone")["result"], "waiting");
    assert_eq!(next(&mut view), check(&web, &phone, "Phone"));

    // The web view answers each ping, every five seconds.
    for at in (5_000..300_000).step_by(5_000) {
        web.move_clock(&clock, at);
        assert_eq!(view.message(), json!({ "type": "ping" }), "at {at} ms");
        view.say(PONG_MESSAGE);
    }
    web.move_clock(&clock, 299_999);
    assert_eq!(phone.status(), "waiting");
    assert!(view.is_open_and_quiet());
    web.move_clock(&clock, 300_000);
    assert_eq!(view.message(), json!({ "type": "ping" }));
    assert_eq!(view.message(), none());
    assert_eq!(view.message(), notice(UNANSWERED));
    assert_eq!(phone.status(), "unanswered");

    let error = json!({ "code": "unavailable", "text": NONE_WAITS });
    let refused = json!({ "type": "result", "id": 2, "error": error });
    assert_eq!(approve(&mut view, 2, "Phone"), refused);
    assert_eq!(phone.enter(&code, "Phone"), json!({ "result": "refused" }));
    assert_eq!(names(&package), ["Laptop"]);
    logged(&web, "pairing ended result=\"unanswered\"");
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-08 (L31-33): a pairing started in a web view survives the loss
/// of that web view's connection. Another web view of the same paired
/// browser is shown it, with the same code, and a web view of a different
/// paired browser is shown none and can neither approve nor cancel it.
/// The code keeps its two minutes: it is taken a millisecond before they
/// are up, with no web view connected. The new browser is told whose
/// approval it waits for, the dialog returns with the check number in a
/// web view of the browser that started the pairing and in no other's,
/// and the approval there pairs. A release archive has no clock to move,
/// so the scenario does not run against one.
#[test]
fn wsign_08_a_pairing_survives_its_web_view_and_returns_in_its_browser_alone() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let (laptop, tablet) = (
        pair(&package, &web, "Laptop"),
        pair(&package, &web, "Tablet"),
    );
    let mut first = idle(&laptop);
    let code = start(&mut first, &web, 1);
    leaves(first);

    let (mut second, pairing) = opened(&laptop);
    assert_eq!(pairing["pairing"]["state"], "code");
    assert_eq!(pairing["pairing"]["code"], json!(code));
    assert_eq!(pairing["pairing"]["expires_ms"], 120_000);
    let mut other = idle(&tablet);
    let error = json!({ "code": "unavailable", "text": NONE_WAITS });
    let refused = json!({ "type": "result", "id": 1, "error": error });
    assert_eq!(approve(&mut other, 1, "Mine"), refused);
    other.say("{\"type\":\"pairing_cancel\",\"id\":2}");
    assert_eq!(next(&mut other), done(2));
    assert!(quiet(&mut other) && quiet(&mut second));
    leaves(second);
    leaves(other);

    web.move_clock(&clock, 119_999);
    let phone = Browser::open(web.addresses()[0]);
    assert_eq!(
        phone.enter(&code, "Phone"),
        json!({ "result": "waiting", "started_by": "Laptop" })
    );
    let (mut back, pairing) = opened(&laptop);
    assert_eq!(pairing, check(&web, &phone, "Phone"));
    assert_eq!(opened(&tablet).1, none());
    assert_eq!(names(&package), ["Laptop", "Tablet"]);
    assert_eq!(approve(&mut back, 1, ""), done(1));
    assert_eq!(next(&mut back), none());
    assert_eq!(phone.status(), "paired");
    assert_eq!(names(&package), ["Laptop", "Tablet", "Phone"]);
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-08 (L34): with the paired browser that started a pairing away,
/// the pairing is cancelled five minutes after its last web view left, on
/// the test's clock and not a millisecond before, though a web view of a
/// different paired browser came meanwhile. The browser that waited is
/// told that its pairing ended, nobody is paired, and the web view that
/// comes back is shown no pairing. A pairing started by `c2 web pair` is
/// unaffected: with no web view connected at all it still waits a
/// millisecond before its own five minutes are up. A release archive has
/// no clock to move, so the scenario does not run against one.
#[test]
fn wsign_08_a_pairing_is_cancelled_when_its_browser_was_away_five_minutes() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let (laptop, tablet) = (
        pair(&package, &web, "Laptop"),
        pair(&package, &web, "Tablet"),
    );
    let mut view = idle(&laptop);
    let code = start(&mut view, &web, 1);
    leaves(view);
    // A browser enters the code a second later: its own five minutes
    // would end a second after the paired browser's.
    web.move_clock(&clock, 1_000);
    let phone = Browser::open(web.addresses()[0]);
    assert_eq!(phone.enter(&code, "Phone")["result"], "waiting");
    web.move_clock(&clock, 299_000);
    let other = idle(&tablet);
    web.move_clock(&clock, 299_999);
    assert_eq!(phone.status(), "waiting");
    let log = web.log();
    assert!(!log.contains("pairing ended"), "{log}");
    web.move_clock(&clock, 300_000);
    assert_eq!(phone.status(), "ended");
    logged(&web, "pairing ended result=\"cancelled\"");
    drop(other);
    assert_eq!(opened(&laptop).1, none());
    assert_eq!(names(&package), ["Laptop", "Tablet"]);
    assert_eq!(phone.enter(&code, "Phone"), json!({ "result": "refused" }));

    // The command's pairing, with no web view connected for as long.
    let mut command = terminal(&package, &["web", "pair"]);
    let code = support::web::shown_code(&mut command);
    assert_eq!(
        phone.enter(&code, "Phone"),
        json!({ "result": "waiting", "started_by": null })
    );
    command.wait_for_text("[> Cancel <]").unwrap();
    web.move_clock(&clock, 599_999);
    assert_eq!(phone.status(), "waiting");
    assert!(command.screen().contains("[> Cancel <]"));
    command.send([3]).unwrap();
    command.wait_exit().unwrap();
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-08 (L31): a web view cancels the pairing of its own paired
/// browser, and every web view of that browser is told, the one that
/// asked too. The code is then refused, and a request that the protocol
/// does not allow closes its socket and starts nothing.
#[test]
fn wsign_08_a_web_view_cancels_its_browsers_pairing_and_each_of_its_web_views_is_told() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let laptop = pair(&package, &web, "Laptop");
    let (mut first, mut second) = (idle(&laptop), idle(&laptop));
    let code = start(&mut first, &web, 4);
    assert_eq!(next(&mut second)["pairing"]["code"], json!(code));
    second.say("{\"type\":\"pairing_cancel\",\"id\":0}");
    assert_eq!(next(&mut second), done(0));
    for view in [&mut first, &mut second] {
        assert_eq!(next(view), none());
        assert_eq!(next(view), notice(CANCELLED));
        assert!(quiet(view));
    }
    let phone = Browser::open(web.addresses()[0]);
    assert_eq!(phone.enter(&code, "Phone"), json!({ "result": "refused" }));

    // Another address than the web monitor is served at.
    let elsewhere = json!({
        "type": "pairing_start", "id": 5, "address": "https://buildbox.example.net",
    });
    first.say(&elsewhere.to_string());
    assert_eq!(first.closed().close_code(), Some(VIOLATION));
    assert!(quiet(&mut second));
    let log = web.log();
    assert_eq!(log.matches("pairing started address=").count(), 2, "{log}");
    assert_eq!(names(&package), ["Laptop"]);
    web.stopped();
    package.isolation.assert_clean();
}
