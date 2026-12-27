//! #1384 (spec #1300): web views count against the monitor's memory, at
//! the Web layer: the packaged web monitor beside real sessions and
//! browser stand-ins, with no browser. The scenario is WLIM-02 of the web
//! monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from that row, from resolution #1134 (items 3 to 7, 12 and 38),
//! from the monitor's operational limits and from the web view protocol's
//! close codes, never taken from the code under test.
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
    browser_signin::{CLOSE, Heard},
    give_up,
    web::WebMonitor,
};
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    remote::kept,
    scripted,
    view::{Page, closed, connects},
    web::{pair, refusal, refused, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

const SIZE: (u16, u16) = (80, 24);

/// What the monitor holds with one release loaded, whatever it shows: its
/// parser, the release and the room for one clipboard copy.
const HELD: u64 = 2_097_152 + 67_108_864 + 2_449_416;
/// What each session's client reserves: its library's share and its stack.
const CLIENT: u64 = 3_407_872 + 2_097_152;
/// The terminal model of a session at its largest, 500 columns by 200 rows,
/// with its first history.
const MODEL: u64 = 4_850_887 + 12_115_200;
/// What a web view reserves beside its `show`: 1 MiB of live bytes, a
/// message each way as its socket holds it, a paste of 1 MiB, 16 messages
/// that wait for the monitor, and the last of each of eight state messages.
const BESIDE: u64 = 1_048_576 + 2 * 69_632 + 1_048_576 + 16 * 65_536 + 8 * 65_536;
/// `web.limits.show_bytes` when nothing sets it.
const SHOW: u64 = 4_194_304;

/// The least `monitor.limits.memory.total_bytes` that holds one session and
/// one web view whose `show` has `show` bytes at most.
const fn least(show: u64) -> u64 {
    HELD + CLIENT + MODEL + BESIDE + show
}

/// A session titled `title` that prints the rows `<title>-1` to
/// `<title>-<rows>`, and ends once [`ends`] says so.
fn printing(package: &Package, title: &str, rows: u32) -> String {
    session_text(title);
    #[cfg(windows)]
    let script = support::programs::named("counting", &format!("{title} {rows}"));
    #[cfg(unix)]
    let script = format!(
        r#"printf '\033]7501;state=working\033\\\033]2;{title}\007'
        i=0; while [ $i -lt {rows} ]; do i=$((i+1)); printf '{title}-%s\r\n' $i; done
        until [ -e "$HOME/{title}.end" ]; do sleep 0.05; done"#
    );
    kept(package, &script)
}

fn ends(package: &Package, title: &str) {
    fs::write(package.isolation.home().join(format!("{title}.end")), b"").unwrap();
}

/// The number of the first row of the `title` session that `page` was shown,
/// of which the last is `last`. No row between them is missing.
fn first_row(page: &Page, title: &str, last: u32) -> u32 {
    let row = |row: &String| -> Option<u32> {
        let number = row.trim_end().strip_prefix(&format!("{title}-"))?;
        number.parse().ok()
    };
    let rows: Vec<u32> = page.all_rows().iter().filter_map(row).collect();
    assert_eq!(rows, Vec::from_iter(rows[0]..=last));
    rows[0]
}

/// Whether `page`, which just connected, is told anything. One that is not
/// is closed with 4006.
fn let_in(page: &mut Page) -> bool {
    let Heard::Frame(frame) = page.view.hear() else {
        panic!("the connection ended with no close frame");
    };
    if frame.kind != CLOSE {
        return true;
    }
    assert_eq!(frame.close_code(), Some(4006));
    false
}

/// Stops `web`, and gives what its terminal said of web views.
fn said(web: WebMonitor) -> Vec<String> {
    let stopped = web.stopped();
    let printed = String::from_utf8(stopped.stdout).unwrap();
    let lines = printed
        .lines()
        .filter_map(|line| line.split_once("web view of "));
    lines.map(|(_, said)| said.to_owned()).collect()
}

/// WLIM-02 (M4-5, M12): the memory holds a session that runs, the history of
/// one that ended, and two web views. The second web view shortens that
/// history from its oldest rows, and nobody gives way. The third, which the
/// user opened, finds no more history to have: the web view that is not seen
/// gives way, though the other was used longer ago. One that connects by
/// itself is closed with 4006, and nobody gives way. The terminal names the
/// setting to raise.
#[test]
fn wlim_02_history_yields_first_then_a_web_view_then_the_new_one_is_refused() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    const LAST: u32 = 8500;
    const LARGE: u64 = 6 * 1_048_576;
    let package = Package::new();
    let ended = printing(&package, "Ended", LAST);
    let runs = printing(&package, "Runs", 0);
    let web = unhurried(
        &package,
        &format!(
            "web.limits.show_bytes = {LARGE}\nmonitor.limits.memory.total_bytes = {}",
            least(LARGE) + 2_500_000
        ),
    );
    let phone = pair(&package, &web, "Phone");
    let mut first = connects(&phone, "user", 1, None, SIZE);
    for session in [&ended, &runs] {
        first.lists(session, "state", &json!("running"));
    }
    assert_eq!(first.selects(1, &ended), Value::Null);
    first.draws(&format!("Ended-{LAST}"));
    ends(&package, "Ended");
    first.until("the history", |page| page.selection["view"] == "history");
    first.caught_up();
    let before = first_row(&first, "Ended", LAST);

    let mut second = connects(&phone, "user", 2, None, SIZE);
    assert_eq!(second.selects(1, &ended), Value::Null);
    second.until("the history", |page| page.selection["view"] == "history");
    second.draws(&format!("Ended-{LAST}"));
    let after = first_row(&second, "Ended", LAST);
    assert!(before < after, "from {before}, then from {after}");
    first.caught_up();

    second.presents(SIZE.0, SIZE.1, &json!({ "visible": false }));
    second.caught_up();
    let mut third = connects(&phone, "user", 3, None, SIZE);
    assert_eq!(closed(&mut second), 4005);
    third.caught_up();
    first.caught_up();

    let mut itself = connects(&phone, "itself", 4, None, SIZE);
    assert_eq!(closed(&mut itself), 4006);
    assert!(itself.texts.is_empty(), "{:?}", itself.texts);
    third.caught_up();
    first.caught_up();

    // What the first one held is free once it is gone.
    drop(first);
    let mut fourth = connects(&phone, "user", 5, None, SIZE);
    fourth.caught_up();
    third.caught_up();

    let who = format!("\"Phone\" ({})", phone.browser_id());
    let raise = "Raise monitor.limits.memory.total_bytes.";
    assert_eq!(
        said(web),
        [
            format!("{who} closed: no memory for another. {raise}"),
            format!("{who} refused: no memory for it. {raise}"),
        ]
    );
    ends(&package, "Runs");
    package.assert_clean();
}

/// WLIM-02 (M5, M12): five sessions leave less than a web view with the
/// largest `show` needs, and there is no web view to give way, so one that
/// its user opened is closed with 4006 too. Once the sessions ended, the same
/// page is let in.
#[test]
fn wlim_02_with_nobody_to_give_way_one_opened_by_hand_is_refused() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    const LARGEST: u64 = 67_108_864;
    const { assert!(5 * CLIENT > CLIENT + MODEL) };
    let package = Package::new();
    let titles = ["Busy-1", "Busy-2", "Busy-3", "Busy-4", "Busy-5"];
    let sessions = titles.map(|title| printing(&package, title, 0));
    let web = unhurried(
        &package,
        &format!(
            "web.limits.show_bytes = {LARGEST}\nmonitor.limits.memory.total_bytes = {}",
            least(LARGEST)
        ),
    );
    let phone = pair(&package, &web, "Phone");
    // The client library writes a log of its own for each client.
    let logs = package.isolation.climon2_home().join("logs");
    let has_client = |session: &String| {
        let mut files = fs::read_dir(logs.join(session)).into_iter().flatten();
        files.any(|file| {
            let name = file.unwrap().file_name();
            name.to_str().unwrap().starts_with("library-")
        })
    };
    give_up::wait_for("every session's client", || {
        sessions.iter().all(has_client).then_some(())
    });
    let mut refused = connects(&phone, "user", 1, None, SIZE);
    assert_eq!(closed(&mut refused), 4006);
    assert!(refused.texts.is_empty(), "{:?}", refused.texts);

    titles.iter().for_each(|title| ends(&package, title));
    let mut tried = 1;
    let mut page = give_up::wait_for("the memory of the sessions", || {
        tried += 1;
        let mut page = connects(&phone, "user", 1, None, SIZE);
        let_in(&mut page).then_some(page)
    });
    page.caught_up();
    let lines = said(web);
    assert_eq!(lines.len(), tried - 1, "{lines:?}");
    let expected = format!(
        "\"Phone\" ({}) refused: no memory for it. Raise monitor.limits.memory.total_bytes.",
        phone.browser_id()
    );
    assert!(lines.iter().all(|line| *line == expected), "{lines:?}");
    package.assert_clean();
}

/// WLIM-02 (M6; user story 170): limits one byte short of one session and
/// one web view stop `c2 web` at its start, naming the setting to raise,
/// and so does `c2 config` say, while the terminal monitor has no web view
/// to hold. Limits that hold exactly both start it, and a web view shows a
/// session.
#[test]
fn wlim_02_limits_that_cannot_hold_a_session_and_a_web_view_stop_the_start() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    for (show, setting) in [
        (SHOW, ""),
        (67_108_864, "web.limits.show_bytes = 67108864\n"),
    ] {
        let short = least(show) - 1;
        let config = format!("{setting}monitor.limits.memory.total_bytes = {short}\n");
        let said = refusal(&refused(&package, &["web"], &config));
        assert!(
            said.contains(&format!(
                "({}) may not exceed monitor.limits.memory.total_bytes ({short})",
                least(show)
            )),
            "{said}"
        );
    }
    let shown = scripted(&package, "c2", &["config"]);
    assert_eq!(shown.status.code(), Some(125));
    let view = String::from_utf8(shown.stdout).unwrap();
    assert!(view.contains("a web view"), "{view}");

    let session = printing(&package, "Alone", 3);
    let web = unhurried(
        &package,
        &format!("monitor.limits.memory.total_bytes = {}", least(SHOW)),
    );
    let phone = pair(&package, &web, "Phone");
    let mut page = connects(&phone, "user", 1, None, SIZE);
    page.lists(&session, "state", &json!("running"));
    assert_eq!(page.selects(1, &session), Value::Null);
    page.draws("Alone-3");
    assert_eq!(said(web), [""; 0]);
    ends(&package, "Alone");
    package.assert_clean();
}
