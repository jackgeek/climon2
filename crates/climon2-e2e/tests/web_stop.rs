//! #1414 (spec #1300): stopping the web monitor never costs work, at the
//! Web layer: the packaged web monitor beside real sessions and a terminal
//! that is attached to one, and browser stand-ins, with no browser. The
//! scenario is WLIFE-02 of the web monitor acceptance documents
//! (`docs/for-humans/behaviour/web-monitor/`). Every expectation is written
//! here from that row, from resolutions #238 (items 4, 5 and 7) and #1015
//! (item 24), from the monitor's EXT-01 and EXT-02 and from the web view
//! protocol's close codes, never taken from the code under test.
//!
//! That a web monitor which is killed outright leaves its sessions to the
//! same rules is WSEL-06 (`web_grace.rs`).
//!
//! What a stop bounds in time it bounds on two clocks that these tests
//! hold still: the web monitor's for its web views, and the monitor's
//! shutdown clock for its sessions. A release archive has neither, so the
//! tests that need one do not run against one.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    Terminal,
    browser_pairing::Browser,
    browser_signin::{CLOSE, Heard, Socket},
    give_up,
    hook_clock::StillClock,
    rerun_outside,
    web::{INTERRUPT, STOP, Signal, State, WebClock, WebMonitor, loopback_addresses, state_file},
};
use serde_json::Value;
use std::{fs, net::TcpStream, path::PathBuf};
use support::{
    Package,
    between::Between,
    frozen::Frozen,
    library::archive,
    remote::{VIEWED_ELSEWHERE, finish, kept, ordinary, sessions_until, shows, watched},
    scripted,
    view::{Page, gets, got, says},
    web::{c2, config, pair, pair_at, refusal, terminal, unhurried, unhurried_command},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();
#[cfg(windows)]
climon2_test_term::outside_relay!();
#[cfg(windows)]
climon2_test_term::session_program!(support::programs::run);

/// The close code that says that the web monitor stopped.
const STOPPED: u16 = 4002;

/// How long a stop gives its web views to answer, in milliseconds of the
/// web monitor's clock.
const ANSWER: u64 = 2000;

/// How long the monitor's shutdown may take by default, in milliseconds
/// of its own clock.
const SHUTDOWN: u64 = 10_000;

/// No request to a session's daemon and no Leave is given up while a test
/// has it stopped.
const PATIENT: &str = "[monitor.limits.deadlines]\noperation_ms = 600000\nleave_ms = 600000\n";

const IN_TERMINAL: &str = "SIZE 24 80";

/// What more a web monitor is sent that [`STOP`] has stopped.
#[cfg(unix)]
const FURTHER: [Signal; 2] = [Signal::SIGINT, Signal::SIGHUP];
#[cfg(windows)]
const FURTHER: [Signal; 2] = [Signal::CtrlBreak, Signal::CtrlC];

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

/// The next close code `view` is sent, after whatever was sent before it.
/// Nothing is answered.
fn code(view: &mut Socket) -> u16 {
    loop {
        let Heard::Frame(frame) = view.hear() else {
            panic!("the connection ended with no close");
        };
        if frame.kind == CLOSE {
            return frame.close_code().expect("a code and no reason");
        }
    }
}

/// `view` is closed with [`STOPPED`], and answers that as a browser does.
/// Nothing follows the close.
fn closed(view: &mut Socket) {
    assert_eq!(code(view), STOPPED);
    let _ = view.send(CLOSE, &STOPPED.to_be_bytes());
    assert_eq!(view.hear(), Heard::Ended);
}

/// A page of `browser` that chose `session`, drew it and controls it.
fn controls(browser: &Browser, session: &str) -> Page {
    let mut page = Page::open(browser, 120, 40);
    page.until("the session", |page| page.titles.contains_key(session));
    assert_eq!(page.selects(1, session), Value::Null);
    page.shown(1, session, (120, 40), "SIZE 40 120");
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
    terminal.wait_for_text(IN_TERMINAL).unwrap();
    terminal
}

/// The session that `terminal` is attached to is that terminal's again,
/// which types `+` in it. `title` had `typed` until then.
fn takes_over(package: &Package, terminal: &mut Terminal, title: &str, typed: &str) {
    give_up::wait_for("the terminal to control its session", || {
        let screen = terminal.screen();
        (screen.contains(IN_TERMINAL) && !screen.contains(VIEWED_ELSEWHERE)).then_some(())
    });
    terminal.wait_for_input_ready().unwrap();
    terminal.send("+").unwrap();
    gets(package, title, &format!("{typed}+"));
}

/// What a stopped web monitor leaves behind for the next one and for the
/// commands: no state file, no command socket and a free port.
fn left_nothing(package: &Package, state: &State) {
    assert!(!state_file(&package.isolation.climon2_home()).exists());
    assert!(!state.socket.exists());
    for address in loopback_addresses(state.port) {
        assert!(TcpStream::connect(address).is_err(), "{address}");
    }
}

/// The sessions that a web monitor controls when it is stopped, and the
/// web views connected to it.
struct Controlled {
    browser: Browser,
    kept: String,
    plain: String,
    shared: String,
    pages: Vec<Page>,
    /// A web view that shows no session.
    idle: Page,
    /// A connection that signed in and said nothing more.
    signed_in: Socket,
    /// The terminal that is attached to the shared session, which a web
    /// view took from it.
    attached: Terminal,
}

impl Controlled {
    /// With `browser` paired with a web monitor of `package`'s home: a web
    /// view that controls a kept session, one that controls an ordinary
    /// session, and one that took a kept session from a terminal.
    fn by(package: &Package, browser: Browser) -> Self {
        let kept = watched(package, "Kept");
        let plain = ordinary(package, "Plain");
        let shared = watched(package, "Shared");
        let mut attached = attach(package, &shared);
        let pages = [&kept, &plain, &shared].map(|id| controls(&browser, id));
        shows(&mut attached, VIEWED_ELSEWHERE);
        let mut idle = Page::open(&browser, 90, 20);
        idle.caught_up();
        let signed_in = browser.sign_in();
        Self {
            kept,
            plain,
            shared,
            pages: pages.into(),
            idle,
            signed_in,
            attached,
            browser,
        }
    }

    /// The user of each web view types, the web monitor took it, and
    /// `stop` stops the web monitor at once. Every web view is closed
    /// with 4002.
    fn typing_until(&mut self, stop: impl FnOnce()) {
        for page in &mut self.pages {
            page.types(1, "typed");
            page.caught_up();
        }
        stop();
        for page in &mut self.pages {
            closed(&mut page.view);
        }
        closed(&mut self.idle.view);
        closed(&mut self.signed_in);
    }

    /// The web monitor has ended. What was typed reached each session.
    /// The kept and the ordinary session run on with nobody attached, and
    /// the shared one is the terminal's again, which types in it.
    fn left(mut self, package: &Package) {
        for title in ["Kept", "Plain", "Shared"] {
            gets(package, title, "typed");
        }
        held_as(package, &self.kept, (0, false));
        held_as(package, &self.plain, (0, false));
        held_as(package, &self.shared, (1, true));
        takes_over(package, &mut self.attached, "Shared", "typed");
        support::detach(&mut self.attached, &self.shared);
        // They are there for the next web monitor.
        let web = unhurried(package, "");
        let browser = pair(package, &web, "Laptop");
        for (id, title) in [(&self.kept, "Kept"), (&self.plain, "Plain")] {
            let mut page = controls(&browser, id);
            page.types(1, "+");
            gets(package, title, "typed+");
        }
        web.stopped();
        drop(self.browser);
        finish(package);
        sessions_until(package, <[String]>::is_empty);
        package.assert_clean();
    }
}

/// WLIFE-02 (PS4, PS7, L24), by `signal`, whose exit status is `status`,
/// while the web monitor controls kept and ordinary sessions with web
/// views connected.
fn stopped_by(signal: Signal, status: i32) {
    let package = Package::new();
    let web = unhurried(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut controlled = Controlled::by(&package, browser);
    let state = web.state().clone();
    let log = web.log_file();
    controlled.typing_until(|| web.signal(signal));
    let ended = web.ended();
    assert_eq!(ended.status.code(), Some(status), "{ended:?}");
    assert_eq!(String::from_utf8_lossy(&ended.stderr), "");
    let log = fs::read_to_string(log).unwrap();
    for text in ["typed", "SIZE 40 120"] {
        assert!(!log.contains(text), "{text}: {log}");
    }
    left_nothing(&package, &state);
    let list = scripted(&package, "c2", &["web", "list"]);
    assert_eq!(list.status.code(), Some(0), "{list:?}");
    let mut pairing = terminal(&package, &["web", "pair"]);
    pairing
        .wait_for_text("no web monitor is running; start one with c2 web")
        .unwrap();
    assert_eq!(pairing.wait_exit().unwrap(), 125);
    controlled.left(&package);
}

#[test]
fn wlife_02_an_interrupt_leaves_every_session_and_closes_every_web_view_with_4002() {
    if rerun_outside() {
        return;
    }
    stopped_by(INTERRUPT, 130);
}

/// Ctrl+Break, which only a Windows console has (WLIFE-02-W). Nothing there
/// is a termination, and no stop gives 143.
#[cfg(windows)]
#[test]
fn wlife_02_w_ctrl_break_leaves_every_session_and_closes_every_web_view_with_4002() {
    if rerun_outside() {
        return;
    }
    stopped_by(Signal::CtrlBreak, 130);
}

#[cfg(unix)]
#[test]
fn wlife_02_a_termination_leaves_every_session_and_closes_every_web_view_with_4002() {
    if rerun_outside() {
        return;
    }
    stopped_by(STOP.0, STOP.1);
}

#[cfg(unix)]
#[test]
fn wlife_02_a_hang_up_leaves_every_session_and_closes_every_web_view_with_4002() {
    if rerun_outside() {
        return;
    }
    stopped_by(Signal::SIGHUP, 129);
}

/// WLIFE-02 (PS4, PS7, L24), by Ctrl+C in the terminal that `c2 web` runs
/// in: the same, with status 130.
#[test]
fn wlife_02_ctrl_c_leaves_every_session_and_closes_every_web_view_with_4002() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let (mut web, state, mut controlled) = in_a_terminal(&package);
    controlled.typing_until(|| web.send("\x03").unwrap());
    assert_eq!(web.wait_exit().unwrap(), 130);
    left_nothing(&package, &state);
    controlled.left(&package);
}

/// `c2 web` in a terminal of its own, what its state file says, and the
/// sessions that it controls.
fn in_a_terminal(package: &Package) -> (Terminal, State, Controlled) {
    let home = package.isolation.climon2_home();
    let (port, taken) = climon2_test_term::web::taken_port();
    fs::write(home.join("config.toml"), config(port, "")).unwrap();
    drop(taken);
    let mut web = Terminal::spawn(unhurried_command(package, &["web"]), 24, 120).unwrap();
    web.wait_for_text("Press Ctrl+C to stop.").unwrap();
    let state = State::parse(&fs::read_to_string(state_file(&home)).unwrap()).unwrap();
    let browser = Browser::open(loopback_addresses(port)[0]);
    let used = browser.origin();
    pair_at(package, &browser, "Phone", &used);
    let controlled = Controlled::by(package, browser);
    (web, state, controlled)
}

/// WLIFE-02-W (PS4, PS7, L24, WN): the console that `c2 web` runs in is
/// closed. Windows ends each of its processes 5 seconds after it was told,
/// and before that every web view is closed with 4002, every session is left
/// and the web monitor ends itself, with 129. The terminal that would show
/// the status is gone, so it is read from the log. A sign-out and a shutdown
/// reach the web monitor as this does, and no test can make them.
#[cfg(windows)]
#[test]
fn wlife_02_w_a_closed_console_leaves_every_session_and_closes_every_web_view_with_4002() {
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let (mut web, state, mut controlled) = in_a_terminal(&package);
    controlled.typing_until(|| web.close());
    give_up::wait_for("the web monitor to stop with 129", || {
        let log = support::remote::logged(&package, "web-");
        log.contains("web monitor stopped status=129 ")
            .then_some(())
    });
    left_nothing(&package, &state);
    controlled.left(&package);
}

/// The web monitor's clock and the clock its sessions' shutdown runs on,
/// which both stand still until the test moves them.
struct Clocks {
    web: WebClock,
    shutdown: StillClock,
    /// While it holds a session's ID, the web monitor does not learn that
    /// its client of that session is gone, which is the last it waits for.
    late: PathBuf,
}

impl Clocks {
    /// A web monitor of `package`'s home whose clocks stand still, with
    /// `settings` in its configuration.
    fn still(package: &Package, settings: &str) -> (WebMonitor, Self) {
        let home = package.isolation.home();
        let clocks = Self {
            web: WebClock::stopped(home.join("web-clock")),
            shutdown: StillClock::stopped(home.join("shutdown-clock")),
            late: home.join("late"),
        };
        let mut command = c2(package, &["web"]);
        command.env("CLIMON2_WEB_CLOCK", clocks.web.file());
        command.env("CLIMON2_MONITOR_SHUTDOWN_CLOCK", clocks.shutdown.file());
        let late = format!("hold-done:{}", clocks.late.display());
        command.env("CLIMON2_MONITOR_FAULT", late);
        let web = WebMonitor::start_on_free_port(&package.isolation, &command, |port| {
            config(port, settings)
        });
        (web.unwrap(), clocks)
    }
}

/// WLIFE-02 (PS4, L24), on the test's clock: no browser holds up a stop.
/// Web views that never answer their close, one of them with much of its
/// session unread, keep the web monitor for 2 seconds of its clock and no
/// longer. Its sessions are left meanwhile, and each web view finds 4002
/// behind what it did not read. A second and a third signal change
/// nothing: not the bound, and not the status, which is the first's.
#[test]
fn wlife_02_a_web_view_that_never_answers_holds_up_no_session_and_the_stop_for_2_seconds() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let (mut web, clocks) = Clocks::still(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut silent = controls(&browser, &alpha);
    let mut unread = controls(&browser, &beta);
    let filling = "0123456789".repeat(10_000);
    climon2_test_term::blanket::web::session_text("0123456789012345");
    says(&package, "Beta", &filling);
    // It took what Beta wrote: its first bytes are read, and no more.
    unread.until("what Beta writes", |page| page.shows("0123456789012345"));

    web.signal(STOP.0);
    held_as(&package, &alpha, (0, false));
    held_as(&package, &beta, (0, false));
    web.move_clock(&clocks.web, ANSWER - 2);
    for further in FURTHER {
        web.signal(further);
    }
    web.move_clock(&clocks.web, ANSWER - 1);
    assert!(web.runs());
    assert_eq!(code(&mut silent.view), STOPPED);
    clocks.web.set(ANSWER);
    assert_eq!(web.ended().status.code(), Some(STOP.1));
    assert_eq!(code(&mut unread.view), STOPPED);
    assert_eq!(silent.view.hear(), Heard::Ended);
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WLIFE-02 (PS7), on the test's clock: the web view that holds a session
/// lost its connection, and the web monitor is stopped in the 15 seconds
/// for which it keeps the session for it. The session is left by the
/// monitor's rules all the same: the terminal attached to it controls it
/// at once, though a web view that is still connected had held it before
/// and has it selected.
#[test]
fn wlife_02_a_session_kept_for_a_lost_web_view_is_left_as_any_other() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let mut attached = attach(&package, &alpha);
    let (web, _clocks) = Clocks::still(&package, "");
    let browser = pair(&package, &web, "Phone");
    let mut before = controls(&browser, &alpha);
    let mut holder = controls(&browser, &alpha);
    assert_eq!(before.loses(&alpha), VIEWED_ELSEWHERE);
    holder.types(1, "typed");
    gets(&package, "Alpha", "typed");
    drop(holder);
    give_up::wait_for("the web monitor to find the connection lost", || {
        let listed = scripted(&package, "c2", &["web", "list", "-j"]);
        let list: Value = serde_json::from_slice(&listed.stdout).unwrap();
        (list["browsers"][0]["views"] == 1).then_some(())
    });
    assert_eq!(held(&package, &alpha), (2, true));
    web.signal(STOP.0);
    closed(&mut before.view);
    assert_eq!(web.ended().status.code(), Some(STOP.1));
    takes_over(&package, &mut attached, "Alpha", "typed");
    assert_eq!(held(&package, &alpha), (1, true));
    support::detach(&mut attached, &alpha);
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WLIFE-02 (PS7), a paste under way: a paste that the web monitor took
/// whole goes to its session in parts, and its session's daemon takes none
/// when the web monitor is stopped. Its web view is closed at once, and
/// the web monitor goes on to hand over every part. The keys of another
/// session, whose daemon answers later still, arrive too.
///
/// No session is left before every input has its answer, so while the
/// second daemon is held the paste has all the time that its command needs
/// to read it. Without that a session daemon drops what the command has
/// not read when the web monitor leaves (`request-input.md`).
#[test]
fn wlife_02_a_paste_that_was_taken_is_handed_over_whole_after_the_stop() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let (mut web, _clocks) = Clocks::still(&package, PATIENT);
    let browser = pair(&package, &web, "Phone");
    let mut page = controls(&browser, &alpha);
    let mut typing = controls(&browser, &beta);
    says(&package, "Alpha", "\u{1b}[?2004hbracketed");
    page.until("the mode", |page| page.shows("bracketed"));
    let [pasted, typed] = [&alpha, &beta].map(|id| Frozen::daemon(&package, id));
    let text = "pasted-whole-".repeat(20_000);
    page.begins_paste(2, &alpha, 1);
    let parts: Vec<_> = (0..text.len()).step_by(52_000).collect();
    let (last, before) = parts.split_last().unwrap();
    for (number, at) in (0..).zip(before) {
        page.sends_part(2, number, &text[*at..at + 52_000]);
    }
    assert_eq!(
        page.ends_paste(2, before.len() as u64, &text[*last..]),
        Value::Null
    );
    typing.types(1, "typed");
    typing.caught_up();
    web.signal(STOP.0);
    closed(&mut page.view);
    closed(&mut typing.view);
    drop(pasted);
    gets(&package, "Alpha", &format!("\u{1b}[200~{text}\u{1b}[201~"));
    assert!(web.runs());
    assert_eq!(got(&package, "Beta"), "");
    drop(typed);
    assert_eq!(web.ended().status.code(), Some(STOP.1));
    gets(&package, "Beta", "typed");
    held_as(&package, &alpha, (0, false));
    held_as(&package, &beta, (0, false));
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WLIFE-02 (PS5, PS7; EXT-02), a session whose daemon does not answer:
/// every web view is closed at once, and every other session is left. The
/// web monitor waits for that one alone, for the monitor's own deadline, and
/// then fails with the climon2 error code and names the
/// session. Meanwhile no command finds a web monitor to ask, and a second
/// one cannot start. The session runs on.
#[test]
fn wlife_02_a_session_that_does_not_answer_holds_up_no_web_view_and_no_other_session() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let beta = watched(&package, "Beta");
    let (mut web, clocks) = Clocks::still(&package, PATIENT);
    let state = web.state().clone();
    let browser = pair(&package, &web, "Phone");
    let mut first = controls(&browser, &alpha);
    let mut second = controls(&browser, &beta);
    let frozen = Frozen::daemon(&package, &alpha);
    fs::write(&clocks.late, &beta).unwrap();
    web.signal(STOP.0);
    closed(&mut first.view);
    closed(&mut second.view);
    give_up::wait_for("the web monitor to serve nobody", || {
        (!web.state_file().exists()).then_some(())
    });
    left_nothing(&package, &state);
    let again = WebMonitor::start(&package.isolation, &c2(&package, &["web"]));
    let again = refusal(&again.err().expect("a second web monitor started"));
    let running = format!("process {}", state.pid);
    assert!(again.contains(&running), "{again}");
    assert!(web.runs());
    for before in [0, SHUTDOWN - 1] {
        clocks.shutdown.set(before);
        give_up::wait_for("the deadline to be looked at", || {
            assert!(web.runs(), "it gave up before {before} ms");
            let kept = format!("shutdown kept at {before} ms on a clock");
            web.log().contains(&kept).then_some(())
        });
    }
    // The other session is left before the deadline, however late that is.
    let gone = format!("client joined session={beta}");
    assert!(!web.log().contains(&gone));
    fs::remove_file(&clocks.late).unwrap();
    give_up::wait_for("the other session to be left", || {
        web.log().contains(&gone).then_some(())
    });
    clocks.shutdown.set(SHUTDOWN + 1);
    let ended = web.ended();
    assert_eq!(ended.status.code(), Some(125), "{ended:?}");
    let said = String::from_utf8(ended.stderr).unwrap();
    assert!(
        said.contains(&alpha) && !said.contains(&beta),
        "it names the one session: {said}"
    );
    drop(frozen);
    held_as(&package, &alpha, (0, false));
    held_as(&package, &beta, (0, false));
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WLIFE-02 (PS7; EXT-02), a session that has answered, and whose client is
/// not gone yet at the monitor's deadline: it is named with what is missing
/// of it, for the web monitor claims nothing that it did not see (#2253).
#[test]
fn wlife_02_a_session_whose_client_is_not_gone_at_the_deadline_is_named() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    let alpha = watched(&package, "Alpha");
    let (web, clocks) = Clocks::still(&package, PATIENT);
    let browser = pair(&package, &web, "Phone");
    let mut page = controls(&browser, &alpha);
    fs::write(&clocks.late, &alpha).unwrap();
    web.signal(STOP.0);
    closed(&mut page.view);
    let held = format!("client's end held session={alpha}");
    give_up::wait_for("the client's end to be held", || {
        web.log().contains(&held).then_some(())
    });
    clocks.shutdown.set(SHUTDOWN + 1);
    let ended = web.ended();
    assert_eq!(ended.status.code(), Some(125), "{ended:?}");
    let said = String::from_utf8(ended.stderr).unwrap();
    let missing = format!("session {alpha}: not destroyed, thread not joined");
    assert!(said.contains(&missing), "{said}");
    held_as(&package, &alpha, (0, false));
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    package.assert_clean();
}

/// WLIFE-02 (PS4, PS7) with WSEL-08, on a shutdown clock that stands still:
/// web views that read history as the web monitor stops, of a session that
/// ended and of one whose connection is lost, are closed with 4002 as any
/// other. Neither session is waited for: nothing of the second is there to
/// leave until its next retry. What was typed on the history reaches
/// nobody, and the second session runs on. A retry that is under way at the
/// stop, to a daemon that does not answer, is a client as any other: the
/// monitor waits for it until its own deadline (EXT-02).
#[test]
fn wlife_02_web_views_that_read_history_are_closed_and_no_session_is_waited_for() {
    if archive() {
        return;
    }
    if rerun_outside() {
        return;
    }
    let package = Package::new();
    climon2_test_term::blanket::web::session_text("Alpha");
    #[cfg(windows)]
    let program = "sized";
    #[cfg(unix)]
    let program = "printf '\\033]2;Alpha\\007'; p=; until [ -e \"$HOME/alpha-ends\" ]; do s=$(stty size); \
         if [ \"$s\" != \"$p\" ]; then printf 'SIZE %s\\r\\n' \"$s\"; p=$s; fi; sleep 0.05; done";
    let alpha = kept(&package, program);
    let beta = watched(&package, "Beta");
    let between = Between::on(&package, &beta);
    // No retry begins before the stop.
    let later = "monitor.limits.retry.initial_ms = 600000\nmonitor.limits.retry.cap_ms = 600000";
    let (web, _clocks) = Clocks::still(&package, later);
    let browser = pair(&package, &web, "Phone");
    let mut pages = Vec::new();
    for id in [&alpha, &beta] {
        let mut before = controls(&browser, id);
        let holder = controls(&browser, id);
        assert_eq!(before.loses(id), VIEWED_ELSEWHERE);
        pages.extend([before, holder]);
    }
    fs::write(package.isolation.home().join("alpha-ends"), "").unwrap();
    between.loses();
    for page in &mut pages {
        page.until("history", |page| page.selection["view"] == "history");
        page.types(1, "typed");
        page.caught_up();
    }
    web.signal(STOP.0);
    for page in &mut pages {
        closed(&mut page.view);
    }
    let ended = web.ended();
    assert_eq!(ended.status.code(), Some(STOP.1), "{ended:?}");
    between.mends();
    held_as(&package, &beta, (0, false));
    assert_eq!(got(&package, "Beta"), "");
    finish(&package);
    sessions_until(&package, <[String]>::is_empty);
    drop(between);
    package.assert_clean();
}
