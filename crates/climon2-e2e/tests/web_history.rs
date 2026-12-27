//! #1372 (spec #1300): what was kept of a finished or disconnected session,
//! in several web views at once, at the Web layer: the packaged web monitor
//! beside real sessions, and browser stand-ins, with no browser. The
//! scenario is WSEL-08 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`), with WLIM-06 and WLIM-07 for
//! a history that is large and a web view that is slow. Every expectation
//! is written here from those rows, from the banners that the acceptance
//! page lists, from #1137 and from the web view protocol's pages of
//! `selection` and `show`, never taken from the code under test.
//!
//! A connection is lost and mended by the test (`support/between.rs`), with
//! the session's real daemon behind it. Nothing here waits for time to
//! pass.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    blanket::web::session_text, browser_pairing::Browser, give_up, rerun_outside, web::WebMonitor,
};
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    between::Between,
    frozen::Frozen,
    library::archive,
    remote::{VIEWED_ELSEWHERE, kept},
    scripted,
    view::{Page, gets, got},
    web::{pair, stopped_clock, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

const NOT_CONTROLLED: &str = "This session is not controlled here.";
/// The most bytes that a web view was sent and has not acknowledged.
const UNACKNOWLEDGED_MOST: u64 = 524_288;
/// `web.limits.show_bytes` at its smallest.
const SMALLEST: u64 = 1_048_576;

/// A session titled `title` that printed the rows `<title>-1` to
/// `<title>-100`, then a row `SIZE <rows> <cols>` for each size it is given,
/// and keeps every size it was given in `$HOME/<title>.sizes` and what it
/// was typed in `$HOME/<title>.got`. It asks for the mouse. It ends with the
/// status that [`ends`] writes.
fn printing(package: &Package, title: &str) -> String {
    [title, "SIZE "].into_iter().for_each(session_text);
    #[cfg(windows)]
    let script = support::programs::named("printing", title);
    #[cfg(unix)]
    let script = format!(
        r#"printf '\033]7501;state=working\033\\\033]2;{title}\007\033[?1002h\033[?1006h'
        stty raw -echo
        i=0; while [ $i -lt 100 ]; do i=$((i+1)); printf '{title}-%s\r\n' $i; done
        cat </dev/tty >"$HOME/{title}.got" &
        p=; until [ -e "$HOME/finish" ]; do
            s=$(stty size)
            if [ "$s" != "$p" ]; then
                printf '%s\n' "$s" >>"$HOME/{title}.sizes"
                printf 'SIZE %s\r\n' "$s"; p=$s
            fi
            sleep 0.05
        done
        kill $!; exit $(cat "$HOME/finish")"#
    );
    kept(package, &script)
}

/// Has every session of `package` that is told so end, with `status`.
fn ends(package: &Package, status: u8) {
    let home = package.isolation.home();
    fs::write(home.join("finish.new"), status.to_string()).unwrap();
    fs::rename(home.join("finish.new"), home.join("finish")).unwrap();
}

/// Every size the [`printing`] session `title` was given.
fn sizes(package: &Package, title: &str) -> String {
    fs::read_to_string(package.isolation.home().join(format!("{title}.sizes"))).unwrap()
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

/// The `selection` of a web view that reads `session` under `banner`.
fn history(session: &str, banner: &str) -> Value {
    json!({
        "type": "selection", "session": session, "view": "history",
        "control": "history", "message": banner, "older_omitted": false,
    })
}

/// Has each of `pages` forget what it was last told it shows, so that what
/// it is told next is new.
fn forget(pages: &mut [&mut Page]) {
    for page in pages {
        page.selection = Value::Null;
    }
}

/// Reads until `page` is told that it reads `session` under `banner`, and
/// not before it was told something since it last forgot.
fn reads(page: &mut Page, session: &str, banner: &str) {
    page.until(banner, |page| page.selection["message"] == banner);
    assert_eq!(page.selection, history(session, banner));
}

/// The rows of `page`'s history and screen that the [`printing`] session
/// printed, as their numbers.
fn printed(page: &Page, title: &str) -> Vec<u32> {
    let row = |row: &String| {
        row.trim_end()
            .strip_prefix(&format!("{title}-"))?
            .parse()
            .ok()
    };
    page.all_rows().iter().filter_map(row).collect()
}

/// The user of `page`, whose next request number is `id`, does everything
/// there to do with the history of `session` that it was sent with the
/// `show` numbered `restoration`: types, clicks, pastes, changes the size,
/// chooses it again and asks for control. Nothing it shows changes.
fn meddles(page: &mut Page, id: u64, session: &str, restoration: u32) {
    page.acks();
    let (selection, show, drawn) = (page.selection.clone(), page.show.clone(), page.drawn);
    page.types(restoration, "LOST-KEYS");
    page.sends(restoration, 1, "\x1b[<0;1;1M");
    let unavailable = json!({ "code": "unavailable", "text": null });
    let pasted = page.pastes(id, session, restoration, "LOST-PASTE");
    assert_eq!(pasted, unavailable);
    page.reports(77, 17);
    assert_eq!(page.selects(id + 1, session), Value::Null);
    assert_eq!(page.takes(id + 2, session), Value::Null);
    page.types(restoration, "LOST-LATER");
    page.caught_up();
    assert_eq!(page.selection, selection);
    assert_eq!((&page.show, page.drawn), (&show, drawn));
}

/// Three web views of `browser` with the session `alpha` selected, of
/// different sizes. The first held it, and the last has it now, at 100
/// columns by 30 rows. The second selected nothing yet.
fn three(browser: &Browser, alpha: &str) -> [Page; 3] {
    let mut first = Page::open(browser, 120, 40);
    assert_eq!(first.selects(1, alpha), Value::Null);
    first.shown(1, alpha, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    let second = Page::open(browser, 90, 20);
    let mut third = Page::open(browser, 100, 30);
    assert_eq!(third.selects(1, alpha), Value::Null);
    third.shown(1, alpha, (100, 30), "SIZE 30 100");
    third.acks();
    third.controls();
    assert_eq!(first.loses(alpha), VIEWED_ELSEWHERE);
    [first, second, third]
}

/// Ends `web`, whose log holds nothing of its sessions, and then every
/// session.
fn leaves(package: &Package, web: WebMonitor) {
    let log = web.log();
    for text in ["Alpha", "SIZE ", "LOST-", "FILLING", "FLOOD", "Written"] {
        assert!(!log.contains(text), "{text}: {log}");
    }
    web.stopped();
    ends(package, 0);
    package.assert_clean();
}

/// WSEL-08 (BH, TL6): a session ends while three web views of different
/// sizes are there. Each reads all that was kept, at the size it has, under
/// the banner with its exact status. The web view that showed it keeps the
/// picture it has. Nothing done in any of them changes what another shows
/// or reaches the session's program, which is given no other size.
#[test]
fn wsel_08_three_web_views_read_a_finished_session_at_once() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = printing(&package, "Alpha");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let [mut first, mut second, mut third] = three(&browser, &alpha);
    let given = sizes(&package, "Alpha");
    assert!(given.ends_with("30 100\n"), "{given:?}");

    let banner = "Failed (exit 2) · read-only history";
    forget(&mut [&mut first, &mut third]);
    ends(&package, 2);
    reads(&mut third, &alpha, banner);
    reads(&mut first, &alpha, banner);
    first.shown(2, &alpha, (100, 30), "SIZE 30 100");
    assert_eq!(second.selects(1, &alpha), Value::Null);
    reads(&mut second, &alpha, banner);
    second.shown(1, &alpha, (100, 30), "SIZE 30 100");
    assert_eq!(third.show["restoration"], 1, "its picture stays");

    meddles(&mut first, 2, &alpha, 2);
    meddles(&mut second, 2, &alpha, 1);
    meddles(&mut third, 2, &alpha, 1);
    for page in [&mut first, &mut second, &mut third] {
        page.caught_up();
        assert_eq!(printed(page, "Alpha"), Vec::from_iter(1..=100));
        assert_eq!(page.listed[&alpha]["status"], "Failed (exit 2)");
        // The program asked for the mouse, and shows a cursor.
        assert_eq!(page.terminal(), (false, false), "no mouse, no cursor");
    }
    assert_eq!(got(&package, "Alpha"), "");
    assert_eq!(sizes(&package, "Alpha"), given);
    leaves(&package, web);
}

/// WSEL-08 (BH): the connection to a session is lost, with its daemon still
/// there, and comes back. Meanwhile each web view reads what was kept, and
/// nobody reaches the daemon. Then the history goes from all of them:
/// the web view that had the session has it back by itself, in a `show` of
/// its own size, and the others show the take control screen. The one that
/// lost it to another web view is told so, and the one that only read it
/// has no claim. One whose user then asks for control has it.
#[test]
fn wsel_08_a_session_that_comes_back_goes_to_the_web_view_that_had_it_alone() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = printing(&package, "Alpha");
    let between = Between::on(&package, &alpha);
    let web = unhurried(
        &package,
        "monitor.limits.retry.initial_ms = 100\nmonitor.limits.retry.cap_ms = 100\n\
         monitor.limits.deadlines.start_ms = 600000",
    );
    let browser = pair(&package, &web, "Phone");
    let [mut first, mut second, mut third] = three(&browser, &alpha);
    let given = sizes(&package, "Alpha");
    third.types(1, "a");
    gets(&package, "Alpha", "a");

    let banner = "Disconnected · Reconnecting... · read-only history";
    forget(&mut [&mut first, &mut third]);
    between.loses();
    reads(&mut third, &alpha, banner);
    reads(&mut first, &alpha, banner);
    first.shown(2, &alpha, (100, 30), "SIZE 30 100");
    assert_eq!(second.selects(1, &alpha), Value::Null);
    reads(&mut second, &alpha, banner);
    second.shown(1, &alpha, (100, 30), "SIZE 30 100");
    // The banner is the same while a retry is under way.
    between.retried();
    meddles(&mut first, 2, &alpha, 2);
    meddles(&mut second, 2, &alpha, 1);
    meddles(&mut third, 2, &alpha, 1);
    third.reports(100, 30);
    third.caught_up();
    assert_eq!(sizes(&package, "Alpha"), given);

    forget(&mut [&mut first, &mut second, &mut third]);
    between.mends();
    third.until("the show", |page| page.show["restoration"] == 2);
    third.shown(2, &alpha, (100, 30), "SIZE 30 100");
    third.acks();
    third.controls();
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);
    assert_eq!(second.loses(&alpha), NOT_CONTROLLED);
    second.types(1, "LOST-READER");
    first.types(2, "LOST-READER");
    second.caught_up();
    first.caught_up();
    third.types(1, "LOST-OLDER");
    third.types(2, "b");
    gets(&package, "Alpha", "ab");
    assert_eq!(held(&package, &alpha), (1, true));
    assert_eq!(sizes(&package, "Alpha"), given);
    first.caught_up();
    second.caught_up();
    let shows = [&first, &second].map(|page| page.show["restoration"].clone());
    assert_eq!(shows, [json!(2), json!(1)], "nothing more was drawn");

    // Until the user chooses.
    second.reports(90, 20);
    assert_eq!(second.takes(9, &alpha), Value::Null);
    second.shown(2, &alpha, (90, 20), "SIZE 20 90");
    second.acks();
    second.controls();
    assert_eq!(third.loses(&alpha), VIEWED_ELSEWHERE);
    second.types(2, "c");
    gets(&package, "Alpha", "abc");
    drop(between);
    leaves(&package, web);
}

/// WSEL-08 (TL6): the daemon of a session is gone for good. Its history
/// stays, under the banner that says so, for the web views that are there
/// and for one that chooses the session later.
#[test]
fn wsel_08_the_history_of_a_session_that_is_gone_stays() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = printing(&package, "Alpha");
    let web = unhurried(
        &package,
        "monitor.limits.retry.initial_ms = 100\nmonitor.limits.retry.cap_ms = 100",
    );
    let browser = pair(&package, &web, "Phone");
    let [mut first, mut second, mut third] = three(&browser, &alpha);
    forget(&mut [&mut first, &mut third]);
    let sessions = package.isolation.climon2_home().join("sessions");
    let record = fs::read(sessions.join(format!("{alpha}.pty"))).unwrap();
    let record: Value = serde_json::from_slice(&record).unwrap();
    Frozen::daemon(&package, &alpha).ends();

    let banner = "Session no longer exists";
    for page in [&mut first, &mut third] {
        reads(page, &alpha, banner);
    }
    first.shown(2, &alpha, (100, 30), "SIZE 30 100");
    assert_eq!(second.selects(1, &alpha), Value::Null);
    reads(&mut second, &alpha, banner);
    second.shown(1, &alpha, (100, 30), "SIZE 30 100");
    assert_eq!(third.show["restoration"], 1);
    assert_eq!(printed(&second, "Alpha"), Vec::from_iter(1..=100));

    // What the killed daemon left goes. Its row and its history stay.
    fs::remove_file(sessions.join(format!("{alpha}.pty"))).unwrap();
    fs::remove_file(record["socket_path"].as_str().unwrap()).unwrap();
    leaves(&package, web);
}

/// WSEL-08 with WSEL-04, on the test's clock: the web view that has a
/// session is away as it ends. The one that is there reads it at once, and
/// goes on when the grace of the other is over.
#[test]
fn wsel_08_a_session_that_ends_while_its_web_view_is_away_is_read_in_the_other() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = printing(&package, "Alpha");
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = pair(&package, &web, "Phone");
    let [mut first, second, third] = three(&browser, &alpha);
    drop((second, third));
    give_up::wait_for("the web monitor to count its web views", || {
        let listed = scripted(&package, "c2", &["web", "list", "-j"]);
        let list: Value = serde_json::from_slice(&listed.stdout).unwrap();
        (list["browsers"][0]["views"] == 1).then_some(())
    });
    forget(&mut [&mut first]);
    ends(&package, 0);
    let banner = "Succeeded · read-only history";
    reads(&mut first, &alpha, banner);
    first.shown(2, &alpha, (100, 30), "SIZE 30 100");
    // Each is less than the silence after which a web view is given up.
    for passed in [14_999, 15_000] {
        web.move_clock(&clock, passed);
        first.caught_up();
    }
    meddles(&mut first, 2, &alpha, 2);
    assert_eq!(printed(&first, "Alpha"), Vec::from_iter(1..=100));
    leaves(&package, web);
}

/// A session that wrote far more than `web.limits.show_bytes` at its
/// smallest, also in the 10,000 rows that a session daemon keeps, and then
/// its last row. Once `$HOME/again` is there it writes as much again, which
/// is more than may wait for a web view that does not draw, and has the
/// title `Written`. It ends when it is told to, so that all of it has been
/// read by then.
#[cfg(windows)]
const FLOOD: &str = "large-history";
#[cfg(unix)]
const FLOOD: &str = "printf '\\033]2;Alpha\\007'; stty raw opost onlcr -echo; \
     w() { yes 'FILLING-THE-WINDOW-ééééééééééééééééééééééééééééééééééééééééééééééééééééééé' \
     | head -n 14000; printf \"$1\"; }; \
     w FLOOD-FIRST; until [ -e \"$HOME/again\" ]; do sleep 0.05; done; \
     w 'FLOOD-LAST\\033]2;Written\\007'; \
     until [ -e \"$HOME/finish\" ]; do sleep 0.05; done";

/// WSEL-08 with WLIM-06 and WLIM-07: a history that is larger than a `show`
/// may be is cut to that, which is said, and is sent no faster than it is
/// drawn. A web view that had fallen behind as its session ended is told so
/// at once, and has the history once it draws again.
#[test]
fn wsel_08_a_large_history_is_held_to_the_limits_in_every_web_view() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    for text in [
        "Alpha",
        "FILLING-THE-WINDOW",
        "FLOOD-FIRST",
        "FLOOD-LAST",
        "Written",
    ] {
        session_text(text);
    }
    let alpha = kept(&package, FLOOD);
    let web = unhurried(&package, &format!("web.limits.show_bytes = {SMALLEST}"));
    let browser = pair(&package, &web, "Phone");
    let mut slow = Page::open(&browser, 80, 24);
    assert_eq!(slow.selects(1, &alpha), Value::Null);
    slow.draws("FLOOD-FIRST");
    slow.acks();
    let numbered = slow.show["restoration"].as_u64().unwrap();
    fs::write(package.isolation.home().join("again"), "").unwrap();
    slow.until("the end of the flood", |page| {
        page.titles[&alpha] == "Written"
    });
    slow.caught_up();
    forget(&mut [&mut slow]);
    ends(&package, 0);
    let banner = "Succeeded · read-only history";
    slow.until("the banner", |page| page.selection["message"] == banner);
    slow.caught_up();
    assert_eq!(slow.show["restoration"], numbered, "it draws nothing");
    let older = |page: &Page| page.selection["older_omitted"] == true;

    let mut reader = Page::open(&browser, 120, 40);
    assert_eq!(reader.selects(1, &alpha), Value::Null);
    reader.until("that older history is left out", older);
    reader.until("the show", |page| page.show["restoration"] == 1);
    assert_eq!(
        (&reader.show["columns"], &reader.show["rows"]),
        (&json!(80), &json!(24))
    );
    reader.caught_up();
    assert!(reader.drawn <= UNACKNOWLEDGED_MOST, "{}", reader.drawn);
    assert!(!reader.shows("FLOOD-LAST"));
    reader.acks();
    reader.draws("FLOOD-LAST");
    reader.acks();
    assert!(reader.drawn > UNACKNOWLEDGED_MOST, "{}", reader.drawn);
    // What turns the mouse and cursor off comes after it.
    assert!(reader.drawn < SMALLEST + 64, "{}", reader.drawn);

    slow.acks();
    slow.until("the show", |page| page.show["restoration"] == numbered + 1);
    slow.draws("FLOOD-LAST");
    slow.acks();
    assert!(older(&slow));
    assert_eq!(slow.drawn, reader.drawn);
    leaves(&package, web);
}

/// WSEL-08 with WLIM-06: a session whose screen alone is larger than a
/// `show` may be ends. Every web view goes on saying that it is too large,
/// with the control state of history, and is sent nothing of it.
#[test]
fn wsel_08_a_finished_session_whose_screen_is_too_large_says_so_everywhere() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    ["Alpha", "\u{e0100}"].into_iter().for_each(session_text);
    // 700 cells of 1,601 bytes each: 1.1 MB, on one screen.
    #[cfg(windows)]
    let program = "large-screen";
    #[cfg(unix)]
    let program = "m=$(printf '\\U000e0100%.0s' $(seq 400)); r=2; while [ $r -lt 12 ]; do \
         printf '\\033[%s;1H' $r; c=0; while [ $c -lt 70 ]; do printf \"x$m\"; c=$((c+1)); done; \
         r=$((r+1)); done; printf '\\033]2;Alpha\\007'; \
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done";
    let alpha = kept(&package, program);
    let web = unhurried(&package, &format!("web.limits.show_bytes = {SMALLEST}"));
    let browser = pair(&package, &web, "Phone");
    let mut holder = Page::open(&browser, 80, 24);
    holder.until("the title", |page| {
        page.titles
            .get(&alpha)
            .is_some_and(|title| title == "Alpha")
    });
    assert_eq!(holder.selects(1, &alpha), Value::Null);
    let large = |control: &str| {
        json!({
            "type": "selection", "session": alpha, "view": "too_large", "control": control,
            "message": "This session's screen is too large to show here", "older_omitted": false,
        })
    };
    let live = large("controlling");
    holder.until("the words", |page| page.selection == live);
    ends(&package, 0);
    let ended = large("history");
    holder.until("the words again", |page| page.selection == ended);
    let mut reader = Page::open(&browser, 120, 40);
    assert_eq!(reader.selects(1, &alpha), Value::Null);
    reader.until("the words", |page| page.selection == ended);
    for page in [&mut holder, &mut reader] {
        page.caught_up();
        assert!(page.bytes.is_empty(), "something of the session was sent");
    }
    leaves(&package, web);
}
