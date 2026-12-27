//! #1429 (spec #1300): the web monitor's records are complete, and hold no
//! secret and no session text, at the Web layer: the packaged web monitor
//! beside real sessions and a real relay, and browser stand-ins, with no
//! browser. The scenarios are WLOG-01, WLOG-02, WLOG-04 and WLOG-05 of the
//! web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows and from resolution #1132 (items 1 to 4, 6, 9, 12
//! and 14), resolution #1135 ("Records") and resolution #1263 (item 29),
//! never taken from the code under test.
//!
//! One web monitor runs through every event of the decision once, so what
//! each event's record holds is proved where the event is: this file holds
//! that all of them are there, once, at the normal level, and that the
//! terminal has a line for exactly the events the decision lists.
//!
//! The 24 hours, the two minutes of a code and the day of a pairing are the
//! web monitor's clock, which the test moves: no test here waits for time
//! to pass. A release archive has no such clock, so the scenario that
//! moves it does not run against one.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use climon2_fixtures::second_release::VERSION as SECOND;
use climon2_test_term::{
    Terminal,
    blanket::web::session_text,
    browser_pairing::Browser,
    browser_passkey::{Created, Device},
    browser_signin::PONG_MESSAGE,
    give_up,
    web::{WebClock, WebMonitor, lines},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use support::{
    Package,
    forker::Forker,
    library::{archive, install_second_release},
    pair::RelayHome,
    remote::{finish, kept, logged, sessions_until, watched},
    restart::restarted,
    scripted,
    view::{Page, closed, gets},
    web::{STOPPED, c2, config, pair, pair_at, shown_code, stopped_clock_logging, terminal},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

const SIZE: (u16, u16) = (120, 40);
const HOUR: u64 = 60 * 60 * 1_000;
const DAY: u64 = 24 * HOUR;
/// How long a pairing code is good for, in milliseconds.
const CODE: u64 = 120_000;
/// How often the web monitor looks for a new version, in milliseconds of
/// its clock.
const LOOK: u64 = 500;

/// The public address that the transport reports, and then withdraws.
const REPORTED: &str = "https://reported.example";

/// The transport that the web monitor is started with.
const FLAGS: [&str; 2] = ["--transport", "mytunnel"];

/// A time zone that is 5 hours and 45 minutes ahead of UTC all year.
#[cfg(unix)]
const ZONE: &str = "<+0545>-5:45";

/// How many seconds the web monitor's time zone is ahead of UTC.
#[cfg(unix)]
fn ahead_of_utc() -> i64 {
    5 * 3_600 + 45 * 60
}

/// As on macOS and Linux. Windows has one time zone for every program, so it
/// is asked which. The Windows Test job sets one that is ahead of UTC.
#[cfg(windows)]
fn ahead_of_utc() -> i64 {
    let asked = "[int][TimeZoneInfo]::Local.GetUtcOffset([DateTime]::UtcNow).TotalSeconds";
    let said = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", asked])
        .output()
        .expect("PowerShell runs");
    let seconds = String::from_utf8(said.stdout).expect("UTF-8");
    seconds.trim().parse().expect("a number of seconds")
}

/// A device that verifies its user.
const VERIFYING: Device = Device {
    verifies_user: true,
};

/// What `c2 web pair` says when its code expired.
const EXPIRED: &str = "climon2: error: the pairing code expired; no browser was paired";

/// The transport of a test build: the addresses that its file lists.
struct Transport {
    file: PathBuf,
}

impl Transport {
    fn reporting(package: &Package, addresses: &[&str]) -> Self {
        let file = package.isolation.home().join("transport");
        let transport = Self { file };
        transport.reports(addresses);
        transport
    }

    /// Reports `addresses` from now on, and withdraws any other.
    fn reports(&self, addresses: &[&str]) {
        let written = self.file.with_extension("new");
        fs::write(&written, addresses.join("\n")).unwrap();
        fs::rename(&written, &self.file).unwrap();
    }
}

/// A web monitor of `package` with `transport`, in the time zone
/// that [`ahead_of_utc`] tells of, whose
/// pairings end after a day, on a clock that stands still at its start. It
/// has recorded its start.
fn started(package: &Package, transport: &Transport) -> (WebMonitor, WebClock) {
    let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
    let mut command = c2(package, &["web"]);
    command.args(FLAGS);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    command.env("CLIMON2_WEB_TRANSPORT", &transport.file);
    #[cfg(unix)]
    command.env("TZ", ZONE);
    let mut web = WebMonitor::start_on_free_port(&package.isolation, &command, |port| {
        config(port, "web.pairing_days = 1")
    })
    .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    // It serves before it records that it started: once its first turn has
    // ended the record is in its log.
    web.move_clock(&clock, 0);
    (web, clock)
}

/// A code of the right shape that is not `code`.
fn wrong(code: &str) -> String {
    let other = if code.starts_with('2') { "3" } else { "2" };
    format!("{other}{}", &code[1..])
}

/// The command ends having paired nobody, and says `why`.
fn ends_unpaired(command: &mut Terminal, why: &str) {
    command.wait_for_text(why).unwrap();
    assert_eq!(command.wait_exit().unwrap(), 125);
}

/// The terminal's user presses Ctrl+C while the code is out.
fn cancel(command: &mut Terminal) {
    command.send([3]).unwrap();
    assert_eq!(command.wait_exit().unwrap(), 130);
}

/// `page`, a web view of a browser at `origin`, adds a passkey of a device
/// that verifies its user under `name`, as the requests `id` and the one
/// after it. The challenge it was given comes with it.
fn adds_passkey(page: &mut Page, origin: &str, id: u64, name: &str) -> (Created, String) {
    let begin = json!({ "type": "passkey_begin", "id": id });
    page.view.say(&begin.to_string());
    let begun = page.whole_result(id);
    let challenge = begun["challenge"].as_str().expect("a challenge").to_owned();
    let bytes = URL_SAFE_NO_PAD.decode(&challenge).expect("base64url");
    let made = VERIFYING.create(&bytes, origin);
    page.view.say(&made.request(id + 1, name).to_string());
    assert_eq!(page.result(id + 1), Value::Null);
    (made, challenge)
}

/// The request `id` of `page`, of the type `kind` with `fields`, and its
/// one `result`, whole.
fn asks(page: &mut Page, id: u64, kind: &str, mut fields: Value) -> Value {
    fields["type"] = json!(kind);
    fields["id"] = json!(id);
    page.view.say(&fields.to_string());
    page.whole_result(id)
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

/// What the web monitor's log holds once it has a record with `text`.
fn recorded(web: &WebMonitor, text: &str) -> String {
    give_up::wait_for(&format!("a record with {text:?}"), || {
        Some(web.log()).filter(|log| log.contains(text))
    })
}

/// The records of `log` that hold every one of `parts`.
fn records<'a>(log: &'a str, parts: &[&str]) -> Vec<&'a str> {
    let holds = |record: &&str| parts.iter().all(|part| record.contains(part));
    log.lines().filter(holds).collect()
}

/// What is wrong with how often `log` holds a record with all of the
/// `parts` of each of `expected`, at the normal level: nothing, when each
/// is there as often as it says.
fn miscounted(log: &str, expected: &[(Vec<String>, usize)]) -> Vec<String> {
    let mut wrong = Vec::new();
    for (parts, count) in expected {
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        let found = records(log, &parts);
        let normal = found.iter().all(|record| record.contains(" INFO "));
        if found.len() != *count || !normal {
            wrong.push(format!("{} of {count}: {parts:?}", found.len()));
        }
    }
    wrong
}

/// The parts `parts` of one record, as [`miscounted`] takes them.
fn parts(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

/// `browser`, paired under `name`, as a terminal line names it.
fn named(name: &str, browser: &Browser) -> String {
    format!("\"{name}\" ({})", browser.browser_id())
}

/// `browser`, paired under `name`, as the fields of a record name it.
fn fields(name: &str, browser: &Browser) -> String {
    format!("browser=\"{name}\" id={}", browser.browser_id())
}

/// The seconds since the Unix epoch of the date and time that `stamp`
/// begins with: `2026-12-22 14:03:05` or `2026-12-22T14:03:05`, read as
/// UTC.
fn seconds(stamp: &str) -> i64 {
    let number = |from: usize, to: usize| -> i64 { stamp[from..to].parse().expect(stamp) };
    let (year, month, day) = (number(0, 4), number(5, 7), number(8, 10));
    // Days from the civil date, as the proleptic Gregorian calendar has it.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468;
    days * 86_400 + number(11, 13) * 3_600 + number(14, 16) * 60 + number(17, 19)
}

/// Whether `text` holds the digits `number` with no digit either side of
/// them: as a number of its own, and not as part of a time or a size.
fn holds_number(text: &str, number: &str) -> bool {
    let digit = |at: Option<char>| at.is_some_and(|at| at.is_ascii_digit());
    text.match_indices(number).any(|(at, found)| {
        let before = text[..at].chars().next_back();
        let after = text[at + found.len()..].chars().next();
        !digit(before) && !digit(after)
    })
}

/// The lines of `printed` from the first one that says `from` on, without
/// the once-a-minute summaries of the visitors, which WLOG-03 holds.
fn lines_from(printed: &[String], from: &str) -> Vec<String> {
    let at = printed.iter().position(|line| line.contains(from));
    let rest = &printed[at.unwrap_or_else(|| panic!("no line says {from:?}: {printed:?}"))..];
    let kept = rest
        .iter()
        .filter(|line| !line.starts_with("c2 web: visitors refused: "));
    kept.map(|line| line.trim_start_matches("c2 web: ").to_owned())
        .collect()
}

/// WLOG-01 and WLOG-05 (D1, D2, D4, D6, D12, D14, PS1), on the test's
/// clock. One web monitor is run through a start, a pairing that is
/// cancelled, one whose code is entered wrong and then expires, one that
/// is completed, a passkey added, used and removed, web views connecting
/// and leaving, a revocation, an expiry, "revoke all", an address
/// reported and withdrawn, a protocol violation, 24 hours, an upgrade
/// restart and a stop.
///
/// Each run has one log under the `web` role. Each event is one record at
/// the normal level with its fields, and one that is about a paired
/// browser names it by its name and its browser ID. A "still running"
/// record comes at 24 hours and not before. A web view's last record has
/// its close reason and its counters. The terminal has a plain line in
/// local time for exactly the events the decision lists, and none for an
/// address that is withdrawn or a protocol violation.
#[test]
fn wlog_01_every_event_is_one_record_with_its_fields_and_the_listed_ones_one_line() {
    if archive() {
        return;
    }
    if climon2_test_term::rerun_outside() {
        return;
    }
    // An installation of its own: no other test sees the new version.
    let package = Package::private();
    let transport = Transport::reporting(&package, &[REPORTED]);
    let (mut web, clock) = started(&package, &transport);
    let door = web.addresses()[0];
    let here = format!("http://localhost:{}", web.port());

    // A pairing that is cancelled, and one whose code expires after a
    // wrong code.
    let mut command = terminal(&package, &["web", "pair"]);
    shown_code(&mut command);
    cancel(&mut command);
    recorded(&web, "pairing ended result=\"cancelled\"");
    let nobody = Browser::open(door);
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    assert_eq!(
        nobody.enter(&wrong(&code), "Nobody"),
        json!({ "result": "refused" })
    );
    recorded(&web, "wrong pairing code");
    web.move_clock(&clock, CODE);
    ends_unpaired(&mut command, EXPIRED);

    // A pairing that is completed, a web view, and a passkey that is
    // added, used by a browser with a new key, and removed.
    let phone = pair(&package, &web, "Phone");
    let mut first = Page::open(&phone, SIZE.0, SIZE.1);
    first.caught_up();
    let (made, challenge) = adds_passkey(&mut first, &here, 1, "Keys");
    // The blanket check looks for the passkey's own key wherever the run
    // wrote.
    climon2_test_term::blanket::key(&made.private);
    let tablet = Browser::open(door);
    let given = tablet.passkey_challenge();
    let used = VERIFYING.uses(&made, &given, &here);
    assert_eq!(tablet.passkey(&used, "Tablet"), "paired");
    let removed = asks(
        &mut first,
        3,
        "passkey_revoke",
        json!({ "passkey": made.passkey_id() }),
    );
    assert_eq!(removed["error"], Value::Null, "{removed}");

    // A revocation, on the serving machine.
    let laptop = pair(&package, &web, "Laptop");
    let revoked = scripted(&package, "c2", &["web", "revoke", "Laptop"]);
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");

    // An hour on, with the phone's web view connected. Then a browser at
    // the public address, which the transport withdraws; a second web
    // view of the phone that breaks the protocol; and the first leaves.
    leap(&web, &clock, CODE + HOUR, &mut [&mut first]);
    first.caught_up();
    let away = Browser::open_public(door, REPORTED.strip_prefix("https://").unwrap());
    pair_at(&package, &away, "Away", REPORTED);
    let mut there = Page::open(&away, SIZE.0, SIZE.1);
    there.caught_up();
    transport.reports(&[]);
    assert_eq!(closed(&mut there), 4004);
    let mut second = Page::open(&phone, SIZE.0, SIZE.1);
    second.caught_up();
    second.view.say("{\"type\":\"other\"}");
    assert_eq!(closed(&mut second), 4007);
    recorded(&web, "reason=\"protocol violation\"");
    drop(first);
    let left = format!("{} left", named("Phone", &phone));
    recorded(&web, "views=0 connected_ms=3600000");

    // 24 hours, and the day of the pairing that was never used again.
    web.move_clock(&clock, DAY - 1);
    let log = web.log();
    assert_eq!(records(&log, &["still running"]), [""; 0], "{log}");
    web.move_clock(&clock, DAY);
    let log = web.log();
    assert_eq!(records(&log, &["still running"]).len(), 1, "{log}");
    assert_eq!(records(&log, &["pairing expired"]), [""; 0], "{log}");
    web.move_clock(&clock, DAY + CODE);
    recorded(&web, "pairing expired");

    // "Revoke all", an upgrade restart and a stop.
    let revoked = scripted(&package, "c2", &["web", "revoke", "--all"]);
    assert_eq!(revoked.status.code(), Some(0), "{revoked:?}");
    recorded(&web, "all revoked");
    let mut forker = Forker::start();
    install_second_release(&package);
    clock.set(DAY + CODE + LOOK);
    restarted(&mut web, SECOND, &FLAGS);
    forker.stop();
    let ended = web.stopped();
    assert_eq!(String::from_utf8_lossy(&ended.stderr), "");

    // One log for each run, under the `web` role.
    let logs = package.logs();
    let of_web = logs.iter().filter(|log| {
        let name = log.file_name().unwrap().to_string_lossy();
        name.starts_with("web-")
    });
    assert_eq!(of_web.count(), 2, "{logs:?}");
    let log = logged(&package, "web-");
    assert_eq!(log.matches(" role=web ").count(), 2, "{log}");

    let (phone_is, tablet_is) = (fields("Phone", &phone), fields("Tablet", &tablet));
    let (laptop_is, away_is) = (fields("Laptop", &laptop), fields("Away", &away));
    let passkey = format!(
        "passkey=\"Keys\" id=\"{}\" by=\"Phone\" browser=\"{}\"",
        made.passkey_id(),
        phone.browser_id()
    );
    let at_here = format!("address={here}");
    let at_public = format!("address={REPORTED}");
    let into = format!("into={SECOND}");
    let expected = [
        (parts(&["web monitor started"]), 2),
        (parts(&["transport reported an address", &at_public]), 1),
        // A pairing is started for the address its command names: the
        // public one, while there is one, unless it names `localhost`.
        (
            parts(&["pairing started", &at_public, "by=\"this machine\""]),
            3,
        ),
        (
            parts(&["pairing started", &at_here, "by=\"this machine\""]),
            2,
        ),
        (parts(&["pairing started"]), 5),
        (parts(&["pairing ended result=\"cancelled\""]), 1),
        (parts(&["pairing ended result=\"expired\""]), 1),
        (parts(&["pairing ended"]), 2),
        (parts(&["wrong pairing code", &at_here]), 1),
        (
            parts(&["browser paired", &phone_is, &at_here, "a pairing code"]),
            1,
        ),
        (
            parts(&["browser paired", &tablet_is, &at_here, "the passkey"]),
            1,
        ),
        (parts(&["browser paired", &laptop_is, &at_here]), 1),
        (parts(&["browser paired", &away_is, &at_public]), 1),
        (parts(&["browser paired"]), 4),
        (parts(&["passkey added", &passkey, &here]), 1),
        (parts(&["passkey removed", &passkey]), 1),
        (
            parts(&["web view connected", &phone_is, &at_here, "views=1"]),
            1,
        ),
        (
            parts(&["web view connected", &phone_is, &at_here, "views=2"]),
            1,
        ),
        (
            parts(&["web view connected", &away_is, &at_public, "views=1"]),
            1,
        ),
        (parts(&["web view connected"]), 3),
        (
            parts(&[
                "web view ended",
                &away_is,
                "reason=\"address withdrawn\" code=4004 views=0",
            ]),
            1,
        ),
        (
            parts(&[
                "web view ended",
                &phone_is,
                "reason=\"protocol violation\" code=4007 views=1",
            ]),
            1,
        ),
        (
            parts(&[
                "web view ended",
                &phone_is,
                "reason=\"left\" views=0 connected_ms=3600000 ",
            ]),
            1,
        ),
        (parts(&["web view ended"]), 3),
        (parts(&["protocol violation", &phone_is]), 2),
        (parts(&["browser revoked", &laptop_is, &at_here]), 1),
        (parts(&["browser revoked"]), 1),
        (parts(&["pairing expired", &tablet_is, &at_here]), 1),
        (parts(&["pairing expired"]), 1),
        (
            parts(&["all revoked browsers=2 passkeys=0 by=\"this machine\""]),
            1,
        ),
        (parts(&["address withdrawn", &at_public]), 1),
        (parts(&["web monitor still running hours=24"]), 1),
        (parts(&["still running"]), 1),
        (parts(&["web monitor restarting for an upgrade", &into]), 1),
        (parts(&["web monitor stopped"]), 1),
    ];
    assert_eq!(miscounted(&log, &expected), [""; 0], "{log}");

    // A web view's last record has its counters, which are numbers: what
    // the phone's first web view carried in its hour.
    let last = records(&log, &["web view ended", "reason=\"left\""])[0];
    for counter in [
        "received_bytes",
        "received_messages",
        "sent_bytes",
        "sent_messages",
        "restorations",
        "window_stalls",
        "input_discarded",
        "notifications",
    ] {
        let (_, value) = last.split_once(&format!(" {counter}=")).expect(counter);
        let value = value.split(' ').next().unwrap();
        assert!(value.parse::<u64>().is_ok(), "{counter}: {last}");
    }
    let carried = |counter: &str| -> u64 {
        let (_, value) = last.split_once(&format!(" {counter}=")).unwrap();
        value.split(' ').next().unwrap().parse().unwrap()
    };
    assert!(carried("received_messages") >= 4, "{last}");
    assert!(carried("sent_messages") >= 4, "{last}");
    assert!(carried("sent_bytes") > carried("sent_messages"), "{last}");

    // WLOG-04 (D9): what proved the passkey and the browsers is in no
    // record.
    let signature = URL_SAFE_NO_PAD.encode(&made.attestation);
    let given = URL_SAFE_NO_PAD.encode(&given);
    for (what, secret) in [
        ("a passkey challenge", challenge.as_str()),
        ("a pairing challenge", given.as_str()),
        ("an attestation", signature.as_str()),
    ] {
        assert!(!log.contains(secret), "{what} is in the log: {log}");
    }
    for browser in [&phone, &tablet, &laptop, &away] {
        let number = browser.check_number();
        assert!(
            !holds_number(&log, &number),
            "the check number {number}: {log}"
        );
    }

    // WLOG-05: a line for exactly the listed events, in order, each once.
    let printed = lines(&ended.stdout);
    let mut before_restart = lines_from(&printed, "pairing started");
    let restarting = before_restart
        .iter()
        .position(|line| line.starts_with("restarting"));
    before_restart.truncate(restarting.map_or(before_restart.len(), |at| at + 1));
    let keys = format!("\"Keys\" ({})", made.passkey_id());
    let started = format!("pairing started on this machine for {REPORTED}");
    let started_here = format!("pairing started on this machine for {here}");
    let expected = [
        started.clone(),
        "pairing ended: it was cancelled".to_owned(),
        started.clone(),
        "pairing ended: the code expired".to_owned(),
        started_here.clone(),
        format!(
            "paired {} at {here}, with a pairing code",
            named("Phone", &phone)
        ),
        format!("{} connected at {here}", named("Phone", &phone)),
        format!(
            "passkey added: {keys} for {here}, in {}",
            named("Phone", &phone)
        ),
        format!(
            "paired {} at {here}, with the passkey {keys}",
            named("Tablet", &tablet)
        ),
        format!("passkey removed: {keys}, in {}", named("Phone", &phone)),
        started_here,
        format!(
            "paired {} at {here}, with a pairing code",
            named("Laptop", &laptop)
        ),
        format!(
            "revoked {} at {here}, on this machine",
            named("Laptop", &laptop)
        ),
        started,
        format!(
            "paired {} at {REPORTED}, with a pairing code",
            named("Away", &away)
        ),
        format!("{} connected at {REPORTED}", named("Away", &away)),
        format!("{} left", named("Away", &away)),
        left,
        format!(
            "pairing expired: {} at {here} was not used",
            named("Tablet", &tablet)
        ),
        "revoked all on this machine. Paired browsers: 2. Passkeys: 0.".to_owned(),
        format!("restarting into climon2 {SECOND} for an upgrade"),
    ];
    assert_eq!(before_restart, expected, "{printed:?}");
    assert_eq!(printed.last().map(String::as_str), Some(STOPPED));
    // In local time: the first line is as far ahead of its record as the
    // zone is ahead of UTC, give or take a minute of a slow machine.
    let first_line = String::from_utf8_lossy(&ended.stdout).into_owned();
    let start = records(&log, &["web monitor started"])[0];
    let ahead = seconds(&first_line) - seconds(start);
    assert!(
        (ahead - ahead_of_utc()).abs() <= 60,
        "{ahead} s ahead: {first_line}"
    );
    package.assert_clean();
}

/// The user of `page` chooses `session`, which it shows then, and
/// controls.
fn chooses(page: &mut Page, id: u64, session: &str) {
    assert_eq!(page.selects(id, session), Value::Null);
    page.until("the session", |page| {
        page.selection["session"] == session && page.show["session"] == session
    });
    page.acks();
    page.controls();
}

/// WLOG-02, WLOG-04 and WLOG-05 (D3, D9, D14, RL, PS1), at the most
/// detailed level. Two browsers show a session, take it from each other,
/// lose control of one, kill one and delete one that ended, and one of
/// them pairs with a relay and forgets it. Meanwhile the sessions are
/// given text of every kind: a title, a line on the screen, keys, a paste
/// and a note.
///
/// Each activity is one record that names the session by its identifier
/// and the browser by its name and its browser ID, and so is each change
/// to a relay; a relay that is paired with or forgotten also has a
/// terminal line. Nothing of any session's text, and no PIN, is in a
/// log at any level, and a browser's name is cleaned and cut. The
/// terminal says nothing of any session.
#[test]
fn wlog_02_session_activity_names_the_session_and_the_browser_and_holds_no_text() {
    if climon2_test_term::rerun_outside() {
        return;
    }
    let hub = Package::new();
    let mut relay = RelayHome::start();
    let alpha = watched(&hub, "Quartz");
    let beta = watched(&hub, "Garnet");
    for text in ["Topaz", "KEPT-LINE-7731"] {
        session_text(text);
    }
    #[cfg(windows)]
    let script = "topaz";
    #[cfg(unix)]
    let script = "printf '\\033]2;Topaz\\007KEPT-LINE-7731'; until [ -e \"$HOME/end\" ]; do sleep 0.05; done";
    let ended = kept(&hub, script);
    let (web, _clock) = stopped_clock_logging(&hub, "", Some("trace"));
    let phone = pair(&hub, &web, "Phone");
    let desk = pair(&hub, &web, "Desk");
    let mut one = Page::open(&phone, SIZE.0, SIZE.1);
    let mut two = Page::open(&desk, SIZE.0, SIZE.1);

    // A name that a terminal and a record must not take as it is.
    let hostile = format!("Desk\u{1b}[2J\r\nid=0 {}", "x".repeat(100));
    let renamed = asks(
        &mut two,
        1,
        "browser_rename",
        json!({ "browser": desk.browser_id(), "name": hostile }),
    );
    assert_eq!(renamed["error"], Value::Null, "{renamed}");
    let cut = format!("Desk[2Jid=0 {}", "x".repeat(52));
    assert_eq!(cut.len(), 64);

    // Shown and controlled; taken by the other browser, and taken back.
    chooses(&mut one, 1, &alpha);
    for text in ["typed-4417", "pasted-8830", "noted-5521"] {
        session_text(text);
    }
    one.types(1, "typed-4417");
    gets(&hub, "Quartz", "typed-4417");
    assert_eq!(one.pastes(2, &alpha, 1, "pasted-8830"), Value::Null);
    gets(&hub, "Quartz", "typed-4417pasted-8830");
    assert_eq!(
        one.saves(3, &alpha, "note", json!("noted-5521")),
        Value::Null
    );
    chooses(&mut two, 2, &alpha);
    one.loses(&alpha);
    assert_eq!(one.takes(4, &alpha), Value::Null);
    one.controls();
    two.loses(&alpha);

    // The other browser goes to a session of its own, so the first loses
    // control to nobody when it chooses another. That one it kills.
    chooses(&mut two, 3, &ended);
    two.until("its text", |page| page.shows("KEPT-LINE-7731"));
    chooses(&mut one, 5, &beta);
    assert_eq!(one.deletes(6, &beta, "terminate"), Value::Null);
    one.unlists(&beta);

    // A session that ended is deleted.
    fs::write(hub.isolation.home().join("end"), b"").unwrap();
    two.lists(&ended, "delete", &json!("remove"));
    two.until("its history", |page| page.selection["view"] == "history");
    assert_eq!(two.deletes(4, &ended, "remove"), Value::Null);
    two.unlists(&ended);

    // A relay is paired with from a web view, and forgotten.
    let address = relay.listen().to_string();
    let pin = relay.mint();
    let pairing = json!({ "relay": null, "address": address, "pin": pin });
    let paired = asks(&mut one, 7, "relay_pair", pairing);
    assert_eq!(paired["error"], Value::Null, "{paired}");
    let (key, relay_name) = (paired["relay"].clone(), paired["name"].clone());
    let relay_name = relay_name.as_str().expect("the relay's name").to_owned();
    // The relay is remembered once the web view is told that it is linked.
    one.until("the relay's row", |page| {
        let rows = page.relays["rows"].as_array();
        rows.is_some_and(|rows| rows.len() == 1 && rows[0]["state"] == "linked")
    });
    let forgotten = asks(&mut one, 8, "relay_forget", json!({ "relay": key }));
    assert_eq!(forgotten["error"], Value::Null, "{forgotten}");
    recorded(&web, "relay forgotten from a web view");
    recorded(&web, "delete requested");

    // Each leaves, one after the other.
    let (phone_is, desk_is) = (fields("Phone", &phone), fields(&cut, &desk));
    drop(one);
    recorded(&web, &format!("web view ended {phone_is}"));
    drop(two);
    recorded(&web, &format!("web view ended {desk_is}"));
    let stopped = web.stopped();
    let log = logged(&hub, "web-");

    let of = |session: &str| format!("session=\"{session}\"");
    let from =
        |name: &str, browser: &Browser| format!("from=\"{name}\" from_id={}", browser.browser_id());
    let (in_alpha, in_beta, in_ended) = (of(&alpha), of(&beta), of(&ended));
    let expected = [
        (parts(&["session shown", &phone_is, &in_alpha]), 2),
        (parts(&["control gained", &phone_is, &in_alpha]), 1),
        (parts(&["session shown", &desk_is, &in_alpha]), 1),
        (
            parts(&["session taken", &desk_is, &in_alpha, &from("Phone", &phone)]),
            1,
        ),
        (
            parts(&["session taken", &phone_is, &in_alpha, &from(&cut, &desk)]),
            1,
        ),
        (parts(&["session taken"]), 2),
        (parts(&["control lost", &phone_is, &in_alpha]), 1),
        (parts(&["session shown", &phone_is, &in_beta]), 1),
        (parts(&["control gained", &phone_is, &in_beta]), 1),
        (parts(&["kill requested", &phone_is, &in_beta]), 1),
        (parts(&["kill requested"]), 1),
        (parts(&["session shown", &desk_is, &in_ended]), 1),
        (parts(&["control gained", &desk_is, &in_ended]), 1),
        (parts(&["control lost", &desk_is, &in_ended]), 1),
        (parts(&["delete requested", &desk_is, &in_ended]), 1),
        (parts(&["delete requested"]), 1),
        (parts(&["relay paired from a web view", &phone_is]), 1),
        (parts(&["relay forgotten from a web view", &phone_is]), 1),
    ];
    assert_eq!(miscounted(&log, &expected), [""; 0], "{log}");
    // Every record of a session names its browser and its session.
    for activity in [
        "session shown",
        "session taken",
        "control gained",
        "control lost",
        "kill requested",
        "delete requested",
    ] {
        for record in records(&log, &[activity]) {
            let named = record.contains(&phone_is) || record.contains(&desk_is);
            assert!(named && record.contains(" session=\""), "{record}");
        }
    }

    // WLOG-04 (D9): no text of a session, no PIN and no name as it was
    // given is in any log of the home, at any level.
    let all = logged(&hub, "");
    assert!(
        all.contains(" TRACE ") || archive(),
        "the most detailed level"
    );
    for secret in [
        "Quartz",
        "Garnet",
        "Topaz",
        "KEPT-LINE-7731",
        "typed-4417",
        "pasted-8830",
        "noted-5521",
        pin.as_str(),
        "\u{1b}",
        &"x".repeat(53),
    ] {
        assert!(!all.contains(secret), "{secret:?} is in a log");
    }

    // WLOG-05: the terminal has the relay's two lines, and nothing of a
    // session.
    let printed = lines(&stopped.stdout);
    let said = lines_from(&printed, "pairing started");
    let here = format!("http://localhost:{}", phone.address().port());
    let started_here = format!("pairing started on this machine for {here}");
    let named_cut = format!("\"{cut}\" ({})", desk.browser_id());
    let expected = [
        started_here.clone(),
        format!(
            "paired {} at {here}, with a pairing code",
            named("Phone", &phone)
        ),
        started_here,
        format!(
            "paired {} at {here}, with a pairing code",
            named("Desk", &desk)
        ),
        format!("{} connected at {here}", named("Phone", &phone)),
        format!("{} connected at {here}", named("Desk", &desk)),
        format!(
            "relay \"{relay_name}\" paired in {}",
            named("Phone", &phone)
        ),
        format!(
            "relay \"{relay_name}\" forgotten in {}",
            named("Phone", &phone)
        ),
        format!("{} left", named("Phone", &phone)),
        format!("{named_cut} left"),
        STOPPED.trim_start_matches("c2 web: ").to_owned(),
    ];
    assert_eq!(said, expected, "{printed:?}");
    for session in [&alpha, &beta, &ended] {
        let all = String::from_utf8_lossy(&stopped.stdout);
        assert!(!all.contains(session.as_str()), "{all}");
    }
    drop(relay);
    finish(&hub);
    sessions_until(&hub, <[String]>::is_empty);
    hub.assert_clean();
}
