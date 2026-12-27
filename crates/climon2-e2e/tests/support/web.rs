//! The Web layer (spec #1300, Testing Decisions): the packaged web monitor,
//! started by `c2 web` in a package's test home, with real programs and no
//! browser. The harness itself is `climon2_test_term::web`; this adds the
//! package: every start here goes through the installed launcher.
use super::{Package, found, library::archive};
use climon2_test_term::{
    Terminal,
    browser_pairing::{Browser, dialog_reads_keys},
    browser_signin::{PONG_MESSAGE, Socket},
    web::{LAST, WebClock, WebMonitor},
};
use portable_pty::CommandBuilder;
use serde_json::{Value, json};
use std::{fs, path::Path, process::Output};

/// The installed launcher.
const LAUNCHER: &str = if cfg!(windows) { "c2.exe" } else { "c2" };

/// Holds that `last`, the last line a stopped web monitor printed, says so
/// and names the log of the run that stopped (WCON-03): of several runs in
/// one home, only that one's log records a stop.
pub fn names_its_log(last: &str) {
    let log = last.strip_prefix(LAST);
    let log = log.unwrap_or_else(|| panic!("not the last line: {last:?}"));
    let log = fs::read_to_string(log).unwrap_or_else(|error| panic!("{last:?}: {error}"));
    assert!(log.contains(" web monitor stopped "), "{last:?}: {log}");
}

/// `c2 <args>` of the package's executable home, for its test home.
pub fn c2(package: &Package, args: &[&str]) -> CommandBuilder {
    let mut command = package.command(package.executable_home().join(LAUNCHER));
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
    stopped_clock_logging(package, rest, None)
}

/// As [`stopped_clock`], with a log that takes the records passing
/// `filter`, a `CLIMON2_LOG` filter such as `info`. With none the log is
/// the build's own: every level in a test build.
///
/// # Panics
///
/// When it does not start.
pub fn stopped_clock_logging(
    package: &Package,
    rest: &str,
    filter: Option<&str>,
) -> (WebMonitor, WebClock) {
    let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
    let mut command = c2(package, &["web"]);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    if let Some(filter) = filter {
        command.env("CLIMON2_LOG", filter);
    }
    let mut web =
        WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, rest))
            .unwrap_or_else(|refused| panic!("c2 web did not start with {rest:?}: {refused:?}"));
    // It serves before it records that it started: once its first turn has
    // ended the record is in its log.
    if !archive() {
        web.move_clock(&clock, 0);
    }
    (web, clock)
}

/// A web monitor as [`stopped_clock`] starts it, for a test that never
/// moves the clock: nothing it bounds in time runs out because a machine is
/// slow. A release archive has no such clock, so against one the test runs
/// on the system's. There a web view is pinged while the test runs: see
/// [`next`].
///
/// # Panics
///
/// When it does not start.
pub fn unhurried(package: &Package, rest: &str) -> WebMonitor {
    if archive() {
        started(package, rest)
    } else {
        stopped_clock(package, rest).0
    }
}

/// `c2 <args>` for a web monitor as [`unhurried`] starts it: its clock
/// stands still at its start, where the build has such a clock.
pub fn unhurried_command(package: &Package, args: &[&str]) -> CommandBuilder {
    let mut command = c2(package, args);
    if !archive() {
        let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
        command.env("CLIMON2_WEB_CLOCK", clock.file());
    }
    command
}

/// How many messages in a row [`next`] passes over: 5 minutes of pings.
const PASSED: u32 = 60;

/// The next message of `view`, a web view of an [`unhurried`] web monitor,
/// that is no `browsers`, `relays`, `bindings` or `availability` message.
/// The list of paired
/// browsers is told again whenever a browser connects or leaves, which a
/// test of something else does not wait for; `web_list.rs` reads those
/// messages itself. The relays are told whenever a link changes, and
/// `web_links.rs` reads them itself. The keys are told once, and what can
/// run whenever the session or how it stands is another: `web_keys.rs`
/// reads both. On a
/// release archive's clock a `ping` comes every 5 seconds: it is answered
/// as a page does, and the message after it is the next one. On the
/// test's clock none is due, so one that comes is the next message.
///
/// # Panics
///
/// When no message comes within the give-up limit, or nothing but what is
/// passed over.
pub fn next(view: &mut Socket) -> Value {
    for _ in 0..PASSED {
        let message = view.message();
        let passed = ["browsers", "relays", "bindings", "availability"];
        if passed.iter().any(|kind| message["type"] == *kind) {
            continue;
        }
        if !archive() || message["type"] != "ping" {
            return message;
        }
        view.say(PONG_MESSAGE);
    }
    panic!("nothing but pings and what is passed over came");
}

/// Holds that the next message of `view` has it show the announcement
/// that says `text`: who can get in changed (WTOAST-03). The web view
/// dismisses it, and is then told that there is no toast: no other
/// announcement waits for it.
///
/// One that another web view dismissed first begins anew in those that
/// have yet to say that they show it. On a release archive's clock that is
/// another time, so `view` is told it once more, with its next number. On
/// the test's clock no time passed: it is the same one, and is not told
/// twice.
///
/// # Panics
///
/// When any message is anything else.
pub fn announced(view: &mut Socket, text: &str) {
    let shown = next(view);
    let first = dismisses(view, &shown, text);
    let mut told = next(view);
    if archive() && !told["toast"].is_null() {
        assert!(dismisses(view, &told, text) > first, "{told}");
        told = next(view);
    }
    assert_eq!(told, json!({ "type": "toast", "toast": null }));
}

/// Holds that `told` has `view` show the announcement that says `text`,
/// which `view` dismisses. The toast's number.
fn dismisses(view: &mut Socket, told: &Value, text: &str) -> u64 {
    let toast = &told["toast"];
    let about = [&told["type"], &toast["kind"], &toast["text"]];
    assert_eq!(about, ["toast", "announcement", text], "{told}");
    let dismissed = json!({ "type": "toast_dismissed", "toast": toast["id"] });
    view.say(&dismissed.to_string());
    toast["id"].as_u64().expect("a toast's number")
}

/// Whether the web monitor holds `view`'s socket and had nothing to tell it
/// but what [`next`] passes over: the very next message is the answer to a
/// `ping` of the web view's own.
pub fn quiet(view: &mut Socket) -> bool {
    view.say("{\"type\":\"ping\"}");
    next(view)["type"] == "pong"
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
    // The blanket check looks for it wherever the run wrote.
    climon2_test_term::blanket::web::pairing_code(&code);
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

/// `c2 web pair` in a terminal, with its pairing started for a browser
/// that uses the address `used`: a public address is named with
/// `--address`. For `localhost` nothing is named, and a command that asks
/// which of several public addresses is answered with the first: the code
/// is good at every address the web monitor serves.
fn pairing_for(package: &Package, used: &str) -> Terminal {
    if used.starts_with("https://") {
        return terminal(package, &["web", "pair", "--address", used]);
    }
    let mut command = terminal(package, &["web", "pair"]);
    let asked = found(&mut command, |screen| {
        let asked = screen.contains("Pair at which one?");
        (asked || screen.contains("Waiting for the browser...")).then_some(asked)
    });
    if asked.expect("the command asks or shows a code") {
        command.send("1\r").expect("answer the question");
    }
    command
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
    pair_with(pairing_for(package, used), browser, name, used);
}

/// As [`pair_at`], with `command` as the `c2 web pair` that runs in its
/// terminal: it has its address, and shows its code next.
///
/// # Panics
///
/// When the pairing does not go as WSIGN-04 has it.
pub fn pair_with(mut command: Terminal, browser: &Browser, name: &str, used: &str) {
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

/// Holds that `file`, which `web` keeps, is its user's alone: on macOS and
/// Linux with the mode 0600, on Windows with the private descriptor.
///
/// # Panics
///
/// When it is not, or when `web` keeps no such file.
pub fn assert_owner_only(web: &WebMonitor, file: &Path) {
    let kept = web.kept();
    let kept = kept.iter().find(|kept| kept.path == file);
    let kept = kept.expect("the web monitor keeps the file");
    #[cfg(unix)]
    assert_eq!(kept.mode, 0o600, "{kept:?}");
    #[cfg(windows)]
    assert_eq!(kept.exposed(), None);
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

/// The entries of [`paired`] without their last use: who is paired, and as
/// what. A paired browser's last use moves whenever a web view of it comes
/// or goes, on whatever clock the web monitor reads, so a test that says
/// that nobody was added, removed or changed compares these.
///
/// # Panics
///
/// As [`paired`] does.
pub fn pairings(package: &Package) -> Vec<Value> {
    let mut entries = paired(package);
    for entry in &mut entries {
        entry.as_object_mut().expect("an entry").remove("used");
    }
    entries
}
