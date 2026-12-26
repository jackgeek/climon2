//! #1415 (spec #1300): the web monitor restarts itself in place when a new
//! version is installed, at the Web layer: the packaged web monitor beside
//! real sessions, the second-release fixture installed as the current
//! version by the real installer, a terminal that is attached to a
//! session, and browser stand-ins, with no browser. The scenarios are
//! WLIFE-03 and, for the settings that a restart reads again (#1416),
//! WLIFE-04 and WLIFE-05 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from those rows, from ADR 0019, from resolutions #238 (items 9 and
//! 12), #915 (item 9), #1015 (item 24) and #1142 (items 6, 26 and 27),
//! from the words of the take control screen and from the web view
//! protocol's close codes, never taken from the code under test.
//!
//! The web monitor looks for a new version by its clock, which the test
//! moves: no test here waits for time to pass. A release archive has no
//! such clock, so these tests do not run against one.
//!
//! What the page does with the close, and that it reloads, is the Page
//! layer's.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_fixtures::second_release::VERSION as SECOND;
use climon2_test_term::{
    Terminal,
    browser_pairing::Browser,
    give_up,
    web::{Answer, State, WebClock, WebMonitor, ask, lines, state_file, taken_port},
};
use nix::sys::signal::Signal;
use serde_json::Value;
use std::{cell::Cell, fs, io::Write, net::TcpStream};
use support::{
    Package, detach,
    forker::Forker,
    library::{VERSION, archive, install_second_release},
    pair::{command_line, runs},
    remote::{VIEWED_ELSEWHERE, finish, logged, ordinary, sessions_until, shows, watched},
    scripted,
    view::{Page, closed, gets},
    web::{c2, config, listing, pair, pair_at, pairings},
};

/// The close code of a web monitor that restarts for an upgrade.
const RESTARTING: u16 = 4001;

/// What the take control screen says of a session that nobody took while
/// the web view had it.
const NOT_CONTROLLED: &str = "This session is not controlled here.";

/// How often the web monitor looks for a new version, in milliseconds of
/// its clock.
const LOOK: u64 = 500;

/// The identifiers of two pages.
const FIRST: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "fedcba9876543210fedcba9876543210";

/// The size of the pages, and what a [`watched`] session shows at it.
const SIZE: (u16, u16) = (120, 40);
const AT_SIZE: &str = "SIZE 40 120";

/// How many `attachments` the daemon of session `id` has, and whether one
/// of them controls it.
fn held(package: &Package, id: &str) -> (u64, bool) {
    let sessions = package.list();
    let session = sessions.iter().find(|session| session["session_id"] == id);
    let state = &session.expect("the session is listed")["state"];
    (
        state["attachments"].as_u64().unwrap(),
        state["controlled"].as_bool().unwrap(),
    )
}

/// Waits until session `id` is held as `how` ([`held`]).
fn held_as(package: &Package, id: &str, how: (u64, bool)) {
    give_up::wait_for("the session to be held so", || {
        (held(package, id) == how).then_some(())
    });
}

/// The page `id` of `browser`, whose user chose `session`: it controls it.
fn showing(browser: &Browser, id: &str, session: &str) -> Page {
    let mut page = Page::again(browser, id, None, SIZE);
    assert_eq!(page.selects(1, session), Value::Null);
    page.shown(1, session, SIZE, AT_SIZE);
    page.acks();
    page.controls();
    page
}

/// `c2 attach` to the session `id` in a terminal of its own, which
/// controls it.
fn attach(package: &Package, id: &str) -> Terminal {
    let mut command = package.command("c2");
    command.args(["attach", id]);
    let mut terminal = Terminal::spawn(command, 24, 80).unwrap();
    terminal.wait_for_text("SIZE 24 80").unwrap();
    terminal
}

/// The flags that the tests here start `c2 web` with, unless they name
/// others. They change nothing: no transport is the default.
const FLAGS: [&str; 2] = ["--transport", "none"];

/// The end of the command line that the web monitor of `version` runs
/// with, started with `flags`.
fn web_of(version: &str, flags: &[&str]) -> String {
    format!("/{version}/climon2-web {}", flags.join(" "))
}

/// A web monitor that `c2 web` started with [`FLAGS`] in `package`'s
/// home, on a free port, with its clock standing still at its start until
/// the test moves it.
fn started(package: &Package) -> (WebMonitor, WebClock) {
    started_with(package, &FLAGS, "")
}

/// As [`started`], with `flags`, and with `rest` as the rest of its
/// `config.toml` (see [`config`]).
fn started_with(package: &Package, flags: &[&str], rest: &str) -> (WebMonitor, WebClock) {
    let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
    let mut command = c2(package, &["web"]);
    command.args(flags);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let web =
        WebMonitor::start_on_free_port(&package.isolation, &command, |port| config(port, rest))
            .unwrap_or_else(|refused| panic!("c2 web did not start: {refused:?}"));
    (web, clock)
}

/// Writes `text` as the file `name` of `package`'s home.
fn saves(package: &Package, name: &str, text: &str) {
    fs::write(package.isolation.climon2_home().join(name), text).unwrap();
}

/// Everything in the `web` folder of `package`'s home, by name.
fn web_folder(package: &Package) -> Vec<String> {
    let folder = package.isolation.climon2_home().join("web");
    let entries = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The state file of `package`'s home, once one names the process `pid`.
fn state_of(package: &Package, pid: u32) -> State {
    let file = state_file(&package.isolation.climon2_home());
    give_up::wait_for("the web monitor to serve again", || {
        let state = fs::read_to_string(&file).ok();
        let state = state.and_then(|text| State::parse(&text));
        state.filter(|state| state.pid == pid)
    })
}

/// Installs the second release as the current version, and lets `web`
/// look for it: its clock moves on to `millis`. Then `meanwhile` runs,
/// while or after the web monitor restarts. Returns once the process that
/// ran the web monitor runs the new version's, serving on the port it
/// had: the state file that it wrote anew.
fn upgraded(
    package: &Package,
    web: &WebMonitor,
    clock: &WebClock,
    millis: u64,
    meanwhile: impl FnOnce(),
) -> State {
    let line = command_line(i32::try_from(web.pid()).unwrap());
    assert!(line.ends_with(&web_of(VERSION, &FLAGS)), "{line}");
    // Until the release has run, a write of its executables in this
    // process fails fast (#1594).
    let mut forker = Forker::start();
    install_second_release(package);
    clock.set(millis);
    meanwhile();
    let state = restarted(package, web, &FLAGS);
    forker.stop();
    state
}

/// Returns once the process of `web`, which was started with `flags`, runs
/// the second release's web monitor with the same flags, serving on the
/// port it had: the state file that it wrote anew.
fn restarted(package: &Package, web: &WebMonitor, flags: &[&str]) -> State {
    let pid = web.pid();
    let before = web.state();
    let process = i32::try_from(pid).unwrap();
    give_up::wait_for("the web monitor to restart into the new version", || {
        runs(process, &web_of(SECOND, flags)).then_some(())
    });
    let state = state_of(package, pid);
    assert_eq!(state.port, before.port, "the same port");
    assert_eq!(state.socket, before.socket);
    assert_eq!(web.listeners(), web.addresses(), "and nothing else");
    state
}

/// A request that a web monitor answers whoever asks.
fn page_request(port: u16) -> Vec<u8> {
    format!("GET / HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").into_bytes()
}

/// Holds that a second `c2 web` in `package`'s home is refused, naming
/// the web monitor `web` that runs.
fn second_is_refused(package: &Package, web: &WebMonitor) {
    let second = scripted(package, "c2", &["web"]);
    assert_eq!(second.status.code(), Some(125), "{second:?}");
    let said = String::from_utf8_lossy(&second.stderr);
    let named = format!(
        "a web monitor is already running in this climon2 home (process {}, port {})",
        web.pid(),
        web.port()
    );
    assert!(said.contains(&named), "{said}");
}

/// What the web monitor's logs hold of the restart: one record of it,
/// which names the new version, and two starts.
fn logged_one_restart(package: &Package) {
    let log = logged(package, "web-");
    let restarts: Vec<_> = log
        .lines()
        .filter(|line| line.contains("web monitor restarting for an upgrade"))
        .collect();
    assert_eq!(restarts.len(), 1, "{log}");
    assert!(restarts[0].ends_with(&format!("into={SECOND}")), "{log}");
    assert_eq!(log.matches("web monitor started").count(), 2, "{log}");
}

/// What `web` printed, once `signal` stopped it: each line without its
/// date and time.
fn printed(web: WebMonitor) -> Vec<String> {
    let ended = web.stop(Signal::SIGTERM);
    assert_eq!(ended.status.code(), Some(143), "{ended:?}");
    assert_eq!(String::from_utf8_lossy(&ended.stderr), "");
    lines(&ended.stdout)
}

fn ends(package: &Package) {
    finish(package);
    sessions_until(package, <[String]>::is_empty);
    package.assert_clean();
}

/// WLIFE-03 (PS9, PS13, Y9, L24), with web views that show sessions. A
/// new version is installed: the web monitor's process runs the new
/// version's web monitor with its original arguments, on the port it had,
/// which never closed: a connection made meanwhile is answered, and a
/// second `c2 web` is refused all along. Every web view is closed with
/// 4001. Every session was yielded at once, though a web view that leaves
/// otherwise keeps its session for a while. A page that comes back by
/// itself has its session again, without a request, because nobody
/// controlled it since; so has a page that its user reloads. A session
/// that a terminal controlled meanwhile is not retaken. An ordinary
/// session runs on as a kept one does. The browsers are
/// paired as they were, and what the web monitor remembered of control is
/// in no file.
#[test]
fn wlife_03_a_new_version_restarts_the_web_monitor_in_place_under_its_web_views() {
    if archive() {
        return;
    }
    // An installation of its own: no other test sees the new version.
    let package = Package::private();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    // An ordinary session would end with a client that went without
    // leaving it.
    let gamma = ordinary(&package, "Gamma");
    let (web, clock) = started(&package);
    let phone = pair(&package, &web, "Phone");
    let laptop = pair(&package, &web, "Laptop");
    let tablet = pair(&package, &web, "Tablet");
    let mut first = showing(&phone, FIRST, &alpha);
    let mut other = showing(&laptop, OTHER, &beta);
    let mut third = showing(&tablet, FIRST, &gamma);
    first.types(1, "a");
    gets(&package, "Alpha", "a");
    let mut idle = Page::open(&phone, 90, 20);
    idle.caught_up();
    let paired = pairings(&package);
    let kept = web_folder(&package);
    let address = web.addresses()[0];

    let mut meanwhile = None;
    let state = upgraded(&package, &web, &clock, LOOK, || {
        for page in [&mut first, &mut other, &mut third, &mut idle] {
            assert_eq!(closed(page), RESTARTING);
        }
        // The port is open at every moment: whichever web monitor has it.
        let mut stream = TcpStream::connect(address).expect("the port never closes");
        stream.write_all(&page_request(address.port())).unwrap();
        meanwhile = Some(stream);
        second_is_refused(&package, &web);
    });
    assert!(state.since >= web.state().since, "it started anew");
    second_is_refused(&package, &web);
    assert_eq!(web_folder(&package), kept, "nothing more is kept");
    assert_eq!(pairings(&package), paired);
    for id in [&alpha, &beta, &gamma] {
        held_as(&package, id, (0, false));
    }
    let answer = Answer::parse(&ask(address, &page_request(address.port())));
    let answer = answer.expect("an answer").status;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");

    // A terminal controls Beta, and leaves it, before its page is back.
    let mut terminal = attach(&package, &beta);
    terminal.wait_for_input_ready().unwrap();
    terminal.send("t").unwrap();
    gets(&package, "Beta", "t");
    detach(&mut terminal, &beta);
    held_as(&package, &beta, (0, false));

    // Back by itself: Alpha is the page's again, and it types in it.
    let mut first = Page::again(&phone, FIRST, Some(&alpha), SIZE);
    first.shown(1, &alpha, SIZE, AT_SIZE);
    first.acks();
    first.controls();
    first.types(1, "b");
    gets(&package, "Alpha", "ab");
    held_as(&package, &alpha, (1, true));
    // Beta was controlled since: its user takes control.
    let mut other = Page::again(&laptop, OTHER, Some(&beta), SIZE);
    assert_eq!(other.loses(&beta), NOT_CONTROLLED);
    held_as(&package, &beta, (0, false));
    assert_eq!(other.takes(1, &beta), Value::Null);
    other.controls();
    // Reloaded by hand: Gamma is the page's again too.
    let mut third = Page::by_hand(&tablet, SIZE.0, SIZE.1);
    third.shown(1, &gamma, SIZE, AT_SIZE);
    third.acks();
    third.controls();
    third.types(1, "c");
    gets(&package, "Gamma", "c");

    let status = scripted(&package, "c2", &["web", "status"]);
    assert_eq!(status.status.code(), Some(0), "{status:?}");
    logged_one_restart(&package);
    drop(meanwhile);
    let printed = printed(web);
    let restarting = format!("c2 web: restarting into climon2 {SECOND} for an upgrade");
    assert_eq!(
        printed.iter().filter(|line| **line == restarting).count(),
        1,
        "{printed:?}"
    );
    let starts = |line: &&String| line.starts_with("c2 web: listening on ");
    assert_eq!(printed.iter().filter(starts).count(), 2, "{printed:?}");
    ends(&package);
}

/// WLIFE-03 (PS9, PS13), with nobody connected, and with a session that a
/// terminal controls. The web monitor restarts in place just the same,
/// and takes no session by itself: the terminal's session stays the
/// terminal's, and a browser that was paired before signs in and chooses
/// a session, which it then controls. A second new look finds nothing
/// new, and nothing restarts again.
#[test]
fn wlife_03_a_new_version_restarts_the_web_monitor_in_place_with_nobody_connected() {
    if archive() {
        return;
    }
    // An installation of its own: no other test sees the new version.
    let package = Package::private();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let (mut web, clock) = started(&package);
    let phone = pair(&package, &web, "Phone");
    let paired = pairings(&package);
    let mut terminal = attach(&package, &beta);
    held_as(&package, &beta, (1, true));

    upgraded(&package, &web, &clock, LOOK, || {});
    assert_eq!(pairings(&package), paired);
    held_as(&package, &alpha, (0, false));
    held_as(&package, &beta, (1, true));
    assert!(!terminal.screen().contains(VIEWED_ELSEWHERE));

    let mut page = showing(&phone, FIRST, &alpha);
    page.types(1, "a");
    gets(&package, "Alpha", "a");
    web.move_clock(&clock, 3 * LOOK);
    assert!(runs(
        i32::try_from(web.pid()).unwrap(),
        &web_of(SECOND, &FLAGS)
    ));
    page.caught_up();
    assert_eq!(page.selection["control"], "controlling");
    let mut taking = showing(&phone, OTHER, &beta);
    shows(&mut terminal, VIEWED_ELSEWHERE);
    taking.types(1, "b");
    gets(&package, "Beta", "b");

    logged_one_restart(&package);
    let printed = printed(web);
    assert_eq!(
        printed.last().map(String::as_str),
        Some("c2 web: stopped: a termination signal")
    );
    drop(terminal);
    ends(&package);
}

/// The one `setup` that `page` was told: what its web monitor's settings
/// say.
fn setup(page: &Page) -> Value {
    let texts = page.texts.iter();
    let messages = texts.map(|text| serde_json::from_str::<Value>(text).unwrap());
    let mut setups = messages.filter(|message| message["type"] == "setup");
    let setup = setups.next().expect("a setup");
    assert_eq!(setups.next(), None, "it is told once");
    setup
}

/// `address` as a `Host` header names it.
fn host(address: &str) -> &str {
    address.strip_prefix("https://").unwrap()
}

/// WLIFE-04 (C6, C26). `config.toml` is changed under a web monitor that
/// was started with `--transport none`, and then a new version is
/// installed. The restarted web monitor has the new settings, with its
/// flag still over them: the file names a transport that is not installed,
/// which would refuse the start. It has the port it had, though the file
/// names another. A public address that the file lists no longer is no
/// longer served: its web view is closed with 4004 where the others get
/// 4001, a request there is refused, and neither the state file, `c2 web
/// status` nor `c2 web pair` offers it. A damaged `keybindings.toml` holds
/// nothing back. A start by hand uses the new port.
#[test]
fn wlife_04_a_restart_has_the_new_settings_with_the_flags_over_them_and_the_port_it_had() {
    if archive() {
        return;
    }
    const GONE: &str = "https://gone.example";
    const STAYS: &str = "https://stays.example";
    const NEW: &str = "https://new.example";
    // An installation of its own: no other test sees the new version.
    let package = Package::private();
    let before = listing(&[GONE, STAYS].map(str::to_owned));
    let (web, clock) = started_with(&package, &FLAGS, &before);
    let door = web.addresses()[0];
    let [phone, laptop] = [GONE, STAYS].map(|address| {
        let browser = Browser::open_public(door, host(address));
        pair_at(&package, &browser, address, address);
        browser
    });
    let desk = pair(&package, &web, "Desk");
    let paired = pairings(&package);
    let open = |browser| {
        let mut page = Page::open(browser, SIZE.0, SIZE.1);
        page.caught_up();
        page
    };
    let mut pages = [&phone, &laptop, &desk].map(open);
    assert_eq!(setup(&pages[2])["wide_from_px"], 700, "the default");

    let (other, held) = taken_port();
    let after = listing(&[STAYS, NEW].map(str::to_owned));
    let after = format!("{after}\nweb.wide_from_px = 900\nweb.transport = \"mytunnel\"");
    saves(&package, "config.toml", &config(other, &after));
    saves(&package, "keybindings.toml", "[bindings");
    let state = upgraded(&package, &web, &clock, LOOK, || {
        let codes = pages.each_mut().map(closed);
        assert_eq!(codes, [4004, RESTARTING, RESTARTING]);
    });
    assert_eq!(state.addresses, [STAYS, NEW]);
    assert_ne!(state.port, other);
    let gone = phone.opened().expect_err("it is not served");
    let gone = String::from_utf8(gone).unwrap();
    assert!(gone.starts_with("HTTP/1.1 421 "), "{gone}");
    for browser in [&laptop, &desk] {
        assert_eq!(setup(&open(browser))["wide_from_px"], 900);
    }
    assert_eq!(pairings(&package), paired, "who is paired stays");
    let status = scripted(&package, "c2", &["web", "status"]);
    assert_eq!(status.status.code(), Some(0), "{status:?}");
    let said = String::from_utf8(status.stdout).unwrap();
    assert!(said.contains(NEW) && !said.contains(GONE), "{said}");
    let refused = scripted(&package, "c2", &["web", "pair", "--address", GONE]);
    assert_ne!(refused.status.code(), Some(0), "{refused:?}");

    let printed = printed(web);
    let waited = |line: &&String| line.contains("not restarting");
    assert_eq!(printed.iter().filter(waited).count(), 0, "{printed:?}");
    // Any program may take the port once it is let go, so the file names one
    // after another until a start has it.
    drop(held);
    let command = c2(&package, &["web", FLAGS[0], FLAGS[1]]);
    let named = Cell::new(other);
    let web = WebMonitor::start_on_free_port(&package.isolation, &command, |port| {
        named.set(port);
        config(port, &after)
    })
    .unwrap_or_else(|refused| panic!("c2 web did not start by hand: {refused:?}"));
    assert_eq!(web.port(), named.get(), "a start by hand uses the new port");
    assert_eq!(web.stop(Signal::SIGTERM).status.code(), Some(143));
    ends(&package);
}

/// WLIFE-05 (C27), with an address given by a flag. A new version is
/// installed while `config.toml` holds a setting out of its range. The web
/// monitor goes on as it was: its web view keeps its session and types in
/// it, and a browser signs in. It prints what is wrong once, however often
/// it looks again, and prints again when something else is wrong: here an
/// edit that is not finished. Once the file is valid it restarts, with the
/// settings of the corrected file and its flag still over them.
#[test]
fn wlife_05_an_invalid_file_holds_the_restart_back_until_it_is_valid() {
    if archive() {
        return;
    }
    const FLAGGED: &str = "https://flag.example";
    let flags = ["--address", FLAGGED];
    // An installation of its own: no other test sees the new version.
    let package = Package::private();
    let alpha = watched(&package, "Alpha");
    let (mut web, clock) = started_with(&package, &flags, "");
    let phone = pair(&package, &web, "Phone");
    let mut page = showing(&phone, FIRST, &alpha);
    let process = i32::try_from(web.pid()).unwrap();

    let port = web.port();
    let invalid = "config.toml is invalid: web.pairing_days must be an integer from 1 to 365";
    saves(
        &package,
        "config.toml",
        &config(port, "web.pairing_days = 0"),
    );
    let mut forker = Forker::start();
    install_second_release(&package);
    let refusals = |package: &Package| {
        let log = logged(package, "web-");
        let said = log.lines().filter(|line| line.contains("not restarting"));
        said.map(str::to_owned).collect::<Vec<_>>()
    };
    let refused = |count: usize| {
        give_up::wait_for("the refusal to be recorded", || {
            (refusals(&package).len() == count).then_some(())
        });
    };
    web.move_clock(&clock, LOOK);
    refused(1);
    assert!(
        refusals(&package)[0].contains(invalid),
        "{:?}",
        refusals(&package)
    );
    for look in 2..5 {
        web.move_clock(&clock, look * LOOK);
        page.caught_up();
    }
    page.types(1, "a");
    gets(&package, "Alpha", "a");
    assert!(runs(process, &web_of(VERSION, &flags)));
    Page::open(&phone, 90, 20).caught_up();
    assert_eq!(refusals(&package).len(), 1, "said once");

    saves(&package, "config.toml", "web.port = ");
    web.move_clock(&clock, 5 * LOOK);
    refused(2);
    page.caught_up();
    assert!(runs(process, &web_of(VERSION, &flags)));

    let corrected = "web.wide_from_px = 900\nweb.addresses = [\"https://file.example\"]";
    saves(&package, "config.toml", &config(port, corrected));
    clock.set(6 * LOOK);
    assert_eq!(closed(&mut page), RESTARTING);
    let state = restarted(&package, &web, &flags);
    forker.stop();
    assert_eq!(state.addresses, [FLAGGED], "the flag is over the file");
    let mut page = Page::again(&phone, FIRST, Some(&alpha), SIZE);
    page.shown(1, &alpha, SIZE, AT_SIZE);
    assert_eq!(setup(&page)["wide_from_px"], 900);

    logged_one_restart(&package);
    let printed = printed(web);
    let said: Vec<_> = printed
        .iter()
        .filter(|line| line.contains("not restarting"))
        .collect();
    assert_eq!(said.len(), 2, "{printed:?}");
    for (line, why) in said.iter().zip([invalid, "config.toml is malformed: "]) {
        assert!(line.contains(SECOND) && line.contains(why), "{line}");
    }
    ends(&package);
}
