//! #1403 (spec #1300): a session's annotations through the web monitor, at
//! the Web layer: the packaged web monitor beside real sessions and a
//! session daemon stand-in, and browser stand-ins, with no browser. The
//! scenarios are WANN-05, WANN-06 and WANN-11 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`). Every
//! expectation is written here from those rows, from resolution #1138
//! (items 17, 18, 41 and 42), from the owner's decisions on #1455 and from
//! the web view protocol's pages of `annotations_set`, `sessions` and
//! `result`, never taken from the code under test. Nothing here needs
//! time to pass.
//!
//! What a page does with a draft while a value changes elsewhere, and what
//! it lets its user type, is the Page layer's.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{blanket::web::session_text, browser_signin::GREETING, give_up};
use serde_json::{Value, json};
use support::{
    Package,
    remote::{VIEWED_ELSEWHERE, finish, watched},
    session_daemon::SessionDaemon,
    view::Page,
    web::{pair, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The sixteen colour names, as the protocol's page of `annotations_set`
/// lists them.
const COLOURS: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright-black",
    "bright-red",
    "bright-green",
    "bright-yellow",
    "bright-blue",
    "bright-magenta",
    "bright-cyan",
    "bright-white",
];

/// The session daemon's words for a name, a note and a colour that it
/// refuses, which the web monitor's refusal has too.
const NAME_REFUSED: &str = "name is not 1 to 64 characters without control characters";
const NOTE_REFUSED: &str =
    "note is not 1 to 4,096 bytes without control characters but line feed and tab";
const COLOUR_REFUSED: &str = "color is not a colour token";

/// The name, colour and note that the daemon of session `id` holds, as
/// `c2 list` says them.
fn stored(package: &Package, id: &str) -> [Value; 3] {
    let sessions = package.list();
    let session = sessions.iter().find(|session| session["session_id"] == id);
    let session = session.expect("the session is listed");
    ["name", "color", "note"].map(|field| session[field].clone())
}

/// Waits until the daemon of session `id` holds `expected`.
fn stores(package: &Package, id: &str, expected: &[Value; 3]) {
    give_up::wait_for("the daemon to hold the annotations", || {
        (stored(package, id) == *expected).then_some(())
    });
}

/// The name, colour and note of the row of `session` as `page` has it.
fn row(page: &Page, session: &str) -> [Value; 3] {
    let row = &page.listed[session];
    ["name", "colour", "note"].map(|field| row[field].clone())
}

/// The error of a `result` that refuses a value in the words `text`.
fn invalid(text: &str) -> Value {
    json!({ "code": "invalid", "text": text })
}

/// WANN-06 (AN18, AN42) from a browser stand-in: the web monitor applies
/// the session daemon's limits to what a browser sends. A name of 64
/// characters and a note of 4,096 bytes are stored exactly as sent, and
/// one over is refused; so is a control character, but a line feed and a
/// tab in a note; a colour is one of the sixteen names. A refusal names
/// the field and holds nothing of the value, the session's daemon keeps
/// what it had, and the web view goes on. Null unsets a field. A session
/// that is not listed is gone. The web view never selected the session,
/// and controls none. No name and no note is in the web monitor's log.
#[test]
fn wann_06_the_web_monitor_holds_what_a_browser_sends_to_the_daemons_limits() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    // Its annotations can be changed once the web monitor is connected
    // to it.
    page.lists(&alpha, "annotate", &Value::Null);
    assert_eq!(row(&page, &alpha), [Value::Null, Value::Null, Value::Null]);

    // A name at its limit, in characters of one to four bytes.
    let name = format!("{}{}", "n\u{e9}\u{8a9e}\u{1f642}".repeat(15), "last");
    assert_eq!(name.chars().count(), 64);
    session_text(&name);
    assert_eq!(page.saves(1, &alpha, "name", json!(name)), Value::Null);
    page.lists(&alpha, "name", &json!(name));
    stores(&package, &alpha, &[json!(name), Value::Null, Value::Null]);

    // One character over, and a control character.
    let over = format!("{name}x");
    session_text(&over);
    let mut id = 2;
    let escape = "escaped\u{1b}[2Jname";
    let bell = "belled\u{7}name";
    let c1 = "c1\u{9b}31mname";
    let lines = "two\nlines";
    for refused in [over.as_str(), escape, bell, c1, lines, "tab\there"] {
        let error = page.saves(id, &alpha, "name", json!(refused));
        assert_eq!(error, invalid(NAME_REFUSED), "{refused:?}");
        id += 1;
    }

    // A note at its limit, with the two control characters it may have.
    let begins = "first line\n\tsecond line \u{e9}";
    let note = format!("{begins}{}", "n".repeat(4096 - begins.len()));
    assert_eq!(note.len(), 4096);
    session_text("first line");
    assert_eq!(page.saves(id, &alpha, "note", json!(note)), Value::Null);
    page.lists(&alpha, "note", &json!(note));
    let longer = format!("{note}x");
    let wide = format!("{}\u{e9}", &note[..4095]);
    assert_eq!(wide.len(), 4097);
    let returned = "carriage\rreturn";
    let escaped = "escaped\u{1b}]0;note\u{7}";
    for refused in [longer.as_str(), wide.as_str(), returned, escaped] {
        id += 1;
        let error = page.saves(id, &alpha, "note", json!(refused));
        assert_eq!(error, invalid(NOTE_REFUSED), "{} bytes", refused.len());
    }

    // A colour is one of the sixteen names, and nothing else is one.
    for colour in COLOURS {
        id += 1;
        assert_eq!(page.saves(id, &alpha, "colour", json!(colour)), Value::Null);
        page.lists(&alpha, "colour", &json!(colour));
    }
    for refused in ["orange", "Red", "bright_red", "#ff0000", "red ", ""] {
        id += 1;
        let error = page.saves(id, &alpha, "colour", json!(refused));
        assert_eq!(error, invalid(COLOUR_REFUSED), "{refused:?}");
    }

    // Nothing that was refused changed what the daemon holds or what the
    // web view is told, and no refusal repeats a value.
    let kept = [json!(name), json!("bright-white"), json!(note)];
    stores(&package, &alpha, &kept);
    page.caught_up();
    assert_eq!(row(&page, &alpha), kept);
    for text in &page.texts {
        if text.contains("\"type\":\"result\"") {
            for value in [
                "escaped",
                "belled",
                "carriage",
                "orange",
                "second line",
                "last",
            ] {
                assert!(!text.contains(value), "{text}");
            }
        }
    }

    // A session that is not listed, and text that names none.
    let absent = "0d5c0000-0000-4000-8000-00000000dead";
    let gone = json!({ "code": "gone", "text": null });
    for session in [absent, "", "not a session"] {
        id += 1;
        assert_eq!(page.saves(id, session, "name", json!("api")), gone);
    }

    // Null unsets each field.
    for (field, at) in [("name", 0), ("colour", 1), ("note", 2)] {
        id += 1;
        assert_eq!(page.saves(id, &alpha, field, Value::Null), Value::Null);
        page.lists(&alpha, field, &Value::Null);
        let mut expected = kept.clone();
        expected[..=at].fill(Value::Null);
        stores(&package, &alpha, &expected);
    }
    assert_eq!(
        page.selection["session"],
        Value::Null,
        "it selected nothing"
    );
    assert_eq!(page.selection["view"], "none");

    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// WANN-05 (AN17, TL2), its Web half: two web views save for one session,
/// the one that shows it and the one that shows its take control screen.
/// Each save reaches both as the session's row, with no other message, so
/// each sees the other's change at once; a field that the other did not
/// save stays as it was; and of two saves of one field the last wins, in
/// both web views and in the session's daemon.
#[test]
fn wann_05_saves_from_two_web_views_reach_both_and_the_last_wins() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut first = Page::open(&browser, 120, 40);
    let mut second = Page::open(&browser, 90, 20);
    assert_eq!(first.selects(1, &alpha), Value::Null);
    first.shown(1, &alpha, (120, 40), "SIZE 40 120");
    first.acks();
    first.controls();
    assert_eq!(second.selects(1, &alpha), Value::Null);
    second.shown(1, &alpha, (90, 20), "SIZE 20 90");
    assert_eq!(first.loses(&alpha), VIEWED_ELSEWHERE);

    // The web view that lost the session saves a name: both are told.
    for name in ["first name", "second name", "third name"] {
        session_text(name);
    }
    assert_eq!(
        first.saves(2, &alpha, "name", json!("first name")),
        Value::Null
    );
    for page in [&mut first, &mut second] {
        page.lists(&alpha, "name", &json!("first name"));
    }
    // The one that shows it saves the same field: the last save wins.
    assert_eq!(
        second.saves(2, &alpha, "name", json!("second name")),
        Value::Null
    );
    for page in [&mut first, &mut second] {
        page.lists(&alpha, "name", &json!("second name"));
    }
    // Each saves another field: neither loses what the other saved.
    session_text("a note from the first");
    let note = json!("a note from the first");
    assert_eq!(first.saves(3, &alpha, "note", note.clone()), Value::Null);
    assert_eq!(
        second.saves(3, &alpha, "colour", json!("cyan")),
        Value::Null
    );
    let both = [json!("second name"), json!("cyan"), note.clone()];
    for page in [&mut first, &mut second] {
        page.lists(&alpha, "note", &note);
        page.lists(&alpha, "colour", &json!("cyan"));
        assert_eq!(row(page, &alpha), both);
    }
    stores(&package, &alpha, &both);

    // Both save one field before either reads its answer: each has its
    // one result, and both end with the value that the daemon holds.
    for (page, name) in [(&mut first, "third name"), (&mut second, "second name")] {
        let set = json!({ "type": "annotations_set", "id": 4, "session": alpha, "name": name });
        page.view.say(&set.to_string());
    }
    assert_eq!(first.result(4), Value::Null);
    assert_eq!(second.result(4), Value::Null);
    let last = give_up::wait_for("the daemon to hold one of the two", || {
        let name = stored(&package, &alpha)[0].clone();
        (name == "third name" || name == "second name").then_some(name)
    });
    for page in [&mut first, &mut second] {
        page.caught_up();
        page.lists(&alpha, "name", &last);
    }
    for page in [&mut first, &mut second] {
        page.caught_up();
        assert_eq!(row(page, &alpha)[0], last);
    }
    assert_eq!(stored(&package, &alpha)[0], last);

    // Saving selected nothing and took nothing: the second still shows
    // the session, and the first its take control screen. Neither was
    // told of a change by anything but `sessions` and its own results.
    assert_eq!(first.selection["view"], "placeholder");
    assert_eq!(second.selection["view"], "live");
    let known =
        |kind: &str| GREETING.contains(&kind) || ["show", "result", "pong", "ping"].contains(&kind);
    for page in [&first, &second] {
        for text in &page.texts {
            let message: Value = serde_json::from_str(text).unwrap();
            let kind = message["type"].as_str().unwrap();
            assert!(known(kind), "{kind}");
        }
    }

    web.stopped();
    finish(&package);
    package.assert_clean();
}

/// What a session daemon stand-in reports, each with the fields of its row
/// that must be null: the ones outside a limit.
fn outside() -> Vec<(&'static str, Value, Vec<&'static str>)> {
    let name = "hostile-name ".repeat(5);
    assert_eq!(name.chars().count(), 65);
    let note = "hostile-note ".repeat(316);
    assert!(note.len() > 4096);
    vec![
        (
            "every field outside its limit",
            json!({ "name": name, "color": "hostile-colour", "note": note }),
            vec!["name", "colour", "note"],
        ),
        (
            "a name that is too long",
            json!({ "name": name, "color": "cyan", "note": "within" }),
            vec!["name"],
        ),
        (
            "a name with a control character",
            json!({ "name": "hostile-name\u{1b}[31m", "color": null, "note": null }),
            vec!["name"],
        ),
        (
            "an empty name",
            json!({ "name": "", "color": null, "note": null }),
            vec!["name"],
        ),
        (
            "a note that is too long",
            json!({ "name": "within", "color": "cyan", "note": note }),
            vec!["note"],
        ),
        (
            "a note with a control character",
            json!({ "name": null, "color": null, "note": "hostile-note\r\u{1b}]0;x\u{7}" }),
            vec!["note"],
        ),
        (
            "a colour that is no name",
            json!({ "name": "within", "color": "hostile-colour", "note": "within" }),
            vec!["colour"],
        ),
        (
            "a colour in other letters",
            json!({ "name": null, "color": "Red", "note": null }),
            vec!["colour"],
        ),
        (
            "a colour that is a number",
            json!({ "name": null, "color": 3, "note": null }),
            vec!["colour"],
        ),
        (
            "a name that is no text",
            json!({ "name": ["hostile-name"], "color": null, "note": null }),
            vec!["name"],
        ),
    ]
}

/// WANN-11 (AN41, LK36) with a session daemon stand-in, evidence for the
/// threat model's THR-07: a name, a note and a colour outside a limit,
/// each alone and all together, reach the browser as not set. The session
/// is still listed, with its command. A colour reaches the browser only as
/// one of the sixteen names, and nothing of a value outside a limit is in
/// any message a browser is sent. Values at their limits pass as they are.
#[test]
fn wann_11_annotations_outside_a_limit_reach_the_browser_as_not_set() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let most_name = "m".repeat(64);
    let most_note = "M".repeat(4096);
    session_text(&most_name);
    let within = json!({ "name": most_name, "color": "bright-white", "note": most_note });
    let good = SessionDaemon::start(&package, &alpha, 0, ("stand-in-good", "Good"), within);
    let cases = outside();
    session_text("hostile-name");
    session_text("hostile-note");
    session_text("hostile-colour");
    let bad: Vec<_> = (1..)
        .zip(&cases)
        .map(|(number, (_, annotations, _))| {
            let command = format!("stand-in-{number}");
            let names = (command.as_str(), "Bad");
            SessionDaemon::start(&package, &alpha, number, names, annotations.clone())
        })
        .collect();

    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, 120, 40);
    // Each stand-in was opened and has reported its annotations, and the
    // values within the limits have reached the browser.
    page.lists(&good.session, "note", &json!(most_note));
    give_up::wait_for("every stand-in to be opened", || {
        bad.iter().all(|daemon| daemon.opened() > 0).then_some(())
    });
    for daemon in &bad {
        page.until("the stand-in's session to be listed", |page| {
            page.listed.contains_key(&daemon.session)
        });
    }
    // Everything the web monitor has to say of them has come.
    page.lists(&alpha, "annotate", &Value::Null);
    assert_eq!(page.saves(1, &alpha, "name", json!("settled")), Value::Null);
    page.lists(&alpha, "name", &json!("settled"));
    page.caught_up();

    let expected = [json!(most_name), json!("bright-white"), json!(most_note)];
    assert_eq!(row(&page, &good.session), expected);
    assert_eq!(page.listed[&good.session]["command"], "stand-in-good");
    for ((number, daemon), (why, _, unset)) in (1..).zip(&bad).zip(&cases) {
        let row = &page.listed[&daemon.session];
        assert_eq!(row["command"], format!("stand-in-{number}"), "{why}");
        for field in unset {
            assert_eq!(row[*field], Value::Null, "{why}: {field}");
        }
    }
    // Whatever a row says of a session is within the limits.
    for text in &page.texts {
        assert!(!text.contains("hostile"), "{text}");
        let message: Value = serde_json::from_str(text).unwrap();
        for row in message["rows"].as_array().into_iter().flatten() {
            let colour = &row["colour"];
            let known = colour.as_str().is_some_and(|name| COLOURS.contains(&name));
            assert!(colour.is_null() || known, "{row}");
            let name = row["name"].as_str().unwrap_or("n");
            let named = (1..=64).contains(&name.chars().count());
            assert!(named && !name.chars().any(char::is_control), "{row}");
            let note = row["note"].as_str().unwrap_or("n");
            let allowed = |character: char| !character.is_control() || "\n\t".contains(character);
            let noted = (1..=4096).contains(&note.len());
            assert!(noted && note.chars().all(allowed), "{row}");
        }
    }

    web.stopped();
    drop((good, bad));
    finish(&package);
    package.assert_clean();
}
