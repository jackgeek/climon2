//! #1400 (spec #1300): every change to who can get in is announced, at the
//! Web layer: the packaged web monitor beside real sessions, and browser
//! stand-ins, with no browser. The scenarios are WSIGN-09 and WTOAST-03 of
//! the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from resolutions #236 (item 9), #1132 (items 14,
//! 18 and 20) and #1137, and from the web view protocol's page of `toast`,
//! never taken from the code under test.
//!
//! The three seconds of a toast and the days of a pairing are the web
//! monitor's clock, which the test moves: no test here waits for time to
//! pass. A release archive has no such clock, and these tests have nothing
//! to say of one. What an announcement looks like on the page is the Page
//! layer's.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use climon2_test_term::{
    browser_pairing::Browser,
    browser_passkey::{Created, Device},
    browser_signin::{CLOSE, Heard, PONG_MESSAGE},
    give_up,
    web::{WebClock, WebMonitor, lines},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use support::{
    Package,
    library::archive,
    remote::{finish, watched},
    scripted,
    view::{Page, closed, raises, settled},
    web::{pair, stopped_clock},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// How long a toast shows, in milliseconds of the web monitor's clock.
const SHOWN: u64 = 3_000;
const DAY: u64 = 24 * 60 * 60 * 1_000;
const SIZE: (u16, u16) = (120, 40);
/// The titles of five sessions: three fill the queue, and two find it full.
const TITLES: [&str; 5] = ["Amber", "Beryl", "Coral", "Drift", "Ember"];

/// A device that verifies its user.
const VERIFYING: Device = Device {
    verifies_user: true,
};

/// `browser`, paired under `name`, as an announcement, a terminal line
/// and a record name it.
fn named(name: &str, browser: &Browser) -> String {
    format!("\"{name}\" ({})", browser.browser_id())
}

/// The announcement that `page` is told to show now, once it is told one
/// that says `text`: all of its `toast`.
fn announced(page: &mut Page, text: &str) -> Value {
    page.is_shown_toast(text);
    let toast = page.toast.clone();
    let whole = json!({
        "id": toast["id"], "kind": "announcement", "state": null, "session": null,
        "machine": null, "text": text, "detail": null, "remaining_ms": SHOWN,
    });
    assert_eq!(toast, whole);
    toast
}

/// Five sessions ask for attention, so that the queue is full: `page`
/// shows the first one's toast, and its time runs.
fn fills_the_queue(package: &Package, page: &mut Page, sessions: &[String; 5]) {
    for (title, session) in TITLES.iter().zip(sessions) {
        raises(package, page, title, session);
    }
    page.is_shown_toast("Amber");
    page.answers_toast("toast_shown");
}

/// Each of `pages` says that it shows its toast in full, and the web
/// monitor has heard it before anything else is done. Beside each page is
/// the number of its last request.
fn show(pages: &mut [(&mut Page, &mut u64)]) {
    for (page, _) in pages.iter_mut() {
        page.answers_toast("toast_shown");
    }
    for (page, ids) in pages.iter_mut() {
        settled(page, ids);
    }
}

/// The toast that an announcement interrupted is back in each of `pages`,
/// for all of its three seconds, under a number of its own.
fn is_back(pages: &mut [&mut Page], interrupted: &Value) {
    for page in pages.iter_mut() {
        page.is_shown_toast("Amber");
        assert_eq!(page.toast["kind"], "attention");
        assert_eq!(page.toast["remaining_ms"], SHOWN, "a full three seconds");
        assert_ne!(page.toast["id"], interrupted["id"]);
    }
}

/// `page`, a web view of a browser at `origin`, adds a passkey of a
/// device that verifies its user under `name`, as the requests `id` and
/// the one after it.
fn adds_passkey(page: &mut Page, origin: &str, id: u64, name: &str) -> Created {
    let begin = json!({ "type": "passkey_begin", "id": id });
    page.view.say(&begin.to_string());
    let begun = page.whole_result(id);
    let challenge = begun["challenge"].as_str().expect("a challenge");
    let challenge = URL_SAFE_NO_PAD.decode(challenge).expect("base64url");
    let made = VERIFYING.create(&challenge, origin);
    page.view.say(&made.request(id + 1, name).to_string());
    assert_eq!(page.result(id + 1), Value::Null);
    made
}

/// The requests `id` of `page`, of the type `kind`, names `field` as
/// `value`, and is done.
fn asks(page: &mut Page, id: u64, kind: &str, field: &str, value: &str) {
    let request = json!({ "type": kind, "id": id, field: value });
    page.view.say(&request.to_string());
    assert_eq!(page.result(id), Value::Null, "{kind}");
}

/// `c2 web revoke <named>`, run as a script runs it, succeeds.
fn revoke(package: &Package, named: &str) {
    let revoked = scripted(package, "c2", &["web", "revoke", named]);
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
}

/// Moves the clock of `web` to `millis` past its start while each of
/// `pages` stays connected: the web monitor stands still while the clock
/// moves, and finds what each web view sent meanwhile when it goes on.
fn leap(web: &WebMonitor, clock: &WebClock, millis: u64, pages: &mut [&mut Page]) {
    web.freeze();
    for page in pages.iter_mut() {
        page.view.say(PONG_MESSAGE);
    }
    clock.set(millis);
    web.thaw();
    let acknowledged = PathBuf::from(format!("{}.ack", clock.file().display()));
    let what = format!("the web monitor to end a turn at {millis} ms");
    give_up::wait_for(&what, || {
        let read = fs::read_to_string(&acknowledged).ok();
        (read == Some(millis.to_string())).then_some(())
    });
}

/// The lines among `printed` that say `line`.
fn said<'a>(printed: &'a [String], line: &str) -> Vec<&'a String> {
    let whole = format!("c2 web: {line}");
    printed.iter().filter(|one| **one == whole).collect()
}

/// Reads whatever `page` was told before the web monitor closed it, none
/// of which is an announcement, and gives the code it was closed with.
fn closed_unannounced(page: &mut Page) -> u16 {
    loop {
        let Heard::Frame(frame) = page.view.hear() else {
            panic!("the connection ended with no close frame");
        };
        if frame.kind == CLOSE {
            return frame.close_code().expect("a code and no reason");
        }
        let told = frame.text().unwrap_or_default();
        assert!(!told.contains("\"announcement\""), "{told}");
    }
}

/// The records of `log` that hold `text`.
fn records<'a>(log: &'a str, text: &str) -> Vec<&'a str> {
    log.lines().filter(|line| line.contains(text)).collect()
}

/// WSIGN-09 (P9, D20), evidence for THR-05, on the test's clock: with two
/// web views watching and the toast queue full, a browser is paired. Each
/// web view is told the pairing's announcement ahead of the queue, in
/// place of the toast that shows: it names the browser by its name and
/// its browser ID, the address and the method. A web view that dismisses
/// it takes it from no other that has yet to show it, however long that
/// one is hidden. Once it was shown
/// for its three seconds the toast it interrupted is back for all of its
/// own. The terminal prints one line and the log has one record, which
/// say the same. A web view that connects later is shown nothing of it.
#[test]
fn wsign_09_a_pairing_is_announced_in_every_web_view_ahead_of_a_full_queue() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let sessions = TITLES.map(|title| watched(&package, title));
    let (mut web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let here = phone.origin();
    let mut first = Page::open(&phone, SIZE.0, SIZE.1);
    let mut second = Page::open(&laptop, SIZE.0, SIZE.1);
    let (mut ids, mut others) = (0, 0);
    settled(&mut first, &mut ids);
    settled(&mut second, &mut others);
    // Those two pairings were announced to nobody, and are not kept.
    assert_eq!((&first.toast, &second.toast), (&Value::Null, &Value::Null));
    fills_the_queue(&package, &mut first, &sessions);
    second.is_shown_toast("Amber");
    let interrupted = first.toast.clone();
    web.move_clock(&clock, 1_000);

    let tablet = pair(&package, &web, "Tablet");
    let text = format!(
        "Paired {} at {here}, with a pairing code",
        named("Tablet", &tablet)
    );
    let announcement = announced(&mut first, &text);
    assert_eq!(announced(&mut second, &text), announcement);
    assert_ne!(announcement["id"], interrupted["id"]);

    // Dismissed in one, before the other said that it shows it.
    first.answers_toast("toast_dismissed");
    settled(&mut first, &mut ids);
    settled(&mut second, &mut others);
    assert_ne!(first.toast["text"], text.as_str());
    assert_eq!(second.toast, announcement, "it is not gone from the other");
    // However long the other cannot be seen, it is shown it when it is
    // seen again, and it is not over before that.
    // The first has no spot meanwhile for what it is to show, and says so:
    // a toast waits three seconds for one that says nothing.
    second.presents(SIZE.0, SIZE.1, &json!({ "visible": false }));
    settled(&mut second, &mut others);
    settled(&mut first, &mut ids);
    if first.toast != Value::Null {
        first.answers_toast("toast_blocked");
        settled(&mut first, &mut ids);
    }
    let mut now = 1_000;
    for _ in 0..3 {
        now += SHOWN;
        web.move_clock(&clock, now);
        settled(&mut first, &mut ids);
        settled(&mut second, &mut others);
        assert_eq!(second.toast, Value::Null, "a hidden page shows none");
    }
    second.reports(SIZE.0, SIZE.1);
    let seen = announced(&mut second, &text);
    show(&mut [(&mut second, &mut others)]);
    web.move_clock(&clock, now + SHOWN - 1);
    settled(&mut second, &mut others);
    assert_eq!(second.toast, seen, "a millisecond before");
    first.reports(SIZE.0, SIZE.1);
    settled(&mut first, &mut ids);
    web.move_clock(&clock, now + SHOWN);
    is_back(&mut [&mut first, &mut second], &interrupted);

    // One that connects now is shown nothing from before.
    let mut later = Page::open(&tablet, SIZE.0, SIZE.1);
    let mut theirs = 0;
    settled(&mut later, &mut theirs);
    assert_eq!(later.toast, Value::Null);

    let log = web.log();
    let paired = records(&log, "browser paired");
    let record = format!(
        "browser paired browser=\"Tablet\" id={} address={here} method=\"a pairing code\"",
        tablet.browser_id()
    );
    assert_eq!(paired.len(), 3, "one record for each pairing: {log}");
    assert!(paired[2].ends_with(&record), "{log}");
    let printed = lines(&web.stopped().stdout);
    assert_eq!(
        said(&printed, &text.replacen('P', "p", 1)).len(),
        1,
        "{printed:?}"
    );
    finish(&package);
}

/// WTOAST-03 (BH, D18), evidence for THR-05 and THR-12, on the test's
/// clock: with the queue full, a revocation from a web view, an added
/// passkey, a removed one and the expiry of a pairing each interrupt the
/// toast that shows, in every web view that is still entitled to one. Each
/// names what changed and the paired browser that did it. A browser that
/// is revoked is closed, and is told nothing of it. Each time the
/// interrupted toast comes back for its full three seconds, with no second
/// bell, and its turn in the queue is kept.
#[test]
fn wtoast_03_a_revocation_a_passkey_and_an_expiry_interrupt_and_the_toast_returns_in_full() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let sessions = TITLES.map(|title| watched(&package, title));
    let (mut web, clock) = stopped_clock(&package, "web.pairing_days = 1");
    let [phone, laptop, tablet, unused] =
        ["Phone", "Laptop", "Tablet", "Unused"].map(|name| pair(&package, &web, name));
    let here = phone.origin();
    let mut first = Page::open(&phone, SIZE.0, SIZE.1);
    let mut second = Page::open(&laptop, SIZE.0, SIZE.1);
    let mut gone = Page::open(&tablet, SIZE.0, SIZE.1);
    let (mut ids, mut others, mut theirs) = (0, 0, 0);
    settled(&mut first, &mut ids);
    settled(&mut second, &mut others);
    settled(&mut gone, &mut theirs);
    fills_the_queue(&package, &mut first, &sessions);
    // Its bell names it as long as nothing has taken its place.
    settled(&mut first, &mut ids);
    settled(&mut second, &mut others);
    let mut now = 1_000;
    web.move_clock(&clock, now);

    // A revocation, from a web view of another paired browser.
    let interrupted = first.toast.clone();
    let rang = interrupted["id"].clone();
    ids += 1;
    asks(
        &mut first,
        ids,
        "browser_revoke",
        "browser",
        &tablet.browser_id(),
    );
    let by_phone = format!("in {}", named("Phone", &phone));
    let revoked = format!("Revoked {} at {here}, {by_phone}", named("Tablet", &tablet));
    let first_told = announced(&mut first, &revoked);
    assert_eq!(announced(&mut second, &revoked), first_told);
    assert_eq!(closed_unannounced(&mut gone), 4003);

    // A passkey is added while that one still shows: it waits its turn
    // behind it, and ahead of everything else.
    show(&mut [(&mut first, &mut ids), (&mut second, &mut others)]);
    ids += 1;
    let made = adds_passkey(&mut first, &here, ids, "Keys");
    ids += 1;
    let key = format!("\"Keys\" ({})", made.passkey_id());
    let added = format!("Passkey added: {key} for {here}, {by_phone}");
    settled(&mut first, &mut ids);
    assert_eq!(first.toast, first_told, "one at a time");
    now += SHOWN;
    web.move_clock(&clock, now);
    let second_told = announced(&mut first, &added);
    assert_eq!(announced(&mut second, &added), second_told);
    assert_ne!(second_told["id"], first_told["id"]);
    show(&mut [(&mut first, &mut ids), (&mut second, &mut others)]);
    now += SHOWN;
    web.move_clock(&clock, now);
    is_back(&mut [&mut first, &mut second], &interrupted);

    // The passkey is removed in the other browser's web view.
    let interrupted = first.toast.clone();
    show(&mut [(&mut first, &mut ids), (&mut second, &mut others)]);
    now += 1_000;
    web.move_clock(&clock, now);
    others += 1;
    asks(
        &mut second,
        others,
        "passkey_revoke",
        "passkey",
        &made.passkey_id(),
    );
    let removed = format!("Passkey removed: {key}, in {}", named("Laptop", &laptop));
    assert_eq!(
        announced(&mut second, &removed),
        announced(&mut first, &removed)
    );
    show(&mut [(&mut first, &mut ids), (&mut second, &mut others)]);
    now += SHOWN;
    web.move_clock(&clock, now);
    is_back(&mut [&mut first, &mut second], &interrupted);

    // A pairing that was never used ends when its day is over. Neither
    // web view has a clear spot for a toast that day, and each says so:
    // one that said nothing of its toast for a day would be passed over.
    let interrupted = first.toast.clone();
    for (page, ids) in [(&mut first, &mut ids), (&mut second, &mut others)] {
        page.answers_toast("toast_blocked");
        settled(page, ids);
    }
    leap(&web, &clock, DAY, &mut [&mut first, &mut second]);
    first.reports(SIZE.0, SIZE.1);
    second.reports(SIZE.0, SIZE.1);
    let expired = format!(
        "Pairing expired: {} at {here} was not used",
        named("Unused", &unused)
    );
    assert_eq!(
        announced(&mut first, &expired),
        announced(&mut second, &expired)
    );
    show(&mut [(&mut first, &mut ids), (&mut second, &mut others)]);
    web.move_clock(&clock, DAY + SHOWN);
    is_back(&mut [&mut first, &mut second], &interrupted);
    // Its turn in the queue is as it was: it shows, and the next follows.
    show(&mut [(&mut first, &mut ids), (&mut second, &mut others)]);
    web.move_clock(&clock, DAY + 2 * SHOWN - 1);
    settled(&mut first, &mut ids);
    assert_eq!(first.toast["text"], "Amber");
    settled(&mut second, &mut others);
    // Its bell rang as it showed first, and at none of its returns.
    let rang = vec![rang];
    assert_eq!((&first.bells, &second.bells), (&rang, &rang));
    web.move_clock(&clock, DAY + 2 * SHOWN);
    first.is_shown_toast("Beryl");
    second.is_shown_toast("Beryl");

    // Each was one record and one line.
    let log = web.log();
    for record in [
        "browser revoked",
        "passkey added",
        "passkey removed",
        "pairing expired",
    ] {
        assert_eq!(records(&log, record).len(), 1, "{record}: {log}");
    }
    let printed = lines(&web.stopped().stdout);
    for text in [&revoked, &added, &removed, &expired] {
        let (capital, rest) = text.split_at(1);
        let line = capital.to_lowercase() + rest;
        assert_eq!(said(&printed, &line).len(), 1, "{line}: {printed:?}");
    }
    finish(&package);
}

/// WSIGN-09, WTOAST-03 (D14, D18, D20): what a command on the serving
/// machine does is announced as done there. A browser and a passkey that
/// `c2 web revoke` removes are each announced in the web views that stay,
/// with one line and one record. A pairing that is made while no web view
/// is connected is a line and a record, and no web view is shown it later.
/// `c2 web revoke --all` is one line and one record that say how many
/// went, and every web view is closed.
#[test]
fn wtoast_03_what_the_serving_machine_revokes_is_announced_as_done_there() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let (web, _clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let tablet = pair(&package, &web, "Tablet");
    let here = phone.origin();
    let mut page = Page::open(&phone, SIZE.0, SIZE.1);
    let mut ids = 0;
    settled(&mut page, &mut ids);
    assert_eq!(page.toast, Value::Null, "nothing is kept for a web view");

    revoke(&package, "Tablet");
    let revoked = format!(
        "Revoked {} at {here}, on this machine",
        named("Tablet", &tablet)
    );
    announced(&mut page, &revoked);
    page.answers_toast("toast_dismissed");
    page.is_shown_no_toast();

    ids += 1;
    let made = adds_passkey(&mut page, &here, ids, "Keys");
    page.is_shown_toast(&format!(
        "Passkey added: \"Keys\" ({}) for {here}, in {}",
        made.passkey_id(),
        named("Phone", &phone)
    ));
    page.answers_toast("toast_dismissed");
    revoke(&package, &made.passkey_id());
    let removed = format!(
        "Passkey removed: \"Keys\" ({}), on this machine",
        made.passkey_id()
    );
    announced(&mut page, &removed);
    page.answers_toast("toast_dismissed");

    let laptop = pair(&package, &web, "Laptop");
    page.is_shown_toast(&format!(
        "Paired {} at {here}, with a pairing code",
        named("Laptop", &laptop)
    ));
    let all = scripted(&package, "c2", &["web", "revoke", "--all"]);
    assert_eq!(all.status.code(), Some(0), "{all:?}");
    assert_eq!(closed(&mut page), 4003);

    let log = web.log();
    assert_eq!(records(&log, "browser revoked").len(), 1, "{log}");
    assert_eq!(records(&log, "passkey removed").len(), 1, "{log}");
    let everybody = records(&log, "all revoked");
    assert_eq!(everybody.len(), 1, "{log}");
    assert!(
        everybody[0].ends_with("all revoked browsers=2 passkeys=0 by=\"this machine\""),
        "{log}"
    );
    let printed = lines(&web.stopped().stdout);
    for line in [
        format!(
            "revoked {} at {here}, on this machine",
            named("Tablet", &tablet)
        ),
        format!(
            "passkey removed: \"Keys\" ({}), on this machine",
            made.passkey_id()
        ),
        "revoked all on this machine. Paired browsers: 2. Passkeys: 0.".to_owned(),
    ] {
        assert_eq!(said(&printed, &line).len(), 1, "{line}: {printed:?}");
    }
    package.isolation.assert_clean();
}

/// WCON-02, WLOG-05 (D14, D18), on the test's clock: the terminal has one
/// line for each browser and each passkey that is revoked, for a pairing
/// that expires and for "revoke all", and no other line that says such a
/// thing. The line names the browser or the passkey, and the place: this
/// machine for `c2 web revoke`, and the paired browser for a web view, also
/// when that browser revokes itself.
#[test]
fn wcon_02_each_revocation_and_expiry_is_one_line_that_names_who_and_where() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let (web, clock) = stopped_clock(&package, "web.pairing_days = 1");
    let [phone, laptop, tablet, desk, unused] =
        ["Phone", "Laptop", "Tablet", "Desk", "Unused"].map(|name| pair(&package, &web, name));
    let here = phone.origin();
    let mut page = Page::open(&phone, SIZE.0, SIZE.1);
    let mut own = Page::open(&laptop, SIZE.0, SIZE.1);

    // On the serving machine: a browser, and a passkey.
    revoke(&package, "Tablet");
    let keys = adds_passkey(&mut page, &here, 1, "Keys");
    revoke(&package, &keys.passkey_id());
    // In a web view: another browser, a passkey, and the browser itself.
    let id = desk.browser_id();
    asks(&mut page, 3, "browser_revoke", "browser", &id);
    let spare = adds_passkey(&mut page, &here, 4, "Spare");
    let id = spare.passkey_id();
    asks(&mut page, 6, "passkey_revoke", "passkey", &id);
    let request = json!({ "type": "browser_revoke", "id": 1, "browser": laptop.browser_id() });
    own.view.say(&request.to_string());
    assert_eq!(closed(&mut own), 4003);
    // A pairing that was not used for its day, and everybody else.
    leap(&web, &clock, DAY, &mut [&mut page]);
    pair(&package, &web, "Last");
    let all = scripted(&package, "c2", &["web", "revoke", "--all"]);
    assert_eq!(all.status.code(), Some(0), "{all:?}");

    let printed = lines(&web.stopped().stdout);
    let gone =
        ["revoked", "passkey removed", "pairing expired"].map(|says| format!("c2 web: {says}"));
    let of_these = |line: &&String| gone.iter().any(|says| line.starts_with(says));
    let gone: Vec<&String> = printed.iter().filter(of_these).collect();
    let in_phone = format!("in {}", named("Phone", &phone));
    let expected = [
        format!(
            "revoked {} at {here}, on this machine",
            named("Tablet", &tablet)
        ),
        format!(
            "passkey removed: \"Keys\" ({}), on this machine",
            keys.passkey_id()
        ),
        format!("revoked {} at {here}, {in_phone}", named("Desk", &desk)),
        format!(
            "passkey removed: \"Spare\" ({}), {in_phone}",
            spare.passkey_id()
        ),
        format!("revoked {0} at {here}, in {0}", named("Laptop", &laptop)),
        format!(
            "pairing expired: {} at {here} was not used",
            named("Unused", &unused)
        ),
        "revoked all on this machine. Paired browsers: 2. Passkeys: 0.".to_owned(),
    ]
    .map(|line| format!("c2 web: {line}"));
    assert_eq!(gone, expected.iter().collect::<Vec<_>>(), "{printed:?}");
    package.isolation.assert_clean();
}

/// WTOAST-03, evidence for THR-05, on the test's clock: of two web views
/// one is told of an announcement and says nothing. A browser is paired,
/// one is revoked and another is paired. The web view that answers is
/// shown the second announcement the moment the first is over there, three
/// seconds after it showed it, with nothing else going on, and the third
/// the moment the second is over. The silent one is told of no other toast
/// meanwhile, and a request of its own is no answer. When it does say that
/// it shows its toast, that one is over for it, and it is shown the two
/// that it was never told of.
#[test]
fn wtoast_03_a_web_view_that_says_nothing_delays_no_announcement_for_another() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let here = phone.origin();
    let mut first = Page::open(&phone, SIZE.0, SIZE.1);
    let mut silent = Page::open(&laptop, SIZE.0, SIZE.1);
    let (mut ids, mut others) = (0, 0);
    settled(&mut first, &mut ids);
    settled(&mut silent, &mut others);

    let tablet = pair(&package, &web, "Tablet");
    let paired = format!(
        "Paired {} at {here}, with a pairing code",
        named("Tablet", &tablet)
    );
    let told = announced(&mut silent, &paired);
    assert_eq!(announced(&mut first, &paired), told);
    show(&mut [(&mut first, &mut ids)]);
    revoke(&package, "Tablet");
    let revoked = format!(
        "Revoked {} at {here}, on this machine",
        named("Tablet", &tablet)
    );
    web.move_clock(&clock, SHOWN - 1);
    settled(&mut first, &mut ids);
    assert_eq!(first.toast, told, "one at a time");
    // Nobody says anything now: the clock alone brings the next one.
    web.move_clock(&clock, SHOWN);
    announced(&mut first, &revoked);
    show(&mut [(&mut first, &mut ids)]);
    let watch = pair(&package, &web, "Watch");
    let again = format!(
        "Paired {} at {here}, with a pairing code",
        named("Watch", &watch)
    );
    web.move_clock(&clock, 2 * SHOWN - 1);
    settled(&mut first, &mut ids);
    assert_eq!(first.toast["text"], revoked.as_str());
    web.move_clock(&clock, 2 * SHOWN);
    announced(&mut first, &again);
    show(&mut [(&mut first, &mut ids)]);
    web.move_clock(&clock, 3 * SHOWN);
    first.is_shown_no_toast();
    // A request of the silent one is no answer to a toast.
    settled(&mut silent, &mut others);
    assert_eq!(silent.toast, told, "it is told of no other meanwhile");

    // It answers, and takes part again: the one it said nothing of is
    // over for it, and it is shown the two that it was never told of.
    let (mut seen, mut numbers) = (Vec::new(), vec![told["id"].clone()]);
    for round in 4..6 {
        show(&mut [(&mut silent, &mut others)]);
        silent.until("the next announcement", |page| {
            page.toast["kind"] == "announcement" && !numbers.contains(&page.toast["id"])
        });
        numbers.push(silent.toast["id"].clone());
        seen.push(silent.toast["text"].as_str().expect("its words").to_owned());
        show(&mut [(&mut silent, &mut others)]);
        web.move_clock(&clock, round * SHOWN);
    }
    seen.sort();
    assert_eq!(seen, [again, revoked], "each one, once");
    settled(&mut silent, &mut others);
    assert_eq!(silent.toast, Value::Null);
    settled(&mut first, &mut ids);
    assert_eq!(first.toast, Value::Null, "the other is shown none again");
    web.stopped();
    package.isolation.assert_clean();
}
