//! #1408 (spec #1300): a hub monitor's relays in the web monitor, at the
//! Web layer: the packaged web monitor linked to a packaged relay with a
//! real session, and browser stand-ins, with no browser. The scenarios are
//! WLINK-05, and the web monitor's part of WLINK-01 and WLINK-02, of the
//! web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from resolution #1135, from chrome.md ("The links
//! slot"), toasts.md ("Link toasts") and from the web view protocol's pages
//! of `relays`, `sessions`, `selection` and `toast`, never taken from the
//! code under test.
//!
//! The web monitor's clock stands still, so a toast that is shown stays.
//! What a page draws of all this is the Page layer's
//! (`browser/tests/links.spec.ts`).

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use serde_json::{Value, json};
use support::{
    pair::RelayHome,
    remote::{finish, linked, logged},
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

/// The session reference of the relay's session, as `page` lists it.
fn relayed(page: &mut Page) -> String {
    let of_a_relay = |page: &Page| page.listed.keys().find(|id| id.contains('/')).cloned();
    page.until("the relay's session", |page| of_a_relay(page).is_some());
    of_a_relay(page).unwrap()
}

/// Reads until `page` is told that its one relay, `laptop`, whose key the
/// session reference `session` begins with, has its link `down` or not,
/// and nothing else of relays.
fn told(page: &mut Page, session: &str, down: bool) {
    let (key, _) = session.split_once('/').unwrap();
    let relay = json!({ "relay": key, "name": "laptop", "down": down });
    // What else a row holds is the links dialog's (`web_links_dialog.rs`).
    page.until("the relay", |page| {
        let rows = page.relays["rows"].as_array();
        let told = rows.is_some_and(|rows| {
            let of = |field: &str| rows.len() == 1 && rows[0][field] == relay[field];
            ["relay", "name", "down"].into_iter().all(of)
        });
        told && page.relays["notice"] == false && page.relays["type"] == "relays"
    });
}

/// How many links the relay has logged coming up. The pairing was one
/// before any monitor ran.
fn links(relay: &RelayHome) -> usize {
    logged(&relay.package, "relay")
        .matches("relay link up")
        .count()
}

/// WLINK-05 (RL): a web monitor is one monitor to a relay. With 16 web
/// views, twice as many as a relay has places for monitors, the relay has
/// one link from it, and every web view lists the relay's session as
/// connected, none as one that a full relay refused.
#[test]
fn wlink_05_a_web_monitor_takes_one_of_a_relays_places_however_many_web_views_it_has() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let (hub, relay) = linked(&["laptop"]);
    let paired = links(&relay);
    let web = unhurried(&hub, "");
    let browser = pair(&hub, &web, "Phone");
    let mut pages: Vec<Page> = (0..16)
        .map(|_| Page::open(&browser, SIZE.0, SIZE.1))
        .collect();
    for page in &mut pages {
        let session = relayed(page);
        told(page, &session, false);
        page.until("the session to be connected", |page| {
            page.listed[&session]["state"] == "idle"
        });
        assert_eq!(page.listed[&session]["machine"], "laptop");
    }
    // Each of them shows the relay's session, and one controls it.
    for (page, id) in pages.iter_mut().zip(1..) {
        let session = relayed(page);
        assert_eq!(page.selects(id, &session), Value::Null);
        page.caught_up();
        assert_eq!(page.listed[&session]["state"], "idle");
    }
    assert_eq!(links(&relay), paired + 1);

    web.stopped();
    drop(relay);
    finish(&hub);
    hub.assert_clean();
}

/// WLINK-01, WLINK-02 (RL, LK26, TL7) at the Web layer. Every web view is
/// told of the relay by its key, which its session's reference begins
/// with, and by the name the hub remembers it by. When the relay is
/// killed, each is told that its link is down, its row shows the link's
/// state, the web view that showed its session shows its history,
/// read-only, under the banner of a lost link, and both are shown one
/// toast that names the relay apart from its text and says the state of
/// the link. When the relay is back, the link is up again, the row says
/// so, and no second toast is raised.
#[test]
fn wlink_02_a_link_that_goes_down_is_told_to_every_web_view_with_one_toast() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let (hub, mut relay) = linked(&["laptop"]);
    let paired = links(&relay);
    let web = unhurried(&hub, "");
    let browser = pair(&hub, &web, "Phone");
    let mut first = Page::open(&browser, SIZE.0, SIZE.1);
    let mut second = Page::open(&browser, SIZE.0, SIZE.1);
    let session = relayed(&mut first);
    assert_eq!(relayed(&mut second), session);
    for page in [&mut first, &mut second] {
        told(page, &session, false);
        assert_eq!(page.listed[&session]["machine"], "laptop");
        assert!(page.toast.is_null());
    }
    assert_eq!(first.selects(1, &session), Value::Null);
    first.until("the relay's session", |page| {
        page.show["session"] == session.as_str()
    });
    first.acks();
    first.controls();

    relay.kill();
    for page in [&mut first, &mut second] {
        told(page, &session, true);
        page.until("the row to show the link's state", |page| {
            page.listed[&session]["state"] == "link_lost"
        });
        assert_eq!(page.listed[&session]["status"], "Link lost");
        page.until("the link toast", |page| !page.toast.is_null());
        let mut toast = page.toast.clone();
        assert_eq!(toast["remaining_ms"].take(), 3_000);
        assert_eq!(toast["id"].take(), 1);
        assert_eq!(
            toast,
            json!({
                "id": null, "kind": "link", "state": "link_lost", "session": null,
                "machine": "laptop", "text": "Link lost", "detail": null,
                "remaining_ms": null,
            })
        );
    }
    first.until("the history of the lost session", |page| {
        page.selection["view"] == "history"
    });
    assert_eq!(first.selection["session"], session.as_str());
    assert_eq!(first.selection["control"], "history");
    assert_eq!(
        first.selection["message"],
        "Link lost · Reconnecting... · read-only history"
    );

    relay.start_again();
    for page in [&mut first, &mut second] {
        told(page, &session, false);
        page.until("the row to be connected again", |page| {
            page.listed[&session]["state"] == "idle"
        });
        page.caught_up();
        // The link coming back raises no toast: the one that shows is the first.
        assert_eq!(page.toast["id"], 1);
        assert_eq!(page.toast["kind"], "link");
    }
    assert_eq!(links(&relay), paired + 2);

    web.stopped();
    drop(relay);
    finish(&hub);
    hub.assert_clean();
}
