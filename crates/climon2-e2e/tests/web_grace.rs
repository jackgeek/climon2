//! #1369 (spec #1300): control follows showing in the web monitor, at the
//! Web layer: the packaged web monitor beside real sessions, a terminal
//! that is attached to one, and browser stand-ins, with no browser. The
//! scenarios are WSEL-04, WSEL-05 and WSEL-06 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`). Every
//! expectation is written here from those rows, from ADR 0019, from
//! resolutions #238 (items 6 to 8, 10 to 12 and 14), #239 (items 6 and 7),
//! #915 (items 5 to 8 and 10) and #1137, and from the web view protocol's
//! pages of `session_select`, `session_take_control`, `selection` and
//! `show`, never taken from the code under test.
//!
//! The 15 seconds are the web monitor's clock, which the test moves: no
//! test here waits for time to pass. A release archive has no such clock,
//! and no session daemon that withholds a capability, so the tests that
//! need either do not run against one.
//!
//! A web view comes back to a session by itself in two ways here: the
//! session goes back to the web view that held it before, and the
//! session's daemon hands control back. That a page which connects again
//! resumes its session is #1388's (`web_resume.rs`), and where a page opens
//! is #1370's.
//! That a return after a yield takes the session only when nobody
//! controlled it since is held with real session daemons on the monitor
//! library that the web monitor runs (`holders_library.rs`,
//! `yielding_library.rs`).

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{Terminal, give_up, rerun_outside};
use serde_json::{Value, json};
use std::path::Path;
use support::{
    Package, detach,
    library::archive,
    remote::{
        TAKE_CONTROL, VIEWED_ELSEWHERE, finish, ordinary, sessions_until, shows, watched,
        watched_without,
    },
    scripted,
    view::{Page, gets, got, says},
    web::{pair, stopped_clock},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

const IN_TERMINAL: &str = "SIZE 24 80";

/// The web monitor's grace, in milliseconds of its clock.
const GRACE: u64 = 15_000;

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

/// What `page` is told once the web monitor's library has attended to
/// every web view twice more: asking for a session that is not listed is
/// answered by the library, after all that it did before.
fn settled(page: &mut Page, id: u64) {
    let gone = json!({ "code": "gone", "text": null });
    assert_eq!(page.selects(id, "0000"), gone);
    assert_eq!(page.selects(id + 1, "0000"), gone);
    page.caught_up();
}

/// `c2 attach` to the session `id` in a terminal of its own, once it
/// shows the session at that terminal's size: it controls it.
fn attach(package: &Package, id: &str) -> Terminal {
    let mut command = package.command("c2");
    command.args(["attach", id]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    terminal.wait_for_text(IN_TERMINAL).unwrap();
    terminal
}

/// WSEL-04 (H7, PS10-11, Y1-2, Y8), on the test's clock. The web view
/// that holds a session loses its connection, in the middle of a paste.
/// For 14.999 seconds nothing changes: the web monitor controls the
/// session, another web view that has it selected shows the take control
/// screen, and the session is sent nothing, the paste least of all. At 15
/// seconds the session goes to the web view that held it before and
/// still has it selected, which is told so and sent a `show` at its own
/// size, as by a choice. With no such web view the web monitor yields at
/// 15 seconds and not before. A web view that switches away on purpose
/// has no grace: the session goes back at once, or is yielded at once.
#[test]
fn wsel_04_control_is_kept_for_15_seconds_after_the_holder_is_lost_and_no_longer() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut second = Page::open(&browser, 90, 20);
    assert_eq!(second.selects(1, &alpha), Value::Null);
    second.shown(1, &alpha, (90, 20), "SIZE 20 90");
    second.acks();
    second.controls();
    let mut first = Page::open(&browser, 120, 40);
    assert_eq!(first.selects(1, &alpha), Value::Null);
    first.shown(1, &alpha, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    first.types(1, "a");
    gets(&package, "Alpha", "a");
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);

    // The holder is lost with a paste under way.
    first.begins_paste(2, &alpha, 1);
    first.sends_part(2, 0, "PASTED");
    drop(first);
    connected(&package, 1);
    web.move_clock(&clock, GRACE - 1);
    settled(&mut second, 2);
    assert_eq!(second.selection["view"], "placeholder");
    assert_eq!(second.show["restoration"], 1);
    assert_eq!(held(&package, &alpha), (1, true));
    assert_eq!(got(&package, "Alpha"), "a");
    web.move_clock(&clock, GRACE);
    second.shown(2, &alpha, (90, 20), "SIZE 20 90");
    second.acks();
    second.controls();
    assert_eq!(second.selection["session"], alpha);
    second.types(2, "b");
    gets(&package, "Alpha", "ab");
    assert_eq!(held(&package, &alpha), (1, true));

    // No web view has it selected: the web monitor yields, at 15 seconds.
    let mut third = Page::open(&browser, 100, 30);
    third.caught_up();
    drop(second);
    connected(&package, 1);
    web.move_clock(&clock, 2 * GRACE - 1);
    settled(&mut third, 1);
    assert_eq!(held(&package, &alpha), (1, true));
    web.move_clock(&clock, 2 * GRACE);
    held_as(&package, &alpha, (0, false));
    assert_eq!(got(&package, "Alpha"), "ab");

    // A deliberate switch: the session goes back at once.
    assert_eq!(third.selects(3, &alpha), Value::Null);
    third.shown(1, &alpha, (100, 30), "SIZE 30 100");
    third.acks();
    third.controls();
    let mut fourth = Page::open(&browser, 120, 40);
    assert_eq!(fourth.selects(1, &alpha), Value::Null);
    fourth.shown(1, &alpha, (120, 40), "SIZE 40 120");
    assert_eq!(third.loses(&alpha), VIEWED_ELSEWHERE);
    assert_eq!(fourth.selects(2, &beta), Value::Null);
    fourth.shown(2, &beta, (120, 40), "SIZE 40 120");
    third.shown(2, &alpha, (100, 30), "SIZE 30 100");
    third.acks();
    third.controls();
    third.types(2, "c");
    gets(&package, "Alpha", "abc");
    assert_eq!(held(&package, &alpha), (1, true));
    // And with no web view that has it selected it is yielded at once:
    // the one that left it for Beta has no claim to it.
    assert_eq!(third.selects(4, &beta), Value::Null);
    third.shown(3, &beta, (100, 30), "SIZE 30 100");
    held_as(&package, &alpha, (0, false));
    assert_eq!(fourth.loses(&beta), VIEWED_ELSEWHERE);
    assert_eq!(got(&package, "Alpha"), "abc");
    assert_eq!(got(&package, "Beta"), "");

    let log = web.log();
    for text in ["PASTED", "SIZE 20 90", "SIZE 30 100"] {
        assert!(!log.contains(text), "{text}: {log}");
    }
    web.stopped();
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WSEL-05 (H6, PS12, Y6-7, Y10, BH). A session that comes back to a web
/// view by itself is taken from nobody: while a terminal's client
/// controls it, the web view it goes back to shows the take control
/// screen, and the terminal goes on typing. A session that nobody took
/// meanwhile is shown again by itself. Take control, a choice by hand,
/// always takes it. A session whose daemon does not offer `yield-v1`
/// stays controlled by the web monitor when its web view leaves it, and a
/// choice by hand shows it again.
#[test]
fn wsel_05_a_return_takes_a_session_from_nobody_and_a_choice_always_takes_it() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let older = watched_without(&package, "Older", Path::new("yield-v1"));
    let (web, _clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut second = Page::open(&browser, 90, 20);
    assert_eq!(second.selects(1, &alpha), Value::Null);
    second.shown(1, &alpha, (90, 20), "SIZE 20 90");
    second.acks();
    second.controls();
    let mut first = Page::open(&browser, 120, 40);
    assert_eq!(first.selects(1, &alpha), Value::Null);
    first.shown(1, &alpha, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);

    // Nobody took it meanwhile: it is shown again by itself.
    assert_eq!(first.selects(2, &beta), Value::Null);
    first.shown(2, &beta, (120, 40), "SIZE 40 120");
    second.shown(2, &alpha, (90, 20), "SIZE 20 90");
    second.acks();
    second.controls();
    second.types(2, "a");
    gets(&package, "Alpha", "a");

    // A terminal's client took it meanwhile: it comes back to the take
    // control screen, and the terminal keeps it.
    assert_eq!(first.selects(3, &alpha), Value::Null);
    first.shown(3, &alpha, (120, 40), "SIZE 40 120");
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);
    let mut terminal = attach(&package, &alpha);
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);
    assert_eq!(first.selects(4, &beta), Value::Null);
    first.shown(4, &beta, (120, 40), "SIZE 40 120");
    settled(&mut second, 2);
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);
    assert_eq!(second.show["restoration"], 2);
    second.types(2, "LOST");
    terminal.wait_for_input_ready().unwrap();
    terminal.send("b").unwrap();
    gets(&package, "Alpha", "ab");
    assert!(terminal.screen().contains(IN_TERMINAL));
    assert!(!terminal.screen().contains(VIEWED_ELSEWHERE));

    // The choice by hand takes it.
    assert_eq!(second.takes(4, &alpha), Value::Null);
    second.shown(3, &alpha, (90, 20), "SIZE 20 90");
    shows(&mut terminal, VIEWED_ELSEWHERE);
    second.acks();
    second.controls();
    second.types(3, "c");
    gets(&package, "Alpha", "abc");

    // A daemon without the capability: control is kept when the web view
    // leaves the session, where Beta, left the same way, is yielded.
    assert_eq!(first.selects(5, &older), Value::Null);
    first.shown(5, &older, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    held_as(&package, &beta, (0, false));
    assert_eq!(first.selects(6, &beta), Value::Null);
    first.shown(6, &beta, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    assert_eq!(
        first.selects(7, "0000"),
        json!({ "code": "gone", "text": null })
    );
    assert_eq!(held(&package, &older), (1, true));
    // A choice by hand shows it again, and it takes what is typed.
    assert_eq!(first.selects(8, &older), Value::Null);
    first.shown(7, &older, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    first.types(7, "o");
    gets(&package, "Older", "o");
    held_as(&package, &beta, (0, false));
    assert_eq!(held(&package, &older), (1, true));
    assert_eq!(got(&package, "Beta"), "");

    terminal.send(TAKE_CONTROL).unwrap();
    give_up::wait_for("the terminal to control its session", || {
        let screen = terminal.screen();
        (screen.contains(IN_TERMINAL) && !screen.contains(VIEWED_ELSEWHERE)).then_some(())
    });
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);
    detach(&mut terminal, &alpha);
    web.stopped();
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WSEL-06 (PS6-8, PS14), on the test's clock. With every web view closed
/// the web monitor yields what it held when the grace is over, and runs
/// on however long nobody comes: a day later it serves a new web view,
/// which finds the yielded session running, with what it said meanwhile,
/// and its state as the session reported it meanwhile. A web monitor that
/// is killed outright leaves its sessions to the rules of every monitor:
/// a kept session runs on with no controller, and an ordinary session,
/// whose last participant went without leaving, ends.
#[test]
fn wsel_06_a_web_monitor_with_no_web_view_holds_nothing_and_runs_on() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let kept = watched(&package, "Kept");
    let plain = ordinary(&package, "Plain");
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    assert_eq!(page.selects(1, &kept), Value::Null);
    page.shown(1, &kept, (120, 40), "SIZE 40 120");
    page.acks();
    page.controls();
    page.types(1, "k");
    gets(&package, "Kept", "k");
    drop(page);
    connected(&package, 0);
    web.move_clock(&clock, GRACE);
    held_as(&package, &kept, (0, false));

    // Nobody comes for a day.
    const DAY: u64 = 24 * 60 * 60 * 1000;
    says(&package, "Kept", "said-alone");
    web.move_clock(&clock, DAY);
    assert!(web.runs());
    assert_eq!(held(&package, &kept), (0, false));
    assert_eq!(held(&package, &plain), (0, false));

    // The yielded session ran on, and the web monitor heard it.
    let mut page = Page::open(&browser, 120, 40);
    page.until("the sessions", |page| page.titles.len() == 2);
    assert_eq!(page.titles[&kept], "Kept");
    assert_eq!(page.selects(1, &kept), Value::Null);
    page.shown(1, &kept, (120, 40), "SIZE 40 120");
    page.until("what it said alone", |page| page.shows("said-alone"));
    page.acks();
    page.controls();
    page.types(1, "l");
    gets(&package, "Kept", "kl");

    // Killed outright while it holds a kept session, and an ordinary one.
    let mut other = Page::open(&browser, 90, 20);
    assert_eq!(other.selects(1, &plain), Value::Null);
    other.shown(1, &plain, (90, 20), "SIZE 20 90");
    other.acks();
    other.controls();
    assert_eq!(held(&package, &kept), (1, true));
    assert_eq!(held(&package, &plain), (1, true));
    web.kill();
    let left = format!("{kept}.pty");
    sessions_until(&package, |sessions| sessions == [left.clone()]);
    held_as(&package, &kept, (0, false));
    assert_eq!(got(&package, "Kept"), "kl");

    // The web monitor that runs next finds the kept session, and takes
    // it when its user chooses it.
    let (web, _clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Laptop");
    let mut page = Page::open(&browser, 120, 40);
    assert_eq!(page.selects(1, &kept), Value::Null);
    page.shown(1, &kept, (120, 40), "SIZE 40 120");
    page.acks();
    page.controls();
    page.types(1, "m");
    gets(&package, "Kept", "klm");
    web.stopped();

    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}
