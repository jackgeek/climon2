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

use climon2_link::{
    Ended, HubClose, HubEnd, Introduction, Link, Next, PairingRun, Pin, PublicKey, RelayClose,
    Revisions, StaticKey,
};
use climon2_test_term::{
    HostModel, HostSettings, JobShape, Options, Terminal, controlled_pwsh, rerun_outside,
};
use std::{
    fs,
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Output},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use support::{Home, Package, TIMEOUT, enter, wait};
use windows_sys::Win32::System::Console::{
    AttachConsole, CTRL_BREAK_EVENT, CTRL_C_EVENT, FreeConsole, GenerateConsoleCtrlEvent,
    SetConsoleCtrlHandler,
};

climon2_test_term::outside_relay!();

/// How long one whole test may take outside every job.
const OUTSIDE: Duration = Duration::from_secs(300);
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
    let shell = home.pwsh(package, pwsh, "OUTER");
    let mut terminal =
        Terminal::spawn_hosted(shell, ROWS, COLS, Options::default(), hosted(model)).unwrap();
    wait(&mut terminal, home, "OUTER> ");
    enter(
        &mut terminal,
        &format!("{command}; \"OUTER-STATUS=$LASTEXITCODE\""),
    );
    // A pseudoconsole repaints from its own buffer, so the key bar can
    // arrive before the detail row: wait for that row to show the address.
    let address = |screen: &str| -> Option<SocketAddr> {
        let detail = screen.lines().nth(1)?;
        detail.trim().split(" · ").next()?.parse().ok()
    };
    // The address comes from the very screen the wait matched: the
    // pseudoconsole may repaint before a second read.
    let shown = std::cell::Cell::new(None);
    let whole = |screen: &str| {
        shown.set(address(screen).filter(|_| drawn(screen)));
        shown.get().is_some()
    };
    if let Err(error) = terminal.wait_for_screen(TIMEOUT, whole) {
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
    TcpStream::connect_timeout(&address, TIMEOUT).expect("the listener is bound");
    terminal.send("s").unwrap();
    exited(&mut terminal, &home, 0);
    assert!(
        TcpStream::connect_timeout(&address, TIMEOUT).is_err(),
        "a stopped relay listens no more"
    );
}

#[test]
fn the_relay_listens_and_stops_from_its_menu_under_windows_terminal() {
    let name = "the_relay_listens_and_stops_from_its_menu_under_windows_terminal";
    if !rerun_outside(name, OUTSIDE) {
        the_relay_listens_and_stops_from_its_menu(HostModel::WindowsTerminal);
    }
}

#[test]
fn the_relay_listens_and_stops_from_its_menu_under_vs_code() {
    let name = "the_relay_listens_and_stops_from_its_menu_under_vs_code";
    if !rerun_outside(name, OUTSIDE) {
        the_relay_listens_and_stops_from_its_menu(HostModel::VsCode);
    }
}

/// One TCP connection on a clock that starts with it, as a stand-in hub
/// monitor drives the link code over it.
struct Dialled(TcpStream, Instant);

impl climon2_link::Carrier for Dialled {
    fn now(&mut self) -> climon2_link::Time {
        climon2_link::Time::since_start(self.1.elapsed())
    }

    fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        std::io::Write::write_all(&mut self.0, bytes)
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Option<Duration>) -> std::io::Result<usize> {
        let wait = wait.unwrap_or(TIMEOUT).max(Duration::from_millis(1));
        self.0.set_read_timeout(Some(wait))?;
        std::io::Read::read(&mut self.0, buffer).map_err(|error| match error.kind() {
            std::io::ErrorKind::WouldBlock => std::io::ErrorKind::TimedOut.into(),
            _ => error,
        })
    }
}

/// The operating system's generator, for a stand-in hub monitor.
struct System;

impl climon2_link::Randomness for System {
    fn fill(&mut self, bytes: &mut [u8]) {
        climon2_platform::randomness::fill(bytes).unwrap();
    }
}

fn dial(address: SocketAddr) -> Dialled {
    Dialled(
        TcpStream::connect_timeout(&address, TIMEOUT).unwrap(),
        Instant::now(),
    )
}

/// Mints an invitation from the relay's pair key and gives its PIN, once
/// two reads of the pair box agree.
fn mint(terminal: &mut Terminal, home: &Home) -> String {
    terminal.send("p").unwrap();
    wait(terminal, home, "│ PIN ");
    let read = |terminal: &Terminal| {
        let screen = terminal.screen();
        let at = screen.find("│ PIN ").expect("the PIN is shown") + "│ PIN ".len();
        screen[at..at + 9].to_owned()
    };
    let mut pin = read(terminal);
    loop {
        thread::sleep(Duration::from_millis(100));
        let again = read(terminal);
        if again == pin {
            return pin;
        }
        pin = again;
    }
}

/// How a stand-in hub monitor's link ended.
type HubLink = Link<HubClose, RelayClose>;

/// A stand-in hub monitor pairs with the relay at `address`, then links
/// and stays linked on a thread of its own until the link ends, which the
/// thread gives. Returns once the relay shows the link.
fn linked(terminal: &mut Terminal, home: &Home, address: SocketAddr) -> JoinHandle<HubLink> {
    let pin = mint(terminal, home);
    let mut private = [0; 32];
    climon2_platform::randomness::fill(&mut private).unwrap();
    let own = StaticKey::from_private(private);
    let introduction = Introduction::new(*own.public().as_bytes(), "laptop").unwrap();
    let pin = Pin::parse(&pin).unwrap();
    let mut pairing = HubEnd::pair(Revisions::published(), pin, introduction);
    climon2_link::drive(&mut pairing, &mut dial(address), &mut System, |_| {
        Ok(Next::Wait)
    })
    .unwrap();
    let PairingRun::Paired(relay) = pairing.pairing().clone() else {
        panic!("the stand-in pairs: {:?}", pairing.pairing());
    };
    let relay = PublicKey::from_bytes(*relay.key());
    let hub = thread::spawn(move || {
        let hello = climon2_link::Hello::new("9.9.9", "laptop", 1 << 20).unwrap();
        let mut hub = HubEnd::dialling(Revisions::published(), own, relay, hello);
        let _ = climon2_link::drive(&mut hub, &mut dial(address), &mut System, |_| {
            Ok(Next::Wait)
        });
        hub.link().clone()
    });
    wait(terminal, home, " Linked");
    hub
}

/// The relay's own note on its home's lock: `pid <pid>, listening on ...`.
fn relay_pid(home: &Home) -> u32 {
    let note = fs::read_to_string(home.home().join(r"links\relay.lock")).unwrap();
    let pid = note.trim_start_matches("pid ").split(',').next().unwrap();
    pid.parse()
        .unwrap_or_else(|_| panic!("the lock's note names no pid: {note:?}"))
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
    // The event reaches this process too, on a thread of its own.
    thread::sleep(Duration::from_millis(500));
}

/// Handles every console event by ignoring it: the null handler ignores
/// only Ctrl+C.
unsafe extern "system" fn ignored(_event: u32) -> i32 {
    1
}

/// Sends the console the relay runs in `event`.
fn interrupt(home: &Home, event: u32) {
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "climon2_interrupter", "--nocapture"])
        .env(INTERRUPTER, format!("{} {event}", relay_pid(home)))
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
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let logs = home.logs();
        if logs.contains(&wanted) {
            return logs;
        }
        assert!(Instant::now() < deadline, "no {wanted:?} in\n{logs}");
        thread::sleep(Duration::from_millis(100));
    }
}

/// RLY-02-W: while a hub monitor is linked, a Ctrl+Break event and a
/// Ctrl+C event each stop the relay cleanly with 130: the link closes with
/// the relay's reason, stopping. The outer `pwsh` hears each event too, and
/// enters its debugger on Ctrl+Break, so the relay's log gives its status.
fn console_events_stop_the_relay_with_130(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    for event in [CTRL_BREAK_EVENT, CTRL_C_EVENT] {
        let (mut terminal, address) = relay(
            &package,
            &home,
            &pwsh,
            model,
            "c2 relay --listen 127.0.0.1:0",
        );
        let hub = linked(&mut terminal, &home, address);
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
    let name = "console_events_stop_the_relay_with_130_under_windows_terminal";
    if !rerun_outside(name, OUTSIDE) {
        console_events_stop_the_relay_with_130(HostModel::WindowsTerminal);
    }
}

#[test]
fn console_events_stop_the_relay_with_130_under_vs_code() {
    let name = "console_events_stop_the_relay_with_130_under_vs_code";
    if !rerun_outside(name, OUTSIDE) {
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
    let (mut terminal, address) = relay(
        &package,
        &home,
        &pwsh,
        model,
        "c2 relay --listen 127.0.0.1:0",
    );
    let hub = linked(&mut terminal, &home, address);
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
    let name = "closing_the_console_stops_the_relay_with_129_under_windows_terminal";
    if !rerun_outside(name, OUTSIDE) {
        closing_the_console_stops_the_relay_with_129(HostModel::WindowsTerminal);
    }
}

#[test]
fn closing_the_console_stops_the_relay_with_129_under_vs_code() {
    let name = "closing_the_console_stops_the_relay_with_129_under_vs_code";
    if !rerun_outside(name, OUTSIDE) {
        closing_the_console_stops_the_relay_with_129(HostModel::VsCode);
    }
}
