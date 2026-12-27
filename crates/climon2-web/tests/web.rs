//! #1325 (spec #1300): the web monitor's executable, run as a program in a
//! test home with no terminal. The scenarios of the acceptance documents
//! run it through `c2 web` in a package (`climon2-e2e`, `tests/web.rs`);
//! these tests hold the executable's own promises: its arguments, its exit
//! statuses and what it prints.
#![cfg(unix)]

mod installed;

use climon2_test_term::{
    Isolation, Mouse, MouseButton, Terminal,
    browser_pairing::{Browser, dialog_reads_keys},
    give_up,
    web::{self, Answer, WebClock, WebMonitor},
};
use installed::{BUILT, WEB};
use nix::sys::signal::Signal;
use std::{
    ffi::CString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    net::TcpListener,
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::Path,
    process::Output,
};

fn port_only(port: u16) -> String {
    format!("[web]\nport = {port}\n")
}

/// A web monitor in `home`, on a free port.
fn started(home: &Isolation) -> WebMonitor {
    WebMonitor::start_on_free_port(home, &home.command(&*WEB), port_only)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"))
}

/// The output of a start that was refused.
fn refused(home: &Isolation, args: &[&str]) -> Output {
    let mut command = home.command(&*WEB);
    command.args(args);
    match WebMonitor::start(home, &command) {
        Ok(_) => panic!("the web monitor started"),
        Err(refused) => refused,
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// Started, it says where it listens, answers on each loopback address
/// and on no other, with the page's document or the refusal, and stops on Ctrl+C, a termination or a hang-up with
/// 128 + the signal, leaving no state file.
#[test]
fn it_serves_on_loopback_until_a_signal_stops_it() {
    for (signal, status, cause) in [
        (Signal::SIGINT, 130, "Ctrl+C"),
        (Signal::SIGTERM, 143, "a termination signal"),
        (Signal::SIGHUP, 129, "its terminal closed"),
    ] {
        let home = Isolation::new();
        let web = started(&home);
        let addresses = web.addresses();
        assert_eq!(web.listeners(), addresses, "{signal}");
        for address in &addresses {
            for (path, status) in [("/", "HTTP/1.1 200 OK"), ("/x", "HTTP/1.1 404 Not Found")] {
                let request = format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n");
                let answer = web::ask(*address, request.as_bytes());
                let answer = Answer::parse(&answer).expect("an HTTP answer");
                assert_eq!(answer.status, status, "{address}{path}");
            }
        }
        let state_file = web.state_file().to_owned();
        let start_lines = web::start_lines(web.port());
        let (log, last) = (web.log_file(), web.last_line());
        let stopped = web.stop(signal);
        assert_eq!(stopped.status.code(), Some(status), "{signal}");
        assert_eq!(
            web::lines(&stopped.stdout),
            [start_lines, vec![last]].concat(),
            "{signal}"
        );
        let log = fs::read_to_string(log).unwrap();
        let record = format!("web monitor stopped status={status} cause=\"{cause}\"\n");
        assert!(log.ends_with(&record), "{signal}: {log}");
        assert_eq!(text(&stopped.stderr), "", "{signal}");
        assert!(!state_file.exists(), "{signal}");
        home.assert_clean();
    }
}

/// An argument is a usage error: status 2 and the usage of `c2 web`,
/// before the climon2 home is touched.
#[test]
fn an_argument_is_a_usage_error_that_touches_no_home() {
    let home = Isolation::new();
    for args in [
        &["-p", "1"][..],
        &["--port", "0"],
        &["--port"],
        &["--address", "http://web.example.com"],
        &["--transport", "None"],
        &["--transport", "none", "pair"],
        &["--no-console", "pair"],
        &["status", "--no-console"],
        &["status", "now"],
        &["--force"],
        &["pair", "now"],
        &["list", "all"],
        &["edit", "Phone"],
        &["edit", "--name", "Pocket"],
    ] {
        let refused = refused(&home, args);
        assert_eq!(refused.status.code(), Some(2), "{args:?}");
        assert_eq!(text(&refused.stdout), "", "{args:?}");
        let said = text(&refused.stderr);
        assert!(said.starts_with("climon2: error: "), "{said}");
        assert!(
            said.ends_with(
                "\nusage: c2 web [-f] [-p <port>] [-a <https origin>]... [-t <name>|none] \
                 [-C] [<verb>]\nRun 'c2 web --help' for more.\n"
            ),
            "{said}"
        );
    }
    let left: Vec<_> = fs::read_dir(home.climon2_home()).unwrap().collect();
    assert!(left.is_empty(), "{left:?}");
}

/// `revoke`, by its name or its shortcut, needs no web monitor: in a home
/// where no browser is paired it fails with the climon2 error code and
/// one line that says that nobody has that name, and prints nothing else.
/// (What it does to a paired browser is WREV-01, in `climon2-e2e`.)
#[test]
fn revoke_runs_with_no_web_monitor_and_says_whom_it_did_not_find() {
    let home = Isolation::new();
    for verb in ["revoke", "r"] {
        let refused = refused(&home, &[verb, "Phone"]);
        assert_eq!(refused.status.code(), Some(125), "{verb}");
        assert_eq!(text(&refused.stdout), "", "{verb}");
        assert_eq!(
            text(&refused.stderr),
            "climon2: error: no paired browser has the name or the browser ID \"Phone\", and no \
             passkey has that passkey ID\n"
        );
    }
}

/// `status`, by its name or its shortcut, says that no web monitor runs
/// and exits with 1, as text and as JSON, and makes nothing in the home. A
/// `config.toml` that cannot be used does not keep it from answering, and
/// a state file that cannot be read does. (What it says of one that runs is
/// WCMD-02, in `climon2-e2e`.)
#[test]
fn status_exits_1_with_no_web_monitor_and_125_when_it_cannot_tell() {
    let home = Isolation::new();
    fs::write(home.climon2_home().join("config.toml"), "web.port = 0\n").unwrap();
    for verb in ["status", "s"] {
        for (args, expected) in [
            (&[verb][..], "not running\n"),
            (&[verb, "--json"], "{\"running\":false}\n"),
        ] {
            let asked = refused(&home, args);
            assert_eq!(asked.status.code(), Some(1), "{args:?}");
            let said = (text(&asked.stdout), text(&asked.stderr));
            assert_eq!(said, (expected.to_owned(), String::new()), "{args:?}");
        }
    }
    let web = home.climon2_home().join("web");
    assert!(!web.exists());
    climon2_platform::private::private_directory(&web).unwrap();
    climon2_platform::private::create_private_file(&web.join("state.json")).unwrap();
    let asked = refused(&home, &["status"]);
    assert_eq!(asked.status.code(), Some(125));
    assert_eq!(text(&asked.stdout), "");
    let said = text(&asked.stderr);
    let why = "climon2: error: cannot tell whether a web monitor runs: ";
    assert!(said.starts_with(why), "{said}");
    assert!(said.ends_with("the state file is damaged\n"), "{said}");
}

/// `list` and `edit`, by their names or their shortcuts, need no web
/// monitor: in a home where no browser is paired `list` says so, as text
/// and as JSON, and `edit` fails with the climon2 error code and one line
/// that says that nobody has that name. A `config.toml` that cannot be
/// used fails `list`, which needs a setting of it, before it lists
/// anything. (What they do with paired browsers is WCMD-04, in
/// `climon2-e2e`.)
#[test]
fn list_and_edit_run_with_no_web_monitor() {
    let home = Isolation::new();
    for verb in ["list", "l"] {
        let listed = refused(&home, &[verb]);
        assert_eq!(listed.status.code(), Some(0), "{verb}");
        let nobody = "No browser is paired.\n\nNo passkey was added.\n";
        assert_eq!(
            (text(&listed.stdout).as_str(), text(&listed.stderr).as_str()),
            (nobody, "")
        );
        let listed = refused(&home, &[verb, "--json"]);
        assert_eq!(listed.status.code(), Some(0), "{verb}");
        assert_eq!(text(&listed.stdout), "{\"browsers\":[],\"passkeys\":[]}\n");
    }
    for verb in ["edit", "e"] {
        let refused = refused(&home, &[verb, "--name", "Pocket", "Phone"]);
        assert_eq!(refused.status.code(), Some(125), "{verb}");
        assert_eq!(text(&refused.stdout), "", "{verb}");
        assert_eq!(
            text(&refused.stderr),
            "climon2: error: no paired browser has the name or the browser ID \"Phone\"\n"
        );
    }
    fs::write(
        home.climon2_home().join("config.toml"),
        "web.pairing_days = 0\n",
    )
    .unwrap();
    let unusable = refused(&home, &["list"]);
    assert_eq!(unusable.status.code(), Some(125));
    assert_eq!(text(&unusable.stdout), "");
    assert!(text(&unusable.stderr).starts_with("climon2: error: "));
}

/// `pair`, by its name or its shortcut, needs a web monitor that runs in
/// the home and a terminal: without either it fails with the climon2
/// error code and one line that says which, and starts no pairing. The
/// web monitor is looked for first.
#[test]
fn pair_needs_a_running_web_monitor_and_a_terminal() {
    let home = Isolation::new();
    let none = "climon2: error: no web monitor is running; start one with c2 web\n";
    for verb in ["pair", "p"] {
        let refused = refused(&home, &[verb]);
        assert_eq!(refused.status.code(), Some(125), "{verb}");
        assert_eq!(
            (
                text(&refused.stdout).as_str(),
                text(&refused.stderr).as_str()
            ),
            ("", none)
        );
    }
    let web = started(&home);
    let refused = refused(&home, &["pair"]);
    assert_eq!(refused.status.code(), Some(125));
    assert_eq!(text(&refused.stdout), "");
    assert_eq!(
        text(&refused.stderr),
        "climon2: error: c2 web pair needs a terminal: it shows a pairing code, and a check \
         number to compare\n"
    );
    assert!(!web.log().contains("pairing started"), "{}", web.log());
    let state = web.state().clone();
    assert!(state.socket.exists(), "{state:?}");
    web.stop(Signal::SIGTERM);
    assert!(!state.socket.exists(), "the command socket is left behind");
}

/// WCMD-07 (W12), with the identity of another user: the command socket
/// takes this user's commands alone, and each end checks who is at the
/// other before a byte is read. No test can connect as a second user, so
/// the platform's hook has one end take its peer for another user's
/// (`climon2_platform::peer::hook`).
///
/// - A web monitor that takes its peers for foreign closes the command's
///   connection unread: the command fails and no pairing starts.
/// - A command that takes its peer for foreign says that the socket is
///   not this user's and sends nothing: no pairing starts.
#[test]
fn wcmd_07_the_command_socket_is_for_this_users_processes_alone() {
    use climon2_platform::peer::hook::FOREIGN;
    let home = Isolation::new();
    let mut wary = home.command(&*WEB);
    wary.env(FOREIGN, "1");
    let web = WebMonitor::start_on_free_port(&home, &wary, port_only)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"));
    let mut command = home.command(&*WEB);
    command.arg("pair");
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    let ended = |screen: &str| screen.contains("climon2: error: ") || screen.contains("Pairing");
    terminal.wait_for_screen(ended).unwrap();
    // How the command finds its connection closed depends on which of
    // the two was first: it fails either way, and is shown no code.
    let screen = terminal.screen();
    assert!(!screen.contains("Pairing"), "{screen}");
    assert!(!screen.contains("no web monitor is running"), "{screen}");
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    assert!(!web.log().contains("pairing started"), "{}", web.log());
    web.stop(Signal::SIGTERM);

    let web = started(&home);
    let mut command = home.command(&*WEB);
    command.arg("pair");
    command.env(FOREIGN, "1");
    let refused = match WebMonitor::start(&home, &command) {
        Ok(_) => panic!("the web monitor started"),
        Err(refused) => refused,
    };
    assert_eq!(refused.status.code(), Some(125));
    assert_eq!(text(&refused.stdout), "");
    assert_eq!(
        text(&refused.stderr),
        "climon2: error: the web monitor's socket is not this user's: peer UID mismatch\n"
    );
    assert!(!web.log().contains("pairing started"), "{}", web.log());
    web.stop(Signal::SIGTERM);
}

/// `pair` in a terminal of `home`, up to where it waits for a browser, and
/// the pairing code that it shows.
fn waiting_for_a_browser(home: &Isolation) -> (Terminal, String) {
    let mut command = home.command(&*WEB);
    command.arg("pair");
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    terminal
        .wait_for_text("Waiting for the browser...")
        .unwrap();
    let screen = terminal.screen();
    let (_, code) = screen.split_once("Pairing code: ").expect("a code");
    let code = code.lines().next().unwrap().trim().to_owned();
    (terminal, code)
}

/// `pair` in a terminal of `home`, whose web monitor is `web`, up to the
/// approval dialog for a browser that calls itself Phone, which reads its
/// keys. Before the browser enters the code, `ahead` is typed.
fn asked_to_approve(home: &Isolation, web: &WebMonitor, ahead: &str) -> (Terminal, Browser) {
    let (mut terminal, code) = waiting_for_a_browser(home);
    let modes = terminal.modes();
    assert!(!modes.mouse && !modes.alternate_screen && modes.autowrap);
    terminal.send(ahead).unwrap();
    let browser = Browser::open(web.addresses()[0]);
    assert_eq!(browser.enter(&code, "Phone")["result"], "waiting");
    terminal.wait_for_text("[> Cancel <]").unwrap();
    dialog_reads_keys(&mut terminal);
    (terminal, browser)
}

/// The rows of the dialog as the terminal shows them.
fn dialog(terminal: &Terminal) -> Vec<String> {
    (0..14)
        .map(|row| terminal.row(row).trim_end().to_owned())
        .collect()
}

/// The terminal is as it was before the dialog: its first screen, which
/// still shows the code, wrapping lines and reporting no clicks.
fn assert_given_back(terminal: &Terminal) {
    let modes = terminal.modes();
    assert!(!modes.alternate_screen, "{modes:?}");
    assert!(!modes.mouse && !modes.sgr_mouse, "{modes:?}");
    assert!(modes.autowrap && !modes.bracketed_paste, "{modes:?}");
    let screen = terminal.screen();
    assert!(screen.contains("Pairing code: "), "{screen}");
    assert!(!screen.contains("[> "), "{screen}");
}

/// #2543: a key pressed at the dialog counts from the moment it is drawn.
/// The command is held right after it wrote the dialog's buttons, before it
/// does anything else, and Ctrl+C is there when it goes on.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[test]
fn a_key_pressed_as_the_dialog_appears_counts() {
    let home = Isolation::new();
    let web = started(&home);
    let (mut terminal, code) = waiting_for_a_browser(&home);
    let tracer = climon2_test_term::ptrace::Tracer::seize(terminal.pid().unsigned_abs());
    let browser = Browser::open(web.addresses()[0]);
    assert_eq!(browser.enter(&code, "Phone")["result"], "waiting");
    loop {
        let call = tracer.next_entry();
        if call.number != libc::SYS_write as u64 {
            continue;
        }
        let written = tracer.memory(call.arguments[1], call.arguments[2]);
        if String::from_utf8_lossy(&written).contains("[> Cancel <]") {
            break;
        }
    }
    assert!(tracer.finish_syscall() > 0, "the dialog was not written");
    terminal.send([3]).unwrap();
    terminal.wait_for_unread_input(1).unwrap();
    tracer.detach();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
    assert_given_back(&terminal);
    assert_eq!(browser.status(), "ended");
    web.stop(Signal::SIGTERM);
}

/// In a terminal, `pair` shows the code, then a dialog on the terminal's
/// other screen with the check number of the browser that entered it,
/// which is the one the browser stand-in works out for itself, the
/// address it used, its name and two buttons, Cancel chosen. Clicks are
/// reported only while the dialog is open. A click on Approve pairs the
/// browser under the name it suggested: status 0 and its browser ID, with
/// the terminal as it was before.
#[test]
fn pair_in_a_terminal_pairs_the_browser_whose_approve_button_is_clicked() {
    let home = Isolation::new();
    let web = started(&home);
    // What is typed before the dialog is drawn presses nothing in it.
    let (mut terminal, browser) = asked_to_approve(&home, &web, "\t\r\t\r");
    let number = browser.check_number();
    let address = format!("http://localhost:{}", web.port());
    assert_eq!(
        dialog(&terminal),
        [
            "A browser entered the pairing code.",
            "",
            &format!("  Address it used: \"{address}\""),
            &format!("  Check number:    {} {}", &number[..3], &number[3..]),
            "",
            "Approve only if that browser shows the same check number.",
            "",
            "  Name: \"Phone\"",
            "        Type to change the name.",
            "",
            "  [  Approve  ]   [> Cancel <]",
            "",
            "Tab or an arrow key chooses a button, and Enter presses it. A click presses one too.",
            "Escape or Ctrl+C cancels.",
        ]
    );
    let modes = terminal.modes();
    assert!(
        modes.alternate_screen && modes.sgr_mouse && modes.mouse,
        "{modes:?}"
    );
    assert!(modes.bracketed_paste, "{modes:?}");
    // Pasted text presses nothing: a Tab and a line end in it neither
    // choose Approve nor press it. Its characters go into the name.
    terminal.paste("\t\r!\t\n").unwrap();
    terminal.wait_for_text("  Name: \"Phone!\"").unwrap();
    assert!(terminal.row(10).contains("[> Cancel <]"));
    assert_eq!(browser.status(), "waiting");
    terminal.send([0x7f]).unwrap();
    terminal.wait_for_text("  Name: \"Phone\"").unwrap();
    assert!(
        !modes.autowrap && !modes.mouse_drag && !modes.mouse_motion,
        "{modes:?}"
    );
    assert_eq!(browser.status(), "waiting");
    // A click beside the buttons presses nothing.
    for (row, column) in [(10, 16), (9, 5), (11, 5)] {
        terminal
            .mouse(Mouse::Press(MouseButton::Left), row, column)
            .unwrap();
        terminal
            .mouse(Mouse::Release(MouseButton::Left), row, column)
            .unwrap();
    }
    terminal.send("!").unwrap();
    terminal.wait_for_text("  Name: \"Phone!\"").unwrap();
    assert_eq!(browser.status(), "waiting");
    terminal.send([0x7f]).unwrap();
    terminal
        .mouse(Mouse::Press(MouseButton::Left), 10, 4)
        .unwrap();
    terminal.wait_for_text("[> Approve <]").unwrap();
    assert_eq!(browser.status(), "waiting", "the button is not let go yet");
    terminal
        .mouse(Mouse::Release(MouseButton::Left), 10, 4)
        .unwrap();
    let paired = format!("Paired \"Phone\" (browser ID {}).", browser.browser_id());
    terminal.wait_for_text(&paired).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    assert_given_back(&terminal);
    assert_eq!(browser.status(), "paired");
    web.stop(Signal::SIGTERM);
}

/// The dialog works by the keyboard alone: typing changes the name, Tab
/// chooses Approve and Enter presses it. Enter alone, with Cancel chosen
/// as it is at the start, pairs nobody, and neither does Escape.
#[test]
fn pair_in_a_terminal_works_by_the_keyboard_alone() {
    let home = Isolation::new();
    let web = started(&home);
    let (mut terminal, browser) = asked_to_approve(&home, &web, "");
    terminal.send([0x7f; 5]).unwrap();
    terminal.send("My phone").unwrap();
    terminal.wait_for_text("  Name: \"My phone\"").unwrap();
    terminal.send("\t").unwrap();
    terminal.wait_for_text("[> Approve <]").unwrap();
    assert_eq!(browser.status(), "waiting");
    terminal.send("\r").unwrap();
    let paired = format!("Paired \"My phone\" (browser ID {}).", browser.browser_id());
    terminal.wait_for_text(&paired).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    assert_given_back(&terminal);

    for cancels in ["\r", "\u{1b}"] {
        let (mut terminal, browser) = asked_to_approve(&home, &web, "");
        terminal.send(cancels).unwrap();
        terminal
            .wait_for_text("climon2: error: the pairing was cancelled; no browser was paired")
            .unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 125);
        assert_given_back(&terminal);
        assert_eq!(browser.status(), "ended");
    }
    web.stop(Signal::SIGTERM);
}

/// Ctrl+C ends the command with 130, while it waits for a browser and in
/// the dialog, and gives the terminal back. The pairing is cancelled.
#[test]
fn ctrl_c_ends_pair_with_130_and_gives_the_terminal_back() {
    let home = Isolation::new();
    let web = started(&home);
    let (mut terminal, browser) = asked_to_approve(&home, &web, "");
    terminal.send([3]).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
    assert_given_back(&terminal);
    give_up::wait_for("the pairing to be cancelled", || {
        web.log()
            .contains("pairing ended result=\"cancelled\"")
            .then_some(())
    });
    assert_eq!(browser.status(), "ended");

    let mut command = home.command(&*WEB);
    command.arg("pair");
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    terminal
        .wait_for_text("Waiting for the browser...")
        .unwrap();
    terminal.send([3]).unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 130);
    web.stop(Signal::SIGTERM);
}

/// The rows that `terminal` shows, without the blanks that end each.
fn rows(terminal: &Terminal, count: usize) -> Vec<String> {
    (0..count)
        .map(|row| terminal.row(row).trim_end().to_owned())
        .collect()
}

/// Sends `keys` to a terminal too small for the dialog, and waits until
/// the command has taken them: it says once more that the terminal is too
/// small.
fn sent_while_too_small(terminal: &mut Terminal, keys: &str) {
    let mark = terminal.received_total();
    terminal.send(keys).unwrap();
    terminal
        .wait_for_bytes_since(mark, b"too small to approve")
        .unwrap();
}

const TOO_SMALL: [&str; 3] = [
    "The terminal is too small to approve here.",
    "Enlarge it to see the dialog.",
    "Escape or Ctrl+C cancels.",
];

/// A terminal too small to show the address, the check number and both
/// buttons whole shows no part of the dialog: it says that it is too
/// small, reports no clicks, and no key approves there. Enlarged to just
/// fit them, it shows the dialog down to its buttons, with Cancel chosen
/// and nothing drawn over them. A button chosen before the terminal
/// became too small is not chosen when it is enlarged again, and Approve
/// can then be pressed.
#[test]
fn pair_in_a_small_terminal_approves_only_once_it_is_enlarged() {
    let home = Isolation::new();
    let web = started(&home);
    let mut command = home.command(&*WEB);
    command.arg("pair");
    let mut terminal = Terminal::spawn(command, 10, 80).unwrap();
    terminal
        .wait_for_text("Waiting for the browser...")
        .unwrap();
    let screen = terminal.screen();
    let (_, code) = screen.split_once("Pairing code: ").expect("a code");
    let code = code.lines().next().unwrap().trim().to_owned();
    let browser = Browser::open(web.addresses()[0]);
    assert_eq!(browser.enter(&code, "Phone")["result"], "waiting");
    dialog_reads_keys(&mut terminal);
    let mut too_small = TOO_SMALL.map(str::to_owned).to_vec();
    too_small.resize(10, String::new());
    assert_eq!(rows(&terminal, 10), too_small);
    let modes = terminal.modes();
    assert!(
        modes.alternate_screen && !modes.mouse && !modes.sgr_mouse,
        "{modes:?}"
    );
    // One key at a time, so that each is taken before the terminal is
    // enlarged.
    for key in ["\t", "\r", "\u{1b}[D", "\r"] {
        sent_while_too_small(&mut terminal, key);
    }
    assert_eq!(browser.status(), "waiting");

    // Eleven rows show the dialog down to its buttons.
    terminal.resize(11, 80).unwrap();
    terminal.wait_for_text("[> Cancel <]").unwrap();
    let number = browser.check_number();
    let address = format!("http://localhost:{}", web.port());
    assert_eq!(
        rows(&terminal, 11),
        [
            "A browser entered the pairing code.",
            "",
            &format!("  Address it used: \"{address}\""),
            &format!("  Check number:    {} {}", &number[..3], &number[3..]),
            "",
            "Approve only if that browser shows the same check number.",
            "",
            "  Name: \"Phone\"",
            "        Type to change the name.",
            "",
            "  [  Approve  ]   [> Cancel <]",
        ]
    );
    let modes = terminal.modes();
    assert!(modes.mouse && modes.sgr_mouse, "{modes:?}");
    assert_eq!(browser.status(), "waiting");

    // Approve is chosen, the terminal becomes too small, and Enter
    // approves nothing there. Enlarged, it has Cancel chosen again.
    terminal.send("\t").unwrap();
    terminal.wait_for_text("[> Approve <]").unwrap();
    terminal.resize(10, 80).unwrap();
    terminal.wait_for_text(TOO_SMALL[0]).unwrap();
    sent_while_too_small(&mut terminal, "\r");
    assert_eq!(rows(&terminal, 10), too_small);
    assert_eq!(browser.status(), "waiting");
    terminal.resize(30, 80).unwrap();
    terminal.wait_for_text("[> Cancel <]").unwrap();
    assert_eq!(
        terminal.row(10).trim_end(),
        "  [  Approve  ]   [> Cancel <]"
    );
    assert_eq!(terminal.row(13).trim_end(), "Escape or Ctrl+C cancels.");
    assert_eq!(browser.status(), "waiting");
    terminal.send("\t\r").unwrap();
    terminal.wait_for_text("Paired \"Phone\"").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    web.stop(Signal::SIGTERM);
}

/// On a clock the test moves, a browser that entered the code waits five
/// minutes for its approval and not a millisecond less. Then the pairing
/// ends by itself: the dialog closes, the command says that the time ran
/// out and fails, the browser is told the same, and nobody is paired.
#[test]
fn an_unanswered_pairing_ends_at_five_minutes_on_the_tests_clock() {
    let home = Isolation::new();
    let folder = tempfile::tempdir().unwrap();
    let clock = WebClock::stopped(folder.path().join("clock"));
    let mut command = home.command(&*WEB);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let mut web = WebMonitor::start_on_free_port(&home, &command, port_only)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"));
    let (mut terminal, browser) = asked_to_approve(&home, &web, "");
    web.move_clock(&clock, 299_999);
    assert_eq!(browser.status(), "waiting");
    assert!(terminal.modes().alternate_screen);
    web.move_clock(&clock, 300_000);
    assert_eq!(browser.status(), "unanswered");
    terminal
        .wait_for_text(
            "climon2: error: nobody approved the browser within five minutes, so the pairing \
             ended; no browser was paired",
        )
        .unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    assert_given_back(&terminal);
    assert!(!home.climon2_home().join("web/browsers.json").exists());
    let log = web.log();
    assert!(log.contains("pairing ended result=\"unanswered\""), "{log}");
    web.stop(Signal::SIGTERM);
}

/// Outside a version folder the web monitor could load no client library,
/// so it does not start, and writes no state file.
#[test]
fn it_does_not_start_outside_a_version_folder() {
    let home = Isolation::new();
    let refused = match WebMonitor::start(&home, &home.command(BUILT)) {
        Ok(_) => panic!("the web monitor started"),
        Err(refused) => refused,
    };
    assert_eq!(refused.status.code(), Some(125));
    let said = text(&refused.stderr);
    let expected = "climon2: error: cannot find the climon2 executable home: ";
    assert!(said.starts_with(expected), "{said}");
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(!web::state_file(&home.climon2_home()).exists());
    home.assert_clean();
}

/// A start that is refused fails with the climon2 error code and one line
/// that says why: a mistake in `config.toml`, a port in use, or a web
/// monitor that already runs in the home.
#[test]
fn a_refused_start_fails_with_125_and_says_why() {
    let home = Isolation::new();
    let config = home.climon2_home().join("config.toml");
    fs::write(&config, "[web]\nport = 0\n").unwrap();
    let mistaken = refused(&home, &[]);
    assert_eq!(mistaken.status.code(), Some(125));
    assert_eq!(text(&mistaken.stdout), "");
    assert_eq!(
        text(&mistaken.stderr),
        "climon2: error: config.toml is invalid: web.port must be an integer from 1 to 65535\n"
    );

    let holder = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = holder.local_addr().unwrap().port();
    fs::write(&config, port_only(port)).unwrap();
    let taken = refused(&home, &[]);
    assert_eq!(taken.status.code(), Some(125));
    assert_eq!(
        text(&taken.stderr),
        format!(
            "climon2: error: cannot listen on 127.0.0.1:{port}: another program is using the \
             port, and c2 web uses no other (the web.port setting chooses it)\n"
        )
    );
    assert!(!web::state_file(&home.climon2_home()).exists());

    let first = started(&home);
    let second = refused(&home, &[]);
    assert_eq!(second.status.code(), Some(125));
    assert_eq!(text(&second.stdout), "");
    assert_eq!(
        text(&second.stderr),
        format!(
            "climon2: error: a web monitor is already running in this climon2 home (process \
             {}, port {})\n",
            first.pid(),
            first.port()
        )
    );
    first.stop(Signal::SIGTERM);
    home.assert_clean();
}

const DAY: u64 = 24 * 60 * 60 * 1000;

/// The "still running" records of `log`.
fn still_running(log: &str) -> Vec<&str> {
    let records = log
        .lines()
        .filter(|line| line.contains("web monitor still running"));
    records.collect()
}

/// #1327, D2: on a clock the test moves (`CLIMON2_WEB_CLOCK`), the log of
/// the run gets a "still running" record at 24 hours and not a
/// millisecond before, and the next 24 hours after that.
#[test]
fn a_still_running_record_comes_every_24_hours_on_the_tests_clock() {
    let home = Isolation::new();
    let folder = tempfile::tempdir().unwrap();
    let clock = WebClock::stopped(folder.path().join("clock"));
    let mut command = home.command(&*WEB);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let mut web = WebMonitor::start_on_free_port(&home, &command, port_only)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"));
    let mut seen = Vec::new();
    for (at, hours) in [
        (0, None),
        (DAY - 1, None),
        (DAY, Some(24)),
        (2 * DAY - 1, None),
        (2 * DAY, Some(48)),
    ] {
        web.move_clock(&clock, at);
        seen.extend(hours.map(|hours| format!("hours={hours}")));
        let log = web.log();
        let records = still_running(&log);
        assert_eq!(records.len(), seen.len(), "at {at} ms: {log}");
        for (record, hours) in records.iter().zip(&seen) {
            assert!(record.contains(" INFO "), "{record}");
            assert!(record.ends_with(hours.as_str()), "{record}");
        }
    }
    web.stop(Signal::SIGTERM);
    home.assert_clean();
}

/// D2, D14: the log of a run has one start record, with the settings of
/// `config.toml` and the release's limits, and one stop record. The
/// lines on the terminal are dated in local time, here five and a half hours
/// ahead of UTC, by the clock that dates the state file.
#[test]
fn a_run_records_its_start_and_its_stop_and_dates_its_lines_in_local_time() {
    let home = Isolation::new();
    let folder = tempfile::tempdir().unwrap();
    let clock = WebClock::stopped(folder.path().join("clock"));
    let mut command = home.command(&*WEB);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    command.env("TZ", "XXX-5:30");
    let config = |port| format!("web.port = {port}\nweb.pairing_days = 7\n");
    let mut web = WebMonitor::start_on_free_port(&home, &command, config)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"));
    web.move_clock(&clock, 90_000);
    let (port, since) = (web.port(), web.state().since);
    let log = web.log_file();
    // The clock stands still for the stop, whose time is judged.
    web.signal(Signal::SIGTERM);
    let stopped = web.ended();
    let log = fs::read_to_string(log).unwrap();
    let records = |what: &str| -> Vec<&str> {
        let records = log.lines().filter(|line| line.contains(what));
        records.collect()
    };
    let started = records("web monitor started");
    assert_eq!(started.len(), 1, "{log}");
    for field in [
        " INFO ".to_owned(),
        format!(" version=\"{}\"", env!("CARGO_PKG_VERSION")),
        format!(" listen=127.0.0.1:{port}"),
        "\"web.pairing_days\":7".to_owned(),
        format!("\"web.port\":{port}"),
        "\"monitor.limits.memory.total_bytes\":".to_owned(),
        " visitors_most=64".to_owned(),
        " request_head_bytes_most=32768".to_owned(),
        " ping_ms=5000".to_owned(),
    ] {
        assert!(started[0].contains(&field), "{field}: {log}");
    }
    let ended = records("web monitor stopped");
    assert_eq!(ended.len(), 1, "{log}");
    let said = " status=143 cause=\"a termination signal\"";
    assert!(ended[0].ends_with(said), "{log}");

    let printed = text(&stopped.stdout);
    let times: Vec<&str> = printed.lines().map(|line| &line[11..19]).collect();
    let local = |past: u64| {
        let seconds = (since + past + 5 * 3600 + 1800) % 86_400;
        let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
        format!("{hours:02}:{minutes:02}:{:02}", seconds % 60)
    };
    let start = [local(0), local(0), local(0), local(0), local(0)];
    assert_eq!(times, [&start[..], &[local(90)]].concat(), "{printed}");
    home.assert_clean();
}

/// D13: a log that cannot be opened leaves the web monitor serving, and the
/// terminal says so once.
#[test]
fn a_log_that_cannot_be_opened_leaves_it_serving() {
    let home = Isolation::new();
    fs::write(home.climon2_home().join("logs"), "not a folder").unwrap();
    let web = started(&home);
    let answer = web::ask(
        web.addresses()[0],
        b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    assert!(Answer::parse(&answer).is_some(), "{answer:?}");
    let web_port = web.port();
    let stopped = web.stop(Signal::SIGTERM);
    assert_eq!(stopped.status.code(), Some(143));
    let lines = web::lines(&stopped.stdout);
    assert_eq!(lines.len(), 7, "{lines:?}");
    let start = web::start_lines(web_port);
    assert_eq!(lines[..4], start[..4]);
    assert_eq!(lines[5], start[4]);
    assert_eq!(lines[6], "c2 web: stopped; this run has no log");
    let said = &lines[4];
    assert!(said.starts_with("c2 web: this run has no log ("), "{said}");
    assert!(
        said.ends_with("). The web monitor keeps serving."),
        "{said}"
    );
    assert_eq!(text(&stopped.stderr), "");
    home.assert_clean();
}

/// A pipe at `path` that is full and that nobody reads. A write to it waits,
/// as one to a stopped terminal does, for as long as the test holds it.
fn full_pipe(path: &Path) -> File {
    let name = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `name` is a C string that outlives the call.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .unwrap();
    for piece in [&[b'x'; 4096][..], b"x"] {
        let full = loop {
            if let Err(error) = pipe.write(piece) {
                break error;
            }
        };
        assert_eq!(full.kind(), io::ErrorKind::WouldBlock);
    }
    pipe
}

/// An output that takes nothing costs the lines and nothing else: the web
/// monitor serves, turns, stops on a signal with its status, and records
/// its start and its stop.
#[test]
fn an_output_that_takes_nothing_holds_up_neither_serving_nor_the_stop() {
    let home = Isolation::new();
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("output");
    let _held = full_pipe(&output);
    let clock = WebClock::stopped(folder.path().join("clock"));
    let mut command = home.command("/bin/sh");
    command.args(["-c", "exec \"$0\" >\"$1\""]);
    command.arg(&*WEB);
    command.arg(&output);
    command.env("CLIMON2_WEB_CLOCK", clock.file());
    let mut web = WebMonitor::start_on_free_port(&home, &command, port_only)
        .unwrap_or_else(|refused| panic!("the web monitor did not start: {refused:?}"));
    web.move_clock(&clock, DAY);
    let answer = web::ask(
        web.addresses()[0],
        b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    let answer = Answer::parse(&answer).expect("an HTTP answer");
    assert_eq!(answer.status, "HTTP/1.1 200 OK");
    let log = web.log_file();
    let stopped = web.stop(Signal::SIGTERM);
    assert_eq!(stopped.status.code(), Some(143));
    assert_eq!(text(&stopped.stderr), "");
    let log = fs::read_to_string(log).unwrap();
    for record in ["started", "still running", "stopped"] {
        let said = format!("web monitor {record} ");
        assert_eq!(log.matches(&said).count(), 1, "{record}: {log}");
    }
    home.assert_clean();
}
