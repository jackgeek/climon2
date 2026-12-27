//! #1396 (spec #1300): the requests by which a web view does the actions of
//! the monitor library, at the Web layer: the packaged web monitor beside
//! real sessions, and a browser stand-in, with no browser. The scenario is
//! WMSG-03 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from that row and from the web view protocol's page of each request.
//!
//! The errors that need a session in a state of its own are held where that
//! state is: the clipboard's in `web_clipboard.rs`, a snapshot's in
//! `web_snapshot.rs`, a changed Delete's in `web_delete.rs`. The requests
//! about pairing, passkeys and notifications are no actions of the library
//! and have their own files. That every action has a request, and that every
//! request has each of its errors, is held in the crate
//! (`crates/climon2-web/src/views.rs`).

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use serde_json::{Value, json};
use support::{
    Package,
    remote::{copying, finish, osc52, print, watched},
    view::Page,
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// Sends the request `kind` with `fields` and the number `id`, and gives the
/// code of the error of its one `result`: empty when it was done.
fn asks(page: &mut Page, id: &mut u64, kind: &str, fields: Value) -> String {
    *id += 1;
    let mut request = json!({ "type": kind, "id": *id });
    for (field, value) in fields.as_object().unwrap() {
        request[field] = value.clone();
    }
    page.view.say(&request.to_string());
    if kind == "paste" {
        let part = json!({ "type": "part", "id": *id, "number": 0, "text": "x", "last": true });
        page.view.say(&part.to_string());
    }
    let result = page.whole_result(*id);
    assert_eq!(result["type"], "result", "{kind}");
    let error = &result["error"];
    error["code"].as_str().unwrap_or_default().to_owned()
}

/// WMSG-03: each request by which the library's actions are asked for gets
/// one `result`, whether it was done or not. What is asked of a session that
/// is not listed is refused with a code of the closed list and changes
/// nothing. A report gets no `result`.
#[test]
fn wmsg_03_each_action_that_is_asked_for_has_one_result() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = copying(&package, "Beta");
    print(&package, "Beta", &osc52(b"a copy"));
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    page.lists(&alpha, "annotate", &Value::Null);
    let mut id = 0;
    let gone = "0123456789abcdef0123456789abcdef";

    for (kind, fields, code) in [
        ("session_select", json!({}), "gone"),
        ("session_take_control", json!({}), "unavailable"),
        ("session_acknowledge", json!({}), "unavailable"),
        ("session_delete", json!({ "offer": "remove" }), "gone"),
        ("annotations_set", json!({ "name": "api" }), "gone"),
        ("clipboard_pull", json!({}), "gone"),
        ("snapshot_take", json!({}), "unavailable"),
    ] {
        let mut fields = fields;
        fields["session"] = json!(gone);
        assert_eq!(asks(&mut page, &mut id, kind, fields), code, "{kind}");
    }
    // The attention jump names no session, and none needs attention.
    let jump = asks(&mut page, &mut id, "attention_jump", json!({}));
    assert_eq!(jump, "unavailable");
    assert_eq!(page.selection["view"], "none");

    let on = |session: &str| json!({ "session": session });
    assert_eq!(asks(&mut page, &mut id, "session_select", on(&alpha)), "");
    page.controls();
    page.draws("SIZE 40 120");
    page.acks();
    // A paste names a picture that the web view was sent.
    for (session, code) in [(gone, "unavailable"), (&*alpha, "")] {
        let paste = json!({ "session": session, "restoration": page.show["restoration"] });
        assert_eq!(asks(&mut page, &mut id, "paste", paste), code, "{session}");
    }
    assert_eq!(asks(&mut page, &mut id, "snapshot_take", on(&alpha)), "");
    let named = json!({ "session": alpha, "name": "api" });
    assert_eq!(asks(&mut page, &mut id, "annotations_set", named), "");
    let bell = json!({ "name": "bell", "value": true });
    assert_eq!(asks(&mut page, &mut id, "preference_set", bell), "");
    // The copy is there once the web monitor is told of it.
    page.until("the copy", |page| !page.listed[&beta]["copy"].is_null());
    assert_eq!(asks(&mut page, &mut id, "clipboard_pull", on(&beta)), "");

    // Another web view has the session, and this one takes it back.
    let mut other = Page::open(&browser, 90, 20);
    assert_eq!(other.selects(1, &alpha), Value::Null);
    page.loses(&alpha);
    let taken = asks(&mut page, &mut id, "session_take_control", on(&alpha));
    assert_eq!(taken, "");
    page.controls();

    // Reports, which are answered by nothing.
    page.reports(120, 40);
    page.view.say("{\"type\":\"acted\"}");
    let shown = page.show["restoration"].as_u64().unwrap();
    page.breaks(u32::try_from(shown).unwrap());
    page.caught_up();
    for id in 1..=id {
        page.whole_result(id);
    }
    let results = page
        .texts
        .iter()
        .filter(|text| text.contains("\"type\":\"result\""));
    assert_eq!(results.count() as u64, id);

    let offer = page.listed[&alpha]["delete"].clone();
    let delete = json!({ "session": alpha, "offer": offer });
    assert_eq!(asks(&mut page, &mut id, "session_delete", delete), "");
    page.unlists(&alpha);
    web.stopped();
    finish(&package);
    package.assert_clean();
}
