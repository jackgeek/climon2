//! The relay on Windows (#548; spec #488, RLY-01 to RLY-06 and the Windows
//! forms). `c2 relay` and `c2 r` hand off to the relay executable of the
//! CLI's own version, and a version without one fails naming it, as
//! `tests/relay.rs` checks on Unix. The Relay layer runs the installed relay
//! from `pwsh` in a qualified host, under both host models: the relay owns
//! the console through the bridged console, and its console events are its
//! stops.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test that starts the relay runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_link_peers::{
    Ended, Link, RelayClose,
    hub::{self, HubLink},
    stand_in::{LinkClock, archive},
};
use climon2_test_term::{
    HostModel, HostSettings, JobShape, Options, Terminal, controlled_pwsh, rerun_outside,
};
use std::{
    fs,
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicBool, Ordering},
    thread::JoinHandle,
};
use support::{Home, Package, enter, relay_note, still::StillLinks, wait};
use windows_sys::Win32::System::Console::{
    AttachConsole, CTRL_BREAK_EVENT, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent,
    SetConsoleCtrlHandler,
};

climon2_test_term::outside_relay!();

const ROWS: u16 = 12;
const COLS: u16 = 80;
/// The key bar of a relay nobody is linked to.
const KEYS: &str = " p Pair  f Forget  s Stop";

/// A version whose folder holds no relay.
const VERSION: &str = "1.2.3";

/// An executable home holding this CLI in a version folder, and nothing else.
fn executable_home(root: &Path) -> PathBuf {
    let folder = root.join("executable home").join(VERSION);
    fs::create_dir_all(&folder).unwrap();
    let cli = folder.join("climon2-cli.exe");
    fs::copy(env!("CARGO_BIN_EXE_climon2-cli"), &cli).unwrap();
    cli
}

fn run(cli: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(cli)
        .args(args)
        .env("CLIMON2_HOME", home)
        .output()
        .unwrap()
}

#[test]
fn a_version_without_a_relay_fails_naming_the_version() {
    let root = tempfile::tempdir().unwrap();
    let cli = executable_home(root.path());
    for args in [&["relay"][..], &["r", "--listen", "127.0.0.1:0"]] {
        let output = run(&cli, &root.path().join("home"), args);

        assert_eq!(output.status.code(), Some(125), "{args:?}: {output:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.starts_with("climon2: error: cannot start the climon2 1.2.3 relay: "),
            "{args:?}: {stderr}"
        );
        assert!(stderr.contains("(logs: "), "{args:?}: {stderr}");
    }
}

/// The host model's settings, with no job around the shell.
fn hosted(model: HostModel) -> HostSettings {
    HostSettings {
        model,
        job: JobShape::None,
    }
}

/// A product, a home and the controlled `pwsh`; `None` where `pwsh` is
/// missing locally.
fn setup() -> Option<(Package, Home, PathBuf)> {
    let pwsh = controlled_pwsh()?;
    Some((Package::new(), Home::new(), pwsh))
}

/// Whether `screen` is the whole listening screen: the status bar on the
/// first row and the key bar, drawn last, on the last.
fn drawn(screen: &str) -> bool {
    let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
    rows.first() == Some(&" Listening") && rows.last() == Some(&KEYS)
}

/// `command`, run by the outer `pwsh` under `model`, which then says what it
/// exited with, once the relay has drawn its listening screen; and the
/// address that screen shows.
fn relay(
    package: &Package,
    home: &Home,
    pwsh: &Path,
    model: HostModel,
    command: &str,
) -> (Terminal, SocketAddr) {
    relay_with(package, home, pwsh, (model, command), &[])
}

/// [`relay`], with `env` set for the relay, such as a test hook it reads.
fn relay_with(
    package: &Package,
    home: &Home,
    pwsh: &Path,
    (model, command): (HostModel, &str),
    env: &[(String, String)],
) -> (Terminal, SocketAddr) {
    let mut shell = home.pwsh(package, pwsh, "OUTER");
    for (name, value) in env {
        shell.env(name, value);
    }
    let mut terminal =
        Terminal::spawn_hosted(shell, ROWS, COLS, Options::default(), hosted(model)).unwrap();
    wait(&mut terminal, home, "OUTER> ");
    enter(
        &mut terminal,
        &format!("{command}; \"OUTER-STATUS=$LASTEXITCODE\""),
    );
    // A pseudoconsole repaints from its own buffer, so the key bar can
    // arrive before the detail row: wait for that row to show the address,
    // whole, which ends with the count of hub monitors remembered. A row cut
    // in the middle of its port still starts with an address (#2185).
    let address = |screen: &str| -> Option<SocketAddr> {
        let detail = screen.lines().nth(1)?.trim();
        let whole = detail.ends_with(" remembered");
        detail.split(" · ").next().filter(|_| whole)?.parse().ok()
    };
    // The address comes from the very screen the wait matched: the
    // pseudoconsole may repaint before a second read.
    let shown = std::cell::Cell::new(None);
    let whole = |screen: &str| {
        shown.set(address(screen).filter(|_| drawn(screen)));
        shown.get().is_some()
    };
    if let Err(error) = terminal.wait_for_screen(whole) {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
    let address = shown.get().expect("the matched screen showed it");
    (terminal, address)
}

/// Waits for the outer shell to say the relay exited with `status`.
fn exited(terminal: &mut Terminal, home: &Home, status: u32) {
    wait(terminal, home, &format!("OUTER-STATUS={status}"));
}

/// RLY-01, RLY-03 (X11, CM4), RLY-02-W: `c2 relay` binds its listener at
/// the start, to the port Windows picked for port 0, shows that port, and
/// stops from its menu with 0, closing the listener. WLNK-05: on loopback
/// it warns of no firewall. A listener on an address that is not loopback,
/// which the relay's unit tests warn of, is not started here: Windows
/// Defender Firewall may ask the desktop's user about each new executable.
fn the_relay_listens_and_stops_from_its_menu(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    let (mut terminal, address) = relay(
        &package,
        &home,
        &pwsh,
        model,
        "c2 relay --listen 127.0.0.1:0",
    );
    assert_eq!(address.ip().to_string(), "127.0.0.1");
    assert_ne!(address.port(), 0, "the screen shows the port bound");
    assert!(
        !terminal.screen().contains("Firewall"),
        "{}",
        terminal.screen()
    );
    TcpStream::connect(address).expect("the listener is bound");
    terminal.send("s").unwrap();
    exited(&mut terminal, &home, 0);
    assert!(
        TcpStream::connect(address).is_err(),
        "a stopped relay listens no more"
    );
}

#[test]
fn the_relay_listens_and_stops_from_its_menu_under_windows_terminal() {
    if !rerun_outside() {
        the_relay_listens_and_stops_from_its_menu(HostModel::WindowsTerminal);
    }
}

#[test]
fn the_relay_listens_and_stops_from_its_menu_under_vs_code() {
    if !rerun_outside() {
        the_relay_listens_and_stops_from_its_menu(HostModel::VsCode);
    }
}

/// Mints an invitation from the relay's pair key and gives its PIN, once
/// the pair box shows it whole.
fn mint(terminal: &mut Terminal, home: &Home) -> String {
    let minted = climon2_test_term::invitation::mint(terminal);
    minted.unwrap_or_else(|error| panic!("no PIN shown: {error}\n{}", home.logs()))
}

/// A stand-in hub monitor pairs with the relay at `address`, then links
/// and stays linked on a thread of its own until the link ends, which the
/// thread gives. Its clock is that of the relay, started with `env`
/// ([`LinkClock::of_relay`]). Returns once the relay shows the link.
fn linked(
    terminal: &mut Terminal,
    home: &Home,
    address: SocketAddr,
    env: &[(String, String)],
) -> JoinHandle<HubLink> {
    let pin = mint(terminal, home);
    let paired = hub::pair(address, &pin, LinkClock::of_relay(env)).unwrap();
    let link = hub::link(address, paired);
    wait(terminal, home, " Linked");
    link
}

/// What names a relay its clock, which stands still in a test build, as the
/// stand-in's does ([`StillLinks`]).
fn owned(hook: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = |&(name, value): &(&str, &str)| (name.to_owned(), value.to_owned());
    hook.iter().map(owned).collect()
}

/// Set in the copy of this test binary that sends the console of the
/// process it names a console event: `<pid> <event>`.
const INTERRUPTER: &str = "CLIMON2_TEST_INTERRUPT_CONSOLE_OF";

/// In the copy [`interrupt`] starts: joins the console of the process
/// `INTERRUPTER` names, ignoring its events itself, and sends every process
/// on it the event, as a program on that console may. A host may have no
/// key for Ctrl+Break (the VS Code model has none), so the event is sent
/// rather than typed.
#[test]
fn climon2_interrupter() {
    let Some(asked) = std::env::var_os(INTERRUPTER) else {
        return;
    };
    let asked = asked.into_string().unwrap();
    let (pid, event) = asked.split_once(' ').unwrap();
    let (pid, event): (u32, u32) = (pid.parse().unwrap(), event.parse().unwrap());
    // SAFETY: console calls with no pointers: this process leaves its own
    // console, joins the relay's and ignores the event it sends.
    unsafe {
        FreeConsole();
        assert_ne!(AttachConsole(pid), 0, "attach to {pid}");
        SetConsoleCtrlHandler(Some(ignored), 1);
        assert_ne!(GenerateConsoleCtrlEvent(event, 0), 0);
    }
    // The event reaches this process too, on a thread of its own: it is
    // sent once that thread has run the handler.
    climon2_test_term::give_up::wait_for("the console event", || {
        HEARD.load(Ordering::SeqCst).then_some(())
    });
}

/// Whether [`ignored`] has handled an event in this process.
static HEARD: AtomicBool = AtomicBool::new(false);

/// Handles every console event by ignoring it, and notes that one came:
/// the null handler ignores only Ctrl+C.
unsafe extern "system" fn ignored(_event: u32) -> i32 {
    HEARD.store(true, Ordering::SeqCst);
    1
}

/// Sends the console the relay runs in `event`.
fn interrupt(home: &Home, event: u32) {
    let status = Command::new(std::env::current_exe().unwrap())
        .args(climon2_test_term::fixture_args("climon2_interrupter"))
        .env(INTERRUPTER, format!("{} {event}", relay_note(home).0))
        .status()
        .unwrap();
    assert!(status.success(), "the interrupter: {status}");
}

/// The stand-in's link ended with the relay's Close for stopping.
fn closed_for_stopping(hub: JoinHandle<HubLink>) {
    let link = hub.join().unwrap();
    assert!(
        matches!(link, Link::Ended(Ended::Closed(RelayClose::Stopping))),
        "{link:?}"
    );
}

/// Every log in `home`, once one records the relay's stop with `status`.
fn stopped_with(home: &Home, status: u32) -> String {
    let wanted = format!("relay stopped status={status} ");
    climon2_test_term::give_up::until(|gave_up| {
        let logs = home.logs();
        if logs.contains(&wanted) {
            return Some(logs);
        }
        assert!(!gave_up, "no {wanted:?} in\n{logs}");
        None
    })
}

/// RLY-02-W: while a hub monitor is linked, a Ctrl+Break event and a
/// Ctrl+C event each stop the relay cleanly with 130: the link closes with
/// the relay's reason, stopping. The outer `pwsh` hears each event too, and
/// enters its debugger on Ctrl+Break, so the relay's log gives its status.
fn console_events_stop_the_relay_with_130(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    let still = StillLinks::new(archive());
    let env = owned(&still.relay_hook());
    for event in [CTRL_BREAK_EVENT, CTRL_C_EVENT] {
        let asked = (model, "c2 relay --listen 127.0.0.1:0");
        let (mut terminal, address) = relay_with(&package, &home, &pwsh, asked, &env);
        let hub = linked(&mut terminal, &home, address, &env);
        interrupt(&home, event);
        closed_for_stopping(hub);
        let log = stopped_with(&home, 130);
        assert!(
            log.contains("relay stopped status=130 cause=\"signal 2\""),
            "{log}"
        );
        for log in fs::read_dir(home.home().join(r"logs\general")).unwrap() {
            fs::remove_file(log.unwrap().path()).unwrap();
        }
        drop(terminal);
    }
}

#[test]
fn console_events_stop_the_relay_with_130_under_windows_terminal() {
    if !rerun_outside() {
        console_events_stop_the_relay_with_130(HostModel::WindowsTerminal);
    }
}

#[test]
fn console_events_stop_the_relay_with_130_under_vs_code() {
    if !rerun_outside() {
        console_events_stop_the_relay_with_130(HostModel::VsCode);
    }
}

/// RLY-02-W, WLNK-04 for a closed console: closing the relay's console
/// while a hub monitor is linked stops it with 129, and the relay sends the
/// link's Close before Windows ends it.
fn closing_the_console_stops_the_relay_with_129(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    let still = StillLinks::new(archive());
    let env = owned(&still.relay_hook());
    let asked = (model, "c2 relay --listen 127.0.0.1:0");
    let (mut terminal, address) = relay_with(&package, &home, &pwsh, asked, &env);
    let hub = linked(&mut terminal, &home, address, &env);
    terminal.close();
    closed_for_stopping(hub);
    let log = stopped_with(&home, 129);
    assert!(
        log.contains("relay stopped status=129 cause=\"signal 1\""),
        "{log}"
    );
}

#[test]
fn closing_the_console_stops_the_relay_with_129_under_windows_terminal() {
    if !rerun_outside() {
        closing_the_console_stops_the_relay_with_129(HostModel::WindowsTerminal);
    }
}

#[test]
fn closing_the_console_stops_the_relay_with_129_under_vs_code() {
    if !rerun_outside() {
        closing_the_console_stops_the_relay_with_129(HostModel::VsCode);
    }
}
