//! #1399 (spec #1300): the toasts of the web views, at the Web layer: the
//! packaged web monitor beside real sessions, and browser stand-ins, with
//! no browser. The scenarios are WTOAST-01 and WTOAST-02 of the web monitor
//! acceptance documents, and what the web monitor has to do with the bell
//! of WTOAST-04, which is the Page layer's (`docs/for-humans/behaviour/web-monitor/`). Every
//! expectation is written here from those rows, from resolution #1137, and
//! from the web view protocol's pages of `toast`, `toast_shown`,
//! `toast_blocked`, `toast_dismissed` and `bell`, never taken from the code under
//! test.
//!
//! The three seconds are the web monitor's clock, which the test moves: no
//! test here waits for time to pass. A release archive has no such clock,
//! and these tests have nothing to say of one. Where a toast goes on the
//! page is the Page layer's.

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
    library::archive,
    remote::{finish, watched},
    view::{Page, raises, settled},
    web::{pair, stopped_clock},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The toast that follows a full queue.
const MORE: &str = "More events occurred. Check sessions list";
/// How long a toast shows, in milliseconds of the web monitor's clock.
const SHOWN: u64 = 3_000;
const SIZE: (u16, u16) = (120, 40);

/// WTOAST-01 (BH, H11), on the test's clock: three sessions and two more
/// ask for attention with two web views open. Both are shown the same
/// toast, one at a time and in turn, and then one for the two that found
/// the queue full. A dismissal in one web view removes the toast in both
/// and acknowledges nothing. Going to a toast's session, by a tap or in
/// the list, clears it, and acknowledges that session alone.
#[test]
fn wtoast_01_two_web_views_are_shown_one_queue_and_a_dismissal_in_one_is_one_in_both() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let titles = ["Amber", "Beryl", "Coral", "Drift", "Ember"];
    let sessions = titles.map(|title| watched(&package, title));
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut first = Page::open(&browser, SIZE.0, SIZE.1);
    let mut second = Page::open(&browser, SIZE.0, SIZE.1);
    // Both are there before anything is raised.
    let (mut ids, mut others) = (0, 0);
    settled(&mut first, &mut ids);
    settled(&mut second, &mut others);
    for (title, session) in titles.iter().zip(&sessions) {
        raises(&package, &mut first, title, session);
    }

    first.is_shown_toast("Amber");
    second.is_shown_toast("Amber");
    assert_eq!(first.toast, second.toast);
    let toast = json!({
        "id": first.toast["id"], "kind": "attention", "state": null, "session": sessions[0],
        "machine": null, "text": "Amber", "detail": null, "remaining_ms": SHOWN,
    });
    assert_eq!(first.toast, toast);
    first.answers_toast("toast_shown");
    second.answers_toast("toast_shown");

    // Dismissed in one.
    second.answers_toast("toast_dismissed");
    first.is_shown_toast("Beryl");
    second.is_shown_toast("Beryl");
    assert_eq!(first.toast["id"], second.toast["id"]);
    assert_ne!(first.toast["id"], toast["id"]);
    assert_eq!(first.listed[&sessions[0]]["state"], "needs_attention");
    // What is said of a toast that is over changes nothing.
    let over = json!({ "type": "toast_dismissed", "toast": toast["id"] });
    first.view.say(&over.to_string());
    settled(&mut first, &mut ids);
    assert_eq!(first.toast["text"], "Beryl");

    // Tapped in the other, which goes to its session.
    first.answers_toast("toast_dismissed");
    ids += 1;
    assert_eq!(first.selects(ids, &sessions[1]), Value::Null);
    first.shown(1, &sessions[1], SIZE, "SIZE 40 120");
    first.acks();
    first.lists(&sessions[1], "state", &json!("acknowledged"));
    first.is_shown_toast("Coral");
    second.is_shown_toast("Coral");
    assert_eq!(second.selection["session"], Value::Null);

    // The third is viewed, from the list, while the web view shows it.
    first.answers_toast("toast_shown");
    ids += 1;
    assert_eq!(first.selects(ids, &sessions[2]), Value::Null);
    first.shown(2, &sessions[2], SIZE, "SIZE 40 120");
    first.acks();
    first.lists(&sessions[2], "state", &json!("acknowledged"));
    first.is_shown_toast(MORE);
    second.is_shown_toast(MORE);
    assert_eq!(first.toast["kind"], "overflow");
    assert_eq!(first.toast["session"], Value::Null);
    first.answers_toast("toast_shown");
    second.answers_toast("toast_shown");
    settled(&mut first, &mut ids);
    settled(&mut second, &mut others);
    web.move_clock(&clock, SHOWN);
    first.is_shown_no_toast();
    second.is_shown_no_toast();
    settled(&mut first, &mut ids);
    assert_eq!(first.toast, Value::Null);
    for missed in [0, 3, 4] {
        let state = &first.listed[&sessions[missed]]["state"];
        assert_eq!(state, "needs_attention", "{}", titles[missed]);
    }

    // No title is in the log.
    let log = web.log();
    for title in titles {
        assert!(!log.contains(title), "{title}: {log}");
    }
    web.stopped();
    finish(&package);
}

/// WTOAST-02 (BH, PS11), on the test's clock: a toast shows for three
/// seconds from when the first web view shows it in full, to the
/// millisecond. A web view with no clear place for it and a hidden one
/// delay nobody. The one with no place may show what is left once it has
/// one. The hidden one is told of no toast, and of the one that still
/// shows, with what is left of it, when it can be seen again. With no web
/// view that has room the toast waits, and then shows for its whole time.
/// A web view that connects later, or comes back, is shown nothing from
/// before.
#[test]
fn wtoast_02_a_toast_shows_for_three_seconds_and_one_web_view_without_room_delays_nobody() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let titles = ["Amber", "Beryl"];
    let [amber, beryl] = titles.map(|title| watched(&package, title));
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut seen = Page::open(&browser, SIZE.0, SIZE.1);
    let mut crowded = Page::open(&browser, SIZE.0, SIZE.1);
    let mut hidden = Page::open(&browser, SIZE.0, SIZE.1);
    let away = json!({ "visible": false, "focused": false });
    hidden.presents(SIZE.0, SIZE.1, &away);
    let (mut ids, mut theirs, mut its) = (0, 0, 0);
    settled(&mut seen, &mut ids);
    settled(&mut crowded, &mut theirs);
    settled(&mut hidden, &mut its);

    raises(&package, &mut seen, "Amber", &amber);
    seen.is_shown_toast("Amber");
    crowded.is_shown_toast("Amber");
    crowded.answers_toast("toast_blocked");
    seen.answers_toast("toast_blocked");
    seen.is_shown_no_toast();
    settled(&mut hidden, &mut its);
    assert_eq!(hidden.toast, Value::Null);
    // Its time has not begun: nobody showed it in full.
    web.move_clock(&clock, 5_000);
    seen.reports(SIZE.0, SIZE.1);
    seen.is_shown_toast("Amber");
    assert_eq!(seen.toast["remaining_ms"], SHOWN);
    seen.answers_toast("toast_shown");
    settled(&mut seen, &mut ids);
    // Another that shows it later does not add to it.
    web.move_clock(&clock, 6_000);
    settled(&mut crowded, &mut theirs);
    crowded.answers_toast("toast_shown");
    hidden.reports(SIZE.0, SIZE.1);
    hidden.is_shown_toast("Amber");
    assert_eq!(hidden.toast["remaining_ms"], 2_000);
    assert_eq!(hidden.toast["id"], seen.toast["id"]);
    hidden.answers_toast("toast_shown");
    settled(&mut hidden, &mut its);
    web.move_clock(&clock, 5_000 + SHOWN - 1);
    for (page, ids) in [(&mut seen, &mut ids), (&mut crowded, &mut theirs)] {
        settled(page, ids);
        assert_eq!(page.toast["text"], "Amber");
    }
    web.move_clock(&clock, 5_000 + SHOWN);
    for page in [&mut seen, &mut crowded, &mut hidden] {
        page.is_shown_no_toast();
    }

    // Nobody has room for the next: it waits, and shows as new.
    hidden.presents(SIZE.0, SIZE.1, &away);
    crowded.presents(SIZE.0, SIZE.1, &away);
    settled(&mut hidden, &mut its);
    settled(&mut crowded, &mut theirs);
    raises(&package, &mut seen, "Beryl", &beryl);
    seen.is_shown_toast("Beryl");
    let blocked = seen.toast["id"].clone();
    seen.answers_toast("toast_blocked");
    seen.is_shown_no_toast();
    web.move_clock(&clock, 20_000);
    settled(&mut seen, &mut ids);
    assert_eq!(seen.toast, Value::Null);
    seen.reports(SIZE.0, SIZE.1);
    seen.is_shown_toast("Beryl");
    assert_eq!(seen.toast["remaining_ms"], SHOWN);
    assert_ne!(seen.toast["id"], blocked);
    seen.answers_toast("toast_shown");

    // One that connects while it shows is told of none.
    let mut late = Page::open(&browser, SIZE.0, SIZE.1);
    let mut last = 0;
    settled(&mut late, &mut last);
    assert!(late.texts.iter().all(|text| !text.contains("\"toast\"")));
    web.stopped();
    finish(&package);
}

/// WTOAST-04 (BH), the web monitor's part, on the test's clock: as a toast
/// that says that a session needs attention or ended is first shown in
/// full, the bell rings in each web view that has room for it, also where
/// that one shows it a moment later. It rings in none that is hidden or has
/// no spot, also when that one shows the toast later, and nowhere twice. A
/// web view whose Snapshot mode is on rings once for each toast that waits
/// for it, as it comes to wait, and not again when that toast shows.
#[test]
fn wtoast_04_the_bell_rings_once_in_each_web_view_that_can_show_the_toast() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let titles = ["Amber", "Beryl", "Coral"];
    let [amber, beryl, coral] = titles.map(|title| watched(&package, title));
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut pages = [(); 4].map(|()| (Page::open(&browser, SIZE.0, SIZE.1), 0));
    let away = json!({ "visible": false, "focused": false });
    pages[3].0.presents(SIZE.0, SIZE.1, &away);
    let settle = |pages: &mut [(Page, u64); 4]| {
        for (page, ids) in pages {
            settled(page, ids);
        }
    };
    settle(&mut pages);

    raises(&package, &mut pages[0].0, "Amber", &amber);
    for (page, _) in &mut pages[..3] {
        page.is_shown_toast("Amber");
    }
    let first = pages[0].0.toast["id"].clone();
    pages[2].0.answers_toast("toast_blocked");
    settle(&mut pages);
    assert!(pages.iter().all(|(page, _)| page.bells.is_empty()));
    pages[0].0.answers_toast("toast_shown");
    settle(&mut pages);
    pages[1].0.answers_toast("toast_shown");
    pages[2].0.answers_toast("toast_shown");
    pages[3].0.reports(SIZE.0, SIZE.1);
    pages[3].0.is_shown_toast("Amber");
    pages[3].0.answers_toast("toast_shown");
    settle(&mut pages);
    let bells = |pages: &[(Page, u64); 4]| pages.each_ref().map(|(page, _)| page.bells.clone());
    let once = [first.clone()].to_vec();
    assert_eq!(bells(&pages), [once.clone(), once.clone(), vec![], vec![]]);
    pages[0].0.answers_toast("toast_dismissed");

    // The first holds its toasts back. One shows elsewhere, and one waits.
    raises(&package, &mut pages[0].0, "Beryl", &beryl);
    for (page, _) in &mut pages {
        page.is_shown_toast("Beryl");
    }
    let second = pages[0].0.toast["id"].clone();
    pages[0].0.holds_toast();
    settle(&mut pages);
    let held = vec![first.clone(), second.clone()];
    assert_eq!(bells(&pages), [held.clone(), once.clone(), vec![], vec![]]);
    raises(&package, &mut pages[0].0, "Coral", &coral);
    settle(&mut pages);
    let held = [held, vec![second.clone()]].concat();
    assert_eq!(bells(&pages), [held.clone(), once, vec![], vec![]]);

    // The mode ends: what it rang for shows in silence.
    pages[0].0.reports(SIZE.0, SIZE.1);
    for (page, _) in &mut pages {
        page.answers_toast("toast_shown");
    }
    settle(&mut pages);
    web.move_clock(&clock, SHOWN);
    for (page, _) in &mut pages {
        page.is_shown_toast("Coral");
        page.answers_toast("toast_shown");
    }
    settle(&mut pages);
    let third = pages[0].0.toast["id"].clone();
    let others = [second, third].to_vec();
    let seen = [[first].to_vec(), others.clone()].concat();
    assert_eq!(bells(&pages), [held, seen, others.clone(), others]);
    web.stopped();
    finish(&package);
}
