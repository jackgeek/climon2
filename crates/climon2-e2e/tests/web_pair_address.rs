//! #1354 (spec #1300): `c2 web pair` in full, at the Web layer: the
//! packaged web monitor and the packaged command in a terminal, real
//! programs, no browser. The scenario is WCMD-03 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`): which
//! address the command pairs at, the QR code it draws for a public one,
//! its dialog in a terminal too small for it, and how it ends. Its parts
//! at `localhost`, with no web monitor and with no terminal are in
//! `web_pairing.rs`, and its end by expiry in `web_pairing_code.rs`.
//! Every expectation is written here from that row, resolution #1142
//! (items 8 to 10) and the QR code standard, never taken from the code
//! under test.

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
    give_up, qr,
    web::{END_OF_INPUT, WebMonitor, type_ahead},
};
use serde_json::{Value, json};
use std::fs;
use support::{
    Package, found,
    web::{c2, pair_at, unhurried},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

const ONE: &str = "https://one.example";
const TWO: &str = "https://two.example";
const QUESTION: &str = "Pair at which one? Type its number, 1 to 2, and press Enter: ";

/// The setting that lists `addresses` as the web monitor's public ones.
fn listed(addresses: &[&str]) -> String {
    format!("web.addresses = {}", json!(addresses))
}

/// `c2 <args>` in a terminal of the package's home, of `rows` by 120.
fn terminal(package: &Package, args: &[&str], rows: u16) -> Terminal {
    Terminal::spawn(c2(package, args), rows, 120).expect("a terminal")
}

/// The pairing code the command shows once it waits for the browser, in
/// its two groups.
fn shown_code(terminal: &mut Terminal) -> String {
    let code = found(terminal, |screen| {
        let (_, rest) = screen.split_once("Pairing code: ")?;
        let waiting = screen.contains("Waiting for the browser...");
        waiting.then(|| rest.lines().next().unwrap_or_default().trim().to_owned())
    });
    let code = code.expect("the command shows a code");
    assert_eq!(code.len(), 9, "{code:?}");
    // The blanket check looks for it wherever the run wrote.
    climon2_test_term::blanket::web::pairing_code(&code);
    code
}

/// What the log of `web` holds once it says that `count` pairings were
/// cancelled.
fn cancelled(web: &WebMonitor, count: usize) -> String {
    give_up::wait_for("the pairing to be cancelled", || {
        let log = web.log();
        let cancelled = log.matches("pairing ended result=\"cancelled\"").count();
        (cancelled == count).then_some(log)
    })
}

/// How many pairings the web monitor's log says were started.
fn pairings(web: &WebMonitor) -> usize {
    web.log().matches("pairing started").count()
}

/// The paired browsers the home's file holds: none while there is no file.
fn paired(package: &Package) -> Vec<Value> {
    let file = package.isolation.climon2_home().join("web/browsers.json");
    let Ok(text) = fs::read_to_string(file) else {
        return Vec::new();
    };
    let file: Value = serde_json::from_str(&text).expect("JSON");
    file["browsers"].as_array().expect("browsers").clone()
}

/// The terminal is as it was: its first screen, wrapping lines and
/// reporting no clicks.
fn assert_given_back(terminal: &Terminal) {
    let modes = terminal.modes();
    assert!(!modes.alternate_screen, "{modes:?}");
    assert!(!modes.mouse && !modes.sgr_mouse, "{modes:?}");
    assert!(modes.autowrap && !modes.bracketed_paste, "{modes:?}");
}

/// Whether `text` holds a character that a QR code is drawn with.
fn draws_blocks(text: &str) -> bool {
    text.chars()
        .any(|one| ('\u{2580}'..='\u{259f}').contains(&one))
}

/// WCMD-03 (C8-10), with one public address: `c2 web pair` uses it and
/// asks nothing. It draws a QR code for it, black on white, with the
/// typed code beside its middle row, and names the address to open. A
/// link of 38 bytes is a QR code of 29 modules a side: 37 columns and 19
/// rows with its quiet zone. In a terminal a row too short to show all
/// of it, the command shows the typed code alone and says why. Ctrl+C
/// exits 130 and leaves no code behind: the terminal is as it was, the
/// pairing is cancelled in the web monitor, and the code is refused from
/// then on. `c2 web` itself draws no QR code, and no record holds the
/// code.
#[test]
fn wcmd_03_pair_draws_a_qr_code_for_the_one_public_address() {
    let package = Package::new();
    let web = unhurried(&package, &listed(&["https://web.example.com"]));
    let browser = Browser::open_public(web.addresses()[0], "web.example.com");

    let mut command = terminal(&package, &["web", "pair"], 30);
    let code = shown_code(&mut command);
    let screen = command.screen();
    assert!(!screen.contains("Pair at which one?"), "{screen}");
    for said in [
        "To pair a phone or a tablet, scan the QR code with it.",
        "Or open https://web.example.com in the browser to pair, and enter the code there.",
        "The code is good for 2 minutes and for one browser. Ctrl+C cancels.",
    ] {
        assert!(screen.contains(said), "{screen}");
    }
    let drawn = qr::shown(&command);
    assert_eq!(qr::fault(&drawn), None, "{drawn:#?}");
    assert_eq!((drawn.len(), drawn[0].chars().count()), (19, 37));
    let rows: Vec<String> = (0..30).map(|row| command.row(row)).collect();
    let top = rows
        .iter()
        .position(|row| row.contains(qr::FINDER[0]))
        .expect("the QR code's first row of modules");
    // The quiet zone is two rows above the first modules.
    let middle: String = rows[top - 2 + 9].trim_end().chars().skip(37).collect();
    assert_eq!(middle, format!("  Pairing code: {code}"));
    assert_eq!(screen.matches("Pairing code: ").count(), 1, "{screen}");

    // Ctrl+C while a browser waits for approval.
    assert_eq!(browser.enter(&code, "Phone")["result"], "waiting");
    command.wait_for_text("[> Cancel <]").unwrap();
    dialog_reads_keys(&mut command);
    command.send([3]).unwrap();
    assert_eq!(command.wait_exit().unwrap(), 130);
    assert_given_back(&command);
    cancelled(&web, 1);
    assert_eq!(browser.status(), "ended");
    assert_eq!(
        browser.enter(&code, "Phone"),
        json!({ "result": "refused" })
    );

    // Ctrl+C while the code is out, in a terminal of 20 rows: one fewer
    // than the QR code needs with the two rows below it.
    let mut short = terminal(&package, &["w", "p"], 20);
    let code = shown_code(&mut short);
    let screen = short.screen();
    assert_eq!(qr::shown(&short), Vec::<String>::new());
    assert!(!draws_blocks(&screen), "{screen}");
    for said in [
        "Open https://web.example.com in the browser to pair, and enter the code there.",
        "This terminal is too small to show the QR code, which needs 62 columns and 21 rows.",
    ] {
        assert!(screen.contains(said), "{screen}");
    }
    short.send([3]).unwrap();
    assert_eq!(short.wait_exit().unwrap(), 130);
    assert_given_back(&short);
    let log = cancelled(&web, 2);
    assert_eq!(
        browser.enter(&code, "Phone"),
        json!({ "result": "refused" })
    );
    assert_eq!(paired(&package), Vec::<Value>::new());
    assert_eq!(
        log.matches("pairing started address=https://web.example.com")
            .count(),
        2,
        "{log}"
    );
    assert!(!log.contains("pair="), "{log}");

    let stopped = web.stopped();
    let printed = String::from_utf8(stopped.stdout).expect("UTF-8 on stdout");
    assert!(printed.contains("https://web.example.com"), "{printed}");
    assert!(!draws_blocks(&printed), "c2 web drew a QR code:\n{printed}");
    package.isolation.assert_clean();
}

/// `c2 web pair` in a terminal, up to its question. The web monitor is
/// held still while `ahead` is typed, so the command cannot have asked
/// yet: what is typed before the question answers nothing.
fn asked(package: &Package, web: &WebMonitor, ahead: &str) -> Terminal {
    web.freeze();
    let mut command = terminal(package, &["web", "pair"], 30);
    type_ahead(&mut command, ahead);
    web.thaw();
    command.wait_for_text(QUESTION).unwrap();
    command
}

/// WCMD-03 (C9), with several public addresses: `c2 web pair` lists them
/// and asks for a number. A line typed before the question, and an
/// answer that is no number of the list, choose nothing, and the number
/// of an address starts the pairing for it. Choosing an address approves
/// nothing: the dialog still opens with Cancel chosen, and in a terminal
/// too small for it no key approves. Ctrl+C at the question exits 130,
/// and input that ends there 125 with its reason; neither starts a
/// pairing.
#[test]
fn wcmd_03_pair_asks_which_of_several_public_addresses() {
    let package = Package::new();
    let web = unhurried(&package, &listed(&[ONE, TWO]));
    let browser = Browser::open_public(web.addresses()[0], "two.example");

    let mut command = asked(&package, &web, "1\r");
    let screen = command.screen();
    let rows: Vec<&str> = screen.lines().map(str::trim_end).collect();
    let question = rows
        .iter()
        .position(|row| *row == QUESTION.trim_end())
        .expect("the question");
    assert_eq!(
        rows[question - 3..question],
        [
            "The web monitor has 2 public addresses:",
            "  1  https://one.example",
            "  2  https://two.example",
        ]
    );
    assert_eq!(pairings(&web), 0);
    command.send("3\r").unwrap();
    command
        .wait_for_screen(|screen| screen.matches(QUESTION).count() == 2)
        .unwrap();
    assert_eq!(pairings(&web), 0);
    command.send("2\r").unwrap();
    let code = shown_code(&mut command);
    let screen = command.screen();
    let open = format!("Or open {TWO} in the browser to pair, and enter the code there.");
    assert!(screen.contains(&open), "{screen}");
    assert_eq!(qr::fault(&qr::shown(&command)), None);
    assert_eq!(pairings(&web), 1);
    let started = format!("pairing started address={TWO}");
    assert!(web.log().contains(&started), "{}", web.log());

    // The dialog in a terminal too small for it, then enlarged.
    command.resize(10, 120).unwrap();
    assert_eq!(browser.enter(&code, "Phone")["result"], "waiting");
    command
        .wait_for_text("The terminal is too small to approve here.")
        .unwrap();
    dialog_reads_keys(&mut command);
    let mark = command.received_total();
    command.send("\t\r").unwrap();
    command
        .wait_for_bytes_since(mark, b"too small to approve")
        .unwrap();
    assert_eq!(browser.status(), "waiting");
    command.resize(30, 120).unwrap();
    command.wait_for_text("[> Cancel <]").unwrap();
    let dialog = command.screen();
    let address = format!("Address it used: \"{TWO}\"");
    assert!(dialog.contains(&address), "{dialog}");
    assert_eq!(browser.status(), "waiting");
    dialog_reads_keys(&mut command);
    command.send([3]).unwrap();
    assert_eq!(command.wait_exit().unwrap(), 130);
    assert_given_back(&command);
    cancelled(&web, 1);
    assert_eq!(
        browser.enter(&code, "Phone"),
        json!({ "result": "refused" })
    );

    // Ending the command at its question.
    let mut command = asked(&package, &web, "");
    command.send([3]).unwrap();
    assert_eq!(command.wait_exit().unwrap(), 130);
    assert_given_back(&command);
    let mut command = asked(&package, &web, "");
    command.send(END_OF_INPUT).unwrap();
    command
        .wait_for_text("climon2: error: no address was chosen, so no pairing was started")
        .unwrap();
    assert_eq!(command.wait_exit().unwrap(), 125);
    assert_eq!(pairings(&web), 1, "{}", web.log());
    assert_eq!(paired(&package), Vec::<Value>::new());
    web.stopped();
    package.isolation.assert_clean();
}

/// WCMD-03 (C9): `--address`, or `-a`, names the public address, and
/// nothing is asked. An address that the web monitor does not serve
/// exits 125 with the addresses it does serve, and one that is no public
/// address and not `localhost` is a usage error; neither starts a pairing.
#[test]
fn wcmd_03_address_skips_the_question() {
    let package = Package::new();
    let web = unhurried(&package, &listed(&[ONE, TWO]));
    for (flag, named) in [("--address", ONE), ("-a", TWO)] {
        let mut command = terminal(&package, &["web", "pair", flag, named], 30);
        shown_code(&mut command);
        let screen = command.screen();
        assert!(!screen.contains("Pair at which one?"), "{screen}");
        let open = format!("Or open {named} in the browser to pair, and enter the code there.");
        assert!(screen.contains(&open), "{screen}");
        assert_eq!(qr::fault(&qr::shown(&command)), None);
        command.send([3]).unwrap();
        assert_eq!(command.wait_exit().unwrap(), 130);
    }
    let log = cancelled(&web, 2);
    for named in [ONE, TWO] {
        let started = format!("pairing started address={named}");
        assert_eq!(log.matches(&started).count(), 1, "{log}");
    }

    let other = ["web", "pair", "-a", "https://other.example"];
    let mut command = terminal(&package, &other, 30);
    assert_eq!(command.wait_exit().unwrap(), 125);
    // The terminal wraps the line: its rows hold every column.
    let said: String = command.screen().lines().collect();
    assert_eq!(
        said.trim_end(),
        "climon2: error: the web monitor that is running does not serve \
         https://other.example; its public addresses: https://one.example, \
         https://two.example"
    );
    let numeric = format!("http://127.0.0.1:{}", web.port());
    let mut command = terminal(&package, &["web", "pair", "-a", &numeric], 30);
    assert_eq!(command.wait_exit().unwrap(), 2);
    assert_eq!(pairings(&web), 2);
    web.stopped();
    package.isolation.assert_clean();
}

/// WCMD-03 (#2335): `--address localhost` starts a pairing at `localhost`
/// beside public addresses, and so does `http://localhost` with any port
/// or none. Nothing is asked, no QR code is drawn, the address to open is
/// `localhost` at the web monitor's own port, and a browser there pairs.
#[test]
fn wcmd_03_address_localhost_pairs_there_beside_public_addresses() {
    let package = Package::new();
    let web = unhurried(&package, &listed(&[ONE, TWO]));
    let local = format!("http://localhost:{}", web.port());
    let open = format!("Open {local} in the browser to pair, and enter the code there.");
    let named = ["localhost", "http://localhost", "http://localhost:9000"];
    for (count, named) in (1..).zip(named) {
        let mut command = terminal(&package, &["web", "pair", "--address", named], 30);
        shown_code(&mut command);
        let screen = command.screen();
        assert!(!screen.contains("Pair at which one?"), "{screen}");
        assert!(screen.contains(&open), "{screen}");
        assert!(!draws_blocks(&screen), "{screen}");
        command.send([3]).unwrap();
        assert_eq!(command.wait_exit().unwrap(), 130);
        let log = cancelled(&web, count);
        let started = format!("pairing started address={local}");
        assert_eq!(log.matches(&started).count(), count, "{log}");
    }
    let browser = Browser::open(web.addresses()[0]);
    pair_at(&package, &browser, "Laptop", &local);
    let entries = paired(&package);
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0]["address"], local);
    web.stopped();
    package.isolation.assert_clean();
}
