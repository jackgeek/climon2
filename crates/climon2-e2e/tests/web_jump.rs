//! #1397 (spec #1300): the attention jump of a web view at the Web layer:
//! the packaged web monitor beside real sessions, and a browser stand-in,
//! with no browser. It supplements WKEY-07 of the web monitor acceptance
//! documents (`docs/for-humans/behaviour/web-monitor/`), whose own layer is
//! Page (`browser/tests/attention.spec.ts`). Every expectation is written
//! here from that row, from resolution #1137 and from the web view
//! protocol's page of `attention_jump`, never taken from the code under
//! test. Nothing here needs time to pass.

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
    remote::{finish, report_state, watched, watched_later},
    view::Page,
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

const SIZE: (u16, u16) = (120, 40);

/// Asks for the attention jump with the request number `id`, and gives the
/// error of its one `result`.
fn jumps(page: &mut Page, id: u64) -> Value {
    let jump = json!({ "type": "attention_jump", "id": id });
    page.view.say(&jump.to_string());
    page.result(id)
}

/// The session `session` asks for attention with `state`, and `page` hears.
fn raises(package: &Package, page: &mut Page, (title, session): (&str, &str), state: &str) {
    report_state(package, title, state);
    page.lists(session, "state", &json!("needs_attention"));
}

/// WKEY-07 (supplement, #1397; BH, WSEL-07): the jump goes to the session
/// that asked last, not to the one that is told first, and takes it. Made in
/// a panel, which closes, it acknowledges that session once it is viewed,
/// and then the next one's turn comes. With none left it says so in the
/// terminal monitor's words, and the selection stays. A page that is opened
/// afterwards goes to the session of the last jump.
#[test]
fn wkey_07_a_jump_goes_to_the_session_that_asked_last_until_none_is_left() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched_later(&package, "Alpha", 1000);
    let beta = watched(&package, "Beta");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::by_hand(&browser, SIZE.0, SIZE.1);
    let none = json!({ "code": "unavailable", "text": "No sessions need attention" });
    assert_eq!(jumps(&mut page, 1), none);
    page.caught_up();
    assert_eq!(page.selection["view"], "none");

    raises(&package, &mut page, ("Beta", &beta), "idle");
    raises(&package, &mut page, ("Alpha", &alpha), "idle");
    page.presents(SIZE.0, SIZE.1, &json!({ "presence": "covered" }));
    for (id, session, show) in [(2, &alpha, 1), (3, &beta, 2)] {
        assert_eq!(jumps(&mut page, id), Value::Null);
        page.shown(show, session, SIZE, "SIZE 40 120");
        page.presents(SIZE.0, SIZE.1, &json!({}));
        page.acks();
        page.controls();
        page.lists(session, "state", &json!("acknowledged"));
    }
    assert_eq!(jumps(&mut page, 4), none);
    page.caught_up();
    assert_eq!(page.selection["session"], json!(beta));
    assert_eq!(page.selection["view"], "live");

    drop(page);
    let mut page = Page::by_hand(&browser, SIZE.0, SIZE.1);
    page.shown(1, &beta, SIZE, "SIZE 40 120");

    web.stopped();
    finish(&package);
    package.assert_clean();
}
