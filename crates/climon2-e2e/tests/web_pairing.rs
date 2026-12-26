//! #1332 (spec #1300): pairing a browser stand-in with `c2 web pair`, at
//! the Web layer: the packaged web monitor and the packaged command in a
//! terminal, real programs, no browser. The scenarios are rows of the web
//! monitor acceptance documents (`docs/for-humans/behaviour/web-monitor/`):
//! WSIGN-04 for a pairing that the command starts, and the parts of
//! WCMD-03 at `localhost`. Every expectation is written here from those
//! rows and the protocol's sign-in page, never taken from the code under
//! test: the stand-in reckons the check number and the browser ID from
//! its own key with its own code (`climon2_test_term::browser_pairing`).
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    Mouse, MouseButton, Terminal,
    browser_pairing::{Browser, dialog_reads_keys},
    give_up,
    web::{WebClock, WebMonitor},
};
use nix::sys::signal::Signal;
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf, process::Stdio};
use support::{
    Package, found,
    library::archive,
    scripted_to,
    web::{c2, config, pairings, started},
};

/// The characters a pairing code is made of.
const ALPHABET: &str = "23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// `c2 <args>` in a terminal of the package's home.
fn terminal(package: &Package, args: &[&str]) -> Terminal {
    Terminal::spawn(c2(package, args), 30, 120).expect("a terminal")
}

/// The pairing code the command shows, as it shows it: two groups of
/// four.
fn shown_code(terminal: &mut Terminal) -> String {
    let code = found(terminal, |screen| {
        let (_, rest) = screen.split_once("Pairing code: ")?;
        let waiting = screen.contains("Waiting for the browser...");
        waiting.then(|| rest.lines().next().unwrap_or_default().trim().to_owned())
    });
    let code = code.expect("the command shows a code");
    let groups: Vec<&str> = code.split(' ').collect();
    assert_eq!(groups.len(), 2, "{code:?}");
    for group in groups {
        assert_eq!(group.len(), 4, "{code:?}");
        assert!(group.chars().all(|one| ALPHABET.contains(one)), "{code:?}");
    }
    // The blanket check looks for it wherever the run wrote.
    climon2_test_term::blanket::web::pairing_code(&code);
    code
}

/// `digits` as the command shows a check number: two groups of three.
fn grouped(digits: &str) -> String {
    format!("{} {}", &digits[..3], &digits[3..])
}

fn browsers_file(package: &Package) -> PathBuf {
    package.isolation.climon2_home().join("web/browsers.json")
}

/// The paired browsers the home's file holds: none while there is no
/// file.
fn paired(package: &Package) -> Vec<Value> {
    let Ok(text) = fs::read_to_string(browsers_file(package)) else {
        return Vec::new();
    };
    let file: Value = serde_json::from_str(&text).expect("JSON");
    file["browsers"].as_array().expect("browsers").clone()
}

/// What the web monitor's log holds once it has a record with `text`.
fn logged(web: &WebMonitor, text: &str) -> String {
    give_up::wait_for(&format!("a record with {text:?}"), || {
        Some(web.log()).filter(|log| log.contains(text))
    })
}

/// What each record of `log` says after its time.
fn records(log: &str) -> String {
    let said = log.lines().map(|line| {
        let (_, said) = line.split_once(' ').unwrap_or_default();
        said.to_owned()
    });
    said.collect::<Vec<_>>().join("\n")
}

/// What the browser's user types for the code that is shown.
type Typed = fn(&str) -> String;

/// How the terminal's user presses Approve.
#[derive(Clone, Copy)]
enum Press {
    /// A click on the button.
    Click,
    /// Tab, then Enter.
    Keys,
}

/// The row of the dialog's buttons and a column of each, counted from 0.
const BUTTONS: usize = 10;
const APPROVE: usize = 8;

/// One pairing from the code to the approval. `typed` turns the code as
/// shown into what the browser's user types; `named` is what the
/// terminal's user types in place of the suggested name, when anything;
/// `name` is the name the browser is then paired under; and `press` how
/// Approve is pressed.
fn pair(package: &Package, web: &WebMonitor, typed: Typed, named: &str, name: &str, press: Press) {
    let address = format!("http://localhost:{}", web.port());
    let before = pairings(package);
    let browser = Browser::open(web.addresses()[0]);
    let mut command = terminal(package, &["web", "pair"]);
    let code = shown_code(&mut command);
    assert!(
        command
            .screen()
            .contains(&format!("Open {address} in the browser"))
    );

    assert_eq!(browser.status(), "ended", "nothing was entered yet");
    let entered = browser.enter(&typed(&code), "Safari, iPhone");
    assert_eq!(entered, json!({ "result": "waiting", "started_by": null }));
    // Both sides show the same six digits, each by its own reckoning, and
    // the command shows the address the browser used.
    let number = browser.check_number();
    assert_eq!(number.len(), 6);
    command.wait_for_text("[> Cancel <]").unwrap();
    let screen = command.screen();
    assert!(
        screen.contains(&format!("Check number:    {}", grouped(&number))),
        "{screen}"
    );
    assert!(
        screen.contains(&format!("Address it used: \"{address}\"")),
        "{screen}"
    );
    assert!(screen.contains("Name: \"Safari, iPhone\""), "{screen}");
    // Entering the code admits nobody.
    assert_eq!(browser.status(), "waiting");
    assert_eq!(pairings(package), before);

    dialog_reads_keys(&mut command);
    if !named.is_empty() {
        command.send([0x7f; "Safari, iPhone".len()]).unwrap();
        command.send(named).unwrap();
        command
            .wait_for_text(&format!("Name: \"{named}\""))
            .unwrap();
    }
    // A name is no approval, and neither is choosing the button.
    match press {
        Press::Click => {
            let down = Mouse::Press(MouseButton::Left);
            command.mouse(down, BUTTONS, APPROVE).unwrap();
        }
        Press::Keys => command.send("\t").unwrap(),
    }
    command.wait_for_text("[> Approve <]").unwrap();
    assert_eq!(browser.status(), "waiting");
    assert_eq!(pairings(package), before);
    match press {
        Press::Click => {
            let up = Mouse::Release(MouseButton::Left);
            command.mouse(up, BUTTONS, APPROVE).unwrap();
        }
        Press::Keys => command.send("\r").unwrap(),
    }
    let id = browser.browser_id();
    command
        .wait_for_text(&format!("Paired \"{name}\" (browser ID {id})."))
        .unwrap();
    assert_eq!(command.wait_exit().unwrap(), 0);
    assert_eq!(browser.status(), "paired");

    // The pairing is in an owner-only file that holds the public key and
    // nothing secret.
    let file = browsers_file(package);
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o7777,
        0o600
    );
    let now = paired(package);
    assert_eq!(now.len(), before.len() + 1);
    let saved = now.last().unwrap().as_object().unwrap();
    let members: Vec<_> = saved.keys().map(String::as_str).collect();
    assert_eq!(
        members,
        ["address", "key", "name", "paired", "shown", "used"]
    );
    assert_eq!(saved["key"], json!(browser.key_text()));
    assert_eq!(saved["name"], json!(name));
    assert_eq!(saved["address"], json!(address));
    assert!(saved["paired"].is_u64());
    assert_eq!(saved["used"], saved["paired"], "not used since");
    assert_eq!(saved["shown"], Value::Null, "it showed no session");

    // The record names the browser, its ID, the address and the method,
    // and no record holds the code or the check number.
    let log = records(&logged(web, &format!("id={id}")));
    let record = format!(
        "browser paired browser=\"{name}\" id={id} address={address} method=\"a pairing code\""
    );
    assert!(log.contains(&record), "{log}");
    let compact = code.replace(' ', "");
    for secret in [
        code.as_str(),
        &compact,
        &number,
        &grouped(&number),
        &browser.key_text(),
    ] {
        assert!(!log.contains(secret), "the log holds {secret:?}:\n{log}");
    }
}

/// WSIGN-04 (P1-9), for a pairing that `c2 web pair` starts: the code is
/// accepted with a space, with a hyphen, in lower case and pasted. Both
/// sides show the same six-digit check number, and the command shows the
/// address the new browser used. Only the approval admits the browser,
/// under the name the user chose; its key is in an owner-only file, and
/// its browser ID is the one the stand-in reckons from its own key.
#[test]
fn wsign_04_a_browser_is_paired_once_the_command_approves_it() {
    let package = Package::new();
    let web = started(&package, "");
    let forms: [(Typed, &str, &str, Press); 4] = [
        (|code| code.to_owned(), "", "Safari, iPhone", Press::Click),
        (
            |code| code.replace(' ', "-"),
            "My phone",
            "My phone",
            Press::Keys,
        ),
        (
            |code| code.replace(' ', "").to_lowercase(),
            "  Büro-Laptop  ",
            "Büro-Laptop",
            Press::Click,
        ),
        (
            |code| format!("  {code}\n"),
            " ",
            "Safari, iPhone",
            Press::Keys,
        ),
    ];
    for (typed, named, name, press) in forms {
        pair(&package, &web, typed, named, name, press);
    }
    assert_eq!(paired(&package).len(), 4);
    let stopped = web.stop(Signal::SIGTERM);
    assert_eq!(stopped.status.code(), Some(143));
    assert!(stopped.stderr.is_empty(), "{stopped:?}");
    package.isolation.assert_clean();
}

/// WSIGN-04 (P6-7): a browser that the user does not approve is not
/// paired, and neither is one that enters another code. A command that
/// ends leaves no code behind.
#[test]
fn wsign_04_a_browser_that_is_not_approved_is_not_paired() {
    let package = Package::new();
    let web = started(&package, "");
    let browser = Browser::open(web.addresses()[0]);

    // Another code than the one shown.
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    let other: String = code.chars().rev().collect();
    let wrong = if other == code {
        "2345 6789".to_owned()
    } else {
        other
    };
    assert_eq!(
        browser.enter(&wrong, "Phone"),
        json!({ "result": "refused" })
    );
    assert_eq!(browser.status(), "ended");
    assert!(!command.screen().contains("Check number"));

    // The right code, and the user presses Enter with Cancel chosen, as
    // it is from the start. What was typed before the dialog was drawn,
    // which would have chosen Approve and pressed it, is dropped.
    command.send("\t\r").unwrap();
    let entered = browser.enter(&code, "Phone");
    assert_eq!(entered, json!({ "result": "waiting", "started_by": null }));
    command.wait_for_text("[> Cancel <]").unwrap();
    assert_eq!(browser.status(), "waiting");
    dialog_reads_keys(&mut command);
    command.send("yes\r").unwrap();
    command
        .wait_for_text("climon2: error: the pairing was cancelled; no browser was paired")
        .unwrap();
    assert_eq!(command.wait_exit().unwrap(), 125);
    assert_eq!(browser.status(), "ended");
    assert_eq!(
        browser.enter(&code, "Phone"),
        json!({ "result": "refused" })
    );

    // The command is ended while its code is out: the code is worth
    // nothing from then on.
    let mut command = terminal(&package, &["w", "p"]);
    let code = shown_code(&mut command);
    command.send([3]).unwrap();
    command.wait_exit().unwrap();
    let log = logged(&web, "pairing ended result=\"cancelled\"");
    assert_eq!(
        log.matches("pairing ended result=\"cancelled\"").count(),
        2,
        "{log}"
    );
    assert_eq!(
        browser.enter(&code, "Phone"),
        json!({ "result": "refused" })
    );
    assert_eq!(browser.status(), "ended");

    assert_eq!(paired(&package), Vec::<Value>::new());
    assert!(!browsers_file(&package).exists());
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// WSIGN-04 (owner, 2026-12-22): a pairing that nobody answers ends by
/// itself five minutes after the browser entered the code, on the test's
/// clock and not a millisecond before. Nobody is paired, the code is worth
/// nothing, and both sides say that the time ran out. A release archive
/// has no clock to move, so the scenario does not run against one.
#[test]
fn wsign_04_an_unanswered_pairing_ends_at_five_minutes() {
    if archive() {
        return;
    }
    let package = Package::new();
    let folder = tempfile::tempdir().unwrap();
    let clock = WebClock::stopped(folder.path().join("web-clock"));
    let mut start = c2(&package, &["web"]);
    start.env("CLIMON2_WEB_CLOCK", clock.file());
    let mut web =
        WebMonitor::start_on_free_port(&package.isolation, &start, |port| config(port, ""))
            .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    let browser = Browser::open(web.addresses()[0]);
    let mut command = terminal(&package, &["web", "pair"]);
    let code = shown_code(&mut command);
    // The code is entered a second before its two minutes are up: the
    // five minutes count from here.
    web.move_clock(&clock, 119_000);
    let entered = browser.enter(&code, "Phone");
    assert_eq!(entered, json!({ "result": "waiting", "started_by": null }));
    command.wait_for_text("[> Cancel <]").unwrap();

    web.move_clock(&clock, 418_999);
    assert_eq!(browser.status(), "waiting");
    assert!(command.screen().contains("[> Cancel <]"));
    web.move_clock(&clock, 419_000);
    assert_eq!(browser.status(), "unanswered");
    command
        .wait_for_text(
            "climon2: error: nobody approved the browser within five minutes, so the pairing \
             ended; no browser was paired",
        )
        .unwrap();
    assert_eq!(command.wait_exit().unwrap(), 125);
    assert_eq!(
        browser.enter(&code, "Phone"),
        json!({ "result": "refused" })
    );
    assert_eq!(paired(&package), Vec::<Value>::new());
    let log = logged(&web, "pairing ended result=\"unanswered\"");
    assert!(!log.contains("browser paired"), "{log}");
    web.stop(Signal::SIGTERM);
    package.isolation.assert_clean();
}

/// What `c2 web pair` printed when it was refused: all on stderr, after
/// it failed with the climon2 error code.
fn refusal(package: &Package) -> String {
    let refused = scripted_to(package, "c2", &["web", "pair"], Stdio::piped());
    assert_eq!(refused.status.code(), Some(125), "{refused:?}");
    assert!(refused.stdout.is_empty(), "{refused:?}");
    String::from_utf8(refused.stderr).expect("UTF-8 on stderr")
}

/// WCMD-03 (C8-10), the parts at `localhost`: the command shows the code
/// in two groups and the address to open, and no QR code, since
/// `localhost` has none. With no web monitor running it exits 125 and
/// says so, and with no terminal it exits 125 and says that, and starts
/// no pairing. (The check number it shows is held in WSIGN-04 above.)
#[test]
fn wcmd_03_pair_needs_a_running_web_monitor_and_a_terminal() {
    let package = Package::new();
    let none = "climon2: error: no web monitor is running; start one with c2 web\n";
    assert_eq!(refusal(&package), none);
    let mut command = terminal(&package, &["web", "pair"]);
    command.wait_for_text(none.trim_end()).unwrap();
    assert_eq!(command.wait_exit().unwrap(), 125);

    let web = started(&package, "");
    assert_eq!(
        refusal(&package),
        "climon2: error: c2 web pair needs a terminal: it shows a pairing code, and a check \
         number to compare\n"
    );
    assert!(!web.log().contains("pairing started"), "{}", web.log());

    let mut command = terminal(&package, &["web", "pair"]);
    shown_code(&mut command);
    let screen = command.screen();
    let open = format!(
        "Open http://localhost:{} in the browser to pair",
        web.port()
    );
    assert!(screen.contains(&open), "{screen}");
    assert!(screen.contains("The code is good for 2 minutes and for one browser."));
    let drawn = |one: char| ('\u{2580}'..='\u{259f}').contains(&one);
    assert!(!screen.chars().any(drawn), "a QR code is drawn:\n{screen}");
    logged(&web, "pairing started");
    command.send([3]).unwrap();
    command.wait_exit().unwrap();
    logged(&web, "pairing ended result=\"cancelled\"");

    // The web monitor stopped: the command finds none again.
    web.stop(Signal::SIGTERM);
    assert_eq!(refusal(&package), none);
    package.isolation.assert_clean();
}
