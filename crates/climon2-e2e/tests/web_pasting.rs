//! #1376 (spec #1300): a paste that travels in parts, and input that a
//! session cannot take, at the Web layer: the packaged web monitor beside a
//! real session, and a browser stand-in, with no browser. The scenarios are
//! WMSG-05, for a paste, and WTERM-06 of the web monitor acceptance
//! documents (`docs/for-humans/behaviour/web-monitor/`). Every expectation
//! is written here from those rows and from the web view protocol's Parts
//! and its pages of `paste`, `part`, `part_ack` and `input_discarded`.
//! What the page refuses before it sends anything is the Page layer's.
//!
//! A session that takes no input is one whose daemon is stopped: how fast
//! the machine is decides nothing.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser_signin::{Heard, VIOLATION},
    give_up,
};
use serde_json::{Value, json};
use support::{
    Package,
    frozen::Frozen,
    remote::{finish, watched},
    view::{Page, gets, got, says},
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The most bytes of one paste.
const PASTE_MOST: usize = 1_048_576;

/// No request to a session's daemon is given up while a test has it
/// stopped.
const PATIENT: &str = "[monitor.limits.deadlines]\noperation_ms = 600000\n";

/// `length` bytes of text that say at each place where they are, with a
/// character of three bytes in each line.
fn long(length: usize) -> String {
    let lines = (0..).map(|line| format!("{line:07}日abcdefghijklmnopqrstuvwxyz\n"));
    let mut text = String::with_capacity(length + 64);
    for line in lines {
        if text.len() + line.len() > length {
            break;
        }
        text.push_str(&line);
    }
    text.push_str(&"e".repeat(length - text.len()));
    text
}

/// `text` in pieces of `size` bytes or little less, each ending with a
/// whole character.
fn cut(mut text: &str, size: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    while text.len() > size {
        let (piece, rest) = text.split_at(text.floor_char_boundary(size));
        pieces.push(piece);
        text = rest;
    }
    pieces.push(text);
    pieces
}

/// WMSG-05 (W4, M19) and WTERM-06 (M22) for a paste: 1 MiB comes in parts,
/// each acknowledged. What the session writes, pings and other requests
/// pass between them, and the session is typed nothing before the last one.
/// Then it is typed all of it, bracketed once, and what is typed next comes
/// after. A run whose connection is lost is typed nowhere, and is not gone
/// on with on another. One byte more than 1 MiB is never taken.
#[test]
fn wmsg_05_a_paste_of_1_mib_comes_in_parts_and_arrives_whole() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, PATIENT);
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.shown(1, &alpha, (120, 40), "SIZE 40 120");
    page.acks();
    says(&package, "Alpha", "\u{1b}[?2004hbracketed");
    page.until("the mode", |page| page.shows("bracketed"));

    let text = long(PASTE_MOST);
    let pieces = cut(&text, 60_000);
    let (last, before) = pieces.split_last().unwrap();
    page.begins_paste(2, &alpha, 1);
    for (number, piece) in (0..).zip(before) {
        page.sends_part(2, number, piece);
    }
    says(&package, "Alpha", "meanwhile");
    page.until("what Alpha says", |page| page.shows("meanwhile"));
    page.caught_up();
    assert_eq!(page.selects(3, "0000")["code"], "gone");
    assert_eq!(got(&package, "Alpha"), "");
    assert_eq!(page.ends_paste(2, before.len() as u64, last), Value::Null);
    let typed = text.replace('\n', "\r");
    let mut all = format!("\u{1b}[200~{typed}\u{1b}[201~");
    // What is typed before all of it went would be refused.
    gets(&package, "Alpha", &all);
    page.types(1, "k");
    all.push('k');
    gets(&package, "Alpha", &all);
    assert_eq!(page.discarded, 0);

    // The connection is lost between two parts.
    page.begins_paste(4, &alpha, 1);
    page.sends_part(4, 0, "LOST");
    drop(page);
    let mut page = Page::open(&browser, 120, 40);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.shown(1, &alpha, (120, 40), "SIZE 40 120");
    page.acks();
    page.types(1, "l");
    all.push('l');
    gets(&package, "Alpha", &all);

    // One byte over the limit, in all.
    let id = 2;
    page.begins_paste(id, &alpha, 1);
    for (number, piece) in (0..).zip(before) {
        page.sends_part(id, number, piece);
    }
    let over = json!({
        "type": "part", "id": id, "number": before.len(),
        "text": format!("{last}!"), "last": true,
    });
    page.view.say(&over.to_string());
    let Heard::Frame(closed) = page.view.hear() else {
        panic!("no close");
    };
    assert_eq!(closed.close_code(), Some(VIOLATION));
    assert_eq!(got(&package, "Alpha"), all);

    let log = web.log();
    assert!(
        !log.contains("LOST") && !log.contains("abcdefghij"),
        "{log}"
    );
    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// WTERM-06 (M23): input comes faster than the session takes it. Nothing
/// slows the web view down. What the session had room for reaches it once
/// and in order; the rest is said to be discarded and never comes, also once
/// the session takes input again. The page can hear of the first that was
/// discarded while more of what it sent is still under way inside the web
/// monitor. The session may have room again for some of that, so what
/// reaches it can go on after a gap.
#[test]
fn wterm_06_input_that_a_session_cannot_take_is_discarded_and_said() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, PATIENT);
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.shown(1, &alpha, (120, 40), "SIZE 40 120");
    page.acks();
    page.types(1, "a");
    gets(&package, "Alpha", "a");

    // Keys and mouse reports in turn, so that no two wait as one.
    let stopped = Frozen::daemon(&package, &alpha);
    let mut sent = Vec::new();
    while page.discarded == 0 {
        assert!(sent.len() < 1000, "nothing was discarded");
        let input = format!("<{}>", sent.len());
        page.sends(1, (sent.len() % 2) as u8, &input);
        page.caught_up();
        sent.push(input);
    }
    drop(stopped);
    give_up::wait_for("the session to take input again", || {
        page.types(1, "z");
        page.caught_up();
        got(&package, "Alpha").ends_with('z').then_some(())
    });
    page.types(1, "k");
    let all = give_up::wait_for("the last key", || {
        let got = got(&package, "Alpha");
        got.ends_with('k').then_some(got)
    });
    // Each is looked for behind the one before it, so none is there twice,
    // none is out of order and none comes after what was typed later.
    let mut rest = all.trim_end_matches('k').trim_end_matches('z');
    rest = rest.strip_prefix('a').unwrap();
    let mut taken = 0;
    for input in &sent {
        if let Some(after) = rest.strip_prefix(input.as_str()) {
            (rest, taken) = (after, taken + 1);
        }
    }
    assert_eq!(rest, "", "{all:?} of {sent:?}");
    assert!(all.starts_with("a<0>"), "{all:?}");
    assert!(taken < sent.len(), "something was discarded");

    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// WTERM-06 (M22-23): a paste goes to its session as fast as that takes it,
/// and is whole. What is typed or pasted while part of it still has to go
/// is refused and said, and does not come later.
#[test]
fn wterm_06_nothing_is_typed_into_the_middle_of_a_paste() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, PATIENT);
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.shown(1, &alpha, (120, 40), "SIZE 40 120");
    page.acks();

    let text = long(300_000);
    let pieces = cut(&text, 60_000);
    let (last, before) = pieces.split_last().unwrap();
    let stopped = Frozen::daemon(&package, &alpha);
    page.begins_paste(2, &alpha, 1);
    for (number, piece) in (0..).zip(before) {
        page.sends_part(2, number, piece);
    }
    assert_eq!(page.ends_paste(2, before.len() as u64, last), Value::Null);
    page.types(1, "EARLY");
    page.until("that it is discarded", |page| page.discarded == 1);
    // Nor does Ctrl+Break overtake it (#2373), whatever the session's console has.
    page.breaks(1);
    page.until("that it is discarded too", |page| page.discarded == 2);
    let unavailable = json!({ "code": "unavailable", "text": null });
    assert_eq!(page.pastes(3, &alpha, 1, "EARLY"), unavailable);
    drop(stopped);
    let mut all = text.replace('\n', "\r");
    gets(&package, "Alpha", &all);
    page.types(1, "k");
    all.push('k');
    gets(&package, "Alpha", &all);
    assert_eq!(page.discarded, 2);

    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// #2114: a session is lost with a key unanswered, which may have arrived.
/// The web view that typed it says so in a toast that names the session,
/// and only that one: a page that shows another session is told of none. A
/// session lost with every key answered has no such toast.
#[test]
fn a_key_that_may_not_have_arrived_is_said_by_the_page_that_typed_it() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let [alpha, beta] = ["Alpha", "Beta"].map(|title| watched(&package, title));
    let web = unhurried(&package, PATIENT);
    let browser = pair(&package, &web, "Phone");
    let mut pages = [&alpha, &beta].map(|session| {
        let mut page = Page::open(&browser, 120, 40);
        assert_eq!(page.selects(1, session), Value::Null);
        page.shown(1, session, (120, 40), "SIZE 40 120");
        page.acks();
        page.types(1, "a");
        page
    });
    gets(&package, "Alpha", "a");
    gets(&package, "Beta", "a");

    let [first, second] = &mut pages;
    let stopped = Frozen::daemon(&package, &alpha);
    first.types(1, "b");
    first.caught_up();
    stopped.ends();
    first.until("the toast", |page| page.toast["kind"] == "unconfirmed");
    let said = "Some keys may not have reached Alpha. Check before typing them again.";
    assert_eq!(first.toast["text"], said);
    assert_eq!(first.toast["session"], json!(alpha));
    second.caught_up();
    assert_eq!(second.toast, Value::Null);
    assert_eq!(got(&package, "Alpha"), "a", "it is not sent again");

    Frozen::daemon(&package, &beta).ends();
    second.lists(&beta, "state", &json!("disconnected"));
    second.caught_up();
    assert_eq!(second.toast, Value::Null, "every key was answered");
    web.stopped();
    finish(&package);
}
