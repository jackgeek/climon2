//! #1411 (spec #1300): a session's clipboard copy is fetched for one web
//! view only, at the Web layer: the packaged web monitor beside real
//! sessions, and browser stand-ins, with no browser. The scenarios are
//! WCLIP-01 to WCLIP-06 and WCLIP-08, and WMSG-05 for a copy, of the web
//! monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from ADR 0023, from resolution #1263 and from the
//! web view protocol's pages of `clipboard_pull`, `part`, `part_ack`,
//! `sessions` and `toast`, never taken from the code under test. What a
//! user does with the command, and what the page writes to the device's
//! clipboard, is the Page layer's (#1412).
//!
//! Each copy's text is registered as session text, so the blanket check
//! that ends every scenario here holds that no log, no file of the web
//! monitor and nothing it printed has any of it.
//!
//! Nothing here waits for time to pass, and no test touches the clipboard
//! of the computer it runs on: a copy ends in the test's own memory.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::blanket::web::session_text;
use serde_json::{Value, json};
use std::fs;
use support::{
    Package,
    frozen::Frozen,
    remote::{copying, finish, linked, osc52, print, printed},
    view::{Page, settled},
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

/// The largest copy with the default `monitor.limits.payload.clipboard_kib`.
const MIB: usize = 1_048_576;

/// What a `result` is when its request was done.
fn done(id: u64) -> Value {
    json!({ "type": "result", "id": id, "error": null })
}

fn error(code: &str, text: Option<&str>) -> Value {
    json!({ "code": code, "text": text })
}

/// The session `title` of `package` copies `text` to the clipboard, and
/// has written it out.
fn copies(package: &Package, title: &str, text: &[u8]) {
    if let Ok(text) = std::str::from_utf8(text) {
        // A long copy is looked for by its beginning.
        let start = text.char_indices().nth(40).map_or(text.len(), |(at, _)| at);
        session_text(&text[..start]);
    }
    print(package, title, &osc52(text));
    printed(&package.isolation.home().join(format!("{title}.copy")));
}

/// A copy of exactly `bytes` bytes that begins with `word`: characters of
/// one, two, three and four bytes, and those that a message writes as two
/// bytes or as six.
fn long(word: &str, bytes: usize) -> String {
    let unit = "a\"\\\n\u{1}é日\u{1f600}";
    let mut text = word.to_owned();
    while text.len() + unit.len() <= bytes {
        text.push_str(unit);
    }
    text.push_str(&"z".repeat(bytes - text.len()));
    assert_eq!(text.len(), bytes);
    text
}

/// Reads until both `pages` are told to show the toast of the kind `copy`
/// that says `text` of `session`, with `detail` under it, and holds that
/// it is the same one. One of them dismisses it, and both are told that
/// there is none.
fn toasted(pages: &mut [&mut Page], session: &str, text: &str, detail: Option<&str>) {
    let mut ids = Vec::new();
    for page in pages.iter_mut() {
        page.is_shown_toast(text);
        let toast = json!({
            "id": page.toast["id"], "kind": "copy", "state": null, "session": session,
            "machine": null, "text": text, "detail": detail, "remaining_ms": 3_000,
        });
        assert_eq!(page.toast, toast);
        ids.push(page.toast["id"].clone());
    }
    assert!(ids.iter().all(|id| *id == ids[0]), "{ids:?}");
    pages[0].answers_toast("toast_dismissed");
    for page in pages.iter_mut() {
        page.is_shown_no_toast();
    }
}

/// Reads what the `clipboard_pull` `id` gives `page`, from the part that
/// is the `first` it was ever sent: each part is of this request, numbered
/// from 0, within one message and not empty, and only the last says that
/// it is the last. Each but the last is acknowledged, but for the first
/// `taken` of them, which the test acknowledged itself. Gives the text
/// and the `result`.
fn reads(page: &mut Page, id: u64, first: usize, taken: usize) -> (String, Value) {
    let mut text = String::new();
    let mut at = first;
    loop {
        page.until("a part or the result", |page| {
            page.parts.len() > at || page.is_answered(id)
        });
        let Some(part) = page.parts.get(at).cloned() else {
            break;
        };
        let number = at - first;
        let piece = part["text"].as_str().expect("the text of a part");
        let expected = json!({
            "type": "part", "id": id, "number": number, "text": piece, "last": part["last"],
        });
        assert_eq!(part, expected);
        assert!(!piece.is_empty());
        assert!(part.to_string().len() <= MESSAGE_MOST);
        text.push_str(piece);
        at += 1;
        if part["last"] == true {
            break;
        }
        if number >= taken {
            page.acknowledges_part(id, number as u64);
        }
    }
    let result = page.whole_result(id);
    assert_eq!(page.parts.len(), at, "no part after the last");
    (text, result)
}

/// Asks for the copy of `session` with the request `id`, and reads it as
/// [`reads`] does.
fn fetches(page: &mut Page, id: u64, session: &str) -> (String, Value) {
    let first = page.parts.len();
    page.asks_copy(id, session);
    reads(page, id, first, 0)
}

/// Whether anything that `page` was told but the parts of a copy holds
/// `text`.
fn told_outside_parts(page: &Page, text: &str) -> bool {
    let written = serde_json::to_string(text).unwrap();
    let inner = &written[1..written.len() - 1];
    let others = page.texts.iter().filter(|told| !told.contains("\"part\""));
    others.into_iter().any(|told| told.contains(inner))
}

/// Ends the scenario: the web monitor stops, the sessions end, and the
/// blanket check of the package's home finds no copy's text.
fn ends(web: climon2_test_term::web::WebMonitor, package: &Package) {
    web.stopped();
    finish(package);
    package.assert_clean();
}

/// WCLIP-01 (CL6-8, CL14, CL24, H13), at the Web layer: a session copies
/// twice with two web views open, one of which holds the session. Each
/// copy toasts in both, the holder's included, with the session and the
/// size and never the text, and its row says its number and size. No byte
/// of a copy is sent to either before one asks. Then only the web view
/// that asked receives the latest copy, exactly. The holder may ask too,
/// and each request fetches again.
#[test]
fn wclip_01_a_copy_is_announced_in_every_web_view_and_sent_to_the_one_that_asks() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = copying(&package, "Alpha");
    copying(&package, "Beta");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut holder = Page::open(&browser, SIZE.0, SIZE.1);
    let mut other = Page::open(&browser, SIZE.0, SIZE.1);
    assert_eq!(holder.selects(1, &alpha), Value::Null);
    holder.until("the session", |page| page.show["session"] == alpha.as_str());
    holder.acks();
    holder.controls();
    let (mut held, mut others) = (1, 0);
    settled(&mut holder, &mut held);
    settled(&mut other, &mut others);
    assert_eq!(holder.listed[&alpha]["copy"], Value::Null);

    let first = "the first copy: quince-7141";
    copies(&package, "Alpha", first.as_bytes());
    let said = format!("Alpha: copied {} B", first.len());
    toasted(&mut [&mut holder, &mut other], &alpha, &said, None);
    let second = "the second copy: 日本 \"medlar-9052\"\r\n\tand a line";
    copies(&package, "Alpha", second.as_bytes());
    let said = format!("Alpha: copied {} B", second.len());
    toasted(&mut [&mut other, &mut holder], &alpha, &said, None);
    for page in [&mut holder, &mut other] {
        let latest = json!({ "number": 2, "size": second.len() });
        page.lists(&alpha, "copy", &latest);
        page.caught_up();
        assert_eq!(
            page.parts,
            [] as [Value; 0],
            "nothing before it is asked for"
        );
        for text in [first, second] {
            assert!(!told_outside_parts(page, text), "{text}");
        }
    }

    others += 1;
    assert_eq!(
        fetches(&mut other, others, &alpha),
        (second.to_owned(), done(others))
    );
    settled(&mut holder, &mut held);
    assert_eq!(holder.parts, [] as [Value; 0], "only the one that asked");
    assert!(!told_outside_parts(&holder, second));
    assert!(!told_outside_parts(&other, second));
    // CL29: the pull is one record, with the browser, the session and the
    // size of the copy. The blanket check holds that nothing of the copy
    // is in a log.
    let pulled = format!(
        "clipboard copy pulled browser=\"Phone\" id={} session=\"{alpha}\" bytes={}",
        browser.browser_id(),
        second.len()
    );
    climon2_test_term::give_up::wait_for("the record of the pull", || {
        (web.log().matches(&pulled).count() == 1).then_some(())
    });

    // The holder may ask too, and so may the other again.
    held += 1;
    assert_eq!(
        fetches(&mut holder, held, &alpha),
        (second.to_owned(), done(held))
    );
    others += 1;
    assert_eq!(
        fetches(&mut other, others, &alpha),
        (second.to_owned(), done(others))
    );
    // Asking took nothing: the holder still controls its session.
    assert_eq!(holder.selection["control"], "controlling");
    assert_eq!(other.selection["session"], Value::Null);
    ends(web, &package);
}

/// WCLIP-02 (CL4-6, CL12, CL16), at the Web layer. A web view that
/// connects after a copy was made is shown no toast, is told the copy's
/// number and size, and can fetch it. A copy made while a relay's link is
/// down cannot be fetched then, and toasts once the link is back, in the
/// library's words, which name the relay. A copy larger than its
/// session's own limit says so with that limit, and the copy before it
/// can still be fetched.
#[test]
fn wclip_02_a_late_web_view_a_link_gap_and_a_copy_too_large_for_its_session() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let (hub, mut relay) = linked(&["laptop"]);
    copying(&relay.package, "Gamma");
    // A session of this machine that holds 1 KiB at most.
    let home = hub.isolation.climon2_home();
    fs::create_dir_all(&home).unwrap();
    let small = "monitor.limits.payload.clipboard_kib = 1\n";
    fs::write(home.join("config.toml"), small).unwrap();
    let delta = copying(&hub, "Delta");
    let web = unhurried(&hub, "");
    let browser = pair(&hub, &web, "Phone");
    let mut early = Page::open(&browser, SIZE.0, SIZE.1);
    let of_gamma = |page: &Page| {
        let mut rows = page.listed.iter();
        let row = rows.find(|(_, row)| row["title"] == "Gamma");
        row.map(|(session, _)| session.clone())
    };
    early.until("the relay's session", |page| of_gamma(page).is_some());
    let gamma = of_gamma(&early).unwrap();
    let mut ids = 0;
    settled(&mut early, &mut ids);

    let before = "made before the late one came: sloe-3310";
    copies(&relay.package, "Gamma", before.as_bytes());
    let said = format!("Gamma: copied {} B", before.len());
    early.is_shown_toast(&said);
    assert_eq!(early.toast["kind"], "copy");
    assert_eq!(early.toast["machine"], "laptop");
    assert_eq!(early.toast["session"], gamma.as_str());
    early.answers_toast("toast_dismissed");
    early.is_shown_no_toast();

    let mut late = Page::open(&browser, SIZE.0, SIZE.1);
    let mut lates = 0;
    settled(&mut late, &mut lates);
    assert!(late.toast.is_null(), "{}", late.toast);
    assert!(!late.texts.iter().any(|told| told.contains("copied")));
    let held = json!({ "number": 1, "size": before.len() });
    assert_eq!(late.listed[&gamma]["copy"], held);
    lates += 1;
    assert_eq!(
        fetches(&mut late, lates, &gamma),
        (before.to_owned(), done(lates))
    );

    // The link goes down, and a copy is made meanwhile.
    relay.kill();
    for page in [&mut early, &mut late] {
        page.until("the link toast", |page| page.toast["kind"] == "link");
    }
    early.answers_toast("toast_dismissed");
    for page in [&mut early, &mut late] {
        page.is_shown_no_toast();
        page.lists(&gamma, "state", &json!("link_lost"));
    }
    let during = "made while the link was down: damson-5586";
    copies(&relay.package, "Gamma", during.as_bytes());
    ids += 1;
    let unreachable = error("unreachable", Some("Cannot reach the session"));
    assert_eq!(fetches(&mut early, ids, &gamma).1["error"], unreachable);
    assert_eq!(early.parts, [] as [Value; 0]);
    relay.start_again();
    let said = format!("Gamma: copied {} B", during.len());
    for page in [&mut early, &mut late] {
        page.is_shown_toast(&said);
        assert_eq!(page.toast["machine"], "laptop");
        page.lists(
            &gamma,
            "copy",
            &json!({ "number": 2, "size": during.len() }),
        );
    }
    late.answers_toast("toast_dismissed");
    for page in [&mut early, &mut late] {
        page.is_shown_no_toast();
    }
    ids += 1;
    assert_eq!(
        fetches(&mut early, ids, &gamma),
        (during.to_owned(), done(ids))
    );

    // Delta holds 1 KiB at most: a copy of that size, then one byte more.
    let fits = long("bullace-2207 ", 1024);
    copies(&hub, "Delta", fits.as_bytes());
    toasted(
        &mut [&mut early, &mut late],
        &delta,
        "Delta: copied 1 KiB",
        None,
    );
    copies(&hub, "Delta", "y".repeat(1025).as_bytes());
    let over = "Delta: copy too large to offer (over 1 KiB)";
    let previous = Some("the previous copy is still available");
    toasted(&mut [&mut late, &mut early], &delta, over, previous);
    assert_eq!(
        late.listed[&delta]["copy"],
        json!({ "number": 1, "size": 1024 })
    );
    lates += 1;
    assert_eq!(fetches(&mut late, lates, &delta), (fits, done(lates)));

    web.stopped();
    finish(&relay.package);
    relay.stop();
    finish(&hub);
    hub.assert_clean();
}

/// WMSG-05 (W4, M19) for a copy, and WCLIP-03 (CL10), at the Web layer. A
/// copy of the largest size goes in parts of one message at most, eight
/// before the first is acknowledged. The session's output, a ping and
/// another request pass between them. The session copies again while the
/// first copy is still on its way: the new copy is announced, the old one
/// arrives whole and exactly, cut between whole characters, and the next
/// request gives the new one.
#[test]
fn wmsg_05_a_copy_goes_in_parts_and_wclip_03_arrives_whole_though_the_session_copies_again() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = copying(&package, "Alpha");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    assert_eq!(page.selects(1, &alpha), Value::Null);
    page.until("the session", |page| page.show["session"] == alpha.as_str());
    page.acks();
    page.controls();
    let mut ids = 1;
    settled(&mut page, &mut ids);
    let mut pages = [&mut page];

    let old = long("the old copy: greengage-6093 ", MIB);
    copies(&package, "Alpha", old.as_bytes());
    toasted(&mut pages, &alpha, "Alpha: copied 1024 KiB", None);
    let [page] = pages;
    ids += 1;
    let pull = ids;
    page.asks_copy(pull, &alpha);
    page.until("eight parts", |page| {
        page.parts.len() == UNACKNOWLEDGED_MOST
    });
    // Everything else passes, and no ninth part comes.
    session_text("said meanwhile");
    print(&package, "Alpha", b"said meanwhile\r\n");
    page.until("the session's output", |page| page.shows("said meanwhile"));
    settled(page, &mut ids);
    assert_eq!(page.parts.len(), UNACKNOWLEDGED_MOST);
    assert!(!page.is_answered(pull));

    // The session copies again while the old copy is on its way.
    let new = "the new copy: mirabelle-4478";
    copies(&package, "Alpha", new.as_bytes());
    let said = format!("Alpha: copied {} B", new.len());
    toasted(&mut [&mut *page], &alpha, &said, None);
    page.lists(&alpha, "copy", &json!({ "number": 2, "size": new.len() }));
    assert_eq!(page.parts.len(), UNACKNOWLEDGED_MOST);

    // One acknowledgement is of every part before it too.
    page.acknowledges_part(pull, 6);
    page.until("seven parts more", |page| page.parts.len() == 15);
    settled(page, &mut ids);
    assert_eq!(page.parts.len(), 15);
    page.acknowledges_part(pull, 7);
    let (text, result) = reads(page, pull, 0, 8);
    assert_eq!(result, done(pull));
    assert_eq!(text.len(), MIB);
    assert!(text == old, "the old copy, exactly");
    assert!(page.parts.len() > 16, "{}", page.parts.len());

    ids += 1;
    assert_eq!(fetches(page, ids, &alpha), (new.to_owned(), done(ids)));
    ends(web, &package);
}

/// WCLIP-04 (CL13, CL26), at the Web layer. A fetch in another web view
/// abandons the one before it, which says so, is sent no part more and so
/// has nothing to use. Two requests of one web view for one session end
/// with the first abandoned and the second given the whole copy, and of
/// two for two sessions the later one's copy arrives.
#[test]
fn wclip_04_a_later_fetch_abandons_the_earlier_which_says_so() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = copying(&package, "Alpha");
    let beta = copying(&package, "Beta");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut first = Page::open(&browser, SIZE.0, SIZE.1);
    let mut second = Page::open(&browser, SIZE.0, SIZE.1);
    let (mut ids, mut others) = (0, 0);
    settled(&mut first, &mut ids);
    settled(&mut second, &mut others);
    let large = long("of Alpha: whortle-8125 ", 700_000);
    copies(&package, "Alpha", large.as_bytes());
    toasted(
        &mut [&mut first, &mut second],
        &alpha,
        "Alpha: copied 683.6 KiB",
        None,
    );
    let little = "of Beta: rowan-1904";
    copies(&package, "Beta", little.as_bytes());
    let said = format!("Beta: copied {} B", little.len());
    toasted(&mut [&mut first, &mut second], &beta, &said, None);
    let abandoned = error("abandoned", None);

    // In one web view, then in another before the first ends.
    ids += 1;
    let earlier = ids;
    first.asks_copy(earlier, &alpha);
    first.until("eight parts", |page| {
        page.parts.len() == UNACKNOWLEDGED_MOST
    });
    others += 1;
    assert_eq!(
        fetches(&mut second, others, &beta),
        (little.to_owned(), done(others))
    );
    assert_eq!(first.result(earlier), abandoned);
    first.acknowledges_part(earlier, 7);
    settled(&mut first, &mut ids);
    assert_eq!(first.parts.len(), UNACKNOWLEDGED_MOST, "no part more");
    assert!(first.parts.iter().all(|part| part["last"] == false));

    // Twice in one web view on one session.
    let before = first.parts.len();
    let (one, two) = (ids + 1, ids + 2);
    ids = two;
    first.asks_copy(one, &alpha);
    first.asks_copy(two, &alpha);
    assert_eq!(first.result(one), abandoned);
    let mine = |page: &Page, id: u64| {
        let parts = page.parts[before..].iter();
        parts
            .filter(|part| part["id"] == id)
            .cloned()
            .collect::<Vec<_>>()
    };
    let of_one = mine(&first, one);
    assert!(
        of_one.iter().all(|part| part["last"] == false),
        "it is not whole"
    );
    let from = before + of_one.len();
    let (text, result) = reads(&mut first, two, from, 0);
    assert_eq!(result, done(two));
    assert!(text == large, "the whole copy, once");
    assert_eq!(mine(&first, one), of_one, "no part more of the first");

    // On two sessions in one web view.
    let before = first.parts.len();
    let (one, two) = (ids + 1, ids + 2);
    ids = two;
    first.asks_copy(one, &alpha);
    first.asks_copy(two, &beta);
    assert_eq!(first.result(one), abandoned);
    let of_one = mine(&first, one).len();
    let (text, result) = reads(&mut first, two, before + of_one, 0);
    assert_eq!((text.as_str(), result), (little, done(two)));
    assert!(mine(&first, one).iter().all(|part| part["last"] == false));
    assert_eq!(ids, two);
    ends(web, &package);
}

/// WCLIP-05 (CL1, CL19, CL22, CL25), at the Web layer.
/// `monitor.limits.payload.clipboard_kib` is the largest copy the web
/// monitor fetches, and a session may hold a larger one. A copy of exactly
/// the limit arrives. One of a byte more is refused with both sizes, in
/// its toast and when it is asked for, and no part of it is sent. A copy
/// that is not valid text is refused in the web monitor's words, and no
/// part of it is sent either.
#[test]
fn wclip_05_a_copy_over_the_limit_or_not_text_is_refused_whole() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    // The sessions hold the default: 1,024 KiB.
    let alpha = copying(&package, "Alpha");
    let web = unhurried(&package, "monitor.limits.payload.clipboard_kib = 2");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    let mut ids = 0;
    settled(&mut page, &mut ids);
    let setup = page.texts.iter().find(|told| told.contains("\"setup\""));
    let setup: Value = serde_json::from_str(setup.expect("the setup")).unwrap();
    assert_eq!(setup["limits"], json!({ "clipboard_bytes": 2048 }));

    let at = long("at the limit: service-7730 ", 2048);
    copies(&package, "Alpha", at.as_bytes());
    toasted(&mut [&mut page], &alpha, "Alpha: copied 2 KiB", None);
    ids += 1;
    assert_eq!(fetches(&mut page, ids, &alpha), (at, done(ids)));

    let over = long("over the limit: azarole-6619 ", 2049);
    copies(&package, "Alpha", over.as_bytes());
    let said = "Alpha: copy too large for this monitor (2.1 KiB, limit 2 KiB)";
    toasted(&mut [&mut page], &alpha, said, None);
    page.lists(&alpha, "copy", &json!({ "number": 2, "size": 2049 }));
    ids += 1;
    let before = page.parts.len();
    let said = "Copy too large for this monitor (2.1 KiB, limit 2 KiB)";
    let too_large = error("too_large", Some(said));
    assert_eq!(fetches(&mut page, ids, &alpha).1["error"], too_large);
    assert_eq!(page.parts.len(), before);

    // Text of another encoding: its bytes are no UTF-8.
    copies(&package, "Alpha", b"caf\xe9 medlar-0091 na\xefve");
    session_text("medlar-0091");
    toasted(&mut [&mut page], &alpha, "Alpha: copied 22 B", None);
    ids += 1;
    let said = "This copy is not text a browser can take";
    let not_text = error("not_text", Some(said));
    assert_eq!(fetches(&mut page, ids, &alpha).1["error"], not_text);
    assert_eq!(page.parts.len(), before, "nothing of it, changed or not");
    settled(&mut page, &mut ids);
    assert!(!page.texts.iter().any(|told| told.contains("medlar-0091")));
    ends(web, &package);
}

/// WCLIP-06 (CL16, CL17), at the Web layer: each ending has its own error
/// and sends no part. A session that made no copy; one whose daemon is
/// lost while its copy is fetched, which did not arrive; that session
/// afterwards, which cannot be reached; one that has ended, whose copy
/// went with it; and one that is not listed.
#[test]
fn wclip_06_each_ending_has_its_own_error_and_sends_no_part() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let stalls = copying(&package, "Stalls");
    let quiet = copying(&package, "Quiet");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut page = Page::open(&browser, SIZE.0, SIZE.1);
    let mut ids = 0;
    settled(&mut page, &mut ids);
    let mut ending = |page: &mut Page, session: &str| {
        ids += 1;
        fetches(page, ids, session).1["error"].clone()
    };

    let no_copy = error("no_copy", Some("This session has no copy"));
    assert_eq!(ending(&mut page, &quiet), no_copy);

    let lost = "lost on its way: bilberry-2846";
    copies(&package, "Stalls", lost.as_bytes());
    let said = format!("Stalls: copied {} B", lost.len());
    toasted(&mut [&mut page], &stalls, &said, None);
    // Its daemon answers nothing from now on, and is asked.
    let daemon = Frozen::daemon(&package, &stalls);
    let mut asked = 1_000;
    page.asks_copy(asked, &stalls);
    settled(&mut page, &mut asked);
    assert!(!page.is_answered(1_000), "it is being fetched");
    daemon.ends();
    let not_arrived = error("not_arrived", Some("The copy did not arrive"));
    assert_eq!(page.result(1_000), not_arrived);
    let mut ids = asked;
    let mut ending = |page: &mut Page, session: &str| {
        ids += 1;
        fetches(page, ids, session).1["error"].clone()
    };
    page.until("the session to be lost", |page| {
        page.listed[&stalls]["state"] != "running"
    });
    let unreachable = error("unreachable", Some("Cannot reach the session"));
    assert_eq!(ending(&mut page, &stalls), unreachable);

    let went = "went with its session: tayberry-5120";
    copies(&package, "Quiet", went.as_bytes());
    let said = format!("Quiet: copied {} B", went.len());
    toasted(&mut [&mut page], &quiet, &said, None);
    finish(&package);
    page.lists(&quiet, "state", &json!("succeeded"));
    let ended = error("ended", Some("The copy went with the session"));
    assert_eq!(ending(&mut page, &quiet), ended);
    let unlisted = "0d5c0000-0000-4000-8000-00000000ffff";
    assert_eq!(ending(&mut page, unlisted), error("gone", None));
    assert_eq!(ending(&mut page, "no reference"), error("gone", None));

    assert_eq!(page.parts, [] as [Value; 0]);
    for text in [lost, went] {
        assert!(!told_outside_parts(&page, text));
    }
    web.stopped();
}

/// WCLIP-08 (CL28), at the Web layer: the connection of a web view is lost
/// while its copy is on its way. The fetch ends there: a web view that
/// connects afterwards, as the same page, is sent nothing of it and no
/// answer to it, and its own request fetches the copy anew.
#[test]
fn wclip_08_a_fetch_ends_with_its_connection_and_is_not_resumed() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = copying(&package, "Alpha");
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let id = format!("{:032x}", 7);
    let mut page = Page::again(&browser, &id, None, SIZE);
    let mut ids = 0;
    settled(&mut page, &mut ids);
    let large = long("lost with its connection: cloudberry-3375 ", 700_000);
    copies(&package, "Alpha", large.as_bytes());
    toasted(&mut [&mut page], &alpha, "Alpha: copied 683.6 KiB", None);
    ids += 1;
    page.asks_copy(ids, &alpha);
    page.until("eight parts", |page| {
        page.parts.len() == UNACKNOWLEDGED_MOST
    });
    drop(page);

    let mut back = Page::again(&browser, &id, None, SIZE);
    let mut backs = 0;
    settled(&mut back, &mut backs);
    settled(&mut back, &mut backs);
    assert_eq!(back.parts, [] as [Value; 0], "it is not resumed");
    assert!(!back.texts.iter().any(|told| told.contains("abandoned")));
    backs += 1;
    let (text, result) = fetches(&mut back, backs, &alpha);
    assert_eq!(result, done(backs));
    assert!(text == large, "the whole copy, anew");
    ends(web, &package);
}
