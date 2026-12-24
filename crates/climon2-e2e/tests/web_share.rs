//! #1368 (spec #1300): the web views of one web monitor share its
//! sessions, at the Web layer: the packaged web monitor beside real
//! sessions, a terminal that is attached to one, a monitor in a terminal,
//! and browser stand-ins, with no browser. The scenarios are WSEL-01 and
//! WSEL-09 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from resolution #239 (items 3, 4, 8 and 9), from
//! the owner's words for the take control screen and from the web view
//! protocol's pages of `session_select`, `session_take_control`,
//! `selection` and `show`, never taken from the code under test. Nothing
//! here needs time to pass.
//!
//! A web view's deliberate acts are two messages: `session_select`, which a
//! row, Next, Previous and a swipe all send, and `session_take_control`.
//! Which of them the page sends for each act is the Page layer's.
//!
//! That a session passes between two web views in the control period that
//! the web monitor already has is not seen from outside a session's daemon
//! and its controller. `holders_library.rs` proves it with real session
//! daemons, on the monitor library that the web monitor runs.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Terminal, give_up};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use support::{
    Package, detach,
    remote::{
        TAKE_CONTROL, VIEWED_ELSEWHERE, enter, finish, local_monitor, sessions_until, shows,
        watched,
    },
    view::{Page, gets, got, says},
    web::{pair, unhurried},
};

/// What the take control screen says of a session that nobody took from
/// this web view (owner's decision on #1455, item 6).
const NOT_CONTROLLED: &str = "This session is not controlled here.";

/// The size a [`watched`] session shows in the monitor of
/// [`local_monitor`]: its host less its top row.
const IN_MONITOR: &str = "SIZE 27 110";
const IN_TERMINAL: &str = "SIZE 24 80";

/// `c2 attach` to the [`watched`] session `id` in a terminal of its own,
/// once it shows the session at that terminal's size: it controls it.
fn attach(package: &Package, id: &str) -> Terminal {
    let mut command = package.command("c2");
    command.args(["attach", id]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    terminal.wait_for_text(IN_TERMINAL).unwrap();
    terminal
}

/// Waits until `client`, a terminal's client or a monitor in a terminal,
/// controls its session again, which shows `size` there.
fn controls(client: &mut Terminal, size: &str) {
    give_up::wait_for("the client to control its session", || {
        let screen = client.screen();
        (screen.contains(size) && !screen.contains(VIEWED_ELSEWHERE)).then_some(())
    });
}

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

/// WSEL-01 (H1-4, H8, BH): a web view's choice takes a session at once
/// from wherever it is held, with no second step. A session that nobody
/// controls, one that a terminal's `c2 attach` controls and one that a
/// monitor in a terminal controls are each taken by one `session_select`:
/// the terminal and the monitor show that the session is viewed elsewhere,
/// as after any Take control. A session that another web view shows is
/// taken by one `session_select` too: it has the new web view's size, the
/// web view that lost it is told the take control screen and its words,
/// is sent nothing more of the session, and what it types reaches no
/// session. Take control on that screen takes the session back from a
/// monitor and from a terminal; WSEL-09's test takes one that nobody
/// controls. No text of a session is in the web monitor's log.
#[test]
fn wsel_01_a_choice_takes_a_session_at_once_from_wherever_it_is_held() {
    let package = Package::new();
    // The monitor in a terminal controls the one session it finds.
    let gamma = watched(&package, "Gamma");
    let mut monitor = local_monitor(&package);
    enter(&mut monitor, "Gamma");
    controls(&mut monitor, IN_MONITOR);
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let mut terminal = attach(&package, &beta);
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut first = Page::open(&browser, 120, 40);

    // A session that nobody controls.
    assert_eq!(held(&package, &alpha), (0, false));
    assert_eq!(first.selects(1, &alpha), Value::Null);
    first.shown(1, &alpha, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    first.types(1, "a");
    gets(&package, "Alpha", "a");
    assert_eq!(held(&package, &alpha), (1, true));

    // A session that `c2 attach` controls.
    assert_eq!(first.selects(2, &beta), Value::Null);
    first.shown(2, &beta, (120, 40), "SIZE 40 120");
    shows(&mut terminal, VIEWED_ELSEWHERE);
    first.acks();
    first.controls();
    first.types(2, "b");
    gets(&package, "Beta", "b");

    // A session that a monitor in a terminal controls.
    assert_eq!(first.selects(3, &gamma), Value::Null);
    first.shown(3, &gamma, (120, 40), "SIZE 40 120");
    shows(&mut monitor, VIEWED_ELSEWHERE);
    first.acks();
    first.controls();
    first.types(3, "g");
    gets(&package, "Gamma", "g");

    // A session that another web view shows.
    let mut second = Page::open(&browser, 90, 20);
    assert_eq!(second.selects(1, &gamma), Value::Null);
    second.shown(1, &gamma, (90, 20), "SIZE 20 90");
    assert_eq!(first.loses(&gamma), VIEWED_ELSEWHERE);
    let sent = first.bytes.len();
    second.acks();
    second.controls();
    first.types(3, "LOST");
    second.types(1, "h");
    gets(&package, "Gamma", "gh");
    says(&package, "Gamma", "gamma-later");
    second.until("what Gamma says", |page| page.shows("gamma-later"));
    first.caught_up();
    assert_eq!(first.bytes.len(), sent, "it was sent more of the session");
    assert_eq!(first.show["restoration"], 3);
    assert_eq!(first.selection["view"], "placeholder");

    // Take control, of a session that a monitor in a terminal took.
    monitor.send(TAKE_CONTROL).unwrap();
    controls(&mut monitor, IN_MONITOR);
    assert_eq!(second.loses(&gamma), VIEWED_ELSEWHERE);
    assert_eq!(second.takes(2, &gamma), Value::Null);
    second.shown(2, &gamma, (90, 20), "SIZE 20 90");
    shows(&mut monitor, VIEWED_ELSEWHERE);
    second.acks();
    second.controls();
    second.types(2, "i");
    gets(&package, "Gamma", "ghi");

    // Take control, of a session that `c2 attach` took.
    assert_eq!(first.selects(4, &beta), Value::Null);
    first.shown(4, &beta, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    terminal.send(TAKE_CONTROL).unwrap();
    controls(&mut terminal, IN_TERMINAL);
    assert_eq!(first.loses(&beta), VIEWED_ELSEWHERE);
    assert_eq!(first.takes(5, &beta), Value::Null);
    first.shown(5, &beta, (120, 40), "SIZE 40 120");
    shows(&mut terminal, VIEWED_ELSEWHERE);
    first.acks();
    first.controls();
    first.types(5, "c");
    gets(&package, "Beta", "bc");

    assert_eq!(got(&package, "Alpha"), "a");
    assert_eq!(got(&package, "Gamma"), "ghi");
    // Nothing that Gamma wrote after it was lost came later either.
    let all = String::from_utf8_lossy(&first.bytes);
    assert!(!all.contains("gamma-later"), "{all}");

    let log = web.log();
    for text in ["gamma-later", "SIZE 20 90", "SIZE 40 120", "LOST"] {
        assert!(!log.contains(text), "{text}: {log}");
    }
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    terminal.send(TAKE_CONTROL).unwrap();
    controls(&mut terminal, IN_TERMINAL);
    detach(&mut terminal, &beta);
    monitor.send("\x1dx").unwrap();
    assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WSEL-09 (H9, BH): Take control on the take control screen acts once
/// however often it is pressed: three presses before any answer are one
/// takeover, one `show`, and each has its one result. It is for the
/// session that the web view selected, and not available for another. Once
/// the web view that took a session lets go of it, the other says that the
/// session is not controlled here, and takes nothing by itself until its
/// user presses Take control. Of two web views that ask for a session one
/// after the other the last one has it, and neither takes it back by itself. While a terminal's client
/// takes the session too, the last takeover wins, from either side, and
/// what a web view types at a session it lost reaches no session.
#[test]
fn wsel_09_take_control_acts_once_and_the_last_takeover_wins() {
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut first = Page::open(&browser, 120, 40);
    let mut second = Page::open(&browser, 90, 20);
    assert_eq!(first.selects(1, &alpha), Value::Null);
    first.shown(1, &alpha, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    first.types(1, "a");
    gets(&package, "Alpha", "a");
    assert_eq!(second.selects(1, &alpha), Value::Null);
    second.shown(1, &alpha, (90, 20), "SIZE 20 90");
    second.acks();
    second.controls();
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);

    // Take control is for the session the web view selected.
    let unavailable = json!({ "code": "unavailable", "text": null });
    assert_eq!(first.takes(2, &beta), unavailable);
    assert_eq!(first.takes(3, "0000"), unavailable);
    first.caught_up();
    assert_eq!(first.selection["view"], "placeholder");
    second.types(1, "b");
    gets(&package, "Alpha", "ab");

    // Pressed three times before any answer: one takeover.
    for id in 4..7 {
        first.presses(id, &alpha);
    }
    first.types(1, "LOST");
    for id in 4..7 {
        assert_eq!(first.result(id), Value::Null);
    }
    first.shown(2, &alpha, (120, 40), "SIZE 40 120");
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);
    first.acks();
    first.controls();
    second.types(1, "LOST");
    first.types(2, "c");
    gets(&package, "Alpha", "abc");
    first.caught_up();
    assert_eq!(first.show["restoration"], 2, "one takeover, one show");

    // The web view that took it lets go of it: nobody took it from the
    // other any more, which says so and takes nothing by itself.
    assert_eq!(first.selects(7, &beta), Value::Null);
    first.shown(3, &beta, (120, 40), "SIZE 40 120");
    second.until("its words", |page| {
        page.selection["message"] == NOT_CONTROLLED
    });
    assert_eq!(second.loses(&alpha), NOT_CONTROLLED);
    second.caught_up();
    assert_eq!(second.show["restoration"], 1);

    // Take control of a session that nobody controls.
    give_up::wait_for("Alpha to be controlled by nobody", || {
        (held(&package, &alpha) == (0, false)).then_some(())
    });
    assert_eq!(second.takes(2, &alpha), Value::Null);
    second.shown(2, &alpha, (90, 20), "SIZE 20 90");
    second.acks();
    second.controls();
    second.types(2, "d");
    gets(&package, "Alpha", "abcd");

    // They take it from each other, one after the other. Each step is
    // heard before the next: which pictures are sent when the requests
    // overlap is a matter of timing, and is held in the web monitor's own
    // tests, with a library they play.
    assert_eq!(first.selects(8, &alpha), Value::Null);
    first.shown(4, &alpha, (120, 40), "SIZE 40 120");
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);
    assert_eq!(second.takes(3, &alpha), Value::Null);
    second.shown(3, &alpha, (90, 20), "SIZE 20 90");
    second.acks();
    second.controls();
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);
    assert_eq!(first.selects(9, &alpha), Value::Null);
    first.shown(5, &alpha, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    assert_eq!(second.loses(&alpha), VIEWED_ELSEWHERE);
    second.types(3, "LOST");
    first.types(5, "e");
    gets(&package, "Alpha", "abcde");
    for page in [&mut first, &mut second] {
        page.caught_up();
    }
    assert_eq!(first.show["restoration"], 5);
    assert_eq!(first.selection["control"], "controlling");
    assert_eq!(second.selection["view"], "placeholder");
    assert_eq!(second.show["restoration"], 3);

    // A terminal's client takes it meanwhile, and the last takeover wins.
    let mut terminal = attach(&package, &alpha);
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);
    first.types(5, "LOST");
    assert_eq!(first.takes(10, &alpha), Value::Null);
    first.shown(6, &alpha, (120, 40), "SIZE 40 120");
    shows(&mut terminal, VIEWED_ELSEWHERE);
    first.acks();
    first.controls();
    first.types(6, "f");
    gets(&package, "Alpha", "abcdef");
    terminal.send(TAKE_CONTROL).unwrap();
    controls(&mut terminal, IN_TERMINAL);
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);
    first.types(6, "LOST");
    terminal.wait_for_input_ready().unwrap();
    terminal.send("g").unwrap();
    gets(&package, "Alpha", "abcdefg");
    for page in [&mut first, &mut second] {
        page.caught_up();
        assert_eq!(page.selection["view"], "placeholder");
    }
    assert_eq!(first.show["restoration"], 6);
    assert_eq!(second.show["restoration"], 3);
    assert_eq!(got(&package, "Beta"), "");

    detach(&mut terminal, &alpha);
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    finish(&package);
    package.assert_clean();
}
