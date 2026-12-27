//! #1350 (spec #1300): what a pairing code is worth, at the Web layer: the
//! packaged web monitor and the packaged `c2 web pair` in a terminal, real
//! programs, no browser. The scenarios are WSIGN-06, WSIGN-07 and WCON-01
//! of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is
//! written here from those rows and from the pairing pages of the web view
//! protocol, never taken from the code under test.
//!
//! Two answers that must be the same answer are compared by every byte
//! the web monitor sent, status line and headers included. Time passes
//! only on the clock the test moves.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    Terminal,
    browser_pairing::{Browser, dialog_reads_keys},
    give_up,
    web::{Answer, WebMonitor},
};
use serde_json::{Value, json};
use std::{fs, path::Path};
use support::{
    Package,
    library::archive,
    web::{c2, listing, pair_with, paired, shown_code, started, stopped_clock, terminal},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

/// What the command says when its pairing ended with nobody paired, for
/// each reason this file brings about.
const EXPIRED: &str = "climon2: error: the pairing code expired; no browser was paired";
const CANCELLED: &str = "climon2: error: the pairing was cancelled; no browser was paired";
const REPLACED: &str =
    "climon2: error: a newer pairing took this one's place; no browser was paired";
const WRONG_CODES: &str = "climon2: error: five wrong codes were entered, so the pairing was \
                           cancelled; no browser was paired";
const WENT_AWAY: &str = "climon2: error: the web monitor went away before the pairing ended";
/// What the command of a newer pairing says of the one it replaced.
const TOOK_PLACE: &str =
    "This pairing took the place of one that was under way, whose code no longer works.";

fn waiting() -> Value {
    json!({ "result": "waiting", "started_by": null })
}

/// A code of the right shape that is not `code`: its first character is
/// another one.
fn wrong(code: &str) -> String {
    let other = if code.starts_with('2') { "3" } else { "2" };
    format!("{other}{}", &code[1..])
}

/// The one answer that refuses a code, every byte of it: what `browser`
/// is sent for a code while no pairing is under way. It is checked here
/// to be the 200 with the refusal the protocol states, and every later
/// refusal is compared with it whole.
fn refusal(browser: &Browser) -> Vec<u8> {
    let bytes = browser.enter_bytes("2345 6789", "Phone");
    let answer = Answer::parse(&bytes).expect("an HTTP answer");
    assert_eq!(answer.status, "HTTP/1.1 200 OK");
    assert_eq!(answer.header("Content-Type"), Some("application/json"));
    assert_eq!(answer.header("Cache-Control"), Some("no-store"));
    assert_eq!(answer.header("Connection"), Some("close"));
    assert_eq!(answer.body, b"{\"result\":\"refused\"}");
    // The checked request gets the same.
    assert_eq!(
        browser.enter("2345 6789", "Phone"),
        json!({ "result": "refused" })
    );
    bytes
}

/// What the web monitor's log holds once it has a record with `text`.
fn logged(web: &WebMonitor, text: &str) -> String {
    give_up::wait_for(&format!("a record with {text:?}"), || {
        Some(web.log()).filter(|log| log.contains(text))
    })
}

/// How many wrong codes the log records, once it records `most` of them.
/// A wrong code is recorded only while a code is outstanding.
fn wrong_codes(web: &WebMonitor, most: usize) -> usize {
    let counted = |log: &str| log.matches("wrong pairing code").count();
    give_up::wait_for(&format!("{most} wrong codes in the log"), || {
        Some(counted(&web.log())).filter(|count| *count >= most)
    })
}

/// The command ends having paired nobody, and says `why`.
fn ends_unpaired(command: &mut Terminal, why: &str) {
    command.wait_for_text(why).unwrap();
    assert_eq!(command.wait_exit().unwrap(), 125);
}

/// The terminal's user approves the browser that waits, under the name it
/// gave itself: Tab chooses Approve and Enter presses it.
fn approve(command: &mut Terminal, browser: &Browser, name: &str) {
    command.wait_for_text("[> Cancel <]").unwrap();
    dialog_reads_keys(command);
    command.send("\t").unwrap();
    command.wait_for_text("[> Approve <]").unwrap();
    command.send("\r").unwrap();
    let paired = format!("Paired \"{name}\" (browser ID {}).", browser.browser_id());
    command.wait_for_text(&paired).unwrap();
    assert_eq!(command.wait_exit().unwrap(), 0);
}

/// The terminal's user presses Enter with Cancel chosen, as it is from
/// the start.
fn cancel(command: &mut Terminal) {
    command.wait_for_text("[> Cancel <]").unwrap();
    dialog_reads_keys(command);
    command.send("\r").unwrap();
    ends_unpaired(command, CANCELLED);
}

/// Whether any file under `folder` holds `text`.
fn held_under(folder: &Path, text: &str) -> bool {
    let entries = fs::read_dir(folder).expect("list a folder of the home");
    entries.map(|entry| entry.expect("an entry")).any(|entry| {
        let kind = entry.file_type().expect("the kind of an entry");
        if kind.is_dir() {
            return held_under(&entry.path(), text);
        }
        let read = kind.is_file().then(|| fs::read(entry.path()).ok());
        let bytes = read.flatten().unwrap_or_default();
        bytes
            .windows(text.len())
            .any(|window| window == text.as_bytes())
    })
}

/// WSIGN-06 (P5, W8): a code admits one browser. With none outstanding a
/// code is refused; so is a wrong one; the first browser to enter the
/// code takes it, and the same code from a second browser is refused
/// while the first waits and after it was paired, and from the first
/// itself once it is used. Every one of those refusals is the same answer
/// in every byte, and only the first browser is paired.
#[test]
fn wsign_06_a_code_admits_one_browser_and_every_refusal_is_the_same_answer() {
    let package = Package::new();
    let web = started(&package, "");
    let first = Browser::open(web.addresses()[0]);
    let second = Browser::open(web.addresses()[0]);
    // None is outstanding.
    let refused = refusal(&second);
    assert_eq!(refusal(&first), refused, "whoever asks");
    assert!(!web.log().contains("wrong pairing code"), "{}", web.log());

    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    // A wrong code, one too short, one too long and none at all.
    let compact = code.replace(' ', "");
    for typed in [wrong(&code), compact[..7].to_owned(), format!("{code}2")] {
        assert_eq!(second.enter_bytes(&typed, "Phone"), refused, "{typed:?}");
    }
    assert_eq!(second.enter_bytes("", ""), refused, "no code");
    assert_eq!(wrong_codes(&web, 4), 4);

    // The first browser takes the code; the second, with the same code,
    // is refused and learns nothing of the first.
    assert_eq!(first.enter(&code, "Safari, iPhone"), waiting());
    assert_eq!(second.enter_bytes(&code, "Phone"), refused, "a used code");
    assert_eq!(second.status(), "ended");
    assert_eq!(first.status(), "waiting");
    assert_eq!(paired(&package), Vec::<Value>::new());

    approve(&mut command, &first, "Safari, iPhone");
    assert_eq!(first.status(), "paired");
    assert_eq!(
        second.enter_bytes(&code, "Phone"),
        refused,
        "after it paired"
    );
    assert_eq!(first.enter_bytes(&code, "Safari, iPhone"), refused);
    assert_eq!(second.status(), "ended");
    let now = paired(&package);
    assert_eq!(now.len(), 1, "{now:?}");
    assert_eq!(now[0]["key"], json!(first.key_text()));

    // A code that was not outstanding counted as no wrong code, and no
    // record holds the code.
    let log = logged(&web, "browser paired");
    assert_eq!(log.matches("wrong pairing code").count(), 4, "{log}");
    assert!(!log.contains(&code) && !log.contains(&compact), "{log}");
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-06 (P5): four wrong codes leave a code good, and the fifth
/// cancels its pairing: the command says so and ends, and the right code
/// is then refused like any other. A new code has its own five.
#[test]
fn wsign_06_the_fifth_wrong_code_cancels_the_pairing() {
    let package = Package::new();
    let web = started(&package, "");
    let browser = Browser::open(web.addresses()[0]);
    let refused = refusal(&browser);

    // Four wrong codes, then the right one.
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    for _ in 0..4 {
        assert_eq!(browser.enter_bytes(&wrong(&code), "Phone"), refused);
    }
    assert_eq!(wrong_codes(&web, 4), 4);
    assert_eq!(
        browser.enter(&code, "Phone"),
        waiting(),
        "four leave it good"
    );
    cancel(&mut command);

    // Five wrong codes.
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    for _ in 0..4 {
        assert_eq!(browser.enter_bytes(&wrong(&code), "Phone"), refused);
    }
    assert_eq!(wrong_codes(&web, 8), 8);
    let screen = command.screen();
    assert!(!screen.contains("climon2: error"), "{screen}");
    assert_eq!(browser.enter_bytes(&wrong(&code), "Phone"), refused);
    ends_unpaired(&mut command, WRONG_CODES);
    assert_eq!(browser.enter_bytes(&code, "Phone"), refused, "cancelled");
    assert_eq!(browser.status(), "ended");

    let log = logged(&web, "pairing ended result=\"wrong_codes\"");
    assert_eq!(log.matches("wrong pairing code").count(), 9, "{log}");
    assert_eq!(paired(&package), Vec::<Value>::new());
    web.stopped();
    package.isolation.assert_clean();
}

/// Whether nothing the web monitor sent `browser` tells the right code at
/// an address its pairing was not started for from a wrong one: `code` is
/// entered beside a wrong one, and each answer is `refused`, whole.
fn refused_alike(browser: &Browser, code: &str, refused: &[u8]) {
    for typed in [wrong(code), code.to_owned()] {
        assert_eq!(browser.enter_bytes(&typed, "Phone"), refused);
        assert_eq!(browser.status(), "ended", "nothing waits for approval");
    }
}

/// WCON-01 (stories 104 to 106): a code is good only at the address its
/// pairing was started for. The right code at `localhost` for a pairing at
/// a public address, at `localhost` on another port, at a second public
/// address, and at a public address for a pairing at `localhost`, is a
/// wrong code: the browser is sent the same bytes as for a wrong one and
/// is told the same when it asks after its pairing, a guess is spent, and
/// the record names the address the code came to. Four such guesses leave
/// the code good at its own address, and the fifth cancels the pairing.
#[test]
fn wcon_01_a_right_code_at_another_address_is_refused_as_a_wrong_one() {
    let package = Package::new();
    let [one, two] = ["https://one.example", "https://two.example"];
    let web = started(&package, &listing(&[one, two].map(str::to_owned)));
    let door = web.addresses()[0];
    let local = Browser::open(door);
    let forwarded = Browser::open_forwarded(door, 9000);
    let at_one = Browser::open_public(door, "one.example");
    let at_two = Browser::open_public(door, "two.example");
    let refused = refusal(&local);
    for browser in [&forwarded, &at_one, &at_two] {
        assert_eq!(refusal(browser), refused, "at {}", browser.origin());
    }

    let mut recorded = 0;
    for (own, right, others) in [
        (one, &at_one, [&local, &at_two]),
        (one, &at_one, [&forwarded, &at_two]),
        ("localhost", &local, [&at_one, &at_two]),
    ] {
        // Four guesses, two of them the right code, leave it good.
        let mut command = terminal(&package, &["web", "pair", "--address", own]);
        let code = shown_code(&mut command);
        for other in others {
            refused_alike(other, &code, &refused);
        }
        recorded += 4;
        assert_eq!(wrong_codes(&web, recorded), recorded);
        assert_eq!(right.enter(&code, "Phone"), waiting(), "at {own}");
        cancel(&mut command);

        // The fifth cancels it, though it is the right code each time.
        let mut command = terminal(&package, &["web", "pair", "--address", own]);
        let code = shown_code(&mut command);
        for _ in 0..5 {
            assert_eq!(others[0].enter_bytes(&code, "Phone"), refused);
        }
        ends_unpaired(&mut command, WRONG_CODES);
        assert_eq!(right.enter_bytes(&code, "Phone"), refused, "cancelled");
        recorded += 5;
        assert_eq!(wrong_codes(&web, recorded), recorded);
    }
    let log = web.log();
    let at = |browser: &Browser| {
        let record = format!("wrong pairing code address={}\n", browser.origin());
        log.matches(&record).count()
    };
    assert_eq!([at(&local), at(&forwarded)], [7, 7], "{log}");
    assert_eq!([at(&at_one), at(&at_two)], [7, 6], "{log}");
    assert_eq!(paired(&package), Vec::<Value>::new());
    web.stopped();
    package.isolation.assert_clean();
}

/// WCON-01 (story 105): `localhost` on any port is one address, so the
/// code of a pairing at `localhost` pairs a browser that reaches the web
/// monitor through a forward from another local port. The command shows
/// the address the browser used, with its port, and the browser is paired
/// at it.
#[test]
fn wcon_01_a_localhost_code_pairs_through_another_local_port() {
    let package = Package::new();
    let web = started(&package, "");
    let forwarded = Browser::open_forwarded(web.addresses()[0], 9000);
    assert_eq!(forwarded.origin(), "http://localhost:9000");
    let command = terminal(&package, &["web", "pair"]);
    pair_with(command, &forwarded, "Laptop", &forwarded.origin());
    let entries = paired(&package);
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0]["address"], forwarded.origin());
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-06 (M15): a newer pairing replaces the one under way, whether
/// its code is still out or a browser already entered it, and both
/// places are told: the older command says why it ended, and the newer
/// one says that it took another's place. The older code is refused, the
/// browser that waited is told that its pairing ended, and the newer code
/// pairs. A pairing that replaced none says nothing of it.
#[test]
fn wsign_06_a_newer_pairing_replaces_the_one_under_way_and_both_places_are_told() {
    let package = Package::new();
    let web = started(&package, "");
    let browser = Browser::open(web.addresses()[0]);
    let refused = refusal(&browser);

    let mut first = terminal(&package, &["web", "pair"]);
    let first_code = shown_code(&mut first);
    assert!(!first.screen().contains(TOOK_PLACE), "{}", first.screen());

    // The first one's code is still out.
    let mut second = terminal(&package, &["web", "pair"]);
    let second_code = shown_code(&mut second);
    assert!(second.screen().contains(TOOK_PLACE), "{}", second.screen());
    ends_unpaired(&mut first, REPLACED);
    assert_eq!(browser.enter_bytes(&first_code, "Phone"), refused);

    // A browser entered the second one's code and waits.
    assert_eq!(browser.enter(&second_code, "Phone"), waiting());
    second.wait_for_text("[> Cancel <]").unwrap();
    let mut third = terminal(&package, &["web", "pair"]);
    let third_code = shown_code(&mut third);
    assert!(third.screen().contains(TOOK_PLACE), "{}", third.screen());
    ends_unpaired(&mut second, REPLACED);
    assert_eq!(browser.status(), "ended");
    assert_eq!(browser.enter_bytes(&second_code, "Phone"), refused);
    assert_eq!(paired(&package), Vec::<Value>::new());

    // The newest pairs.
    assert_eq!(browser.enter(&third_code, "Phone"), waiting());
    approve(&mut third, &browser, "Phone");
    assert_eq!(browser.status(), "paired");
    let log = logged(&web, "browser paired");
    let replaced = "pairing ended result=\"replaced\"";
    assert_eq!(log.matches(replaced).count(), 2, "{log}");

    // The one before ended: the next takes nobody's place.
    let mut fourth = terminal(&package, &["web", "pair"]);
    shown_code(&mut fourth);
    assert!(!fourth.screen().contains(TOOK_PLACE), "{}", fourth.screen());
    fourth.send([3]).unwrap();
    fourth.wait_exit().unwrap();
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-06 (P5, AC45): a code dies at two minutes on the test's clock
/// and not a millisecond before. One code is entered 119,999 ms after it
/// was made and is taken. Another is still outstanding 119,999 ms after
/// it was made, and at 120,000 ms its pairing has ended: the command says
/// that the code expired, and the code is refused like any other. A
/// release archive has no clock to move, so the scenario does not run
/// against one.
#[test]
fn wsign_06_a_code_dies_at_two_minutes_and_not_a_millisecond_before() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = Browser::open(web.addresses()[0]);
    let refused = refusal(&browser);

    // Made at 0 and entered a millisecond before its two minutes.
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    web.move_clock(&clock, 119_999);
    assert_eq!(browser.enter(&code, "Phone"), waiting());
    cancel(&mut command);

    // Made at 119,999: a millisecond before its two minutes it is still
    // the outstanding code, which a wrong code counted against it shows.
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    web.move_clock(&clock, 239_998);
    assert_eq!(browser.enter_bytes(&wrong(&code), "Phone"), refused);
    assert_eq!(wrong_codes(&web, 1), 1);
    let log = web.log();
    assert!(!log.contains("result=\"expired\""), "{log}");
    let screen = command.screen();
    assert!(screen.contains("Waiting for the browser..."), "{screen}");
    assert!(!screen.contains("climon2: error"), "{screen}");

    // At its two minutes it is dead.
    web.move_clock(&clock, 239_999);
    assert_eq!(browser.enter_bytes(&code, "Phone"), refused, "expired");
    ends_unpaired(&mut command, EXPIRED);
    assert_eq!(browser.status(), "ended");
    assert_eq!(browser.enter_bytes(&wrong(&code), "Phone"), refused);
    let log = logged(&web, "pairing ended result=\"expired\"");
    assert_eq!(log.matches("wrong pairing code").count(), 1, "{log}");
    assert_eq!(paired(&package), Vec::<Value>::new());
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-06 (P14): a code does not survive a restart of the web monitor,
/// whether it was still out or a browser had entered it. The command is
/// told that the web monitor went away, the code is refused by the web
/// monitor that runs next, the browser that waited is told that its
/// pairing ended, nobody is paired, and no file of the home holds the
/// code.
#[test]
fn wsign_06_a_code_does_not_survive_a_restart() {
    let package = Package::new();
    let mut web = started(&package, "");
    let browser = Browser::open(web.addresses()[0]);
    let refused = refusal(&browser);
    let home = package.isolation.climon2_home();

    for entered in [false, true] {
        let mut command = terminal(&package, &["web", "pair"]);
        let code = shown_code(&mut command);
        if entered {
            assert_eq!(browser.enter(&code, "Phone"), waiting());
            command.wait_for_text("[> Cancel <]").unwrap();
            assert_eq!(browser.status(), "waiting");
        }
        logged(&web, "pairing started");
        for form in [code.clone(), code.replace(' ', "")] {
            assert!(!held_under(&home, &form), "a file holds the code");
        }

        web.stopped();
        ends_unpaired(&mut command, WENT_AWAY);
        // The same home and the same port: the browser's page is still
        // the one it loaded.
        web = WebMonitor::start(&package.isolation, &c2(&package, &["web"]))
            .unwrap_or_else(|refused| panic!("c2 web did not start again: {refused:?}"));
        assert_eq!(web.addresses()[0], browser.address());
        assert_eq!(browser.enter_bytes(&code, "Phone"), refused, "restarted");
        assert_eq!(browser.status(), "ended");
        assert!(!web.log().contains("wrong pairing code"), "{}", web.log());
        assert_eq!(paired(&package), Vec::<Value>::new());
    }
    web.stopped();
    package.isolation.assert_clean();
}

/// WSIGN-07 (M31): the pairing request sent again with the same code and
/// key while the browser waits gets the same answer in every byte, however
/// the code is typed, and spends no guess: four wrong codes had been
/// entered before, and the pairing is still approved. The browser asks
/// after its pairing every two seconds of the test's clock, stops, and
/// comes back: each time it is answered at once, with the clock standing
/// still, by a web monitor that then ends the connection, so nothing is
/// held open while it waits. Asking changes nothing and gives the
/// pairing no more time. A release archive has no clock to move, so the
/// scenario does not run against one.
#[test]
fn wsign_07_the_request_sent_again_gets_the_same_answer_and_nothing_is_held_open() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock(&package, "");
    let browser = Browser::open(web.addresses()[0]);
    let refused = refusal(&browser);

    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    for _ in 0..4 {
        assert_eq!(browser.enter_bytes(&wrong(&code), "Phone"), refused);
    }
    assert_eq!(wrong_codes(&web, 4), 4);

    // The first answer, and the same request again and again.
    let answered = browser.enter_bytes(&code, "Phone");
    let answer = Answer::parse(&answered).expect("an HTTP answer");
    assert_eq!(answer.status, "HTTP/1.1 200 OK");
    assert_eq!(
        serde_json::from_slice::<Value>(&answer.body).unwrap(),
        waiting()
    );
    command.wait_for_text("[> Cancel <]").unwrap();
    let lower = code.replace(' ', "-").to_lowercase();
    for typed in [code.as_str(), code.as_str(), lower.as_str(), code.as_str()] {
        assert_eq!(browser.enter_bytes(typed, "Phone"), answered, "{typed:?}");
    }
    assert_eq!(browser.enter(&code, "Phone"), waiting());
    assert_eq!(browser.status(), "waiting");

    // Every two seconds for a minute: each request is answered and its
    // connection ended while the clock stands, or the stand-in would
    // never have read the answer to its end.
    for asked in 1..=30 {
        web.move_clock(&clock, asked * 2_000);
        assert_eq!(browser.status(), "waiting", "after {asked} requests");
    }
    // It stops asking, and comes back a millisecond before its five
    // minutes are up. The requests gave it no more time.
    web.move_clock(&clock, 299_999);
    assert_eq!(browser.status(), "waiting");
    assert_eq!(browser.enter_bytes(&code, "Phone"), answered);
    let screen = command.screen();
    assert!(screen.contains("[> Cancel <]"), "{screen}");

    // No guess was spent, and no record was made of the repeats.
    let log = web.log();
    assert_eq!(log.matches("wrong pairing code").count(), 4, "{log}");
    assert!(!log.contains("pairing ended"), "{log}");
    approve(&mut command, &browser, "Phone");
    assert_eq!(browser.status(), "paired");
    assert_eq!(paired(&package).len(), 1);
    web.stopped();
    package.isolation.assert_clean();
}
