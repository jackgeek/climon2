//! #1354 (spec #1300; resolution #1142, items 8 to 10): `pair` at the web
//! monitor's own executable, in a terminal, where the web monitor has
//! public addresses: which one it pairs at, the QR code it draws for it,
//! and how it ends. The scenario is WCMD-03, which `climon2-e2e` holds
//! through `c2 web pair` (`tests/web_pair_address.rs`). Every expectation
//! is written here from the resolution and the QR code standard, never
//! taken from the code under test.
#![cfg(unix)]

mod installed;

use climon2_test_term::{
    Isolation, Terminal, browser_pairing::Browser, give_up, qr, web::WebMonitor,
};
use installed::WEB;
use nix::sys::signal::Signal;
use serde_json::json;

const ONE: &str = "https://one.example";
const TWO: &str = "https://two.example";
const QUESTION: &str = "Pair at which one? Type its number, 1 to 2, and press Enter: ";

/// A web monitor in `home`, on a free port, that lists `addresses` as its
/// public ones.
fn started(home: &Isolation, addresses: &[&str]) -> WebMonitor {
    let listed = json!(addresses).to_string();
    let config = |port: u16| format!("[web]\nport = {port}\naddresses = {listed}\n");
    WebMonitor::start_on_free_port(home, &home.command(&*WEB), config)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"))
}

/// `pair` with `args` in a terminal of `home`, of `rows` by 120.
fn pair(home: &Isolation, args: &[&str], rows: u16) -> Terminal {
    let mut command = home.command(&*WEB);
    command.arg("pair");
    command.args(args);
    Terminal::spawn(command, rows, 120).unwrap()
}

/// The pairing code that `terminal` shows once it waits for the browser,
/// in its two groups.
fn code(terminal: &mut Terminal) -> String {
    terminal
        .wait_for_text("Waiting for the browser...")
        .unwrap();
    let screen = terminal.screen();
    let (_, code) = screen.split_once("Pairing code: ").expect("a code");
    code.lines().next().unwrap().trim().to_owned()
}

/// How many pairings the web monitor's log says were started.
fn pairings(web: &WebMonitor) -> usize {
    web.log().matches("pairing started").count()
}

/// Waits until the log of `web` says that `count` pairings were cancelled.
fn cancelled(web: &WebMonitor, count: usize) {
    give_up::wait_for("the pairing to be cancelled", || {
        let log = web.log();
        let cancelled = log.matches("pairing ended result=\"cancelled\"").count();
        (cancelled == count).then_some(())
    });
}

/// The terminal is as it was: its first screen, wrapping lines and
/// reporting no clicks.
fn assert_given_back(terminal: &Terminal) {
    let modes = terminal.modes();
    assert!(!modes.alternate_screen, "{modes:?}");
    assert!(!modes.mouse && !modes.sgr_mouse, "{modes:?}");
    assert!(modes.autowrap && !modes.bracketed_paste, "{modes:?}");
}

/// C9, C10: with one public address `pair` uses it, and asks nothing. It
/// draws a QR code for it, black on white, with the typed code beside
/// its middle row, and says the address to open. A link of 38 bytes is a
/// QR code of 29 modules a side: 37 columns and 19 rows with its quiet
/// zone. A browser that types the code is taken as any other. Ctrl+C
/// ends the command with 130, the terminal as it was, and the code is
/// worth nothing from then on. No record holds the code.
#[test]
fn with_one_public_address_pair_draws_its_qr_code_with_the_code_beside_it() {
    let home = Isolation::new();
    let web = started(&home, &["https://web.example.com"]);
    let mut terminal = pair(&home, &[], 30);
    let code = code(&mut terminal);
    let screen = terminal.screen();
    assert!(!screen.contains("Pair at which one?"), "{screen}");
    assert!(
        screen.contains("To pair a phone or a tablet, scan the QR code with it."),
        "{screen}"
    );
    let open = "Or open https://web.example.com in the browser to pair, and enter the code there.";
    assert!(screen.contains(open), "{screen}");
    assert!(screen.contains("The code is good for 2 minutes and for one browser. Ctrl+C cancels."));

    let drawn = qr::shown(&terminal);
    assert_eq!(qr::fault(&drawn), None, "{drawn:#?}");
    assert_eq!((drawn.len(), drawn[0].chars().count()), (19, 37));
    let rows: Vec<String> = (0..30).map(|row| terminal.row(row)).collect();
    let top = rows
        .iter()
        .position(|row| row.contains(qr::FINDER[0]))
        .expect("the QR code's first row of modules");
    let beside = format!("  Pairing code: {code}");
    assert_eq!(
        rows[top - 2 + 9]
            .trim_end()
            .chars()
            .skip(37)
            .collect::<String>(),
        beside
    );
    assert_eq!(screen.matches("Pairing code: ").count(), 1, "{screen}");
    assert!(rows[top - 2 + 19].starts_with("Waiting for the browser..."));
    assert_given_back(&terminal);

    let browser = Browser::open_public(web.addresses()[0], "web.example.com");
    assert_eq!(browser.enter(&code, "Phone")["result"], "waiting");
    terminal.wait_for_text("[> Cancel <]").unwrap();
    terminal.send([3]).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
    assert_given_back(&terminal);
    cancelled(&web, 1);
    assert_eq!(browser.status(), "ended");
    assert_eq!(
        browser.enter(&code, "Phone"),
        json!({ "result": "refused" })
    );
    let log = web.log();
    assert!(
        log.contains("pairing started address=https://web.example.com"),
        "{log}"
    );
    for held in [code.as_str(), &code.replace(' ', ""), "pair="] {
        assert!(!log.contains(held), "the log holds {held:?}:\n{log}");
    }
    web.stop(Signal::SIGTERM);
}

/// C10: the QR code is drawn only where the terminal shows all of it at
/// once with the two rows below it: 21 rows for this one. A row less,
/// and the terminal gets the typed code alone and is told why.
#[test]
fn a_terminal_too_short_for_the_qr_code_gets_the_typed_code_alone() {
    let home = Isolation::new();
    let web = started(&home, &["https://web.example.com"]);

    let mut fits = pair(&home, &[], 21);
    let shown = code(&mut fits);
    let drawn = qr::shown(&fits);
    assert_eq!(qr::fault(&drawn), None, "{drawn:#?}");
    assert_eq!(drawn.len(), 19);
    assert!(
        fits.row(9)
            .trim_end()
            .ends_with(&format!("  Pairing code: {shown}"))
    );
    fits.send([3]).unwrap();
    assert_eq!(fits.wait_exit().unwrap(), 130);

    let mut short = pair(&home, &[], 20);
    let shown = code(&mut short);
    assert_eq!(shown.len(), 9, "{shown:?}");
    assert_eq!(qr::shown(&short), Vec::<String>::new());
    let screen = short.screen();
    let why = "This terminal is too small to show the QR code, which needs 62 columns and 21 rows.";
    assert!(screen.contains(why), "{screen}");
    let open = "Open https://web.example.com in the browser to pair, and enter the code there.";
    assert!(screen.contains(open), "{screen}");
    let block = |one: char| ('\u{2580}'..='\u{259f}').contains(&one);
    assert!(!screen.chars().any(block), "{screen}");
    short.send([3]).unwrap();
    assert_eq!(short.wait_exit().unwrap(), 130);
    cancelled(&web, 2);
    web.stop(Signal::SIGTERM);
}

/// `pair` in a terminal of `home`, up to its question. What is typed
/// before the question is shown answers nothing: the web monitor is held
/// still while `ahead` is typed, so the command cannot have asked yet.
fn asked(home: &Isolation, web: &WebMonitor, ahead: &str) -> Terminal {
    web.signal(Signal::SIGSTOP);
    let mut terminal = pair(home, &[], 30);
    terminal.send(ahead).unwrap();
    web.signal(Signal::SIGCONT);
    terminal.wait_for_text(QUESTION).unwrap();
    terminal
}

/// C9: with several public addresses `pair` lists them and asks for a
/// number. A line typed before the question, and an answer that is no
/// number of the list, choose nothing: the question is asked again. The
/// number of an address starts the pairing for it, with its QR code.
#[test]
fn with_several_public_addresses_pair_asks_for_a_number() {
    let home = Isolation::new();
    let web = started(&home, &[ONE, TWO]);
    let mut terminal = asked(&home, &web, "1\n");
    let screen = terminal.screen();
    let asked = screen
        .lines()
        .position(|row| row.trim_end() == QUESTION.trim_end())
        .expect("the question");
    let list: Vec<&str> = screen.lines().map(str::trim_end).collect();
    assert_eq!(
        list[asked - 3..asked],
        [
            "The web monitor has 2 public addresses:",
            "  1  https://one.example",
            "  2  https://two.example",
        ]
    );
    assert_eq!(pairings(&web), 0);
    assert_given_back(&terminal);

    terminal.send("3\n").unwrap();
    terminal
        .wait_for_screen(|screen| screen.matches(QUESTION).count() == 2)
        .unwrap();
    assert_eq!(pairings(&web), 0);
    terminal.send("2\n").unwrap();
    let code = code(&mut terminal);
    let screen = terminal.screen();
    let open = format!("Or open {TWO} in the browser to pair, and enter the code there.");
    assert!(screen.contains(&open), "{screen}");
    assert_eq!(qr::fault(&qr::shown(&terminal)), None);
    let log = web.log();
    assert!(
        log.contains(&format!("pairing started address={TWO}")),
        "{log}"
    );
    assert_eq!(pairings(&web), 1);

    // The answer chose an address and approved nothing: the browser still
    // waits for the user's press of Approve.
    let browser = Browser::open_public(web.addresses()[0], "two.example");
    assert_eq!(browser.enter(&code, "Phone")["result"], "waiting");
    terminal.wait_for_text("[> Cancel <]").unwrap();
    assert_eq!(browser.status(), "waiting");
    terminal.send([3]).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
    cancelled(&web, 1);
    web.stop(Signal::SIGTERM);
}

/// C8, C9: at the question nothing is started yet. Ctrl+C there ends the
/// command with 130, and input that ends there with the climon2 error
/// code and its reason. Neither starts a pairing.
#[test]
fn ending_pair_at_its_question_starts_nothing() {
    let home = Isolation::new();
    let web = started(&home, &[ONE, TWO]);
    let mut terminal = asked(&home, &web, "");
    terminal.send([3]).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
    assert_given_back(&terminal);

    let mut terminal = asked(&home, &web, "");
    // Ctrl+D on an empty line ends a terminal's input.
    terminal.send([4]).unwrap();
    terminal
        .wait_for_text("climon2: error: no address was chosen, so no pairing was started")
        .unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    assert_given_back(&terminal);
    assert_eq!(pairings(&web), 0, "{}", web.log());
    web.stop(Signal::SIGTERM);
}

/// C9: `--address` names the public address and nothing is asked. An
/// address that the web monitor does not serve is refused with the
/// climon2 error code and the addresses it does serve, and starts
/// nothing.
#[test]
fn address_names_the_public_address_to_pair_at() {
    let home = Isolation::new();
    let web = started(&home, &[ONE, TWO]);
    for named in [ONE, TWO] {
        let mut terminal = pair(&home, &["--address", named], 30);
        code(&mut terminal);
        let screen = terminal.screen();
        assert!(!screen.contains("Pair at which one?"), "{screen}");
        let open = format!("Or open {named} in the browser to pair, and enter the code there.");
        assert!(screen.contains(&open), "{screen}");
        terminal.send([3]).unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 130);
    }
    cancelled(&web, 2);
    let log = web.log();
    for named in [ONE, TWO] {
        let started = format!("pairing started address={named}");
        assert_eq!(log.matches(&started).count(), 1, "{log}");
    }

    let mut terminal = pair(&home, &["--address", "https://other.example"], 30);
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    // The terminal wraps the line: its rows hold every column.
    let said: String = terminal.screen().lines().collect();
    assert_eq!(
        said.trim_end(),
        "climon2: error: the web monitor that is running does not serve \
         https://other.example; its public addresses: https://one.example, \
         https://two.example"
    );
    assert_eq!(pairings(&web), 2);
    web.stop(Signal::SIGTERM);
}
