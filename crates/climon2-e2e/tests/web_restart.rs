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
//! On Windows the new web monitor is another process, which the old one
//! starts and waits for (#1438). What is the same on every platform is
//! written once; what Windows alone has to show, which process holds what
//! and how each of them ends, is in the tests named `wlife_03_w`. Those move
//! no clock but for the look at a new version, so they run against a release
//! archive too, whose web monitor looks by itself.
//!
//! What the page does with the close, and that it reloads, is the Page
//! layer's.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_fixtures::second_release::VERSION as SECOND;
use climon2_test_term::{
    Terminal,
    browser_pairing::Browser,
    give_up,
    web::{Answer, WebMonitor, ask, lines, taken_port},
};
use serde_json::Value;
use std::{cell::Cell, fs, io::Write, net::TcpStream};
use support::{
    Package, detach,
    forker::Forker,
    library::{VERSION, archive, install_second_release},
    pair::runs,
    remote::{VIEWED_ELSEWHERE, finish, logged, ordinary, sessions_until, shows, watched},
    restart::{FLAGS, LOOK, restarted, started, started_with, upgraded, web_of},
    scripted,
    view::{Page, closed, gets},
    web::{c2, config, listing, pair, pair_at, pairings},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The close code of a web monitor that restarts for an upgrade.
const RESTARTING: u16 = 4001;

/// What the take control screen says of a session that nobody took while
/// the web view had it.
const NOT_CONTROLLED: &str = "This session is not controlled here.";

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

/// A request that a web monitor answers whoever asks.
fn page_request(port: u16) -> Vec<u8> {
    format!("GET / HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").into_bytes()
}

/// Holds that a second `c2 web` in `package`'s home is refused, naming the
/// port of the web monitor `web` that runs: the process that it names.
fn second_is_refused(package: &Package, web: &WebMonitor) -> u32 {
    let second = scripted(package, "c2", &["web"]);
    assert_eq!(second.status.code(), Some(125), "{second:?}");
    let said = String::from_utf8_lossy(&second.stderr);
    let before = "a web monitor is already running in this climon2 home (process ";
    let named = said.split_once(before).map(|(_, named)| named);
    let named = named.and_then(|named| named.split_once(&format!(", port {})", web.port())));
    let (pid, _) = named.unwrap_or_else(|| panic!("{said}"));
    pid.parse().expect("a process ID")
}

/// Holds that `c2 web status` names the process of `web` as the one that
/// serves.
fn status_names(package: &Package, web: &WebMonitor) {
    let status = scripted(package, "c2", &["web", "status", "--json"]);
    assert_eq!(status.status.code(), Some(0), "{status:?}");
    let status: Value = serde_json::from_slice(&status.stdout).expect("JSON");
    assert_eq!(status["pid"], web.pid(), "{status}");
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

/// What `web` printed, once it was stopped: each line without its
/// date and time. The process that the test started ends with the status of
/// the stop, whichever process served.
fn printed(web: WebMonitor) -> Vec<String> {
    let ended = web.stopped();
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
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
        return;
    }
    // An installation of its own: no other test sees the new version.
    let package = Package::private();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    // An ordinary session would end with a client that went without
    // leaving it.
    let gamma = ordinary(&package, "Gamma");
    let (mut web, clock) = started(&package);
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
    let mut named = 0;
    let before = upgraded(&package, &mut web, &clock, LOOK, |web| {
        for page in [&mut first, &mut other, &mut third, &mut idle] {
            assert_eq!(closed(page), RESTARTING);
        }
        // The port is open at every moment: whichever web monitor has it.
        let mut stream = TcpStream::connect(address).expect("the port never closes");
        stream.write_all(&page_request(address.port())).unwrap();
        meanwhile = Some(stream);
        named = second_is_refused(&package, web);
    });
    // Whichever of the two held the home then.
    assert!([before.pid, web.pid()].contains(&named), "{named}");
    assert_eq!(second_is_refused(&package, &web), web.pid());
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

    status_names(&package, &web);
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
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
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

    upgraded(&package, &mut web, &clock, LOOK, |_| {});
    status_names(&package, &web);
    assert_eq!(pairings(&package), paired);
    held_as(&package, &alpha, (0, false));
    held_as(&package, &beta, (1, true));
    assert!(!terminal.screen().contains(VIEWED_ELSEWHERE));

    let mut page = showing(&phone, FIRST, &alpha);
    page.types(1, "a");
    gets(&package, "Alpha", "a");
    web.move_clock(&clock, 3 * LOOK);
    assert!(runs(web.pid().cast_signed(), &web_of(SECOND, &FLAGS)));
    page.caught_up();
    assert_eq!(page.selection["control"], "controlling");
    let mut taking = showing(&phone, OTHER, &beta);
    shows(&mut terminal, VIEWED_ELSEWHERE);
    taking.types(1, "b");
    gets(&package, "Beta", "b");

    logged_one_restart(&package);
    let printed = printed(web);
    assert_eq!(printed.last().map(String::as_str), Some(STOPPED));
    drop(terminal);
    ends(&package);
}

/// What a stopped web monitor prints last.
const STOPPED: &str = if cfg!(windows) {
    "c2 web: stopped: Ctrl+C"
} else {
    "c2 web: stopped: a termination signal"
};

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
    let (mut web, clock) = started_with(&package, &FLAGS, &before);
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
    upgraded(&package, &mut web, &clock, LOOK, |_| {
        let codes = pages.each_mut().map(closed);
        assert_eq!(codes, [4004, RESTARTING, RESTARTING]);
    });
    assert_eq!(web.state().addresses, [STAYS, NEW]);
    assert_ne!(web.port(), other);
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
    web.stopped();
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
    // cargo's job lets no session daemon out of it.
    #[cfg(windows)]
    if climon2_test_term::rerun_outside() {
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
    let process = web.pid().cast_signed();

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
    restarted(&mut web, SECOND, &flags);
    forker.stop();
    assert_eq!(
        web.state().addresses,
        [FLAGGED],
        "the flag is over the file"
    );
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

/// What only Windows has to show of a restart: the old web monitor's process,
/// and those that wait for it, run on beside the new one.
#[cfg(windows)]
mod windows {
    use super::{support::library::install_as, *};
    use climon2_platform::home_lock;
    use climon2_test_term::{
        Terminal,
        held::{self, Object, Observed},
        web::{Signal, State, WebClock, state_file},
    };
    use std::os::windows::io::OwnedHandle;

    /// A version for a second restart: the second release under another name.
    const THIRD: &str = "0.0.98";

    /// The programs that wait after `restarts` restarts, from the web monitor
    /// that serves up to the launcher that the test started: each web monitor
    /// is started by a CLI, and that by a launcher.
    fn programs(restarts: usize) -> Vec<&'static str> {
        ["climon2-web.exe", "climon2-cli.exe", "c2.exe"].repeat(restarts + 1)
    }

    /// The processes from the web monitor `serving` up to `root`, which are
    /// what [`programs`] says after `restarts` restarts.
    fn chain(serving: u32, root: u32, restarts: usize) -> Vec<Observed> {
        let chain = Observed::up_to(serving, root);
        let names: Vec<_> = chain.iter().map(|one| one.program.as_str()).collect();
        assert_eq!(names, programs(restarts));
        chain
    }

    /// Holds that every process of `chain` ends, each with `status`.
    fn all_end_with(chain: &[Observed], status: u32) {
        let ends: Vec<_> = chain.iter().map(Observed::status).collect();
        assert_eq!(ends, vec![status; chain.len()]);
    }

    /// Whether a web monitor could start in `package`'s home: its lock is
    /// free.
    fn free(package: &Package) -> bool {
        let lock = package
            .isolation
            .climon2_home()
            .join("web")
            .join("web.lock");
        matches!(home_lock::take(&lock), Ok(home_lock::Taken::Held(_)))
    }

    /// A web monitor that restarted twice, and the processes from the one
    /// that serves up to the launcher.
    fn restarted_twice(package: &Package) -> (WebMonitor, Vec<Observed>) {
        let (mut web, clock) = started(package);
        upgraded(package, &mut web, &clock, LOOK, |_| {});
        install_as(package, THIRD);
        clock.set(2 * LOOK);
        restarted(&mut web, THIRD, &FLAGS);
        let chain = chain(web.pid(), web.root(), 2);
        (web, chain)
    }

    /// WLIFE-03-W: what the new web monitor's process holds of the old one's
    /// is its two listeners, its home's lock and the standard handles, and no
    /// other file, socket or pipe. The processes that wait hold none of the
    /// listeners and not the lock.
    #[test]
    fn wlife_03_w_the_new_process_holds_the_listeners_and_the_lock_and_nothing_else() {
        let package = Package::private();
        let (mut web, clock) = started(&package);
        // Copies of all that the old web monitor holds, which stay on the
        // same files, sockets and pipes.
        let old = held::files(web.pid());
        upgraded(&package, &mut web, &clock, LOOK, |_| {});

        let from_old = |one: &OwnedHandle| old.iter().any(|other| held::same(one, other));
        let shared: Vec<_> = held::files(web.pid())
            .into_iter()
            .filter(from_old)
            .collect();
        assert!(old.len() > shared.len(), "the old one held more");
        let named = |one: &OwnedHandle| match held::object(one) {
            Object::File(path) => path.file_name().unwrap().to_string_lossy().into_owned(),
            Object::Listener(address) => address.to_string(),
            Object::Pipe => "a pipe".to_owned(),
            Object::Console => "the console".to_owned(),
            Object::Device(name) => name,
        };
        // Several handles may be on one of them, as when a program between
        // the two gave its standard handles on.
        let mut distinct: Vec<&OwnedHandle> = Vec::new();
        for one in &shared {
            if !distinct.iter().any(|other| held::same(one, other)) {
                distinct.push(one);
            }
        }
        let mut names: Vec<_> = distinct.into_iter().map(named).collect();
        names.sort();
        // The harness gives `c2 web` the device NUL to read, and a pipe each
        // for what it prints and for its errors. Windows gives every program
        // that starts in a console a handle on it.
        let mut expected: Vec<_> = web.addresses().iter().map(ToString::to_string).collect();
        expected.extend(
            [
                r"\Device\Null",
                "a pipe",
                "a pipe",
                "the console",
                "web.lock",
            ]
            .map(str::to_owned),
        );
        expected.sort();
        assert_eq!(names, expected);

        for waits in &chain(web.pid(), web.root(), 1)[1..] {
            let held = held::files(waits.pid);
            for one in &shared {
                let what = held::object(one);
                let holds = held.iter().any(|other| held::same(one, other));
                let handed = matches!(what, Object::File(_) | Object::Listener(_));
                assert!(!(handed && holds), "{waits:?} holds {what:?}");
            }
        }
        drop((old, shared));
        web.stopped();
        assert!(free(&package));
        package.isolation.assert_clean();
    }

    /// WLIFE-03-W with WLIFE-02-W: after two restarts, Ctrl+C and Ctrl+Break
    /// in the console stop the web monitor that serves with 130, and every
    /// process that waits ends with it and with its status.
    #[test]
    fn wlife_03_w_ctrl_c_and_ctrl_break_end_every_process_with_130_after_two_restarts() {
        for signal in [Signal::CtrlC, Signal::CtrlBreak] {
            let package = Package::private();
            let (web, chain) = restarted_twice(&package);
            let ended = web.stop(signal);
            assert_eq!(ended.status.code(), Some(130), "{signal:?}: {ended:?}");
            assert_eq!(lines(&ended.stdout).last().unwrap(), STOPPED);
            all_end_with(&chain, 130);
            assert!(free(&package));
            package.isolation.assert_clean();
        }
    }

    /// WLIFE-03-W: when the web monitor that serves is ended from outside,
    /// every process that waits ends with it and with its status, and the
    /// home can be served again.
    #[test]
    fn wlife_03_w_a_web_monitor_that_is_ended_takes_every_process_that_waits_with_it() {
        let package = Package::private();
        let (web, chain) = restarted_twice(&package);
        web.kill();
        all_end_with(&chain, 1);
        assert!(free(&package));
        let again = support::web::started(&package, "");
        again.stopped();
        package.isolation.assert_clean();
    }

    /// What the state file of `package`'s home says, once it names a process
    /// other than `old`.
    fn serving(package: &Package, old: Option<u32>) -> State {
        let file = state_file(&package.isolation.climon2_home());
        give_up::wait_for("a web monitor to serve", || {
            let state = State::parse(&fs::read_to_string(&file).ok()?)?;
            (Some(state.pid) != old).then_some(state)
        })
    }

    /// `c2 web` in a console of its own, and what its state file says. The
    /// port was free a moment before, so any program can take it first:
    /// another is then tried.
    fn in_a_console(package: &Package, clock: &WebClock) -> (Terminal, State) {
        for _ in 0..10 {
            let (port, held) = taken_port();
            drop(held);
            saves(package, "config.toml", &config(port, ""));
            let mut command = c2(package, &["web"]);
            if !archive() {
                command.env("CLIMON2_WEB_CLOCK", clock.file());
            }
            let mut terminal = package.isolation.terminal(command, 30, 120);
            let serves = support::found(&mut terminal, |screen| {
                let taken = screen.contains("cannot listen on");
                (taken || screen.contains("Press Ctrl+C to stop.")).then_some(!taken)
            });
            if serves.expect("c2 web serves or says why not") {
                return (terminal, serving(package, None));
            }
        }
        panic!("another program took the port that was free, ten times over");
    }

    /// WLIFE-03-W with WLIFE-02-W: closing the console of a web monitor that
    /// restarted stops the one that serves with 129, and every process that
    /// waits ends with 129.
    #[test]
    fn wlife_03_w_closing_the_console_ends_every_process_with_129_after_a_restart() {
        let package = Package::private();
        let clock = WebClock::stopped(package.isolation.home().join("web-clock"));
        let (mut terminal, old) = in_a_console(&package, &clock);
        install_second_release(&package);
        clock.set(LOOK);
        let new = serving(&package, Some(old.pid));
        assert_eq!(new.port, old.port);
        let chain = chain(new.pid, terminal.pid(), 1);
        terminal.close();
        all_end_with(&chain, 129);
        assert!(!state_file(&package.isolation.climon2_home()).exists());
        assert!(free(&package));
        drop(terminal);
        package.isolation.assert_clean();
    }
}
