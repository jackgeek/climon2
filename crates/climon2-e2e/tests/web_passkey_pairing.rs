//! #1362 (spec #1300): a browser pairs again with a passkey, and the
//! limit of 32 paired browsers, at the Web layer: the packaged web
//! monitor, the packaged `c2 web pair` and `c2 web revoke`, and browser
//! stand-ins; real programs, no browser. The scenarios are WSIGN-11 and
//! WLIM-03 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is
//! written here from those rows, from resolutions #236 (items 10 and
//! 13), #1143 (item 9) and #1134 (items 13 and 30) and from the web view
//! protocol's Pairing with a passkey, never taken from the code under
//! test: each passkey is made and used by the stand-in's own device
//! (`climon2_test_term::browser_passkey`), which writes what a browser
//! returns byte by byte.
//!
//! Two answers that must be the same answer are compared by every byte
//! the web monitor sent, status line and headers included. Time passes
//! only on the clock the test moves.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    Terminal,
    browser_pairing::{Browser, dialog_reads_keys},
    browser_passkey::{Created, Device},
    browser_signin::{PONG_MESSAGE, Socket},
    give_up,
    web::{Answer, WebMonitor, lines},
};
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{
    Package,
    library::archive,
    scripted,
    web::{
        listing, next, pair, paired, pairings, quiet, shown_code, stopped_clock, terminal,
        unhurried, unhurried_command,
    },
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

/// A device that verifies its user, and one that does not.
const VERIFYING: Device = Device {
    verifies_user: true,
};
const UNVERIFYING: Device = Device {
    verifies_user: false,
};

/// What `c2 web pair` says when 32 browsers are paired.
const FULL: &str = "climon2: error: 32 browsers are paired already, and no more can be; no \
                    browser was paired. Revoke one first: c2 web revoke <browser>";

/// A web view of `browser` that has read everything it is told first:
/// its `pairing` comes last.
fn opened(browser: &Browser) -> Socket {
    let mut view = browser.view();
    while next(&mut view)["type"] != "pairing" {}
    view
}

/// The next `browsers` message of `view` that lists `count` browsers.
/// Every message before it is a `browsers` message too: the list is told
/// again whenever a browser connects or leaves, and nothing else is due.
/// [`next`] passes these over, so they are read here as `web_list.rs`
/// reads them, a release archive's `ping` answered as a page does.
fn listed(view: &mut Socket, count: usize) -> Value {
    for _ in 0..8 {
        let message = view.message();
        if archive() && message["type"] == "ping" {
            view.say(PONG_MESSAGE);
            continue;
        }
        assert_eq!(message["type"], "browsers", "{message}");
        if message["browsers"].as_array().map(Vec::len) == Some(count) {
            return message;
        }
    }
    panic!("the list never held {count} browsers");
}

/// The `result` of `request`, which `view` sends: the next message it is
/// told.
fn answered(view: &mut Socket, request: &Value) -> Value {
    view.say(&request.to_string());
    next(view)
}

/// `browser`, which is paired, adds a passkey of a device that verifies
/// its user in a web view, under `name`, and closes the web view.
fn adds_passkey(browser: &Browser, name: &str) -> Created {
    let mut view = opened(browser);
    let begun = answered(&mut view, &json!({ "type": "passkey_begin", "id": 1 }));
    let challenge = begun["challenge"].as_str().expect("a challenge");
    let challenge = base64url(challenge);
    let made = VERIFYING.create(&challenge, &browser.origin());
    let added = answered(&mut view, &made.request(2, name));
    assert_eq!(added, json!({ "type": "result", "id": 2, "error": null }));
    made
}

fn base64url(text: &str) -> Vec<u8> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.decode(text).expect("base64url")
}

/// The name of every file under `folder`, and the content of the file
/// of passkeys: what a challenge would be kept in, were one kept.
fn kept(folder: &Path) -> (Vec<String>, Vec<u8>) {
    let entries = fs::read_dir(folder).expect("the web folder");
    let mut names: Vec<String> = entries
        .map(|entry| entry.expect("an entry").file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    let passkeys = fs::read(folder.join("passkeys.json")).expect("the file of passkeys");
    (names, passkeys)
}

/// The one answer that refuses a passkey, every byte of it: what
/// `browser` is sent when it returns a challenge that no web monitor
/// gave. It is checked here to be the 200 with the refusal the protocol
/// states, and every later refusal is compared with it whole.
fn refusal(browser: &Browser, made: &Created) -> Vec<u8> {
    let unasked = VERIFYING.uses(made, &[0; 40], &browser.origin());
    let bytes = browser.passkey_bytes(&unasked, "Tablet");
    let answer = Answer::parse(&bytes).expect("an HTTP answer");
    assert_eq!(answer.status, "HTTP/1.1 200 OK");
    assert_eq!(answer.header("Content-Type"), Some("application/json"));
    assert_eq!(answer.header("Cache-Control"), Some("no-store"));
    assert_eq!(answer.header("Connection"), Some("close"));
    assert_eq!(answer.body, b"{\"result\":\"refused\"}");
    assert_eq!(browser.passkey(&unasked, "Tablet"), "refused");
    bytes
}

/// What the web monitor's log holds once it has a record with `text`.
fn logged(web: &WebMonitor, text: &str) -> String {
    give_up::wait_for(&format!("a record with {text:?}"), || {
        Some(web.log()).filter(|log| log.contains(text))
    })
}

/// `c2 web revoke <named>`, run as a script runs it.
fn revoke(package: &Package, named: &str) {
    let revoked = scripted(package, "c2", &["web", "revoke", named]);
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
}

/// WSIGN-11 (P10, W9, M30), with WSIGN-10's "the new pairing is a new
/// paired browser" at this layer: a browser that holds no pairing asks
/// for a challenge, its listed passkey is used for it, and it is paired
/// with no code, no check number and nobody's approval. The web monitor
/// keeps nothing for the challenge: the home's files are the same after
/// it was given, and it returns on another connection. The pairing is a
/// new paired browser beside the first: in the file with its own key,
/// its name, the address and a last use, in one record and one terminal
/// line that name the passkey, in the `browsers` message a web view is
/// told then (WREV-05), and it signs in. Sending the same again
/// changes nothing. A browser whose device did not verify its user is
/// not paired.
#[test]
fn wsign_11_a_listed_passkey_pairs_a_new_browser_with_no_code() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let made = adds_passkey(&phone, "Phone's keys");
    let here = phone.origin();
    let home = package.isolation.climon2_home().join("web");

    // A browser whose key is gone: a new key, at the same address.
    let tablet = Browser::open(web.addresses()[0]);
    let before = kept(&home);
    let challenge = tablet.passkey_challenge();
    assert_eq!(challenge.len(), 40);
    assert_eq!(kept(&home), before, "nothing is kept for a challenge");
    assert_ne!(tablet.passkey_challenge(), Vec::<u8>::new());
    assert_eq!(paired(&package).len(), 1);

    // A device that did not verify its user pairs nobody.
    let unverified = UNVERIFYING.uses(&made, &challenge, &here);
    assert_eq!(tablet.passkey(&unverified, "Tablet"), "refused");
    assert_eq!(paired(&package).len(), 1);
    assert_eq!(tablet.status(), "ended", "no code's pairing is its own");

    // A web view of the first browser is told who is paired, and is
    // told again once the passkey pairs another.
    let mut watching = opened(&phone);
    assert!(quiet(&mut watching));
    let used = VERIFYING.uses(&made, &challenge, &here);
    assert_eq!(tablet.passkey(&used, "Tablet"), "paired");
    let told = listed(&mut watching, 2);
    let listed = told["browsers"].as_array().expect("the browsers");
    let ids: Vec<&Value> = listed.iter().map(|browser| &browser["id"]).collect();
    assert_eq!(
        ids,
        [&json!(phone.browser_id()), &json!(tablet.browser_id())]
    );
    assert_eq!(listed[1]["name"], "Tablet");
    assert_eq!(listed[1]["address"], here);
    assert_eq!(told["passkeys"][0]["id"], made.passkey_id());
    drop(watching);
    let all = paired(&package);
    assert_eq!(all.len(), 2, "a new paired browser, beside the first");
    let entry = &all[1];
    assert_eq!(entry["key"], tablet.key_text());
    assert_eq!(entry["name"], "Tablet");
    assert_eq!(entry["address"], here);
    assert!(entry["paired"].as_u64().is_some_and(|paired| paired > 0));
    assert_eq!(
        entry["used"], entry["paired"],
        "its pairing is its first use"
    );
    assert_eq!(all[0]["key"], phone.key_text());

    // It signs in as any paired browser, and the first one still does.
    let mut view = opened(&tablet);
    assert!(quiet(&mut view));
    drop(view);
    let mut first = opened(&phone);
    assert!(quiet(&mut first));
    drop(first);

    // Sent again, on a new connection: the same answer, and nothing
    // changes.
    let held = kept(&home);
    assert_eq!(tablet.passkey(&used, "Tablet again"), "paired");
    let unchanged = paired(&package);
    assert_eq!(unchanged[1]["name"], "Tablet");
    assert_eq!(unchanged[1]["paired"], entry["paired"]);
    assert_eq!(unchanged.len(), 2);
    assert_eq!(kept(&home), held);

    // One record and one terminal line, which name the browser and the
    // passkey that was used.
    let method = format!("the passkey \"Phone's keys\" ({})", made.passkey_id());
    let id = tablet.browser_id();
    let log = logged(&web, "method=\"the passkey");
    let records: Vec<&str> = log
        .lines()
        .filter(|line| line.contains("browser paired") && line.contains(&id))
        .collect();
    assert_eq!(records.len(), 1, "{log}");
    let record = format!("browser paired browser=\"Tablet\" id={id} address={here} method=");
    assert!(records[0].contains(&record), "{log}");
    assert!(records[0].contains(&made.passkey_id()), "{log}");
    let printed = lines(&web.stopped().stdout);
    let line = format!("paired \"Tablet\" ({id}) at {here}, with {method}");
    let said: Vec<&String> = printed
        .iter()
        .filter(|said| said.ends_with(&line))
        .collect();
    assert_eq!(said.len(), 1, "{printed:?}");
    package.isolation.assert_clean();
}

/// WSIGN-11 (W9), the two minutes as a pair on the moved clock: a
/// challenge that returns 120,000 ms after it was given pairs its
/// browser, and one that returns at 120,001 ms does not, and is refused
/// as anything else is. A release archive has no clock to move, so the
/// scenario does not run against one.
#[test]
fn wsign_11_a_challenge_is_good_for_two_minutes_and_not_a_millisecond_more() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let made = adds_passkey(&phone, "Keys");
    let here = phone.origin();
    let tablet = Browser::open(web.addresses()[0]);
    let refused = refusal(&tablet, &made);

    // Given at 0 and returned a millisecond after its two minutes.
    let late = tablet.passkey_challenge();
    web.move_clock(&clock, 120_001);
    let used = VERIFYING.uses(&made, &late, &here);
    assert_eq!(tablet.passkey_bytes(&used, "Tablet"), refused, "late");
    assert_eq!(paired(&package).len(), 1);

    // Given at 120,001 and returned at its two minutes exactly.
    let on_time = tablet.passkey_challenge();
    web.move_clock(&clock, 240_001);
    let used = VERIFYING.uses(&made, &on_time, &here);
    assert_eq!(tablet.passkey(&used, "Tablet"), "paired");
    let all = paired(&package);
    assert_eq!(all.len(), 2);
    assert_eq!(all[1]["key"], tablet.key_text());
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-11 (P10, W9, M30): a challenge pairs only the key that asked,
/// at the address it asked at, with a passkey that is still listed, and
/// until the web monitor that gave it ends. Returned for another
/// browser's key, at another address, with a passkey that was removed
/// while it was out, or after a restart, it pairs nobody, and every
/// refusal is the same answer in every byte.
#[test]
fn wsign_11_every_refusal_is_the_same_answer_and_pairs_nobody() {
    let package = Package::new();
    let public = "https://web.example.com".to_owned();
    let mut web = unhurried(&package, &listing(std::slice::from_ref(&public)));
    let door = web.addresses()[0];
    let phone = pair(&package, &web, "Phone");
    let made = adds_passkey(&phone, "Keys");
    let spare = adds_passkey(&phone, "Spare keys");
    let here = phone.origin();
    let tablet = Browser::open(door);
    let refused = refusal(&tablet, &made);
    let challenge = tablet.passkey_challenge();
    let good = VERIFYING.uses(&made, &challenge, &here);

    // Another browser's key.
    let other = Browser::open(door);
    assert_eq!(other.passkey_bytes(&good, "Other"), refused, "another key");
    // Another address: the same key, carried to a listed public
    // address, with the passkey used for either address.
    let away = tablet.carried_to_public(door, "web.example.com");
    assert_eq!(away.origin(), public);
    assert_eq!(
        away.passkey_bytes(&good, "Away"),
        refused,
        "another address"
    );
    let there = VERIFYING.uses(&made, &challenge, &public);
    assert_eq!(
        away.passkey_bytes(&there, "Away"),
        refused,
        "another address"
    );
    // A passkey of the other address, with a challenge asked there.
    let asked_there = away.passkey_challenge();
    let elsewhere = VERIFYING.uses(&made, &asked_there, &public);
    assert_eq!(away.passkey_bytes(&elsewhere, "Away"), refused);
    // No user verification, and a passkey that was never listed.
    let unverified = UNVERIFYING.uses(&made, &challenge, &here);
    assert_eq!(tablet.passkey_bytes(&unverified, "Tablet"), refused);
    let stranger = VERIFYING.create(&[0; 32], &here);
    let unlisted = VERIFYING.uses(&stranger, &challenge, &here);
    assert_eq!(tablet.passkey_bytes(&unlisted, "Tablet"), refused);

    // A passkey that is removed while its challenge is out.
    revoke(&package, &made.passkey_id());
    assert_eq!(tablet.passkey_bytes(&good, "Tablet"), refused, "removed");
    assert_eq!(paired(&package).len(), 1);

    // After a restart, with a passkey that is still listed: the same
    // home and the same port.
    let kept_good = VERIFYING.uses(&spare, &challenge, &here);
    let stopped = web.stopped();
    assert_eq!(stopped.status.code(), Some(143), "{stopped:?}");
    web = WebMonitor::start(&package.isolation, &unhurried_command(&package, &["web"]))
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    assert_eq!(web.addresses()[0], tablet.address());
    assert_eq!(
        tablet.passkey_bytes(&kept_good, "Tablet"),
        refused,
        "restarted"
    );
    assert_eq!(paired(&package).len(), 1, "nobody was paired");

    // The same passkey pairs with a challenge of the web monitor that
    // runs now: what was refused above was the challenge.
    let fresh = tablet.passkey_challenge();
    let used = VERIFYING.uses(&spare, &fresh, &here);
    assert_eq!(tablet.passkey(&used, "Tablet"), "paired");
    assert_eq!(paired(&package).len(), 2);
    web.stopped();
    package.isolation.assert_clean();
}

/// `c2 web pair` with its code shown.
fn pairing(package: &Package) -> (Terminal, String) {
    let mut command = terminal(package, &["web", "pair"]);
    let code = shown_code(&mut command);
    (command, code)
}

/// The command ends with nobody paired, and says that 32 browsers are
/// paired: [`FULL`], which is longer than the terminal is wide and so
/// continues on its next row.
fn ends_full(command: &mut Terminal) {
    command
        .wait_for_text("Revoke one first:")
        .expect("why it ended");
    assert_eq!(command.wait_exit().expect("the command ends"), 125);
    let said: String = command.screen().lines().collect();
    assert!(said.contains(FULL), "{said}");
}

/// WLIM-03 (P13, M13), the browser half: 32 browsers are paired, by a
/// code and by a passkey. A 33rd pairing is refused when it is started:
/// `c2 web pair` says to revoke one first and shows no code, a web
/// view's `pairing_start` is refused with `full`, and a passkey that
/// checked is answered `full`. Two pairings that were started with one
/// place left do not make 33: the one that is approved second is told
/// that 32 are paired. Nothing is removed to make room: the file holds
/// the same 32 throughout.
#[test]
fn wlim_03_a_33rd_browser_is_refused_when_its_pairing_is_started() {
    let package = Package::new();
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let made = adds_passkey(&phone, "Keys");
    let here = phone.origin();
    let pairs_with_passkey = |name: &str| {
        let browser = Browser::open(web.addresses()[0]);
        let used = VERIFYING.uses(&made, &browser.passkey_challenge(), &here);
        (browser.passkey(&used, name), browser)
    };
    for count in 2..=31 {
        let (result, _) = pairs_with_passkey(&format!("Browser {count}"));
        assert_eq!(result, "paired", "browser {count}");
    }
    assert_eq!(paired(&package).len(), 31);

    // One place is left, and two pairings are started for it: one with
    // a code, whose browser waits for its approval, and one with a
    // passkey, which takes the place.
    let (mut command, code) = pairing(&package);
    let waiting = Browser::open(web.addresses()[0]);
    assert_eq!(waiting.enter(&code, "Too late")["result"], "waiting");
    command.wait_for_text("[> Cancel <]").expect("the dialog");
    let (result, last) = pairs_with_passkey("Browser 32");
    assert_eq!(result, "paired");
    let all = pairings(&package);
    assert_eq!(all.len(), 32);
    dialog_reads_keys(&mut command);
    command.send("\t").expect("choose Approve");
    command
        .wait_for_text("[> Approve <]")
        .expect("Approve chosen");
    command.send("\r").expect("approve");
    ends_full(&mut command);
    assert_eq!(waiting.status(), "ended");
    assert_eq!(pairings(&package), all, "nobody was added or removed");

    // A 33rd, started on the serving machine: no code is shown.
    let mut command = terminal(&package, &["web", "pair"]);
    ends_full(&mut command);
    let screen = command.screen();
    assert!(!screen.contains("Pairing code"), "{screen}");
    // Started in a web view.
    let mut view = opened(&phone);
    let start = json!({ "type": "pairing_start", "id": 1, "address": here });
    let full = json!({ "type": "result", "id": 1, "error": { "code": "full", "text": null } });
    assert_eq!(answered(&mut view, &start), full);
    assert!(quiet(&mut view), "no pairing is shown");
    drop(view);
    // With a passkey: `full` for one that checked, and the refusal for
    // one that did not.
    let (result, _) = pairs_with_passkey("Browser 33");
    assert_eq!(result, "full");
    let stranger = Browser::open(web.addresses()[0]);
    let unverified = UNVERIFYING.uses(&made, &stranger.passkey_challenge(), &here);
    assert_eq!(stranger.passkey(&unverified, "Stranger"), "refused");
    // One of the 32 is still told that it is paired.
    let again = VERIFYING.uses(&made, &last.passkey_challenge(), &here);
    assert_eq!(last.passkey(&again, "Browser 32"), "paired");
    assert_eq!(pairings(&package), all, "the same 32, as they were");

    // Once one is revoked, a pairing starts again.
    revoke(&package, &last.browser_id());
    assert_eq!(paired(&package).len(), 31);
    let (result, _) = pairs_with_passkey("Browser 32 again");
    assert_eq!(result, "paired");
    assert_eq!(paired(&package).len(), 32);
    web.stopped();
    package.isolation.assert_clean();
}
