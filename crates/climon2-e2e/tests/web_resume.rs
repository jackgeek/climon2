//! #1388 (spec #1300): a page that connects again by itself has its
//! session back if nobody took it, at the Web layer: the packaged web
//! monitor beside real sessions, a terminal that is attached to one, and
//! browser stand-ins, with no browser. The scenarios are WLOSS-10 and
//! WSEL-05 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from ADR 0019, from resolutions #239 (items 3 and
//! 5 to 7), #238 (items 11 and 12) and #1015 (items 7, 21 and 22), from the
//! words of the take control screen and from the web view protocol's Hello
//! section, never taken from the code under test.
//!
//! The 15 seconds of a lost web view are the web monitor's clock, which the
//! test moves: no test here waits for time to pass. A release archive has
//! no such clock, so the tests that need it do not run against one.
//!
//! What the page shows of it is the Page layer's
//! (`browser/tests/resume.spec.ts`).

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    Terminal, browser_pairing::Browser, browser_signin::Heard, give_up, rerun_outside,
    web::WebMonitor,
};
use serde_json::{Value, json};
use support::{
    Package, detach, kill_session,
    library::archive,
    remote::{VIEWED_ELSEWHERE, finish, sessions_until, watched},
    scripted,
    view::{Page, gets, got},
    web::{pair, stopped_clock, unhurried, unhurried_command},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// What the take control screen says of a session that nobody took while
/// the web view had it.
const NOT_CONTROLLED: &str = "This session is not controlled here.";

/// The web monitor's grace, in milliseconds of its clock.
const GRACE: u64 = 15_000;

/// The identifiers of two pages.
const FIRST: &str = "0123456789abcdef0123456789abcdef";
const SECOND: &str = "fedcba9876543210fedcba9876543210";

/// The size of the pages, and what a [`watched`] session shows at it.
const SIZE: (u16, u16) = (120, 40);
const AT_SIZE: &str = "SIZE 40 120";

/// How many `attachments` the daemon of session `id` has, and whether one
/// of them controls it.
fn held(package: &Package, id: &str) -> (u64, bool) {
    let sessions = package.list();
    let session = sessions.iter().find(|session| session["session_id"] == id);
    let state = &session.expect("the session is listed")["state"];
    (
        state["attachments"].as_u64().unwrap(),
        state["controlled"].as_bool().unwrap(),
    )
}

/// Waits until session `id` is held as `how` ([`held`]).
fn held_as(package: &Package, id: &str, how: (u64, bool)) {
    give_up::wait_for("the session to be held so", || {
        (held(package, id) == how).then_some(())
    });
}

/// Waits until `c2 web list` says that the browsers named here have so many
/// web views.
fn connected(package: &Package, counts: &[(&str, u64)]) {
    give_up::wait_for("the web monitor to count its web views", || {
        let listed = scripted(package, "c2", &["web", "list", "-j"]);
        assert_eq!(listed.status.code(), Some(0), "{listed:?}");
        let list: Value = serde_json::from_slice(&listed.stdout).unwrap();
        let browsers = list["browsers"].as_array().unwrap();
        let has = |(name, count): &(&str, u64)| {
            let mut named = browsers.iter().filter(|browser| browser["name"] == *name);
            named.next().unwrap()["views"] == *count
        };
        counts.iter().all(has).then_some(())
    });
}

/// The page `id` of `browser`, whose user chose `session`: it controls it.
fn showing(browser: &Browser, id: &str, session: &str) -> Page {
    let mut page = Page::again(browser, id, None, SIZE);
    assert_eq!(page.selects(1, session), Value::Null);
    page.shown(1, session, SIZE, AT_SIZE);
    page.acks();
    page.controls();
    page
}

/// The page `id` of `browser`, which connects again by itself after it
/// showed `session`.
fn back(browser: &Browser, id: &str, session: &str) -> Page {
    Page::again(browser, id, Some(session), SIZE)
}

/// Holds that `page` has `session` back: the first `selection` it is told
/// names it, and it is sent one `show`, at its size.
fn has(page: &mut Page, session: &str) {
    page.shown(1, session, SIZE, AT_SIZE);
    page.acks();
    page.controls();
    assert_eq!(selections(page)[0], *session);
}

/// The session of each `selection` that `page` was told, in order.
fn selections(page: &Page) -> Vec<Value> {
    let messages = page.texts.iter();
    let messages = messages.map(|text| serde_json::from_str::<Value>(text).unwrap());
    messages
        .filter(|message| message["type"] == "selection")
        .map(|message| message["session"].clone())
        .collect()
}

/// Holds that `page` shows the take control screen of `session` as nobody
/// took it from the page, and that nothing of the session comes to it.
fn refused(page: &mut Page, session: &str) {
    assert_eq!(page.loses(session), NOT_CONTROLLED);
    page.caught_up();
    assert_eq!(page.selection["view"], "placeholder");
    assert_eq!(page.show, Value::Null);
    assert_eq!(selections(page)[0], *session);
}

/// `c2 attach` to the session `id` in a terminal of its own, which
/// controls it.
fn attach(package: &Package, id: &str) -> Terminal {
    let mut command = package.command("c2");
    command.args(["attach", id]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    terminal.wait_for_text("SIZE 24 80").unwrap();
    terminal
}

fn ends(package: &Package) {
    finish(package);
    sessions_until(package, <[String]>::is_empty);
    package.assert_clean();
}

/// WLOSS-10 (L7, H6; Y8), on the test's clock. The page that holds a
/// session loses its connection and connects again by itself within 15
/// seconds: it is told of the session at once and sent a new `show`, and
/// types in it, without a request. Nobody saw the session change hands:
/// another tab that has it selected is told nothing, and the web monitor
/// held it all along. The same when the web monitor had not found the
/// connection lost yet: that one ends. Nothing happens later, when the 15
/// seconds would have been over.
#[test]
fn wloss_10_a_page_that_is_back_within_15_seconds_has_its_session_unseen() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let (mut web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let mut other = showing(&phone, SECOND, &alpha);
    let mut page = showing(&phone, FIRST, &alpha);
    assert_eq!(other.loses(&alpha), VIEWED_ELSEWHERE);
    page.types(1, "a");
    gets(&package, "Alpha", "a");
    other.caught_up();

    drop(page);
    connected(&package, &[("Phone", 1)]);
    let selected = selections(&other).len();
    web.move_clock(&clock, GRACE - 1);
    let mut page = back(&phone, FIRST, &alpha);
    has(&mut page, &alpha);
    page.types(1, "b");
    gets(&package, "Alpha", "ab");
    for page in [&mut page, &mut other] {
        page.caught_up();
    }
    web.move_clock(&clock, 2 * GRACE - 2);
    page.types(1, "c");
    gets(&package, "Alpha", "abc");
    assert_eq!(held(&package, &alpha), (1, true));

    // Its connection stands as far as the web monitor knows.
    let mut again = back(&phone, FIRST, &alpha);
    has(&mut again, &alpha);
    while page.view.hear() != Heard::Ended {}
    connected(&package, &[("Phone", 2)]);
    again.types(1, "d");
    gets(&package, "Alpha", "abcd");
    assert_eq!(held(&package, &alpha), (1, true));

    other.caught_up();
    assert_eq!(selections(&other).len(), selected, "it is told nothing");
    assert_eq!(other.selection["view"], "placeholder");
    assert_eq!(other.show["restoration"], 1);

    web.stopped();
    ends(&package);
}

/// WLOSS-10, WSEL-05 (H6, PS12, Y7), on the test's clock. After the 15
/// seconds the session was yielded. A page that connects again by itself
/// then has it back when nobody controlled it since. When a terminal's
/// client took it, and also when that has left it again, the page shows
/// the take control screen, and takes it once its user says so.
#[test]
fn wloss_10_after_the_15_seconds_a_session_comes_back_only_if_no_client_took_it() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let (mut web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let page = showing(&phone, FIRST, &alpha);
    drop(page);
    connected(&package, &[("Phone", 0)]);
    web.move_clock(&clock, GRACE);
    held_as(&package, &alpha, (0, false));
    let mut page = back(&phone, FIRST, &alpha);
    has(&mut page, &alpha);
    page.types(1, "a");
    gets(&package, "Alpha", "a");
    assert_eq!(held(&package, &alpha), (1, true));

    // Taken, and left again.
    drop(page);
    connected(&package, &[("Phone", 0)]);
    web.move_clock(&clock, 2 * GRACE);
    held_as(&package, &alpha, (0, false));
    let mut terminal = attach(&package, &alpha);
    let mut page = back(&phone, FIRST, &alpha);
    refused(&mut page, &alpha);
    terminal.wait_for_input_ready().unwrap();
    terminal.send("t").unwrap();
    gets(&package, "Alpha", "at");
    assert!(!terminal.screen().contains(VIEWED_ELSEWHERE));
    drop(page);
    connected(&package, &[("Phone", 0)]);
    detach(&mut terminal, &alpha);
    held_as(&package, &alpha, (0, false));
    let mut page = back(&phone, FIRST, &alpha);
    refused(&mut page, &alpha);
    assert_eq!(held(&package, &alpha), (0, false));

    assert_eq!(page.takes(1, &alpha), Value::Null);
    page.shown(1, &alpha, SIZE, AT_SIZE);
    page.acks();
    page.controls();
    page.types(1, "b");
    gets(&package, "Alpha", "atb");

    web.stopped();
    ends(&package);
}

/// WLOSS-10 (H2, H6), on the test's clock. Two tabs of one browser lose
/// their connections at once, one that shows the session and one that
/// shows its take control screen, and connect again by themselves. The
/// session goes to the tab that had it, though the other comes first,
/// within the 15 seconds and after them. A page of another paired browser
/// that gives the same identifier is no part of that.
#[test]
fn wloss_10_of_two_tabs_the_one_that_had_the_session_has_it_back() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let (mut web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    for late in [false, true] {
        let mut second = showing(&phone, SECOND, &alpha);
        let first = showing(&phone, FIRST, &alpha);
        assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);
        drop((first, second));
        connected(&package, &[("Phone", 0), ("Laptop", 0)]);
        if late {
            web.move_clock(&clock, GRACE);
            held_as(&package, &alpha, (0, false));
        }
        let mut same = back(&laptop, FIRST, &alpha);
        refused(&mut same, &alpha);
        let mut second = back(&phone, SECOND, &alpha);
        refused(&mut second, &alpha);
        assert_eq!(held(&package, &alpha), (u64::from(!late), !late));
        let mut first = back(&phone, FIRST, &alpha);
        has(&mut first, &alpha);
        for page in [&mut same, &mut second] {
            page.caught_up();
            assert_eq!(page.selection["view"], "placeholder");
        }
    }
    assert_eq!(got(&package, "Alpha"), "");
    web.stopped();
    ends(&package);
}

/// WLOSS-10 (H6), on the test's clock. While a page is gone the user of
/// another web view takes its session, within the 15 seconds or after
/// them. The page shows the take control screen when it connects again by
/// itself, while the other web view shows the session and also once that
/// has let go of it. The other web view is told nothing.
#[test]
fn wloss_10_a_session_that_another_web_view_took_does_not_come_back() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    for late in [false, true] {
        let package = Package::new();
        let alpha = watched(&package, "Alpha");
        let beta = watched(&package, "Beta");
        let (mut web, clock) = stopped_clock(&package, "");
        let phone = pair(&package, &web, "Phone");
        let laptop = pair(&package, &web, "Laptop");
        drop(showing(&phone, FIRST, &alpha));
        connected(&package, &[("Phone", 0)]);
        if late {
            web.move_clock(&clock, GRACE);
            held_as(&package, &alpha, (0, false));
        }
        let mut other = showing(&laptop, SECOND, &alpha);
        let mut page = back(&phone, FIRST, &alpha);
        refused(&mut page, &alpha);
        other.caught_up();
        assert_eq!(other.selection["view"], "live");
        assert_eq!(other.show["restoration"], 1);

        drop(page);
        connected(&package, &[("Phone", 0)]);
        assert_eq!(other.selects(2, &beta), Value::Null);
        other.shown(2, &beta, SIZE, AT_SIZE);
        held_as(&package, &alpha, (0, false));
        let mut page = back(&phone, FIRST, &alpha);
        refused(&mut page, &alpha);
        assert_eq!(held(&package, &alpha), (0, false));
        assert_eq!(got(&package, "Alpha"), "");
        web.stopped();
        ends(&package);
    }
}

/// WLOSS-10 beside WSEL-06: a web monitor that was started again knows of
/// no page what it held. A page that connects again by itself has its
/// session selected and shows the take control screen, and takes it from
/// nobody, though nobody controls it.
#[test]
fn wloss_10_a_web_monitor_that_was_started_again_gives_a_page_nothing_back() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let page = showing(&phone, FIRST, &alpha);
    web.stopped();
    drop(page);
    let web = WebMonitor::start(&package.isolation, &unhurried_command(&package, &["web"]))
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    let mut page = back(&phone, FIRST, &alpha);
    assert_eq!(page.loses(&alpha), NOT_CONTROLLED);
    page.caught_up();
    assert_eq!(page.show, Value::Null);
    assert_eq!(held(&package, &alpha), (0, false));
    assert_eq!(page.takes(1, &alpha), Value::Null);
    page.controls();

    web.stopped();
    ends(&package);
}

/// WLOSS-10 beside WSEL-08 and WSEL-11: what became of the session while
/// its page was gone. Of one that ended the page shows the history, and
/// one that was deleted leaves it with no session, and with no error.
#[test]
fn wloss_10_a_page_finds_its_session_ended_or_gone() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let page = showing(&phone, FIRST, &alpha);
    let other = showing(&phone, SECOND, &beta);
    drop((page, other));
    connected(&package, &[("Phone", 0)]);
    // Deleted by another page.
    let mut deleter = Page::open(&phone, 90, 20);
    deleter.lists(&beta, "title", &json!("Beta"));
    let offer = deleter.listed[&beta]["delete"].as_str().unwrap().to_owned();
    assert_eq!(deleter.deletes(1, &beta, &offer), Value::Null);
    deleter.unlists(&beta);
    let mut other = back(&phone, SECOND, &beta);
    other.until("its selection", |page| !page.selection.is_null());
    other.caught_up();
    assert_eq!(selections(&other), [Value::Null]);
    assert_eq!(other.show, Value::Null);
    for text in &other.texts {
        assert!(!text.contains("\"type\":\"result\""), "{text}");
    }

    kill_session(&package, &alpha);
    let mut page = back(&phone, FIRST, &alpha);
    page.until("the history", |page| page.selection["view"] == "history");
    page.until("its text", |page| page.shows(AT_SIZE));
    assert_eq!(page.selection["session"], alpha);

    web.stopped();
    ends(&package);
}

/// WLOSS-10 (L21, L22), on the test's clock. A tab that is hidden stays
/// connected and keeps its session for as long as it answers, a minute
/// here. Seen again it has the session as it was. Hidden while another tab
/// takes the session, it takes nothing by being seen again.
#[test]
fn wloss_10_a_hidden_tab_keeps_its_session_and_takes_none_when_it_is_seen_again() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let (mut web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let mut page = showing(&phone, FIRST, &alpha);
    let (columns, rows) = SIZE;
    let hidden = json!({ "visible": false, "focused": false, "presence": "covered" });
    page.presents(columns, rows, &hidden);
    // Each `ping` of the web monitor is answered.
    for pings in 1..=12 {
        web.move_clock(&clock, pings * 5000);
        page.until("the ping", |page| page.pings as u64 >= pings);
        page.caught_up();
    }
    assert_eq!(held(&package, &alpha), (1, true));
    page.reports(columns, rows);
    page.types(1, "a");
    gets(&package, "Alpha", "a");
    assert_eq!(page.show["restoration"], 1);

    page.presents(columns, rows, &hidden);
    let mut other = showing(&phone, SECOND, &alpha);
    assert_eq!(page.loses(&alpha), VIEWED_ELSEWHERE);
    page.reports(columns, rows);
    page.types(1, "LOST");
    page.caught_up();
    other.types(1, "b");
    gets(&package, "Alpha", "ab");
    assert_eq!(page.selection["view"], "placeholder");
    assert_eq!(other.selection["view"], "live");

    web.stopped();
    ends(&package);
}
