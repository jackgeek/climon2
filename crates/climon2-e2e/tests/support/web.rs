//! The Web layer (spec #1300, Testing Decisions): the packaged web monitor,
//! started by `c2 web` in a package's test home, with real programs and no
//! browser. The harness itself is `climon2_test_term::web`; this adds the
//! package: every start here goes through the installed launcher.
use super::{Package, found};
use climon2_test_term::{
    Terminal,
    browser_pairing::{Browser, dialog_reads_keys},
    web::{WebClock, WebMonitor},
};
use portable_pty::CommandBuilder;
use serde_json::Value;
use std::{fs, process::Output};

/// `c2 <args>` of the package's executable home, for its test home.
pub fn c2(package: &Package, args: &[&str]) -> CommandBuilder {
    let mut command = package.command(package.executable_home().join("c2"));
    command.args(args);
    command
}

/// The `config.toml` that sets `web.port` and then holds `rest`, which
/// names its settings by their whole paths, such as `web.pairing_days = 1`.
pub fn config(port: u16, rest: &str) -> String {
    format!("web.port = {port}\n{rest}\n")
}

/// A web monitor that `c2 web` started in the package's home, on a free
/// port, with `rest` as the rest of its `config.toml` (see [`config`]).
///
/// # Panics
///
/// When it does not start.
pub fn started(package: &Package, rest: &str) -> WebMonitor {
    let command = c2(package, &["web"]);
    WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, rest))
        .unwrap_or_else(|refused| panic!("c2 web did not start with {rest:?}: {refused:?}"))
}

/// As [`started`], with the web monitor's clock standing still at its start
/// until the test moves it: nothing it bounds in time runs out because a
/// machine is slow. A release archive has no such clock and keeps the
/// system's.
///
/// # Panics
///
/// When it does not start.
pub fn stopped_clock(package: &Package, rest: &str) -> (WebMonitor, WebClock) {
    let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
    let mut command = c2(package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let web =
        WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, rest))
            .unwrap_or_else(|refused| panic!("c2 web did not start with {rest:?}: {refused:?}"));
    (web, clock)
}

/// What `c2 <args>` left when the home's `config.toml` is `config` and the
/// web monitor does not start.
///
/// # Panics
///
/// When it starts.
pub fn refused(package: &Package, args: &[&str], config: &str) -> Output {
    let file = package.isolation.climon2_home().join("config.toml");
    fs::write(file, config).expect("write config.toml");
    match WebMonitor::start(&package.isolation, &c2(package, args)) {
        Ok(web) => panic!("c2 {args:?} started on port {} with {config:?}", web.port()),
        Err(refused) => refused,
    }
}

/// What a refused start printed on stderr, which is all it printed, after
/// it failed with the climon2 error code.
pub fn refusal(refused: &Output) -> String {
    assert_eq!(refused.status.code(), Some(125), "{refused:?}");
    assert!(refused.stdout.is_empty(), "{refused:?}");
    String::from_utf8(refused.stderr.clone()).expect("UTF-8 on stderr")
}

/// The characters a pairing code is made of.
const ALPHABET: &str = "23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// `c2 <args>` in a terminal of the package's home.
///
/// # Panics
///
/// When the terminal cannot be made.
pub fn terminal(package: &Package, args: &[&str]) -> Terminal {
    Terminal::spawn(c2(package, args), 30, 120).expect("a terminal")
}

/// The pairing code `c2 web pair` shows, as it shows it: two groups of
/// four.
///
/// # Panics
///
/// When the command shows no code, or one that is not shaped so.
pub fn shown_code(terminal: &mut Terminal) -> String {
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
    code
}

/// A browser stand-in with a new key that `c2 web pair` paired with `web`
/// under `name`, at `localhost` on the web monitor's port: the code is
/// entered, and the terminal's user chooses Approve and presses Enter.
///
/// # Panics
///
/// When the pairing does not go as WSIGN-04 has it.
pub fn pair(package: &Package, web: &WebMonitor, name: &str) -> Browser {
    let browser = Browser::open(web.addresses()[0]);
    let used = browser.origin();
    pair_at(package, &browser, name, &used);
    browser
}

/// The rest of a `config.toml` that lists the public addresses
/// `addresses` (see [`config`]).
pub fn listing(addresses: &[String]) -> String {
    let quoted: Vec<String> = addresses.iter().map(|one| format!("\"{one}\"")).collect();
    format!("web.addresses = [{}]", quoted.join(", "))
}

/// `c2 web pair` pairs `browser`, which has its page open, under `name`:
/// the code is entered, the dialog names `used` as the address the
/// browser used, and the terminal's user chooses Approve and presses
/// Enter.
///
/// # Panics
///
/// When the pairing does not go as WSIGN-04 has it.
pub fn pair_at(package: &Package, browser: &Browser, name: &str, used: &str) {
    let mut command = terminal(package, &["web", "pair"]);
    let code = shown_code(&mut command);
    assert_eq!(browser.enter(&code, name)["result"], "waiting");
    command.wait_for_text("[> Cancel <]").expect("the dialog");
    command
        .wait_for_text(&format!("Address it used: \"{used}\""))
        .expect("the address the browser used");
    dialog_reads_keys(&mut command);
    command.send("\t").expect("choose Approve");
    command
        .wait_for_text("[> Approve <]")
        .expect("Approve chosen");
    command.send("\r").expect("approve");
    let paired = format!("Paired \"{name}\" (browser ID {}).", browser.browser_id());
    command.wait_for_text(&paired).expect("paired");
    assert_eq!(command.wait_exit().expect("the command ends"), 0);
    assert_eq!(browser.status(), "paired");
}

/// The paired browsers the package's home holds in its file: none while
/// there is no file.
///
/// # Panics
///
/// When the file is not the JSON object with `browsers`.
pub fn paired(package: &Package) -> Vec<Value> {
    let file = package.isolation.climon2_home().join("web/browsers.json");
    let Ok(text) = fs::read_to_string(file) else {
        return Vec::new();
    };
    let file: Value = serde_json::from_str(&text).expect("JSON");
    file["browsers"].as_array().expect("browsers").clone()
}
