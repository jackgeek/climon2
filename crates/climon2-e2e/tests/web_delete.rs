//! #1373 (spec #1300): a session is deleted from a web view, with several
//! web views open, at the Web layer: the packaged web monitor beside real
//! sessions, and browser stand-ins, with no browser. The scenario is WSEL-11
//! of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`), with WSEL-03 and WSEL-08 for
//! a deleted session that was shown last and for its history. Every
//! expectation is written here from those rows, from resolution #1137, from
//! the words of the terminal monitor's confirmation and from the web view
//! protocol's pages, never taken from the code under test.
//!
//! What a web view was told is read until each step's own message came, and
//! nothing here waits for time to pass.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::rerun_outside;
use serde_json::{Value, json};
use support::{
    Package,
    between::Between,
    remote::{VIEWED_ELSEWHERE, finish, kept, listed, sessions_until, watched},
    view::{Page, gets, got},
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

const NOT_CONTROLLED: &str = "This session is not controlled here.";

fn refused(code: &str) -> Value {
    json!({ "code": code, "text": null })
}

/// The sessions that `page` lists, in the monitor's order: by group, the
/// newest change first, and by session ID.
fn order(page: &Page) -> Vec<String> {
    let mut rows: Vec<_> = page.listed.values().collect();
    rows.sort_by_key(|row| {
        let changed = std::cmp::Reverse(row["changed"].as_u64().unwrap());
        let session = row["session"].as_str().unwrap().to_owned();
        (row["order"].as_u64().unwrap(), changed, session)
    });
    let ids = rows.iter().map(|row| row["session"].as_str().unwrap());
    ids.map(str::to_owned).collect()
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

/// The user of `page` chooses `session`, which it shows then as its `show`
/// with the number `restoration`, and controls.
fn chooses(page: &mut Page, id: u64, session: &str) {
    assert_eq!(page.selects(id, session), Value::Null);
    page.until("the session", |page| {
        page.selection["session"] == session && page.show["session"] == session
    });
    page.acks();
    page.controls();
}

/// Reads until `page` has `session` selected and shows its take control
/// screen, and says why.
fn falls(page: &mut Page, session: &str) -> String {
    page.until("the neighbour", |page| page.selection["session"] == session);
    page.loses(session)
}

/// WSEL-11 (BH, W10): one of three running sessions is deleted, with a web
/// view that holds it, one that lost it to that one, one that holds its
/// neighbour and one that shows nothing. The offer names what will happen.
/// Nothing is begun by a request with another offer or by a second one. The
/// session's program ends, and nothing of it is listed or kept. The web
/// views that had it selected come to the neighbour and take it from
/// nobody: its program is asked for nothing, and the web view that holds it
/// types on. A page that opens where the deleted session was shown last goes
/// nowhere. The last session deleted leaves no selection.
#[test]
fn wsel_11_a_deleted_session_is_gone_everywhere_and_its_neighbour_is_taken_from_nobody() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    for title in ["Alpha", "Beta", "Gamma"] {
        watched(&package, title);
    }
    let web = unhurried(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let mut idle = Page::open(&phone, 80, 24);
    idle.until("three connected sessions", |page| {
        let running = page.listed.values().filter(|row| row["state"] == "running");
        running.count() == 3 && page.titles.values().all(|title| !title.is_empty())
    });
    let [above, deleted, below] = order(&idle).try_into().unwrap();
    let title = |id: &str| idle.titles[id].clone();
    let (gone_title, below_title) = (title(&deleted), title(&below));

    let mut second = Page::open(&laptop, 90, 20);
    chooses(&mut second, 1, &deleted);
    let mut first = Page::open(&phone, 120, 40);
    chooses(&mut first, 1, &deleted);
    assert_eq!(second.loses(&deleted), VIEWED_ELSEWHERE);
    let mut third = Page::open(&phone, 100, 30);
    chooses(&mut third, 1, &below);
    third.types(1, "a");
    gets(&package, &below_title, "a");

    let row = first.listed[&deleted].clone();
    assert_eq!(row["delete"], "terminate");
    assert_eq!(row["delete_label"], "Terminate and remove");
    assert_eq!(first.deletes(2, &deleted, "remove"), refused("conflict"));
    assert_eq!(first.deletes(3, "0000", "terminate"), refused("gone"));
    first.types(1, "b");
    gets(&package, &gone_title, "b");

    second.selection = Value::Null;
    assert_eq!(first.deletes(4, &deleted, "terminate"), Value::Null);
    let again = first.deletes(5, &deleted, "terminate");
    assert_ne!(again, Value::Null, "it is begun once");
    for page in [&mut first, &mut second, &mut third, &mut idle] {
        page.unlists(&deleted);
        assert_eq!(order(page), [above.clone(), below.clone()]);
    }
    assert_eq!(falls(&mut first, &below), NOT_CONTROLLED);
    assert_eq!(falls(&mut second, &below), NOT_CONTROLLED);
    assert_eq!(idle.selection["session"], Value::Null, "it had none");
    let of = |id: &str| id.replace('-', "");
    sessions_until(&package, |files| {
        !files.iter().any(|file| of(file).contains(&of(&deleted)))
    });
    assert!(!listed(&package).contains(&deleted));

    // What is typed at the neighbour's take control screen reaches nobody.
    first.types(1, "LOST");
    first.caught_up();
    third.types(1, "c");
    gets(&package, &below_title, "ac");
    assert_eq!(third.show["restoration"], 1, "it was drawn once");
    assert_eq!(held(&package, &below), (1, true));
    assert_eq!(first.show["session"], deleted, "nothing of the neighbour");
    // Its history went with it.
    assert_eq!(second.selects(2, &deleted), refused("gone"));
    let mut opened = Page::by_hand(&laptop, 120, 40);
    opened.lists(&below, "delete", &json!("terminate"));
    opened.caught_up();
    assert_eq!(opened.selection["session"], Value::Null);
    assert_eq!(opened.show, Value::Null);

    // With none below it a selection falls to the one before, which nobody
    // holds: it is not taken either.
    drop((second, opened));
    assert_eq!(idle.deletes(1, &below, "terminate"), Value::Null);
    for page in [&mut first, &mut third] {
        assert_eq!(falls(page, &above), NOT_CONTROLLED);
    }
    assert_eq!(held(&package, &above), (0, false), "nobody has it");
    assert_eq!(idle.deletes(2, &above, "terminate"), Value::Null);
    for page in [&mut first, &mut third] {
        page.until("no selection", |page| page.selection["view"] == "none");
        assert_eq!(page.selection["session"], Value::Null);
    }
    sessions_until(&package, <[String]>::is_empty);

    let log = web.log();
    for text in [gone_title.as_str(), below_title.as_str(), "LOST"] {
        assert!(!log.contains(text), "{text}: {log}");
    }
    web.stopped();
    package.assert_clean();
}

/// WSEL-11, WSEL-08: a session ends while its confirmation is open, so what
/// Delete does to it is another. The request that carries the first offer is
/// refused, and the session stays with its history. One with the new offer
/// removes it from every web view, and the history with it.
#[test]
fn wsel_11_a_session_that_ended_meanwhile_is_deleted_only_as_it_is_offered_now() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    #[cfg(windows)]
    let program = "kept-line";
    #[cfg(unix)]
    let program =
        "printf '\\033]2;Alpha\\007KEPT-LINE'; until [ -e \"$HOME/end\" ]; do sleep 0.05; done";
    let alpha = kept(&package, program);
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut first = Page::open(&browser, 80, 24);
    chooses(&mut first, 1, &alpha);
    first.until("its text", |page| page.shows("KEPT-LINE"));
    let mut second = Page::open(&browser, 90, 20);
    second.lists(&alpha, "delete", &json!("terminate"));

    std::fs::write(package.isolation.home().join("end"), b"").unwrap();
    second.lists(&alpha, "delete", &json!("remove"));
    assert_eq!(second.listed[&alpha]["delete_label"], "Remove");
    assert_eq!(second.deletes(1, &alpha, "terminate"), refused("conflict"));
    second.caught_up();
    assert_eq!(second.listed[&alpha]["delete"], "remove");
    first.until("its history", |page| page.selection["view"] == "history");
    assert!(first.shows("KEPT-LINE"));

    assert_eq!(second.deletes(2, &alpha, "remove"), Value::Null);
    for page in [&mut first, &mut second] {
        page.unlists(&alpha);
    }
    first.until("no selection", |page| page.selection["view"] == "none");
    assert_eq!(first.selects(2, &alpha), refused("gone"));
    assert_eq!(second.deletes(3, &alpha, "remove"), refused("gone"));

    web.stopped();
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WSEL-11 (BH): the connection to a session is lost, which is no proof that
/// it ended, so Delete still offers to terminate it. Once that is confirmed
/// the row stays, as a Delete under way, and another request is refused. The
/// web view that asked is lost too, and one that connects later finds the
/// Delete under way and asks for nothing. When the daemon can be reached the
/// session ends, and it is not listed any more.
#[test]
fn wsel_11_a_disconnected_session_is_deleted_once_its_daemon_is_reached() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let between = Between::on(&package, &alpha);
    let web = unhurried(
        &package,
        "monitor.limits.retry.initial_ms = 100\nmonitor.limits.retry.cap_ms = 100\n\
         monitor.limits.deadlines.start_ms = 600000\n\
         monitor.limits.deadlines.operation_ms = 600000",
    );
    let browser = pair(&package, &web, "Phone");
    let mut first = Page::open(&browser, 80, 24);
    chooses(&mut first, 1, &alpha);
    between.loses();
    first.until("its history", |page| page.selection["view"] == "history");
    assert_eq!(first.listed[&alpha]["delete"], "terminate");
    assert_eq!(first.deletes(2, &alpha, "terminate"), Value::Null);
    first.lists(&alpha, "delete", &json!("pending"));
    assert_eq!(first.listed[&alpha]["delete_label"], Value::Null);
    assert_eq!(first.deletes(3, &alpha, "terminate"), refused("conflict"));
    drop(first);

    let mut later = Page::open(&browser, 80, 24);
    later.lists(&alpha, "delete", &json!("pending"));
    between.mends();
    later.unlists(&alpha);
    assert_eq!(
        order(&later),
        std::slice::from_ref(&beta),
        "no other was deleted"
    );
    assert_eq!(later.listed[&beta]["delete"], "terminate");
    assert_eq!(listed(&package), [beta]);
    assert_eq!(got(&package, "Beta"), "");

    web.stopped();
    drop(between);
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}
