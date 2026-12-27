//! #1409 (spec #1300): the links dialog of a web view, at the Web layer:
//! the packaged web monitor, a packaged relay with a real session, and
//! browser stand-ins, with no browser. The scenarios are WLINK-03 and
//! WLINK-04 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`), which are evidence for
//! THR-04 of the threat model. Every expectation is written here from those
//! rows, from resolution #1135 ("The links dialog", "Pairing runs" and
//! "Records") and from the web view protocol's pages of `relays` and of the
//! five relay requests, never taken from the code under test.
//!
//! No test waits on a clock: a pairing is held open by an address of the
//! test's own, which answers nothing until the test lets go of it. What a
//! page draws of all this is the Page layer's
//! (`browser/tests/links-dialog.spec.ts`).

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{give_up, web::WebMonitor};
use serde_json::{Value, json};
use std::net::TcpListener;
use support::{
    Package,
    pair::RelayHome,
    remote::{finish, linked},
    view::Page,
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The size of the pages.
const SIZE: (u16, u16) = (120, 40);

const UNDER_WAY: &str = "a pairing is already under way";
const FORGOTTEN: &str = "this relay is no longer remembered";

/// Asks of `page` the request `id` of `kind` with `fields`, and gives its
/// one `result`, whole.
fn asks(page: &mut Page, id: u64, kind: &str, fields: Value) -> Value {
    sends(page, id, kind, fields);
    page.whole_result(id)
}

/// Sends the request `id` of `kind` with `fields` from `page`, and reads
/// nothing.
fn sends(page: &mut Page, id: u64, kind: &str, mut fields: Value) {
    fields["type"] = json!(kind);
    fields["id"] = json!(id);
    page.view.say(&fields.to_string());
}

/// The request to pair with a new relay at `address` with `pin`.
fn new(address: &str, pin: &str) -> Value {
    json!({ "relay": null, "address": address, "pin": pin })
}

/// What refuses a request with `code` and `text`.
fn refused(id: u64, code: &str, text: &str) -> Value {
    json!({ "type": "result", "id": id, "error": { "code": code, "text": text } })
}

/// Reads until `page` is told of exactly `count` relays, and gives the rows.
fn rows(page: &mut Page, count: usize) -> Vec<Value> {
    let relays = |page: &Page| page.relays["rows"].as_array().cloned().unwrap_or_default();
    page.until("the relays", |page| {
        page.relays["type"] == "relays" && relays(page).len() == count
    });
    relays(page)
}

/// Reads until the one relay that `page` is told of has `value` as its
/// `field`, and gives its row.
fn row(page: &mut Page, field: &str, value: &Value) -> Value {
    page.until("the relay's row", |page| {
        let rows = page.relays["rows"].as_array();
        rows.is_some_and(|rows| rows.len() == 1 && &rows[0][field] == value)
    });
    page.relays["rows"][0].clone()
}

/// The web monitor's log once it has a record with `text`.
fn logged(web: &WebMonitor, text: &str) -> String {
    give_up::wait_for(&format!("a record with {text:?}"), || {
        Some(web.log()).filter(|log| log.contains(text))
    })
}

/// A PIN that is not `pin`.
fn other(pin: &str) -> String {
    let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
    let first = digits.chars().next().unwrap();
    let turned = if first == '9' { '0' } else { '9' };
    format!("{turned}{}", &digits[1..])
}

/// WLINK-03 (RL, D3, D14) at the Web layer. A web view pairs the web
/// monitor with a relay by its address and PIN: what cannot be a pairing
/// is refused before anything is begun, a wrong PIN pairs with nothing,
/// and the right one answers with the relay, its suggested name and its
/// fingerprint. Every web view is told of the new relay and its session,
/// with no toast. The pairing is one record with the browser ID and one
/// line on the terminal, and no record or line holds a PIN.
#[test]
fn wlink_03_a_web_view_pairs_with_a_relay_and_no_record_holds_the_pin() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let hub = Package::new();
    let mut relay = RelayHome::start();
    let web = unhurried(&hub, "");
    let browser = pair(&hub, &web, "Phone");
    let mut first = Page::open(&browser, SIZE.0, SIZE.1);
    let mut second = Page::open(&browser, SIZE.0, SIZE.1);
    assert_eq!(rows(&mut first, 0), Vec::<Value>::new());
    assert_eq!(rows(&mut second, 0), Vec::<Value>::new());
    let address = relay.listen().to_string();

    let invalid = [
        (
            json!({ "relay": null, "address": null, "pin": "12345678" }),
            "type the address that reaches the relay",
        ),
        (
            new("  ", "12345678"),
            "type the address that reaches the relay",
        ),
        (
            new(&address, "1234567"),
            "a PIN is 8 digits; hyphens and spaces are ignored",
        ),
        (
            new(&address, "1234567x"),
            "a PIN is 8 digits; hyphens and spaces are ignored",
        ),
    ];
    for (id, (request, why)) in (1..).zip(invalid) {
        assert_eq!(
            asks(&mut first, id, "relay_pair", request),
            refused(id, "invalid", why)
        );
    }
    let unknown = json!({ "relay": "ab".repeat(32), "address": null, "pin": "12345678" });
    assert_eq!(
        asks(&mut first, 5, "relay_pair", unknown),
        refused(5, "gone", FORGOTTEN)
    );

    // A wrong PIN pairs with nothing, and says why in the library's words.
    let pin = relay.mint();
    let wrong = other(&pin);
    let failed = asks(&mut first, 6, "relay_pair", new(&address, &wrong));
    assert_eq!(failed["error"]["code"], "unavailable", "{failed}");
    assert!(failed["error"]["text"].is_string(), "{failed}");
    assert_eq!(failed.as_object().unwrap().len(), 3, "{failed}");
    assert_eq!(rows(&mut first, 0), Vec::<Value>::new());

    // The right one, typed with a hyphen and a space.
    let pin = relay.mint();
    let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
    let typed = format!("{}-{} ", &digits[..4], &digits[4..]);
    let paired = asks(&mut first, 7, "relay_pair", new(&address, &typed));
    assert_eq!(paired["error"], Value::Null, "{paired}");
    assert_eq!(paired["known"], false);
    let key = paired["relay"].as_str().unwrap().to_owned();
    assert_eq!(key.len(), 64);
    let (name, print) = (paired["name"].clone(), paired["fingerprint"].clone());
    assert_eq!(paired["suggested"], name);
    assert_eq!(paired.as_object().unwrap().len(), 8, "{paired}");

    for page in [&mut first, &mut second] {
        let told = row(page, "state", &json!("linked"));
        assert_eq!(told["relay"], key.as_str());
        assert_eq!(told["name"], name);
        assert_eq!(told["fingerprint"], print);
        assert_eq!(told["address"], address.as_str());
        assert_eq!(told["down"], false);
        assert_eq!(told["reason"], Value::Null);
        assert_eq!(
            told["commands"],
            json!(["pair", "edit", "disconnect", "forget"])
        );
        page.until("the relay's session", |page| {
            page.listed.keys().any(|session| session.starts_with(&key))
        });
        assert!(page.toast.is_null());
    }

    let log = logged(&web, "relay paired from a web view");
    let record = log
        .lines()
        .find(|line| line.contains("relay paired from a web view"))
        .unwrap();
    assert!(
        record.contains("browser=Phone") || record.contains("browser=\"Phone\""),
        "{record}"
    );
    assert!(
        record.contains(&format!("id={}", browser.browser_id())),
        "{record}"
    );
    assert_eq!(
        log.matches("relay not paired from a web view").count(),
        6,
        "{log}"
    );
    drop((first, second));
    let recorded = web.log();
    let stopped = web.stopped();
    let printed = String::from_utf8([stopped.stdout, stopped.stderr].concat()).unwrap();
    let line = format!(
        "relay {name} paired in \"Phone\" ({})",
        browser.browser_id()
    );
    assert_eq!(printed.matches(&line).count(), 1, "{printed}");
    assert_eq!(printed.matches(" paired in ").count(), 1, "{printed}");
    // No PIN that was typed, as it was typed or as its digits, is in a
    // record or on the terminal.
    let log = hub
        .logs()
        .into_iter()
        .map(|path| std::fs::read_to_string(path).unwrap());
    let all = format!("{printed}{recorded}{}", log.collect::<String>());
    for pin in [
        digits.as_str(),
        typed.trim(),
        wrong.as_str(),
        "1234567x",
        "1234567",
    ] {
        assert!(!all.contains(pin), "{pin} in {all}");
    }
    drop(relay);
    finish(&hub);
    hub.assert_clean();
}

/// WLINK-03 (RL, "Pairing runs") at the Web layer. While a pairing runs, a
/// second one is refused at once, from the web view that asked for the
/// first and from another, and other requests are answered. The pairing
/// belongs to the web monitor: it ends, and is recorded, when the web view
/// that submitted it is gone. Then another may be asked for.
#[test]
fn wlink_03_a_pairing_ends_without_its_web_view_and_a_second_is_refused_meanwhile() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let hub = Package::new();
    let web = unhurried(&hub, "");
    let browser = pair(&hub, &web, "Phone");
    let mut first = Page::open(&browser, SIZE.0, SIZE.1);
    let mut second = Page::open(&browser, SIZE.0, SIZE.1);
    // An address that takes the dial and answers nothing, until it is let go.
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = held.local_addr().unwrap().to_string();
    sends(&mut first, 1, "relay_pair", new(&address, "12345678"));
    let (dialled, _) = held.accept().unwrap();

    let busy = |id| refused(id, "busy", UNDER_WAY);
    assert_eq!(
        asks(&mut second, 1, "relay_pair", new(&address, "87654321")),
        busy(1)
    );
    assert_eq!(
        asks(&mut first, 2, "relay_pair", new(&address, "87654321")),
        busy(2)
    );
    // Another request of the web view that pairs is answered meanwhile.
    let unknown = json!({ "relay": "ab".repeat(32) });
    assert_eq!(
        asks(&mut first, 3, "relay_disconnect", unknown),
        refused(3, "gone", FORGOTTEN)
    );
    assert!(!first.is_answered(1));

    // Its web view goes. The pairing ends all the same, and is recorded.
    drop(first);
    assert_eq!(
        asks(&mut second, 2, "relay_pair", new(&address, "87654321")),
        busy(2)
    );
    // So far the three that were refused are recorded, and no other: the
    // two of the other web view, and the second of the web view that
    // pairs, which its own connection refused and asked nothing for (RL,
    // "Records"; #1429).
    let not_paired = |log: &str| log.matches("relay not paired from a web view").count();
    let log = give_up::wait_for("the records of the refused", || {
        Some(web.log()).filter(|log| not_paired(log) >= 3)
    });
    assert_eq!(not_paired(&log), 3, "{log}");
    drop((dialled, held));
    let log = give_up::wait_for("the record of the pairing's end", || {
        Some(web.log()).filter(|log| not_paired(log) == 4)
    });
    assert!(!log.contains("relay paired from a web view"), "{log}");
    assert_eq!(rows(&mut second, 0), Vec::<Value>::new());

    // Another may be asked for now: it is begun, and fails as the address answers nothing.
    let again = asks(&mut second, 3, "relay_pair", new(&address, "87654321"));
    assert_eq!(again["error"]["code"], "unavailable", "{again}");
    drop(second);
    let recorded = web.log();
    let stopped = web.stopped();
    let printed = String::from_utf8([stopped.stdout, stopped.stderr].concat()).unwrap();
    assert!(!printed.contains(" paired in "), "{printed}");
    let log = hub
        .logs()
        .into_iter()
        .map(|path| std::fs::read_to_string(path).unwrap());
    let all = format!("{printed}{recorded}{}", log.collect::<String>());
    assert!(
        !all.contains("12345678") && !all.contains("87654321"),
        "{all}"
    );
    hub.assert_clean();
}

/// WLINK-04 (RL, D3) at the Web layer. A web view renames a relay, gives
/// it another address, disconnects and reconnects it, and every web view
/// is told each change in the relay's row. A name that the library
/// refuses changes nothing. When one web view forgets the relay, the
/// other's edit of it is refused as gone, in words. Each change is one
/// record with the browser ID, and the forgetting is one line on the
/// terminal.
#[test]
fn wlink_04_a_web_view_edits_disconnects_reconnects_and_forgets_a_relay() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let (hub, relay) = linked(&["laptop"]);
    let web = unhurried(&hub, "");
    let browser = pair(&hub, &web, "Phone");
    let mut first = Page::open(&browser, SIZE.0, SIZE.1);
    let mut second = Page::open(&browser, SIZE.0, SIZE.1);
    let told = row(&mut first, "state", &json!("linked"));
    let key = told["relay"].as_str().unwrap().to_owned();
    let address = told["address"].as_str().unwrap().to_owned();
    assert_eq!(told["name"], "laptop");
    let named = |relay: &str| json!({ "relay": relay });
    let done = |id| json!({ "type": "result", "id": id, "error": null });

    let rename = json!({ "relay": key, "name": "buildbox", "address": null });
    assert_eq!(asks(&mut first, 1, "relay_edit", rename), done(1));
    for page in [&mut first, &mut second] {
        let told = row(page, "name", &json!("buildbox"));
        assert_eq!(told["address"], address.as_str());
        page.until("the session's machine", |page| {
            page.listed
                .iter()
                .any(|(session, row)| session.starts_with(&key) && row["machine"] == "buildbox")
        });
    }
    // An empty name is refused in the library's words, and nothing changes.
    let nameless = json!({ "relay": key, "name": "", "address": null });
    let refusal = asks(&mut first, 2, "relay_edit", nameless);
    assert_eq!(refusal["error"]["code"], "invalid", "{refusal}");
    assert!(refusal["error"]["text"].is_string(), "{refusal}");
    // Nothing to change is done, and changes nothing.
    let nothing = json!({ "relay": key, "name": null, "address": null });
    assert_eq!(asks(&mut first, 3, "relay_edit", nothing), done(3));

    assert_eq!(
        asks(&mut second, 1, "relay_disconnect", named(&key)),
        done(1)
    );
    for page in [&mut first, &mut second] {
        let told = row(page, "state", &json!("link_disconnected"));
        assert_eq!(told["name"], "buildbox");
        assert_eq!(told["down"], false);
        assert_eq!(
            told["commands"],
            json!(["pair", "edit", "reconnect", "forget"])
        );
        assert!(page.toast.is_null());
    }
    assert_eq!(
        asks(&mut second, 2, "relay_reconnect", named(&key)),
        done(2)
    );
    for page in [&mut first, &mut second] {
        let told = row(page, "state", &json!("linked"));
        assert_eq!(
            told["commands"],
            json!(["pair", "edit", "disconnect", "forget"])
        );
    }
    // The address is another: the row says so. The link that is up stays.
    let moved = json!({ "relay": key, "name": null, "address": "127.0.0.1:1" });
    assert_eq!(asks(&mut first, 4, "relay_edit", moved), done(4));
    row(&mut second, "address", &json!("127.0.0.1:1"));

    // One web view forgets the relay, and the other, which edits it, is told.
    assert_eq!(asks(&mut second, 3, "relay_forget", named(&key)), done(3));
    for page in [&mut first, &mut second] {
        assert_eq!(rows(page, 0), Vec::<Value>::new());
        page.until("the relay's sessions to leave", |page| {
            !page.listed.keys().any(|session| session.starts_with(&key))
        });
    }
    let late = json!({ "relay": key, "name": "mine", "address": null });
    assert_eq!(
        asks(&mut first, 5, "relay_edit", late),
        refused(5, "gone", FORGOTTEN)
    );
    for (id, kind) in [
        (6, "relay_disconnect"),
        (7, "relay_reconnect"),
        (8, "relay_forget"),
    ] {
        assert_eq!(
            asks(&mut first, id, kind, named(&key)),
            refused(id, "gone", FORGOTTEN)
        );
    }

    let log = logged(&web, "relay not forgotten from a web view");
    let id = format!("id={}", browser.browser_id());
    for (record, count) in [
        ("relay edited from a web view", 3),
        ("relay not edited from a web view", 2),
        ("relay disconnected from a web view", 1),
        ("relay not disconnected from a web view", 1),
        ("relay reconnected from a web view", 1),
        ("relay not reconnected from a web view", 1),
        ("relay forgotten from a web view", 1),
        ("relay not forgotten from a web view", 1),
    ] {
        let records: Vec<_> = log.lines().filter(|line| line.contains(record)).collect();
        assert_eq!(records.len(), count, "{record}: {log}");
        assert!(records.iter().all(|line| line.contains(&id)), "{records:?}");
    }
    drop((first, second));
    let stopped = web.stopped();
    let printed = String::from_utf8([stopped.stdout, stopped.stderr].concat()).unwrap();
    let line = format!(
        "relay \"buildbox\" forgotten in \"Phone\" ({})",
        browser.browser_id()
    );
    assert_eq!(printed.matches(&line).count(), 1, "{printed}");
    assert_eq!(printed.matches(" in \"Phone\" (").count(), 1, "{printed}");
    drop(relay);
    finish(&hub);
    hub.assert_clean();
}
