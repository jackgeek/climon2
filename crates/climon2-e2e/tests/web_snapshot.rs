//! #1380 (spec #1300): the copy panel's snapshot, at the Web layer: the
//! packaged web monitor beside real sessions, and browser stand-ins, with
//! no browser. The scenarios are WTERM-08, what of it a web view is told,
//! and WMSG-05, for a snapshot, of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from resolution #1143 (W5) and from the web view
//! protocol's Parts and its pages of `snapshot_take`, `part` and
//! `part_ack`. What a user does in the copy panel is the Page layer's.
//!
//! Nothing here waits for time to pass.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    blanket::web::session_text,
    browser_signin::{Heard, VIOLATION},
};
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    remote::kept,
    view::{Page, says},
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// A web view's size.
const SIZE: (u16, u16) = (100, 24);

/// The most bytes of one message of the protocol, and the most parts that
/// are not acknowledged.
const MESSAGE_MOST: usize = 65_536;
const UNACKNOWLEDGED_MOST: usize = 8;

/// The monitor keeps the whole history of a [`printing`] session.
const ALL_KEPT: &str = "monitor.limits.history.max_rows = 40000\n\
    monitor.limits.memory.history_bytes_per_session = 60000000\n\
    monitor.limits.memory.history_bytes_total = 60000000\n";

/// What each row of [`printing`] says after its number: characters of two
/// columns and three bytes, and those that a message writes as two bytes.
/// No row wraps. The daemon does not tell a web monitor which rows of the
/// screen it had as it connected do, and the history tells of its own.
const WORDS: &str = "\"\\日日日日日日日日日日日日日日日日日日日日日日日日日日日日日日.";

/// What a session says once it is shown: a line of three rows. The first
/// ends in a blank, which is still there in the line.
fn meanwhile() -> String {
    let first = format!("said meanwhile {}", "on ".repeat(28));
    assert_eq!(first.len(), usize::from(SIZE.0) - 1);
    format!("{first}\u{65e5}\u{65e5}{} the end", "x".repeat(110))
}

/// The row `number` that the session `title` prints.
fn row(title: &str, number: usize) -> String {
    format!("{title}-{number} {WORDS}")
}

/// A session titled `title` that prints the rows 1 to `rows`, then each
/// text that [`says`] gives it as a row of its own, until [`ends`] says so.
fn printing(package: &Package, title: &str, rows: usize) -> String {
    session_text(title);
    session_text(WORDS);
    let home = package.isolation.home();
    let all: Vec<String> = (1..=rows)
        .map(|number| row(title, number) + "\r\n")
        .collect();
    fs::write(home.join(format!("{title}.rows")), all.concat()).unwrap();
    #[cfg(windows)]
    let script = support::programs::named("saying", title);
    #[cfg(unix)]
    let script = format!(
        r#"printf '\033]7501;state=working\033\\\033]2;{title}\007'
        cat "$HOME/{title}.rows"
        until [ -e "$HOME/{title}.end" ]; do
        if [ -e "$HOME/{title}.say" ]; then
        printf '%s\r\n' "$(cat "$HOME/{title}.say")"; rm "$HOME/{title}.say"; fi
        sleep 0.05; done"#
    );
    kept(package, &script)
}

fn ends(package: &Package, title: &str) {
    fs::write(package.isolation.home().join(format!("{title}.end")), b"").unwrap();
}

/// The lines of the text that `parts` hold: rows that wrap are one line.
/// Their numbers go up from 0, only the last says that it is the last, and
/// none is empty.
fn lines(parts: &[Value], id: u64) -> Vec<String> {
    let mut lines = vec![String::new()];
    for (number, part) in parts.iter().enumerate() {
        let last = number + 1 == parts.len();
        let expected = json!({
            "type": "part", "id": id, "number": number, "rows": part["rows"], "last": last,
        });
        assert_eq!(*part, expected);
        let rows = part["rows"].as_array().unwrap();
        assert!(!rows.is_empty());
        for row in rows {
            let row = row.as_object().unwrap();
            assert_eq!(row.keys().collect::<Vec<_>>(), ["text", "wrapped"]);
            lines
                .last_mut()
                .unwrap()
                .push_str(row["text"].as_str().unwrap());
            if row["wrapped"] == false {
                lines.push(String::new());
            }
        }
    }
    lines
}

/// Reads the snapshot `id` to its end and acknowledges each part that has
/// one after it, from the one that `page` was sent `first`. Gives its lines
/// and its `result`.
fn reads(page: &mut Page, id: u64, first: usize) -> (Vec<String>, Value) {
    let mut number = first;
    loop {
        page.until("a part", |page| page.parts.len() > number);
        if page.parts[number]["last"] == true {
            break;
        }
        page.acknowledges_part(id, page.parts[number]["number"].as_u64().unwrap());
        number += 1;
    }
    let result = page.whole_result(id);
    (lines(&page.parts[first..], id), result)
}

/// The lines of `all` that hold anything.
fn said(all: &[String]) -> Vec<&str> {
    all.iter()
        .map(String::as_str)
        .filter(|line| !line.is_empty())
        .collect()
}

fn refused(code: &str) -> Value {
    json!({ "code": code, "text": null })
}

/// WTERM-08 (W5) and WMSG-05 (W4) for a snapshot: the whole screen and
/// history of a session come as plain text in parts, no more than eight of
/// them before the first is acknowledged. Meanwhile the session's output, a
/// ping and another request pass, a second snapshot is refused, and the
/// first is not over. Asked again it is a new one. A snapshot whose
/// connection is lost goes on nowhere, and an acknowledgement of a part
/// that was not sent closes the socket.
#[test]
fn wmsg_05_a_snapshot_comes_in_parts_and_is_the_whole_session() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    const ROWS: usize = 9000;
    let package = Package::new();
    let alpha = printing(&package, "Alpha", ROWS);
    let web = unhurried(&package, ALL_KEPT);
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.draws(&format!("Alpha-{ROWS} "));

    page.asks_snapshot(2, &alpha);
    page.until("eight parts", |page| {
        page.parts.len() == UNACKNOWLEDGED_MOST
    });
    page.caught_up();
    says(&package, "Alpha", &meanwhile());
    page.until("what Alpha says", |page| page.shows("said meanwhile"));
    page.acks();
    assert_eq!(page.selects(3, "0000")["code"], "gone");
    page.asks_snapshot(4, &alpha);
    assert_eq!(page.result(4), refused("busy"));
    page.caught_up();
    assert_eq!(
        page.parts.len(),
        UNACKNOWLEDGED_MOST,
        "none is acknowledged"
    );
    assert!(!page.is_answered(2));

    // One acknowledgement stands for all of them, and makes room for as many.
    page.acknowledges_part(2, 7);
    page.until("eight more", |page| {
        page.parts.len() == 2 * UNACKNOWLEDGED_MOST
    });
    page.caught_up();
    assert_eq!(page.parts.len(), 2 * UNACKNOWLEDGED_MOST);
    page.acknowledges_part(2, 8);
    page.until("the next", |page| {
        page.parts.len() == 2 * UNACKNOWLEDGED_MOST + 1
    });
    page.caught_up();
    assert_eq!(page.parts.len(), 2 * UNACKNOWLEDGED_MOST + 1);
    let mut number = 9;
    while page.parts.last().unwrap()["last"] != true {
        page.acknowledges_part(2, number);
        number += 1;
        page.caught_up();
    }
    let done = json!({ "type": "result", "id": 2, "error": null, "older_omitted": false });
    assert_eq!(page.whole_result(2), done);
    let rows: Vec<String> = (1..=ROWS).map(|number| row("Alpha", number)).collect();
    let snapshot = lines(&page.parts, 2);
    assert_eq!(said(&snapshot), rows, "as it was when it was asked for");
    assert!(page.texts.iter().all(|text| text.len() <= MESSAGE_MOST));

    // Refresh.
    let before = page.parts.len();
    page.asks_snapshot(5, &alpha);
    let (snapshot, result) = reads(&mut page, 5, before);
    assert_eq!(result["error"], Value::Null);
    let last = said(&snapshot);
    assert_eq!(last.len(), ROWS + 1);
    assert_eq!(last.last(), Some(&&*meanwhile()));

    // The connection is lost between two parts.
    page.asks_snapshot(6, &alpha);
    let before = page.parts.len();
    page.until("a part", |page| page.parts.len() > before);
    drop(page);
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.draws("said meanwhile");
    page.caught_up();
    assert_eq!(page.parts, [Value::Null; 0], "none is resumed");
    page.asks_snapshot(2, &alpha);
    page.until("eight parts", |page| {
        page.parts.len() == UNACKNOWLEDGED_MOST
    });
    page.acknowledges_part(2, 8);
    let closed = loop {
        let Heard::Frame(frame) = page.view.hear() else {
            panic!("no close");
        };
        if let Some(code) = frame.close_code() {
            break code;
        }
    };
    assert_eq!(closed, VIOLATION);

    let log = web.log();
    assert!(
        !log.contains(WORDS) && !log.contains("said meanwhile"),
        "{log}"
    );
    web.stopped();
    ends(&package, "Alpha");
    package.assert_clean();
}

/// WTERM-08 (W5): a snapshot holds at most `web.limits.show_bytes`, its
/// newest rows, and says that older ones are left out.
#[test]
fn wterm_08_a_snapshot_is_cut_from_its_oldest_rows_at_the_limit() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    const MOST: usize = 1_048_576;
    const ROWS: usize = 9000;
    let package = Package::new();
    let alpha = printing(&package, "Alpha", ROWS);
    let web = unhurried(
        &package,
        &format!("web.limits.show_bytes = {MOST}\n{ALL_KEPT}"),
    );
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.draws(&format!("Alpha-{ROWS} "));
    page.asks_snapshot(2, &alpha);
    let (snapshot, result) = reads(&mut page, 2, 0);
    let cut = json!({ "type": "result", "id": 2, "error": null, "older_omitted": true });
    assert_eq!(result, cut);
    let text: usize = snapshot.iter().map(String::len).sum();
    assert!(text <= MOST, "{text}");
    assert!(text > MOST / 2, "no more is left out than must be: {text}");
    let kept = said(&snapshot);
    let first = ROWS + 1 - kept.len();
    let rows: Vec<String> = (first..=ROWS).map(|number| row("Alpha", number)).collect();
    assert_eq!(kept, rows);
    web.stopped();
    ends(&package, "Alpha");
    package.assert_clean();
}

/// WTERM-08: a web view gets a snapshot of the session that it shows and of
/// no other. One whose session another web view takes is sent no more of
/// it, and its snapshot is over.
#[test]
fn wterm_08_a_snapshot_is_of_the_session_that_the_web_view_shows() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    const ROWS: usize = 9000;
    let package = Package::new();
    let alpha = printing(&package, "Alpha", ROWS);
    let beta = printing(&package, "Beta", 1);
    let web = unhurried(&package, ALL_KEPT);
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    page.asks_snapshot(1, &alpha);
    assert_eq!(page.result(1), refused("unavailable"), "it selected none");
    assert_eq!(page.selects(2, &alpha), Value::Null);
    page.draws(&format!("Alpha-{ROWS} "));
    page.asks_snapshot(3, &beta);
    assert_eq!(page.result(3), refused("unavailable"));

    page.asks_snapshot(4, &alpha);
    page.until("eight parts", |page| {
        page.parts.len() == UNACKNOWLEDGED_MOST
    });
    let mut other = Page::open(&browser, SIZE.0, SIZE.1);
    assert_eq!(other.selects(1, &alpha), Value::Null);
    other.draws(&format!("Alpha-{ROWS} "));
    page.loses(&alpha);
    assert_eq!(page.result(4), refused("unavailable"));
    page.acknowledges_part(4, 7);
    page.caught_up();
    assert_eq!(page.parts.len(), UNACKNOWLEDGED_MOST);
    page.asks_snapshot(5, &alpha);
    assert_eq!(page.result(5), refused("unavailable"));
    other.asks_snapshot(2, &alpha);
    let (snapshot, _) = reads(&mut other, 2, 0);
    assert_eq!(said(&snapshot).len(), ROWS);

    web.stopped();
    ends(&package, "Alpha");
    ends(&package, "Beta");
    package.assert_clean();
}

/// WTERM-08 (W5): the memory is the least that a session and a web view
/// can have, and the session's history has all of it. A snapshot is refused
/// for want of room, and the web view and its session go on.
#[test]
fn wterm_08_a_snapshot_is_refused_when_there_is_no_room() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    const ROWS: usize = 9000;
    // As WLIM-02's own test has it (`web_memory.rs`).
    const LEAST: u64 = 102_130_127;
    let package = Package::new();
    let alpha = printing(&package, "Alpha", 1);
    let web = unhurried(
        &package,
        &format!("monitor.limits.memory.total_bytes = {LEAST}\n{ALL_KEPT}"),
    );
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.draws("Alpha-1 ");
    // Its history grows until there is no room, and then loses its oldest
    // rows as others come.
    let rows: Vec<String> = (2..=ROWS).map(|number| row("Alpha", number)).collect();
    says(&package, "Alpha", &rows.join("\r\n"));
    page.draws(&format!("Alpha-{ROWS} "));
    for id in [2, 3] {
        page.asks_snapshot(id, &alpha);
        let answered = |page: &Page| page.is_answered(id) || !page.parts.is_empty();
        page.until("an answer", answered);
        assert_eq!(page.parts, [Value::Null; 0]);
        assert_eq!(page.result(id), refused("no_room"));
    }
    says(&package, "Alpha", "it goes on");
    page.draws("it goes on");
    web.stopped();
    ends(&package, "Alpha");
    package.assert_clean();
}
