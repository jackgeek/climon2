//! #499 (spec #488): the relay executable itself, started in a real terminal
//! with no CLI in front of it. RLY-01, RLY-02 and RLY-03, as far as a relay
//! with no link yet can show them: what it binds, what it shows, how it
//! refuses to start and how it stops. Expectations come from the relay
//! executable resolution (#194) and the command-surface resolution (#478).
//! The dashboard's states, panes and boxes, RLY-04 to RLY-06, come from the
//! relay interface resolution (#408) (#510).

use climon2_test_net::{OwnPort, listens};
#[cfg(unix)]
use climon2_test_term::InputTerminal;
use climon2_test_term::{
    Isolation, Modes, Terminal, give_up, hook_clock::StillClock, process_command,
};
#[cfg(unix)]
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use std::{
    fs,
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Output, Stdio},
    time::Duration,
};

const RELAY: &str = env!("CARGO_BIN_EXE_climon2-relay");
const ROWS: u16 = 10;
const COLS: u16 = 60;
/// The key bar of a relay nobody is linked to.
const KEYS: &str = " p Pair  f Forget  s Stop";
const USAGE: &str = "climon2: error: wrong arguments for 'relay'
usage: c2 relay [-f] [-l <ip>:<port>]...
Run 'c2 relay --help' for more.
";

/// The relay in a terminal of its own, in `home`'s climon2 home.
fn start(home: &Isolation, args: &[&str]) -> Terminal {
    start_sized(home, args, ROWS, COLS)
}

/// [`start`] in a terminal of `rows` by `cols`.
fn start_sized(home: &Isolation, args: &[&str], rows: u16, cols: u16) -> Terminal {
    let mut relay = home.command(RELAY);
    relay.args(args);
    home.terminal(relay, rows, cols)
}

/// Presses the pair key and gives the new invitation's PIN, once the pair
/// box shows it whole, with the listen address as a hint.
fn mint(terminal: &mut Terminal, address: SocketAddr) -> String {
    mint_after(terminal, address, "")
}

/// [`mint`], with `typed` sent before the pair key in the same write.
fn mint_after(terminal: &mut Terminal, address: SocketAddr, typed: &str) -> String {
    let pin = climon2_test_term::invitation::mint_after(terminal, typed).unwrap();
    let hint = format!("│ Address {address} (a hint)");
    terminal.wait_for_text(&hint).unwrap();
    climon2_test_term::blanket::pin(&pin);
    pin
}

/// The relay with no terminal: stdin from /dev/null, the rest into pipes.
fn scripted(home: &Isolation, args: &[&str]) -> Output {
    let isolated = home.command(RELAY);
    let mut relay = process_command(RELAY);
    relay
        .args(args)
        .env_clear()
        .envs(isolated.iter_full_env_as_str())
        .current_dir(home.home())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    climon2_test_term::output(&mut relay)
}

/// Whether `screen` is the whole listening screen: the status bar on the
/// first row and the key bar, drawn last, on the last.
fn drawn(screen: &str) -> bool {
    let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
    rows.first() == Some(&" Listening") && rows.last() == Some(&KEYS)
}

/// The detail row of `screen` when it is the whole listening screen: the
/// status bar, the key bar, and a detail row painted to its end, the count
/// of hub monitors remembered. A pseudoconsole repaints from its own
/// buffer, so the key bar can arrive before the detail row, and the
/// address on that row before the rest of it (#1010).
fn whole_detail(screen: &str) -> Option<&str> {
    let detail = screen.lines().nth(1)?.trim();
    (drawn(screen) && detail.ends_with(" remembered")).then_some(detail)
}

/// The listen addresses a whole detail row shows, before the count of hub
/// monitors remembered.
fn addresses(detail: &str) -> Option<Vec<SocketAddr>> {
    let listed = detail.split(" · ").next()?;
    listed
        .split(", ")
        .map(|address| address.parse().ok())
        .collect()
}

/// Waits for the whole listening screen and returns its detail row, read
/// from the very screen the wait matched: the pseudoconsole may repaint
/// before a second read.
fn listening_detail(terminal: &mut Terminal) -> String {
    let shown = std::cell::RefCell::new(None);
    let whole = |screen: &str| {
        *shown.borrow_mut() = whole_detail(screen)
            .filter(|detail| addresses(detail).is_some())
            .map(str::to_owned);
        shown.borrow().is_some()
    };
    if terminal.wait_for_screen(whole).is_err() {
        panic!("no whole listening screen:\n{}", terminal.screen());
    }
    shown.into_inner().expect("the matched screen showed it")
}

/// Waits for the whole listening screen and returns the one address its
/// detail row shows.
fn listening(terminal: &mut Terminal) -> SocketAddr {
    let detail = listening_detail(terminal);
    match addresses(&detail).as_deref() {
        Some(&[address]) => address,
        _ => panic!("not one listen address: {detail}"),
    }
}

/// The one general log a relay run left in `home`.
fn relay_log(home: &Isolation) -> PathBuf {
    let general = home
        .climon2_home()
        .canonicalize()
        .unwrap()
        .join("logs/general");
    let mut logs: Vec<_> = fs::read_dir(&general)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(logs.len(), 1, "{logs:?}");
    let log = logs.pop().unwrap();
    let name = log.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("relay-"), "{name}");
    log
}

/// A start that failed: status 125, nothing on stdout, and on stderr the
/// reason and the name of the log that recorded it.
fn assert_start_failure(output: &Output, home: &Isolation, reason: &str) {
    assert_eq!(output.status.code(), Some(125), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let log = relay_log(home);
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("climon2: error: {reason} (logs: {})\n", log.display())
    );
    let recorded = fs::read_to_string(&log).unwrap();
    assert!(recorded.contains(" role=relay "), "{recorded}");
    assert!(recorded.contains(reason), "{recorded}");
}

/// A loopback port nothing held a moment ago, other than those in `avoid`.
/// Another process may take it before the caller does: a test that has to
/// configure a number starts through [`start_on_free_port`].
fn free_port(avoid: &[u16]) -> u16 {
    loop {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        if !avoid.contains(&port) {
            return port;
        }
    }
}

/// How many ports [`start_on_free_port`] tries before it gives up.
const PORT_ATTEMPTS: usize = 5;

/// Starts a relay on a port the test picked, which the test cannot hand over
/// bound. When the relay reports the port taken (another process bound it
/// after it was chosen), it picks a fresh one and starts again, up to
/// [`PORT_ATTEMPTS`] times, then fails with the last screen. `launch` starts
/// the relay for a port; the terminal that is listening comes back with the
/// port it listens on.
///
/// The refusal is recognised by the relay's own words, `cannot listen on
/// <address>: `, and its exit status, 125, not by the OS reason after them:
/// Linux and macOS say "Address already in use", Windows "Only one usage of
/// each socket address ... (os error 10048)".
fn start_on_free_port(avoid: &[u16], launch: impl Fn(u16) -> Terminal) -> (Terminal, u16) {
    let mut last = String::new();
    for _ in 0..PORT_ATTEMPTS {
        let port = free_port(avoid);
        let mut terminal = launch(port);
        let refused = format!("climon2: error: cannot listen on 127.0.0.1:{port}: ");
        let listened = std::cell::Cell::new(false);
        terminal
            .wait_for_screen(|screen| {
                listened.set(drawn(screen));
                listened.get() || screen.replace('\n', "").contains(&refused)
            })
            .unwrap_or_else(|_| panic!("neither listening nor refused:\n{}", terminal.screen()));
        if listened.get() {
            return (terminal, port);
        }
        assert_eq!(terminal.wait_exit().unwrap(), 125);
        last = terminal.screen();
    }
    panic!("no free port in {PORT_ATTEMPTS} tries; the last screen:\n{last}");
}

/// After a clean stop: the status, the shell's screen and modes back, and no
/// log named.
fn assert_stopped(terminal: &mut Terminal, status: u32) {
    // A Unix status is an i32 and a Windows one a u32.
    assert_eq!(i64::from(terminal.wait_exit().unwrap()), i64::from(status));
    assert_eq!(terminal.modes(), Modes::BASELINE, "{}", terminal.screen());
    let screen = terminal.screen();
    assert!(!screen.contains("Listening"), "{screen}");
    assert!(!screen.contains("logs:"), "{screen}");
    assert!(!screen.contains("error"), "{screen}");
}

/// RLY-01, RLY-03 (X11, CM4): the listener is bound at start, to the port the
/// system picked when asked for port 0, and the screen shows that port. The
/// key bar names stop, and stop from it exits 0.
#[test]
fn the_relay_listens_shows_the_bound_address_and_stops_from_its_menu() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    // The status bar and the key bar are on the very screen that showed it.
    let address = listening(&mut terminal);
    assert_eq!(address.ip().to_string(), "127.0.0.1");
    assert_ne!(
        address.port(),
        0,
        "the screen shows the port actually bound"
    );
    assert!(terminal.modes().alternate_screen);
    // The cursor is hidden just after the frame is drawn.
    let hidden = give_up::poll_for(|| (!terminal.modes().cursor_visible).then_some(()));
    assert!(hidden.is_some(), "the cursor stays shown");
    TcpStream::connect(address).expect("the listener is bound");
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    home.assert_clean();
}

/// RLY-03 (X11): stop closes the listener. Its port is the test's own, so
/// whatever listened there afterwards would be the relay's (#2562).
#[test]
fn a_relay_stopped_from_its_menu_listens_no_more() {
    let home = Isolation::new();
    let port = OwnPort::claim();
    let mut terminal = start(&home, &["--listen", &port.address().to_string()]);
    assert_eq!(listening(&mut terminal), port.address());
    assert!(listens(port.address()).unwrap());
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    assert!(!listens(port.address()).unwrap());
    home.assert_clean();
}

/// #501 (X6, P4-5, ST5): the pair key mints a link invitation, whose PIN
/// and listen address the screen shows; the relay's identity was made at
/// its start and the PIN is written to no file.
#[test]
fn the_pair_key_shows_a_pin_and_the_address_to_pair_with() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    let address = listening(&mut terminal);
    let links = home.climon2_home().canonicalize().unwrap().join("links");
    assert!(links.join("relay-identity.json").is_file());
    let pin = mint(&mut terminal, address);
    assert_eq!(pin.len(), 9, "{}", terminal.screen());
    assert!(
        pin[..4]
            .bytes()
            .chain(pin[5..].bytes())
            .all(|b| b.is_ascii_digit())
    );
    assert_eq!(&pin[4..5], "-");
    for entry in fs::read_dir(&links).unwrap() {
        let text = fs::read(entry.unwrap().path()).unwrap();
        let text = String::from_utf8_lossy(&text);
        assert!(!text.contains(&pin) && !text.contains(&pin.replace('-', "")));
    }
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    home.assert_clean();
}

/// X10: an idle relay keeps running, and keys that are not its stop key,
/// Ctrl+C and an escape sequence holding an `s` among them, do nothing.
#[test]
fn an_idle_relay_keeps_running_whatever_else_is_typed() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    let address = listening(&mut terminal);
    // The ignored keys and the pair key go in one write, so the relay may
    // read them all at once: an escape ends with its sequence, and every
    // key after it acts (#1825). Once it shows the invitation the pair key
    // minted, it has acted on every key before it.
    mint_after(&mut terminal, address, "x\x03q\r\x1bs");
    terminal.send("\x1b").unwrap();
    hides(&mut terminal, "│ PIN ");
    assert_eq!(listening(&mut terminal), address);
    TcpStream::connect(address).expect("the relay still runs");
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
}

/// RLY-02 (CM5): SIGTERM stops the relay cleanly with status 143. Windows
/// has no signals and no 143 (RLY-02-W); its console events are
/// `climon2-cli`'s `relay_windows.rs`.
#[cfg(unix)]
#[test]
fn sigterm_stops_the_relay_with_143() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    listening(&mut terminal);
    kill(Pid::from_raw(terminal.pid()), Signal::SIGTERM).unwrap();
    assert_stopped(&mut terminal, 143);
    home.assert_clean();
}

/// RLY-02 (CM5): a closing terminal hangs the relay up, which stops it
/// cleanly with status 129. Windows has no SIGHUP: closing the console is
/// `relay_windows.rs`'s `closing_the_console_stops_the_relay_with_129`.
#[cfg(unix)]
#[test]
fn a_hangup_signal_stops_the_relay_with_129() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    listening(&mut terminal);
    kill(Pid::from_raw(terminal.pid()), Signal::SIGHUP).unwrap();
    assert_stopped(&mut terminal, 129);
}

/// RLY-02 (CM5): a terminal whose input has closed stops the relay cleanly
/// with status 129, whether or not a signal came with it. A Unix terminal
/// device; on Windows the console's input closes only with the console,
/// `relay_windows.rs`'s `closing_the_console_stops_the_relay_with_129`.
#[cfg(unix)]
#[test]
fn closed_terminal_input_stops_the_relay_with_129() {
    let home = Isolation::new();
    let input = InputTerminal::open(ROWS, COLS).unwrap();
    let mut shell = home.command("/bin/sh");
    shell.args([
        "-c",
        "trap '' HUP; \"$0\" --listen 127.0.0.1:0 < \"$1\"; echo \"STATUS=$?\"",
        RELAY,
    ]);
    shell.arg(input.path());
    let mut terminal = Terminal::spawn(shell, ROWS, COLS).unwrap();
    listening(&mut terminal);
    input.hang_up();
    terminal.wait_for_text("STATUS=129").unwrap();
    assert_eq!(terminal.modes(), Modes::BASELINE, "{}", terminal.screen());
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// A relay redraws for its terminal's new size: the key bar stays on the
/// last row.
#[test]
fn the_relay_redraws_when_its_terminal_is_resized() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    let address = listening(&mut terminal);
    terminal.resize(6, 40).unwrap();
    // Forty columns cut the detail row short: one screen shows the address
    // on it, up to its separator, with both bars.
    let detail = format!(" {address} · ");
    let redrawn = |screen: &str| {
        let rows: Vec<_> = screen.lines().collect();
        rows.len() == 6
            && rows[5].trim_end() == KEYS
            && rows[0].trim_end() == " Listening"
            && rows[1].starts_with(&detail)
    };
    if terminal.wait_for_screen(redrawn).is_err() {
        panic!("not redrawn at 6 by 40:\n{}", terminal.screen());
    }
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
}

/// #1032: a terminal that stops reading fills up, and the relay's output,
/// which shares its input's non-blocking open file, then takes no more
/// bytes for now. The relay waits for room, as a blocking terminal makes a
/// program wait, and draws on once the terminal reads again: it never ends
/// for want of room (macOS, whose terminals hold about a kilobyte, ended it
/// mid-frame with "Resource temporarily unavailable"). Each resize between
/// two large sizes draws a whole frame, until the terminal is full.
#[cfg(unix)]
#[test]
fn a_terminal_that_stops_reading_holds_the_relay_up_without_ending_it() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    let address = listening(&mut terminal);
    terminal.stop_reading();
    let mut rows = 60;
    give_up::wait_for("the relay to fill its terminal", || {
        rows = if rows == 60 { 61 } else { 60 };
        terminal.resize(rows, 200).unwrap();
        terminal.output_blocked().unwrap().then_some(())
    });
    terminal.resume_reading();
    terminal.resize(ROWS, COLS).unwrap();
    let detail = format!(" {address} · ");
    let redrawn = |screen: &str| {
        let rows: Vec<_> = screen.lines().collect();
        rows.len() == usize::from(ROWS)
            && rows[usize::from(ROWS) - 1].trim_end() == KEYS
            && rows[1].starts_with(&detail)
    };
    if terminal.wait_for_screen(redrawn).is_err() {
        panic!(
            "not drawn on after the terminal read again:\n{}",
            terminal.screen()
        );
    }
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
}

/// RLY-01 (X4), RLY-02 (CM5): without a terminal the relay refuses to start:
/// 125, the reason and its log on stderr, and nothing bound. The test holds
/// the port the relay is told to listen on from before the relay starts
/// until it has ended, so no other process can take it meanwhile: a relay
/// that tried to bind it would fail on the port being taken, and say that
/// instead of that it needs a terminal.
#[test]
fn the_relay_refuses_to_start_without_a_terminal() {
    let home = Isolation::new();
    let held = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = held.local_addr().unwrap().port();
    let output = scripted(&home, &["--listen", &format!("127.0.0.1:{port}")]);
    assert_start_failure(&output, &home, "c2 relay needs a terminal");
    drop(held);
    assert!(!home.climon2_home().join("links").exists());
}

/// RLY-02 (CM5): an unknown flag or a malformed `--listen` is a usage error,
/// status 2, answered before the home is touched: no log is written or named.
#[test]
fn a_usage_error_is_2_and_touches_no_home() {
    let home = Isolation::new();
    for args in [
        &["--port", "7222"][..],
        &["--listen", "localhost:7222"],
        &["--listen", "127.0.0.1"],
        &["--listen"],
        &["extra"],
    ] {
        let output = scripted(&home, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr), USAGE, "{args:?}");
    }
    assert!(!home.climon2_home().join("logs").exists());
    // In a terminal too: the screen is never entered.
    let mut terminal = start(&home, &["--nope"]);
    assert_eq!(terminal.wait_exit().unwrap(), 2);
    assert!(terminal.screen().contains("usage: c2 relay [-f]"));
    assert!(!terminal.screen().contains("Listening"));
}

/// RLY-01 (X9): a second start in the same home fails and names the running
/// relay, which carries on; a relay in another home starts beside it.
#[test]
fn a_second_relay_in_one_home_fails_naming_the_first_and_two_homes_run_two() {
    let home = Isolation::new();
    let mut first = start(&home, &["--listen", "127.0.0.1:0"]);
    let address = listening(&mut first);
    let mut second = start(&home, &["--listen", "127.0.0.1:0"]);
    assert_eq!(second.wait_exit().unwrap(), 125);
    let refusal = second.screen().replace('\n', "");
    let named = format!(
        "climon2: error: a relay is already running in this climon2 home (pid {}, listening on {address}) (logs: ",
        first.pid()
    );
    assert!(refusal.contains(&named), "{}", second.screen());
    assert!(!refusal.contains("Listening"), "{}", second.screen());
    assert_eq!(second.modes(), Modes::BASELINE);

    let other = Isolation::new();
    let mut elsewhere = start(&other, &["--listen", "127.0.0.1:0"]);
    assert_ne!(listening(&mut elsewhere), address);
    TcpStream::connect(address).expect("the first relay still listens");
    elsewhere.send("s").unwrap();
    assert_stopped(&mut elsewhere, 0);

    first.send("s").unwrap();
    assert_stopped(&mut first, 0);
    // The home is free again once its relay has stopped.
    let mut again = start(&home, &["--listen", "127.0.0.1:0"]);
    listening(&mut again);
    again.send("s").unwrap();
    assert_stopped(&mut again, 0);
}

/// RLY-01 (X11), RLY-02: a port already in use is a start failure, 125, that
/// names the address and the log; the home is not left locked.
#[test]
fn a_port_in_use_is_a_start_failure() {
    let home = Isolation::new();
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap();
    let mut terminal = start(&home, &["--listen", &address.to_string()]);
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    let screen = terminal.screen().replace('\n', "");
    let reason = format!("climon2: error: cannot listen on {address}: ");
    assert!(screen.contains(&reason), "{}", terminal.screen());
    let log = relay_log(&home);
    assert!(
        screen.contains(&format!("(logs: {})", log.display())),
        "{}",
        terminal.screen()
    );
    assert!(!screen.contains("Listening"), "{}", terminal.screen());
    assert_eq!(terminal.modes(), Modes::BASELINE);
    fs::remove_file(log).unwrap();
    let mut free = start(&home, &["--listen", "127.0.0.1:0"]);
    listening(&mut free);
    free.send("s").unwrap();
    assert_stopped(&mut free, 0);
}

/// ADV-03 (U3): started inside a nested session, the relay refuses to
/// start, before it binds or touches the terminal; inside a session at
/// depth 1 it starts.
#[test]
fn adv_03_the_relay_refuses_to_start_in_a_nested_session() {
    let home = Isolation::new();
    let session = ("CLIMON2_SESSION_ID", "0d5c0000-0000-4000-8000-000000000001");
    let mut nested = home.command(RELAY);
    nested.args(["--listen", "127.0.0.1:0"]);
    nested.env(session.0, session.1);
    nested.env("CLIMON2_SESSION_DEPTH", "2");
    let mut terminal = home.terminal(nested, ROWS, COLS);
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    let screen = terminal.screen().replace('\n', "");
    let reason = "climon2: error: c2 relay cannot start in a nested session (its environment came through 2 sessions)";
    assert!(screen.contains(reason), "{}", terminal.screen());
    assert!(!screen.contains("Listening"), "{}", terminal.screen());
    assert_eq!(terminal.modes(), Modes::BASELINE);
    fs::remove_file(relay_log(&home)).unwrap();

    let mut inside = home.command(RELAY);
    inside.args(["--listen", "127.0.0.1:0"]);
    inside.env(session.0, session.1);
    inside.env("CLIMON2_SESSION_DEPTH", "1");
    let mut terminal = home.terminal(inside, ROWS, COLS);
    listening(&mut terminal);
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
}

fn configure(home: &Isolation, text: &str) {
    fs::write(home.climon2_home().join("config.toml"), text).unwrap();
}

/// RLY-03 (CM3): with no flag, a relay listens where the last relay in its
/// home did.
#[test]
fn a_relay_with_no_flag_listens_where_the_last_one_did() {
    let home = Isolation::new();
    for _ in 0..PORT_ATTEMPTS {
        let (mut terminal, port) = start_on_free_port(&[], |port| {
            start(&home, &["--listen", &format!("127.0.0.1:{port}")])
        });
        let first = listening(&mut terminal);
        assert_eq!(first, SocketAddr::from(([127, 0, 0, 1], port)));
        terminal.send("s").unwrap();
        assert_stopped(&mut terminal, 0);

        // Another process may take the port between the two relays: then
        // the second start names it as refused, and the test starts over.
        let mut terminal = start(&home, &[]);
        let refused = format!("cannot listen on {first}: ");
        let listened = std::cell::Cell::new(false);
        terminal
            .wait_for_screen(|screen| {
                listened.set(drawn(screen));
                listened.get() || screen.replace('\n', "").contains(&refused)
            })
            .unwrap();
        if !listened.get() {
            assert_eq!(terminal.wait_exit().unwrap(), 125);
            continue;
        }
        assert_eq!(listening(&mut terminal), first);
        terminal.send("s").unwrap();
        assert_stopped(&mut terminal, 0);
        return;
    }
    panic!("the first relay's port was taken on each of {PORT_ATTEMPTS} tries");
}

/// RLY-03 (#1279): a relay that cannot read the addresses its home
/// remembers, here because a folder stands at the file's name, says in its
/// events pane and in its log that the ones it was given are not
/// remembered, and leaves what is there alone.
#[test]
fn a_relay_says_that_addresses_it_could_not_read_are_left_alone() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    listening(&mut terminal);
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    let remembered = home.climon2_home().join("links/relay.listen");
    fs::remove_file(&remembered).unwrap();
    fs::create_dir(&remembered).unwrap();

    let mut terminal = start_sized(&home, &["--listen", "127.0.0.1:0"], 24, 80);
    let said = "these addresses are not remembered: cannot read links";
    terminal.wait_for_text(said).unwrap();
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    assert!(remembered.is_dir());
    let logs = home.climon2_home().join("logs/general");
    let said = format!("event=\"{said}/relay.listen: ");
    let logged = fs::read_dir(logs).unwrap().any(|log| {
        let log = fs::read_to_string(log.unwrap().path()).unwrap();
        log.contains("relay cannot read its remembered addresses") && log.contains(&said)
    });
    assert!(logged, "no log says so");
}

/// RLY-03 (CM3): `--listen` repeated listens on every address given, an
/// IPv4 and an IPv6 loopback together: the screen shows each, and each
/// takes a connection. The IPv6 part is skipped on a host without an IPv6
/// loopback.
#[test]
fn a_relay_listens_on_an_ipv4_and_an_ipv6_address_together() {
    if TcpListener::bind("[::1]:0").is_err() {
        eprintln!("skipped: this host has no IPv6 loopback");
        return;
    }
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0", "--listen", "[::1]:0"]);
    let shown = addresses(&listening_detail(&mut terminal)).expect("listen addresses");
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown[0].is_ipv4() && shown[1].is_ipv6(), "{shown:?}");
    for address in &shown {
        TcpStream::connect(address).expect("every address is listened on");
    }
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
}

/// RLY-03 (CM3): with no flag and nothing remembered the relay listens on
/// 127.0.0.1:7222. Another relay, or another run of this test, may hold that
/// port on this machine: then the start failure names the same address.
#[test]
fn the_default_listen_address_is_loopback_7222() {
    let home = Isolation::new();
    let mut terminal = start(&home, &[]);
    let listening_on_default = |screen: &str| {
        whole_detail(screen).is_some_and(|detail| detail.starts_with("127.0.0.1:7222 · "))
    };
    let refused = "cannot listen on 127.0.0.1:7222: ";
    // Which it was is read from the very screen the wait matched.
    let listened = std::cell::Cell::new(false);
    terminal
        .wait_for_screen(|screen| {
            listened.set(listening_on_default(screen));
            listened.get() || screen.replace('\n', "").contains(refused)
        })
        .unwrap();
    if listened.get() {
        terminal.send("s").unwrap();
        assert_stopped(&mut terminal, 0);
    } else {
        assert_eq!(terminal.wait_exit().unwrap(), 125);
    }
}

/// RLY-03 (CM4): an IPv6 literal is a listen value, shown in brackets.
#[test]
fn an_ipv6_literal_is_listened_on() {
    if TcpListener::bind("[::1]:0").is_err() {
        eprintln!("skipped: this host has no IPv6 loopback");
        return;
    }
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "[::1]:0"]);
    // Both parts of the row come from one whole screen (#1010).
    let detail = listening_detail(&mut terminal);
    assert!(detail.starts_with("[::1]:"), "{detail}");
    assert!(detail.ends_with(" · 0 hub monitors remembered"), "{detail}");
    let address = addresses(&detail).expect("a listen address")[0];
    assert!(address.is_ipv6(), "{address}");
    TcpStream::connect(address).expect("the listener is bound");
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
}

/// RLY-02 (CM5): bad configuration is a start failure, 125, that names the
/// setting and the log, and binds nothing.
#[test]
fn bad_configuration_is_a_start_failure() {
    let home = Isolation::new();
    configure(&home, "relay = []");
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    let screen = terminal.screen().replace('\n', "");
    assert!(
        screen.contains("climon2: error: config.toml is invalid: "),
        "{}",
        terminal.screen()
    );
    assert!(screen.contains("(logs: "), "{}", terminal.screen());
    assert!(!screen.contains("Listening"));
    assert!(!home.climon2_home().join("links").exists());
}

/// RLY-02: a clean stop names no log, and the relay's log records how the
/// run went, under the relay role.
#[test]
fn a_clean_stop_names_no_log_and_the_log_records_the_run() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    let address = listening(&mut terminal);
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    let recorded = fs::read_to_string(relay_log(&home)).unwrap();
    assert!(recorded.contains(" role=relay "), "{recorded}");
    assert!(recorded.contains("relay started"), "{recorded}");
    assert!(
        recorded.contains(&format!("listen={address}")),
        "{recorded}"
    );
    assert!(recorded.contains("relay stopped"), "{recorded}");
    assert!(recorded.contains("status=0"), "{recorded}");
    assert_links_are_private(&home.climon2_home());
}

/// The links folder and everything in it is owner-only. On Windows that is
/// the private descriptor, which #550's blanket check reads (ADR 0013).
#[cfg(not(unix))]
fn assert_links_are_private(home: &Path) {
    assert!(home.join("links").is_dir());
}

/// The links folder and everything in it is owner-only.
#[cfg(unix)]
fn assert_links_are_private(home: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let links = home.join("links");
    let mode = |path: &Path| fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode(&links), 0o700);
    let files: Vec<_> = fs::read_dir(&links)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(!files.is_empty());
    for file in files {
        assert_eq!(mode(&file), 0o600, "{}", file.display());
    }
}

/// LIM-08 at the Relay layer (LM5-6, CM25): the relay reads `relay.limits`
/// once, at its start, and logs the effective values there: a 268435456-byte
/// memory total by default, the values the file sets, and none of the
/// fields that exist only for the monitor, which it ignores whatever they
/// hold. A file changed while it runs changes nothing until the next start,
/// which refuses the file's invalid limits explicitly.
#[test]
fn lim_08_relay_limits_are_read_once_at_the_start_and_logged() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    listening(&mut terminal);
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    let recorded = fs::read_to_string(relay_log(&home)).unwrap();
    assert!(
        recorded.contains(
            r#"limits={"memory":{"total_bytes":268435456,"queue_bytes_total":67108864},"#
        ),
        "{recorded}"
    );

    let home = Isolation::new();
    configure(
        &home,
        "[relay.limits]
memory = { total_bytes = 300000000, client_bytes = 0 }
deadlines.leave_ms = 1234
scheduling.loads = 0
history.max_rows = 1
ui.fps = 0
",
    );
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    listening(&mut terminal);
    configure(&home, "relay.limits.memory.total_bytes = 0");
    terminal.send("p").unwrap();
    terminal.wait_for_text(" PIN ").unwrap();
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    let recorded = fs::read_to_string(relay_log(&home)).unwrap();
    assert_eq!(recorded.matches("relay started").count(), 1, "{recorded}");
    assert!(
        recorded.contains(r#""total_bytes":300000000,"#),
        "{recorded}"
    );
    assert!(recorded.contains(r#""leave_ms":1234,"#), "{recorded}");
    for absent in [
        "client_bytes",
        "\"loads\"",
        "history",
        "max_rows",
        "\"ui\"",
        "fps",
    ] {
        assert!(!recorded.contains(absent), "{absent}: {recorded}");
    }

    let refused = refusal(&home);
    assert!(
        refused.contains("relay.limits.memory.total_bytes must be an integer from 1 to"),
        "{refused}"
    );
}

/// What a relay started in `home` in a wide terminal printed as it failed
/// to start with 125, its rows joined.
fn refusal(home: &Isolation) -> String {
    let mut relay = home.command(RELAY);
    relay.args(["--listen", "127.0.0.1:0"]);
    let mut terminal = home.terminal(relay, 12, 400);
    assert_eq!(terminal.wait_exit().unwrap(), 125);
    let screen = terminal.screen();
    let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
    rows.concat()
}

/// LIM-08 at the Relay layer (LM5): invalid `relay.limits` is a start
/// failure, 125, that names the settings and the log, and the relay binds
/// and locks nothing: a setting out of its range, settings that disagree,
/// a wrong type, and a record ceiling below the least a link allows.
#[test]
fn lim_08_invalid_relay_limits_are_a_start_failure() {
    for (limits, reason) in [
        (
            "queues.event_records = 0",
            "relay.limits.queues.event_records must be an integer from 1 to 4294967295",
        ),
        (
            "memory.queue_bytes_total = 1000\nqueues.request_bytes = 1001",
            "relay.limits.queues.request_bytes (1001) may not exceed \
             relay.limits.memory.queue_bytes_total (1000)",
        ),
        (
            r#"deadlines.leave_ms = "soon""#,
            "relay.limits.deadlines.leave_ms: invalid type: string \"soon\", expected u32",
        ),
        (
            "payload.wire_frame_bytes = 16383",
            "relay.limits.payload.wire_frame_bytes (16383) must be at least 16384",
        ),
    ] {
        let home = Isolation::new();
        configure(&home, &format!("[relay.limits]\n{limits}\n"));
        let refused = refusal(&home);
        assert!(
            refused.starts_with("climon2: error: config.toml is invalid: "),
            "{refused}"
        );
        assert!(refused.contains(reason), "{reason}: {refused}");
        assert!(refused.contains("(logs: "), "{refused}");
        assert!(!home.climon2_home().join("links").exists());
    }
}

/// Whether the relay closed `stream`, sending nothing, once it closed it:
/// the read waits as give-up code does.
fn closed(stream: &TcpStream) -> bool {
    use std::io::Read;
    let mut reading = stream.try_clone().unwrap();
    let (read, got) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = read.send(matches!(reading.read(&mut [0; 1]), Ok(0)));
    });
    give_up::received(
        &format!("the relay to close {}", stream.local_addr().unwrap()),
        &got,
    )
}

/// Whether `stream` is open with nothing to read, as it stands now.
fn open(stream: &TcpStream) -> bool {
    stream.set_nonblocking(true).unwrap();
    let peeked = stream.peek(&mut [0; 1]);
    stream.set_nonblocking(false).unwrap();
    peeked.is_err_and(|error| error.kind() == std::io::ErrorKind::WouldBlock)
}

/// SEC-05 at the Relay layer (T5, LM8): the packaged relay holds eight
/// connections that have not authenticated and closes a ninth at once,
/// with nothing sent. A held connection that never sends its opening
/// request is closed at the request's 10-second deadline, with nothing
/// sent, and then a new connection is held again. The relay keeps running
/// throughout. Its clock stands still (#1701): no connection is closed for
/// its deadline until the test moves the clock past it.
#[test]
fn sec_05_the_relay_holds_eight_unauthenticated_connections_and_no_more() {
    let home = Isolation::new();
    let clock = StillClock::stopped(home.home().join("relay-clock"));
    let mut relay = home.command(RELAY);
    relay.args(["--listen", "127.0.0.1:0"]);
    relay.env("CLIMON2_RELAY_CLOCK", clock.file());
    let mut terminal = home.terminal(relay, ROWS, COLS);
    let address = listening(&mut terminal);
    let dial = || TcpStream::connect(address).unwrap();
    // Accepted in the order they were dialled: the ninth comes after the
    // eight, and no clock has closed one of them.
    let held: Vec<_> = (0..8).map(|_| dial()).collect();
    let ninth = dial();
    assert!(closed(&ninth), "the ninth was held");
    for stream in &held {
        assert!(open(stream), "one of eight closed");
    }
    // The request's deadline is 10 seconds after each connection's first
    // step: on time at 10000 ms, late just after. Each of the eight has
    // taken its first step, at 0 ms, once the log says it kept it there.
    let kept = "test hook: connection kept at 0 ms on a clock standing still";
    give_up::wait_for("each of the eight to be kept at 0 ms", || {
        let log = fs::read_to_string(relay_log(&home)).ok()?;
        (log.matches(kept).count() == 8).then_some(())
    });
    clock.set(10_001);
    for stream in &held {
        assert!(closed(stream), "held past 10 s");
    }
    // Each closed only once its place was free: a stand-in hub monitor
    // dialling now is answered, as a refused connection never is.
    dial_incompatible(address, climon2_link::Purpose::Link);
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
}

/// The file of a clock that stands still, for the relay a stand-in hub
/// monitor dials: the stand-in's stands still too ([`Dialled`], #1883).
fn still_clock(home: &Isolation) -> std::path::PathBuf {
    let clock = StillClock::stopped(home.home().join("relay-clock"));
    clock.file().to_owned()
}

/// The relay for a stand-in hub monitor ([`still_clock`]), on any loopback
/// port, in a terminal of 24 rows by 100.
fn start_still(home: &Isolation) -> Terminal {
    let mut relay = home.command(RELAY);
    relay.args(["--listen", "127.0.0.1:0"]);
    relay.env("CLIMON2_RELAY_CLOCK", still_clock(home));
    home.terminal(relay, 24, 100)
}

/// A hub monitor stand-in's byte stream: one loopback connection.
struct Dialled(TcpStream);

impl climon2_link::Carrier for Dialled {
    fn now(&mut self) -> climon2_link::Time {
        climon2_link::Time::since_start(Duration::ZERO)
    }

    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        std::io::Write::write_all(&mut self.0, bytes)
    }

    /// Its clock stands still, so no deadline of the stand-in's comes and a
    /// wait lasts until bytes arrive; only a hung relay meets the give-up.
    fn receive(&mut self, buffer: &mut [u8], _: Option<Duration>) -> std::io::Result<usize> {
        climon2_test_term::give_up::limit_tcp_reads(&self.0);
        std::io::Read::read(&mut self.0, buffer).map_err(|error| match error.kind() {
            std::io::ErrorKind::WouldBlock => std::io::ErrorKind::TimedOut.into(),
            _ => error,
        })
    }
}

/// No randomness: an opening exchange draws none.
struct Unused;

impl climon2_link::Randomness for Unused {
    fn fill(&mut self, _: &mut [u8]) {
        unreachable!("the opening exchange draws no randomness");
    }
}

/// A stand-in hub monitor of link revisions 2 and 3 dials `address` for
/// `purpose` and is refused as incompatible, with the relay's list; the
/// address it dialled from.
fn dial_incompatible(address: SocketAddr, purpose: climon2_link::Purpose) -> SocketAddr {
    use climon2_link::{HubEnd, Next, Opening, Revisions};
    let stream = TcpStream::connect(address).unwrap();
    let from = stream.local_addr().unwrap();
    let mut hub = HubEnd::new(purpose, Revisions::new(&[2, 3]).unwrap());
    let mut wire = Dialled(stream);
    climon2_link::drive(&mut hub, &mut wire, &mut Unused, |_| Ok(Next::Wait)).unwrap();
    let theirs = Revisions::published();
    assert_eq!(hub.opening(), &Opening::Incompatible { theirs });
    from
}

/// REV-02 at the Relay layer (V15-18, RT9): a hub monitor that shares no
/// link revision with the relay, come to pair or to link, turns its
/// status bar to Incompatible, with where it dialled from marked
/// unauthenticated, both ends' revisions and the machine to upgrade: this
/// one, as the hub monitor's newest revision is the newer. The live
/// invitation stays on screen, untouched. An event line, on screen and in
/// the log, records the refusal once, however often the hub monitor
/// redials.
#[test]
fn rev_02_a_hub_monitor_sharing_no_link_revision_shows_incompatible() {
    let home = Isolation::new();
    let mut terminal = start_still(&home);
    let address = listening(&mut terminal);
    let pin = mint(&mut terminal, address);

    let from = dial_incompatible(address, climon2_link::Purpose::Pair);
    let expected = [
        format!(" Incompatible: {from} (unauthenticated)"),
        " Link revisions: relay 1, hub monitor 2, 3 · upgrade climon2 on this machine".to_owned(),
    ];
    let event = format!(" hub monitor at {from} (unauthenticated) shares no link revision");
    let shown = |screen: &str| {
        let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
        rows[..2] == expected
            && screen.contains(&event)
            && screen.contains(&format!("│ PIN {pin}"))
            && rows[23] == KEYS
    };
    if terminal.wait_for_screen(shown).is_err() {
        panic!("wanted {expected:#?}\n{}", terminal.screen());
    }
    let again = dial_incompatible(address, climon2_link::Purpose::Link);
    terminal
        .wait_for_text(&format!(" Incompatible: {again} (unauthenticated)"))
        .unwrap();
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    let log = fs::read_to_string(relay_log(&home)).unwrap();
    let line =
        "shares no link revision (relay 1; hub monitor 2, 3): upgrade climon2 on this machine";
    assert_eq!(log.matches(line).count(), 1, "{log}");
    assert!(log.contains(&format!("hub monitor at {from} ")), "{log}");
    home.assert_clean();
}

/// What forgetting does, as the forget boxes say it.
const FORGETTING: &str = "Forgetting closes its link now. It needs a new PIN to pair again.";

/// Waits until the screen shows `text`, or fails with the screen.
fn shows(terminal: &mut Terminal, text: &str) {
    if terminal.wait_for_text(text).is_err() {
        panic!("{text:?} never shown:\n{}", terminal.screen());
    }
}

/// Waits until the screen no longer shows `text`.
fn hides(terminal: &mut Terminal, text: &str) {
    if terminal
        .wait_for_screen(|screen| !screen.contains(text))
        .is_err()
    {
        panic!("{text:?} still shown:\n{}", terminal.screen());
    }
}

/// The operating system's generator, for a stand-in hub monitor's pairing.
struct System;

impl climon2_link::Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        climon2_platform::randomness::fill(bytes).unwrap();
    }
}

/// A stand-in hub monitor named `name`, with the key `key`, pairs with the
/// relay at `address` using `pin`; how its run ended.
fn pair_with(
    address: SocketAddr,
    pin: &str,
    key: [u8; 32],
    name: &str,
) -> climon2_link::PairingRun {
    use climon2_link::{HubEnd, Introduction, Next, Pin, Revisions};
    let stream = TcpStream::connect(address).unwrap();
    let introduction = Introduction::new(key, name).unwrap();
    let pin = Pin::parse(pin).unwrap();
    let mut hub = HubEnd::pair(Revisions::published(), pin, introduction);
    let mut wire = Dialled(stream);
    climon2_link::drive(&mut hub, &mut wire, &mut System, |_| Ok(Next::Wait)).unwrap();
    hub.pairing().clone()
}

/// A PIN that is not `pin`.
fn wrong(pin: &str) -> String {
    let digits: String = pin.chars().filter(char::is_ascii_digit).collect();
    let last = (digits.as_bytes()[7] - b'0' + 1) % 10;
    format!("{}{last}", &digits[..7])
}

/// Where STO-07 puts the relay's wall clock: 2026-11-28 at 10:00 UTC.
const WALL: &str = "1795860000";

/// RLY-04, RLY-05, PAIR-02 at the Relay layer (X3, RT1-5, RT10, RT12-13):
/// unlinked, the dashboard shows its three panes, the sessions pane says
/// the relay is not looking at sessions, and the key bar lists one letter
/// per action. Pair turns the status bar to Pairing and opens the pair box
/// with the PIN, the listen address as a hint, the time left and the
/// attempts left; pair again mints a new PIN; Escape cancels it, closing
/// the box and leaving an event line. Forget with nobody remembered says
/// so and what forgetting does, and Escape closes it. With nobody linked,
/// stop stops at once.
#[test]
fn rly_04_an_unlinked_relay_shows_its_dashboard_and_boxes() {
    let home = Isolation::new();
    let mut terminal = start_sized(&home, &["--listen", "127.0.0.1:0"], 24, 100);
    let address = listening(&mut terminal);
    // A pseudoconsole repaints from its own buffer, so the panes and the
    // detail row can arrive in any order: wait for one screen with all.
    let detail = format!(" {address} · 0 hub monitors remembered");
    let shown = [
        "┌ Sessions ",
        "┌ Remembered hub monitors ",
        "┌ Events ",
        "│Not looking at sessions",
        "│while no hub monitor is linked",
    ];
    let drawn = |screen: &str| {
        let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
        shown.iter().all(|text| screen.contains(text))
            && rows.get(1) == Some(&detail.as_str())
            && rows.get(23) == Some(&KEYS)
    };
    if terminal.wait_for_screen(drawn).is_err() {
        panic!("not the whole dashboard:\n{}", terminal.screen());
    }

    let first = mint(&mut terminal, address);
    // The status bars and the expiry come from one whole screen, and the
    // expiry from a row drawn to its end: a pseudoconsole can show a row
    // partly repainted.
    let open = format!(" Invitation open · {address} · 0 hub monitors remembered");
    let expires = std::cell::RefCell::new(String::new());
    let pairing = |screen: &str| {
        let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
        let expiry = rows.iter().find_map(|row| {
            let (_, shown) = row.split_once("│ Expires in ")?;
            let (left, _) = shown.split_once(" · 3 attempts left │")?;
            Some(left.to_owned())
        });
        let whole = rows.first() == Some(&" Pairing") && rows.get(1) == Some(&open.as_str());
        if let Some(expiry) = expiry.clone().filter(|_| whole) {
            *expires.borrow_mut() = expiry;
        }
        whole && expiry.is_some()
    };
    if terminal.wait_for_screen(pairing).is_err() {
        panic!("not the whole pairing screen:\n{}", terminal.screen());
    }
    // A new invitation has five minutes, less however long this machine took
    // to show it.
    let expiry = expires.into_inner();
    let (minutes, seconds) = expiry.split_once(':').expect(&expiry);
    let left = minutes.parse::<u32>().expect(&expiry) * 60 + seconds.parse::<u32>().expect(&expiry);
    assert!(seconds.len() == 2 && left <= 300, "{expiry}");
    assert_ne!(mint(&mut terminal, address), first);
    terminal.send("\x1b").unwrap();
    hides(&mut terminal, "│ PIN ");
    shows(&mut terminal, " invitation cancelled");
    let listening = |screen: &str| screen.lines().next().map(str::trim_end) == Some(" Listening");
    if terminal.wait_for_screen(listening).is_err() {
        panic!("not listening again:\n{}", terminal.screen());
    }

    terminal.send("f").unwrap();
    shows(&mut terminal, "┌ Forget a hub monitor ");
    shows(&mut terminal, "│ No hub monitor is remembered");
    shows(&mut terminal, FORGETTING);
    terminal.send("\x1b").unwrap();
    hides(&mut terminal, "┌ Forget a hub monitor ");
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    home.assert_clean();
}

/// PAIR-03 at the Relay layer (P10-12, RT10): a bare connection is no
/// attempt and is not reported. Each failed attempt is reported in the
/// pair box, with its source address marked unauthenticated, and as an
/// event line with the attempts left; the third uses the invitation up,
/// which closes the box and leaves an event line.
#[test]
fn pair_03_each_failed_attempt_is_reported_and_the_third_uses_it_up() {
    let home = Isolation::new();
    let mut terminal = start_still(&home);
    let address = listening(&mut terminal);
    let pin = mint(&mut terminal, address);
    drop(TcpStream::connect(address).unwrap());
    let failed = |run| matches!(run, climon2_link::PairingRun::Failed { counted: true });
    assert!(failed(pair_with(address, &wrong(&pin), [9; 32], "laptop")));
    shows(&mut terminal, "│ Expires in ");
    shows(&mut terminal, " · 2 attempts left");
    shows(&mut terminal, "│ Attempt failed from 127.0.0.1:");
    shows(&mut terminal, "(unauthenticated): 2 attempts left");
    // One event line, read from a screen that shows it whole.
    let one_event = |screen: &str| {
        screen.matches("pairing attempt failed").count() == 1
            && screen.contains(" pairing attempt failed from 127.0.0.1:")
    };
    if terminal.wait_for_screen(one_event).is_err() {
        panic!("not one failed attempt event:\n{}", terminal.screen());
    }
    assert!(failed(pair_with(address, &wrong(&pin), [9; 32], "laptop")));
    shows(&mut terminal, " · 1 attempt left");
    assert!(failed(pair_with(address, &wrong(&pin), [9; 32], "laptop")));
    shows(&mut terminal, "(unauthenticated): 0 attempts left");
    shows(&mut terminal, " invitation used up");
    hides(&mut terminal, "│ PIN ");
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    let log = fs::read_to_string(relay_log(&home)).unwrap();
    assert_eq!(log.matches("pairing attempt failed").count(), 3, "{log}");
    assert!(!log.contains(&pin), "{log}");
    home.assert_clean();
}

/// STO-07 and RLY-05 at the Relay layer (P23, RT2, RT10, RT12, ST7-8): a
/// pairing closes the pair box and leaves an event line naming the hub
/// monitor by name and fingerprint. The remembered pane then shows it by
/// the name it suggested and its fingerprint, and the forget box by its
/// pairing day and last link too; nothing offers a rename. Choosing it
/// asks whether the user is sure, with Cancel chosen, and says what
/// forgetting does; Cancel keeps it, and Forget forgets it. The relay's wall
/// clock stands at [`WALL`], so the pairing day is known.
#[test]
fn sto_07_a_paired_hub_monitor_is_listed_then_forgotten_once_sure() {
    let home = Isolation::new();
    let mut relay = home.command(RELAY);
    relay.args(["--listen", "127.0.0.1:0"]);
    relay.env("CLIMON2_RELAY_CLOCK", still_clock(&home));
    relay.env("CLIMON2_RELAY_WALL", WALL);
    let mut terminal = home.terminal(relay, 24, 100);
    let address = listening(&mut terminal);
    let pin = mint(&mut terminal, address);
    let run = pair_with(address, &pin, [9; 32], "laptop");
    assert!(
        matches!(run, climon2_link::PairingRun::Paired(_)),
        "{run:?}"
    );
    let print = climon2_link::PublicKey::from_bytes([9; 32]).fingerprint();
    shows(&mut terminal, &format!(" paired with laptop {print}"));
    hides(&mut terminal, "│ PIN ");
    shows(&mut terminal, "│laptop · never linked");
    shows(&mut terminal, &format!("│  {print}"));
    shows(&mut terminal, " · 1 hub monitor remembered");

    terminal.send("f").unwrap();
    let listed = "│ > laptop · paired 2026-11-28 · never linked";
    shows(&mut terminal, listed);
    shows(&mut terminal, &format!("│     {print}"));
    assert!(!terminal.screen().contains("ename"), "no rename");
    terminal.send("\r").unwrap();
    shows(&mut terminal, "┌ Forget laptop? ");
    shows(&mut terminal, "│ Are you sure you want to forget laptop?");
    shows(&mut terminal, FORGETTING);
    shows(&mut terminal, "│ [ Cancel ]     Forget");
    terminal.send("\r").unwrap();
    hides(&mut terminal, "┌ Forget laptop? ");
    shows(&mut terminal, "│laptop · never linked");

    terminal.send("f").unwrap();
    shows(&mut terminal, listed);
    terminal.send("\r").unwrap();
    shows(&mut terminal, "┌ Forget laptop? ");
    terminal.send("\x1b[C").unwrap();
    shows(&mut terminal, "│   Cancel     [ Forget ]");
    terminal.send("\r").unwrap();
    shows(&mut terminal, &format!(" forgot laptop {print}"));
    shows(&mut terminal, "│None yet: p pairs a hub monitor");
    shows(&mut terminal, " · 0 hub monitors remembered");
    let links = home.climon2_home().canonicalize().unwrap().join("links");
    let remembered = fs::read_to_string(links.join("hub-monitors.json")).unwrap();
    assert!(!remembered.contains("laptop"), "{remembered}");
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    home.assert_clean();
}

/// RLY-06 at the Relay layer (X5): nothing controls or queries a running
/// relay but its own terminal. It holds no socket but its listener, makes
/// none in its home, and a relay started with a stop, status or forget
/// command is a usage error that leaves the first running.
#[test]
fn rly_06_a_running_relay_has_no_control_surface_but_its_screen() {
    let home = Isolation::new();
    let mut terminal = start(&home, &["--listen", "127.0.0.1:0"]);
    let address = listening(&mut terminal);
    #[cfg(target_os = "linux")]
    {
        let fds = fs::read_dir(format!("/proc/{}/fd", terminal.pid())).unwrap();
        let sockets = fds
            .filter_map(|fd| fs::read_link(fd.unwrap().path()).ok())
            .filter(|target| target.to_string_lossy().starts_with("socket:"))
            .count();
        assert_eq!(sockets, 1, "only the listener");
    }
    let mut stack = vec![home.climon2_home().to_path_buf()];
    while let Some(folder) = stack.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            // A Windows relay could make no Unix socket; its home holds only
            // files and folders.
            #[cfg(unix)]
            {
                use std::os::unix::fs::FileTypeExt;
                assert!(!kind.is_socket(), "{}", entry.path().display());
            }
            if kind.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    for command in ["stop", "status", "forget"] {
        let output = scripted(&home, &[command]);
        assert_eq!(output.status.code(), Some(2), "{command}: {output:?}");
    }
    assert_eq!(listening(&mut terminal), address);
    terminal.send("s").unwrap();
    assert_stopped(&mut terminal, 0);
    home.assert_clean();
}
