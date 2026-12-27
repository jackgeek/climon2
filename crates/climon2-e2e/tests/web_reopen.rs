//! #1370 (spec #1300): a page that its user opens or reloads goes to the
//! session that its paired browser showed last, at the Web layer: the
//! packaged web monitor beside real sessions, a terminal that is attached
//! to one, and browser stand-ins, with no browser. The scenario is WSEL-03
//! of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from that row, from resolutions #239 (item 5) and #1137, from the
//! words of the take control screen and from the web view protocol's Hello
//! section, never taken from the code under test. Nothing here needs time
//! to pass.
//!
//! What the page shows of it, and that the browser holds nothing of it, is
//! the Page layer's (`browser/tests/reopen.spec.ts`).

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{Terminal, browser_pairing::Browser, give_up, web::WebMonitor};
use serde_json::{Value, json};
use support::{
    Package, detach, kill_session,
    remote::{VIEWED_ELSEWHERE, finish, sessions_until, shows, watched},
    scripted,
    view::{Page, gets, got},
    web::{pair, paired, unhurried, unhurried_command},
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

/// `browser` opened by hand, at the size the scenarios give a page.
fn opened(browser: &Browser) -> Page {
    Page::by_hand(browser, 120, 40)
}

/// Holds that `page` shows no session once it was told of `listed`, and
/// that it was told of no error: it is on the sessions list.
fn on_the_list(page: &mut Page, listed: &str) {
    page.until("the sessions", |page| page.listed.contains_key(listed));
    page.caught_up();
    assert_eq!(page.selection["session"], Value::Null, "{}", page.selection);
    assert_eq!(page.selection["view"], "none");
    assert_eq!(page.selection["message"], Value::Null);
    assert_eq!(page.show, Value::Null, "nothing is shown");
    for text in &page.texts {
        assert!(!text.contains("\"type\":\"result\""), "{text}");
    }
}

/// `c2 attach` to the [`watched`] session `id` in a terminal of its own,
/// which controls it.
fn attach(package: &Package, id: &str) -> Terminal {
    let mut command = package.command("c2");
    command.args(["attach", id]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    terminal.wait_for_text("SIZE 24 80").unwrap();
    terminal
}

/// WSEL-03 (H1-3, P10): reloaded by hand, a page shows the session its
/// paired browser showed last and types in it, without a request. Opened
/// in a second tab, it takes that session from the first, which shows the
/// take control screen. A browser that showed none opens on the sessions
/// list, and once it chose the same session, that is where it goes too,
/// though the other browser shows it. What a browser showed last is the
/// last it chose, and outlives the web monitor.
#[test]
fn wsel_03_a_page_opened_by_hand_goes_to_the_session_its_browser_showed_last() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let web = unhurried(&package, "");
    let (phone, laptop) = (
        pair(&package, &web, "Phone"),
        pair(&package, &web, "Laptop"),
    );
    let mut first = opened(&phone);
    on_the_list(&mut first, &alpha);
    assert_eq!(first.selects(1, &beta), Value::Null);
    assert_eq!(first.selects(2, &alpha), Value::Null);
    first.controls();

    // Reloaded: the connection ends and the page connects anew.
    drop(first);
    let mut first = opened(&phone);
    first.shown(1, &alpha, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    first.types(1, "a");
    gets(&package, "Alpha", "a");

    // A second tab.
    let mut second = Page::by_hand(&phone, 90, 20);
    second.shown(1, &alpha, (90, 20), "SIZE 20 90");
    second.acks();
    second.controls();
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);
    first.types(1, "LOST");
    second.types(1, "b");
    gets(&package, "Alpha", "ab");

    // Another paired browser has its own last session: none, then this.
    let mut other = opened(&laptop);
    on_the_list(&mut other, &alpha);
    second.caught_up();
    assert_eq!(second.selection["view"], "live", "nothing was taken");
    assert_eq!(other.selects(1, &alpha), Value::Null);
    other.controls();
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);
    assert_eq!(second.takes(1, &alpha), Value::Null);
    assert_eq!(other.loses(&alpha), VIEWED_ELSEWHERE);
    drop(other);
    let mut other = opened(&laptop);
    other.shown(1, &alpha, (120, 40), "SIZE 40 120");
    other.controls();
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);

    // The file has it, and the log does not. With another web monitor on
    // the same file the page goes there again. Nobody remembers there that
    // the session was controlled here, so its user takes control.
    let last = |name: &str| {
        let browsers = paired(&package);
        let its = browsers.iter().find(|browser| browser["name"] == name);
        its.expect("it is paired")["shown"].clone()
    };
    assert_eq!(
        [last("Phone"), last("Laptop")],
        [json!(alpha), json!(alpha)]
    );
    let log = web.log();
    assert!(!log.contains("not saved"), "{log}");
    web.stopped();
    let web = WebMonitor::start(&package.isolation, &unhurried_command(&package, &["web"]))
        .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
    let mut first = opened(&phone);
    assert_eq!(first.loses(&alpha), NOT_CONTROLLED);
    assert_eq!(first.takes(1, &alpha), Value::Null);
    first.controls();

    web.stopped();
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WSEL-03 (H3; #1137): a page that is opened takes its session from no
/// other client. The terminal that controls it keeps it, and the page
/// shows the take control screen until its user presses Take control.
#[test]
fn wsel_03_a_page_opened_by_hand_takes_its_session_from_no_other_client() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let mut page = opened(&phone);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.controls();
    let mut terminal = attach(&package, &alpha);
    page.until("the loss", |page| page.selection["view"] == "placeholder");

    drop(page);
    let mut page = opened(&phone);
    page.until("the session", |page| page.selection["session"] == alpha);
    assert_eq!(page.selection["view"], "placeholder");
    page.caught_up();
    assert_eq!(page.selection["view"], "placeholder");
    assert_eq!(page.show, Value::Null);
    terminal.send("t").unwrap();
    gets(&package, "Alpha", "t");
    assert!(!terminal.screen().contains(VIEWED_ELSEWHERE));

    assert_eq!(page.takes(1, &alpha), Value::Null);
    page.controls();
    shows(&mut terminal, VIEWED_ELSEWHERE);
    assert_eq!(got(&package, "Alpha"), "t");

    web.stopped();
    terminal.send("t").unwrap();
    give_up::wait_for("the terminal to control its session", || {
        (!terminal.screen().contains(VIEWED_ELSEWHERE)).then_some(())
    });
    detach(&mut terminal, &alpha);
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WSEL-03: with the last session ended, a page opens on the sessions
/// list and is told of no error. A browser that was revoked and paired
/// again showed none.
#[test]
fn wsel_03_with_no_session_to_go_to_a_page_opens_on_the_sessions_list() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let mut page = opened(&phone);
    assert_eq!(page.selects(1, &beta), Value::Null);
    page.controls();
    drop(page);
    kill_session(&package, &beta);
    on_the_list(&mut opened(&phone), &alpha);

    let mut page = opened(&phone);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.controls();
    drop(page);
    let revoked = scripted(&package, "c2", &["web", "revoke", "Phone"]);
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
    let phone = pair(&package, &web, "Phone");
    on_the_list(&mut opened(&phone), &alpha);

    web.stopped();
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WSEL-03 (H5) beside retained history (WSEL-08): a session that ended
/// while a page showed it is still listed, with the history that page goes
/// on reading. A page that is opened then does not go to it: it opens on
/// the sessions list, with no error, and the first page reads on. The
/// history is there for a user who chooses it.
#[test]
fn wsel_03_a_session_that_ended_and_is_still_listed_is_not_gone_to() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let mut reading = opened(&phone);
    assert_eq!(reading.selects(1, &alpha), Value::Null);
    reading.shown(1, &alpha, (120, 40), "SIZE 40 120");
    reading.acks();
    reading.controls();
    finish(&package);
    reading.until("the history", |page| page.selection["view"] == "history");

    let mut page = opened(&phone);
    on_the_list(&mut page, &alpha);
    reading.caught_up();
    assert_eq!(reading.selection["view"], "history");
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.until("the history", |page| page.selection["view"] == "history");
    page.until("its text", |page| page.shows("SIZE 40 120"));

    // Reading it is not showing a session that a page can go back to.
    on_the_list(&mut opened(&phone), &alpha);
    web.stopped();
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}
