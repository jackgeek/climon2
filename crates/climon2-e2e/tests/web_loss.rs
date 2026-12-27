//! #1385 (spec #1300): a web view whose connection is lost, at the Web
//! layer: the packaged web monitor beside a real session, and browser
//! stand-ins, with no browser. The scenario is WLOSS-03 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`). Every
//! expectation is written here from that row, from resolution #1015 (item
//! 8) and from the web view protocol's Parts and its pages of `paste` and
//! `show`, never taken from the code under test.
//!
//! What a page shows meanwhile, and that it sends nothing, is the Page
//! layer's (`browser/tests/loss.spec.ts`). That a paste whose parts did
//! not all come is typed nowhere is WMSG-05 (`web_pasting.rs`), and how
//! long a lost web view keeps its session is WSEL-04 (`web_grace.rs`).
//!
//! A session that takes no input is one whose daemon is stopped, and the
//! web monitor's time for a lost web view passes on the test's clock: how
//! fast the machine is decides nothing. A release archive has no such
//! clock, so the test does not run against one.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::give_up;
use serde_json::{Value, json};
use support::{
    Package,
    frozen::Frozen,
    library::archive,
    remote::{finish, watched},
    scripted,
    view::{Page, gets, got},
    web::{pair, stopped_clock},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// No request to a session's daemon is given up while a test has it
/// stopped.
const PATIENT: &str = "[monitor.limits.deadlines]\noperation_ms = 600000\n";

/// How long the web monitor keeps the session of a web view whose
/// connection is lost, in milliseconds of its clock.
const GRACE: u64 = 15_000;

/// Waits until `c2 web list` says that the one paired browser has `count`
/// web views: the web monitor has found that a connection ended.
fn connected(package: &Package, count: u64) {
    give_up::wait_for("the web monitor to count its web views", || {
        let listed = scripted(package, "c2", &["web", "list", "-j"]);
        assert_eq!(listed.status.code(), Some(0), "{listed:?}");
        let list: Value = serde_json::from_slice(&listed.stdout).unwrap();
        (list["browsers"][0]["views"] == count).then_some(())
    });
}

/// Returns once the web monitor's library has attended to every web view
/// twice more: asking for a session that is not listed is answered by
/// the library, after all that it did before. The requests have the
/// numbers `id` and the next.
fn settled(page: &mut Page, id: u64) {
    let gone = json!({ "code": "gone", "text": null });
    assert_eq!(page.selects(id, "0000"), gone);
    assert_eq!(page.selects(id + 1, "0000"), gone);
    page.caught_up();
}

/// WLOSS-03 (L8), on the test's clock. A web view sends a paste whole,
/// and keys behind it, and then its connection is lost before the
/// session has taken the paste. Whatever the web monitor had not given
/// the session by then is never given to it: not when the session takes
/// input again, not when a web view of the same browser connects and
/// shows the session, and not when the web monitor's time for the lost
/// web view is over. What the new web view types arrives next, once.
#[test]
fn wloss_03_what_a_lost_web_view_sent_is_not_given_to_its_session_later() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let (mut web, clock) = stopped_clock(&package, PATIENT);
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.shown(1, &alpha, (120, 40), "SIZE 40 120");
    page.acks();
    page.controls();
    page.types(1, "a");
    gets(&package, "Alpha", "a");

    // The session takes nothing while the paste comes, whole, and keys
    // after it. Then the connection is gone.
    let text = "pasted-whole-".repeat(20_000);
    let frozen = Frozen::daemon(&package, &alpha);
    page.begins_paste(2, &alpha, 1);
    let parts: Vec<_> = (0..text.len()).step_by(52_000).collect();
    let (last, before) = parts.split_last().unwrap();
    for (number, at) in (0..).zip(before) {
        page.sends_part(2, number, &text[*at..at + 52_000]);
    }
    let ended = page.ends_paste(2, before.len() as u64, &text[*last..]);
    assert_eq!(ended, Value::Null);
    page.types(1, "LATE");
    drop(page);
    connected(&package, 0);

    // A web view of the same browser connects, and shows no session yet.
    // The web monitor has done with the lost one before the session takes
    // input again, and nobody takes the session from it meanwhile.
    let mut again = Page::open(&browser, 120, 40);
    settled(&mut again, 1);
    drop(frozen);
    let start = give_up::wait_for("the session to get what its daemon was given", || {
        let all = got(&package, "Alpha");
        (all.len() > 1).then_some(all)
    });
    assert!(
        start.starts_with("apasted-whole-"),
        "{}",
        &start[..start.len().min(40)]
    );

    // The lost web view's time passes to its end, while the session
    // takes input.
    web.move_clock(&clock, GRACE - 1);
    settled(&mut again, 3);
    web.move_clock(&clock, GRACE);
    settled(&mut again, 5);

    // What the new web view types arrives next. Between the two keys is
    // what the session's daemon was given of the paste before the loss,
    // from its start: never all of it, and no key that came behind it.
    assert_eq!(again.selects(7, &alpha), Value::Null);
    again.shown(1, &alpha, (120, 40), "SIZE 40 120");
    again.acks();
    again.controls();
    again.types(1, "z");
    let all = give_up::wait_for("the session to get z", || {
        let all = got(&package, "Alpha");
        all.ends_with('z').then_some(all)
    });
    let between = &all[1..all.len() - 1];
    assert!(text.starts_with(between), "{} bytes", between.len());
    assert!(between.len() < text.len(), "all of the paste came");
    assert!(!all.contains("LATE"));
    again.types(1, "!");
    gets(&package, "Alpha", &format!("{all}!"));

    let log = web.log();
    assert!(!log.contains("pasted-whole") && !log.contains("LATE"));
    web.stopped();
    finish(&package);
    package.assert_clean();
}
