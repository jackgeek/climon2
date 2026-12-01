//! The Pair layer's harness on Windows (#550; spec #488, Evidence policy):
//! a packaged relay and packaged hub monitors on one host, each in its own
//! climon2 home, joined over loopback TCP, with a real session daemon behind
//! the relay. The relay runs as `c2 relay` from `pwsh` in a qualified host,
//! as `relay_windows.rs` runs it; the hub monitors are [`Hub`]s. Every
//! [`Home`] makes the blanket checks when it is dropped (SEC-10).
//!
//! The Unix suites' harness is `climon2-e2e`'s `support/pair.rs`; the two
//! share the link peers (`climon2-link-peers`), not this file.
use super::{Home, Package, TIMEOUT, enter, hub::Hub, wait};
use climon2_test_term::{HostModel, HostSettings, JobShape, Options, Terminal, controlled_pwsh};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    cell::Cell,
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Console::{
    AttachConsole, FreeConsole, GenerateConsoleCtrlEvent, SetConsoleCtrlHandler,
};

const ROWS: u16 = 24;
const COLS: u16 = 120;
/// The key bar of a relay nobody is linked to.
const KEYS: &str = " p Pair  f Forget  s Stop";

/// The relayed session's program: it titles itself [`RELAYED`], says
/// `RELAYED READY` and runs until `$Dir\finish` exists.
const SESSION: &str = r#"param($Dir)
$e = [char]27; $b = [char]7
[Console]::Write("$e]2;RELAYED$b")
[Console]::Write("RELAYED READY`r`n")
while (-not (Test-Path "$Dir\finish")) { Start-Sleep -Milliseconds 100 }
"#;

/// The title of the session every relay home starts with.
pub const RELAYED: &str = "RELAYED";

/// How long one whole Pair test may take outside every job.
const OUTSIDE: Duration = Duration::from_secs(300);

/// Runs `body` as the test `name` outside every job, through the relay its
/// binary declares with `climon2_test_term::outside_relay!`: cargo and the
/// CI runner run tests in a job that refuses breakaway, and a daemon must
/// leave every job, as it does under a real host.
pub fn outside(name: &str, body: impl FnOnce()) {
    if !climon2_test_term::rerun_outside(name, OUTSIDE) {
        body();
    }
}

/// The host model's settings, with no job around the shell.
fn hosted(model: HostModel) -> HostSettings {
    HostSettings {
        model,
        job: JobShape::None,
    }
}

/// A relay running from `pwsh` in a qualified host, in a home of its own
/// that has one live session.
pub struct RelayHome {
    /// First, so the relay's console goes before its home is checked and
    /// removed.
    terminal: Terminal,
    pub package: Package,
    pub home: Home,
    pwsh: PathBuf,
    model: HostModel,
    /// What the outer `pwsh` runs to start the relay, before `--listen`.
    program: &'static str,
    /// What the relay's environment adds, such as a test hook it reads.
    env: Vec<(String, String)>,
    listen: SocketAddr,
    session: String,
}

impl RelayHome {
    /// Starts a headless session, then `c2 relay` on any loopback port under
    /// `model`, and waits until the relay shows the address it listens on;
    /// `None` where `pwsh` is missing locally.
    pub fn start(model: HostModel) -> Option<Self> {
        Self::start_in(model, Home::new(), "127.0.0.1:0")
    }

    /// As [`RelayHome::start`], listening on `listen`.
    pub fn start_on(model: HostModel, listen: &str) -> Option<Self> {
        Self::start_in(model, Home::new(), listen)
    }

    /// As [`RelayHome::start`], in the home `home`, listening on `listen`.
    pub fn start_in(model: HostModel, home: Home, listen: &str) -> Option<Self> {
        Self::started(model, home, "c2 relay", listen, Vec::new())
    }

    /// As [`RelayHome::start`], but the relay runs inside a session of its
    /// own at depth 1, as `c2 exec c2 relay` starts it.
    pub fn start_in_session(model: HostModel) -> Option<Self> {
        Self::started(
            model,
            Home::new(),
            "c2 exec c2 relay",
            "127.0.0.1:0",
            Vec::new(),
        )
    }

    /// As [`RelayHome::start`], with `config` as the relay home's
    /// `config.jsonc`, written before anything runs there, and `env` set
    /// for the relay, such as a test hook it reads.
    pub fn start_configured(model: HostModel, config: &str, env: &[(&str, &str)]) -> Option<Self> {
        let home = Home::new();
        fs::create_dir_all(home.home()).unwrap();
        fs::write(home.home().join("config.jsonc"), config).unwrap();
        let env = env
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Self::started(model, home, "c2 relay", "127.0.0.1:0", env)
    }

    fn started(
        model: HostModel,
        home: Home,
        program: &'static str,
        listen: &str,
        env: Vec<(String, String)>,
    ) -> Option<Self> {
        let pwsh = controlled_pwsh()?;
        let package = Package::new();
        fs::create_dir_all(work(&home)).unwrap();
        let session = headless(&package, &home, &pwsh, SESSION);
        let launched = Launch {
            package: &package,
            home: &home,
            pwsh: &pwsh,
            model,
            program,
            env: &env,
        };
        let (terminal, listen) = launched.relay(listen);
        Some(Self {
            terminal,
            package,
            home,
            pwsh,
            model,
            program,
            env,
            listen,
            session,
        })
    }

    /// Where the home's session programs keep their files: each gets it as
    /// its one argument.
    pub fn work(&self) -> PathBuf {
        work(&self.home)
    }

    /// `pwsh` in the relay's home, outside any session, with the prompt
    /// `<prompt>> ` and the package on `PATH`.
    pub fn shell(&self, prompt: &str) -> portable_pty::CommandBuilder {
        self.home.pwsh(&self.package, &self.pwsh, prompt)
    }

    /// The host model the relay runs under.
    pub fn model(&self) -> HostModel {
        self.model
    }

    /// The headless session the home started with.
    pub fn session(&self) -> &str {
        &self.session
    }

    /// The address the relay listens on, as its screen shows it.
    pub fn listen(&self) -> SocketAddr {
        self.listen
    }

    /// Starts the relay again on the address it listened on, once it has
    /// stopped: its hub monitors redial.
    pub fn start_again(&mut self) {
        let listen = self.listen.to_string();
        self.start_again_on(&listen);
        assert_eq!(self.listen.to_string(), listen);
    }

    /// Starts the relay again, once it has stopped, listening on `listen`,
    /// as a relay moved to another address is.
    pub fn start_again_on(&mut self, listen: &str) {
        let launched = Launch {
            package: &self.package,
            home: &self.home,
            pwsh: &self.pwsh,
            model: self.model,
            program: self.program,
            env: &self.env,
        };
        let (terminal, address) = launched.relay(listen);
        self.terminal = terminal;
        self.listen = address;
    }

    /// Presses the pair key and gives the PIN the pair box shows, over the
    /// listen address as a hint: a new one, as minting again revokes the PIN
    /// shown before. The PIN is registered for the blanket checks.
    pub fn mint(&mut self) -> String {
        let before = pin_shown(&self.screen());
        self.terminal.send("p").unwrap();
        let hint = format!("│ Address {} (a hint)", self.listen);
        let minted = |screen: &str| {
            screen.contains(&hint)
                && pin_shown(screen).is_some_and(|pin| Some(&pin) != before.as_ref())
        };
        if self.terminal.wait_for_screen(TIMEOUT, minted).is_err() {
            panic!("no new PIN shown:\n{}", self.screen());
        }
        // A pseudoconsole repaints only the cells that change, so a PIN read
        // while it is drawn can be half old, half new: it is read until two
        // reads apart agree.
        let mut pin = pin_shown(&self.screen());
        loop {
            thread::sleep(Duration::from_millis(100));
            let again = pin_shown(&self.screen());
            if again == pin {
                break;
            }
            pin = again;
        }
        let pin = pin.unwrap();
        climon2_test_term::blanket::pin(&pin);
        pin
    }

    /// Waits until `text` shows on the relay's screen.
    pub fn wait_for(&mut self, text: &str) {
        wait(&mut self.terminal, &self.home, text);
    }

    /// Waits until `done` holds of the relay's whole screen.
    pub fn wait_for_screen(&mut self, done: impl Fn(&str) -> bool) {
        if self.terminal.wait_for_screen(TIMEOUT, done).is_err() {
            panic!("the relay's screen is {:?}", self.screen());
        }
    }

    pub fn screen(&self) -> String {
        self.terminal.screen()
    }

    /// Row `row` of the relay's screen, without trailing blanks.
    pub fn row(&self, row: usize) -> String {
        self.terminal.row(row).trim_end().to_owned()
    }

    /// Whether the relay's console has rung its bell.
    pub fn rang(&self) -> bool {
        self.terminal
            .host_signals()
            .contains(&climon2_test_term::HostSignal::Bell)
    }

    /// Starts another headless session in the relay's home running the
    /// `pwsh` script `script`, which gets the work folder as its one
    /// argument and must end once that holds `finish`; its id.
    pub fn headless(&self, script: &str) -> String {
        headless(&self.package, &self.home, &self.pwsh, script)
    }

    /// Stops the relay from its menu and starts it again on the address it
    /// listened on: every link to it drops, and its hub monitors redial.
    /// `between` runs while it is stopped.
    pub fn restart(&mut self, between: impl FnOnce()) {
        self.press_stop();
        self.exited(0);
        between();
        self.start_again();
    }

    /// Forgets, from the relay's forget box, the hub monitor whose key
    /// fingerprint starts with `print`: opens the box, moves the highlight
    /// down to it, chooses it, moves to Forget and confirms.
    pub fn forget(&mut self, print: &str) {
        self.press("f");
        self.wait_for("┌ Forget a hub monitor ");
        let highlighted = |screen: &str| {
            let lines: Vec<_> = screen.lines().collect();
            lines
                .windows(2)
                .any(|pair| pair[0].contains("│ > ") && pair[1].contains(print))
        };
        let deadline = Instant::now() + TIMEOUT;
        while !highlighted(&self.screen()) {
            assert!(Instant::now() < deadline, "{}", self.screen());
            self.press("\x1b[B");
            thread::sleep(Duration::from_millis(300));
        }
        self.press("\r");
        self.wait_for("│ Are you sure you want to forget ");
        self.press("\x1b[C");
        self.wait_for("│   Cancel     [ Forget ]");
        self.press("\r");
        let deadline = Instant::now() + TIMEOUT;
        while self.screen().contains("Are you sure") {
            assert!(Instant::now() < deadline, "{}", self.screen());
            thread::sleep(Duration::from_millis(20));
        }
    }

    /// Kills the relay outright with `TerminateProcess`, as a crash or a
    /// power loss ends it: it leaves nothing and closes nothing
    /// deliberately.
    pub fn kill(&mut self) {
        climon2_test_term::end_process(self.pid());
        self.exited(1);
    }

    /// Types `keys` at the relay's console.
    pub fn press(&mut self, keys: &str) {
        self.terminal.send(keys).unwrap();
    }

    /// Presses the stop key, and confirms the stop if the relay asks, as it
    /// does while a hub monitor is linked (RT13).
    pub fn press_stop(&mut self) {
        self.terminal.send("s").unwrap();
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let screen = self.screen();
            if screen.contains("┌ Stop the relay? ") {
                self.terminal.send("\x1b[C").unwrap();
                self.wait_for("│   Cancel     [ Stop ]");
                self.terminal.send("\r").unwrap();
                return;
            }
            if screen.contains("OUTER-STATUS=") {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the relay neither stopped nor asked:\n{screen}"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Waits for the outer shell to say the relay exited with `status`.
    pub fn exited(&mut self, status: u32) {
        // A relay killed mid-redraw leaves the cursor where its last write
        // did, so `pwsh` may print the status across the end of a row: the
        // rows are read as one line, as a wrapped row fills to its edge.
        let text = format!("OUTER-STATUS={status}");
        self.wait_for_screen(|screen| screen.replace('\n', "").contains(&text));
    }

    /// The relay's process, by the note on its home's lock.
    pub fn pid(&self) -> u32 {
        let note = fs::read_to_string(self.home.home().join(r"links\relay.lock")).unwrap();
        let pid = note.trim_start_matches("pid ").split(',').next().unwrap();
        pid.parse()
            .unwrap_or_else(|_| panic!("the lock's note names no pid: {note:?}"))
    }

    /// Sends the relay's console `event` (`CTRL_C_EVENT` or
    /// `CTRL_BREAK_EVENT`) from a copy of this test binary, whose
    /// `climon2_interrupter` test must call [`interrupter`].
    pub fn interrupt(&self, event: u32) {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "climon2_interrupter", "--nocapture"])
            .env(INTERRUPTER, format!("{} {event}", self.pid()))
            .status()
            .unwrap();
        assert!(status.success(), "the interrupter: {status}");
    }

    /// Closes the relay's console, as its user closing the window does.
    pub fn close(&mut self) {
        self.terminal.close();
    }

    /// Stops the relay from its menu, which ends with 0, then ends the
    /// home's session.
    pub fn stop(mut self) {
        self.press_stop();
        self.exited(0);
        self.finish();
    }

    /// Ends the home's session, once the relay has ended.
    pub fn finish(self) {
        fs::write(work(&self.home).join("finish"), b"").unwrap();
        let deadline = Instant::now() + TIMEOUT;
        while !self.home.sessions().is_empty() {
            assert!(Instant::now() < deadline, "the relayed session never ended");
            thread::sleep(Duration::from_millis(100));
        }
    }
}

/// What starting a relay needs.
struct Launch<'a> {
    package: &'a Package,
    home: &'a Home,
    pwsh: &'a Path,
    model: HostModel,
    program: &'a str,
    env: &'a [(String, String)],
}

impl Launch<'_> {
    /// The relay's program with `--listen <listen>`, run by an outer `pwsh`
    /// under the model, which then says what it exited with, once the relay
    /// has drawn its listening screen; and the address that screen shows.
    fn relay(&self, listen: &str) -> (Terminal, SocketAddr) {
        let mut shell = self.home.pwsh(self.package, self.pwsh, "OUTER");
        for (name, value) in self.env {
            shell.env(name, value);
        }
        let settings = hosted(self.model);
        let mut terminal =
            Terminal::spawn_hosted(shell, ROWS, COLS, Options::default(), settings).unwrap();
        wait(&mut terminal, self.home, "OUTER> ");
        let line = format!(
            "{} --listen {listen}; \"OUTER-STATUS=$LASTEXITCODE\"",
            self.program
        );
        enter(&mut terminal, &line);
        // The address comes from the very screen the wait matched: the
        // pseudoconsole may repaint before a second read, and can draw the
        // key bar before the detail row.
        let shown = Cell::new(None);
        let whole = |screen: &str| {
            let rows: Vec<_> = screen.lines().map(str::trim_end).collect();
            let drawn = rows.first() == Some(&" Listening") && rows.last() == Some(&KEYS);
            let address = rows.get(1).and_then(|detail| listen_address(detail));
            shown.set(address.filter(|_| drawn));
            shown.get().is_some()
        };
        if let Err(error) = terminal.wait_for_screen(TIMEOUT, whole) {
            panic!("{error}\nLOGS:\n{}", self.home.logs());
        }
        (terminal, shown.get().expect("the matched screen showed it"))
    }
}

/// The listen address a relay's detail row starts with.
pub fn listen_address(detail: &str) -> Option<SocketAddr> {
    detail.trim().split(" · ").next()?.parse().ok()
}

/// The PIN the pair box on `screen` shows, if it is open.
fn pin_shown(screen: &str) -> Option<String> {
    let at = screen.find("│ PIN ")? + "│ PIN ".len();
    screen.get(at..at + 9).map(str::to_owned)
}

/// Where the relayed session's program keeps its files.
fn work(home: &Home) -> PathBuf {
    home.0.path().join("work")
}

/// A headless session in the relay's home running the `pwsh` script
/// `script` with the work folder as its one argument, by its id: a real
/// session daemon behind the relay. The script must end once the work
/// folder holds `finish`.
fn headless(package: &Package, home: &Home, pwsh: &Path, script: &str) -> String {
    let count = fs::read_dir(work(home)).unwrap().count();
    let file = work(home).join(format!("session-{count}.ps1"));
    fs::write(&file, script).unwrap();
    let mut command = Command::new(package.launcher());
    let output = climon2_test_term::process_outside_any_session(&mut command)
        .args(["exec", "--headless"])
        .arg(pwsh)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&file)
        .arg(work(home))
        .env("CLIMON2_HOME", home.home())
        .env("LOCALAPPDATA", home.local())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{output:?}
{}",
        home.logs()
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// `c2 m p <address>` run by an outer `pwsh` under `model` in `hub`'s home,
/// which then says what it exited with, once it prompts for the PIN.
pub fn pair_in_terminal(hub: &Hub, model: HostModel, address: &str) -> Terminal {
    let pwsh = controlled_pwsh().expect("the hub has pwsh");
    let shell = hub.home.pwsh(&hub.package, &pwsh, "OUTER");
    let mut terminal =
        Terminal::spawn_hosted(shell, ROWS, COLS, Options::default(), hosted(model)).unwrap();
    wait(&mut terminal, &hub.home, "OUTER> ");
    enter(
        &mut terminal,
        &format!("c2 m p {address}; \"OUTER-STATUS=$LASTEXITCODE\""),
    );
    wait(&mut terminal, &hub.home, "PIN: ");
    terminal
}

/// Set in the copy of a test binary that sends the console of the process
/// it names a console event: `<pid> <event>`.
const INTERRUPTER: &str = "CLIMON2_TEST_INTERRUPT_CONSOLE_OF";

/// In the copy [`RelayHome::interrupt`] starts: joins the console of the
/// process `INTERRUPTER` names, ignoring its events itself, and sends every
/// process on it the event, as a program on that console may. A host may
/// have no key for Ctrl+Break (the VS Code model has none), so the event is
/// sent rather than typed. Elsewhere it does nothing.
pub fn interrupter() {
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

/// The contents of every general log `home` wrote whose name starts with
/// `role`.
pub fn logged(home: &Home, role: &str) -> String {
    let general = home.home().join(r"logs\general");
    let logs = fs::read_dir(general)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().path());
    logs.filter(|path| {
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(role)
    })
    .map(|path| fs::read_to_string(path).unwrap_or_default())
    .collect()
}

/// How many times `home`'s `role` logs say `text`.
pub fn times(home: &Home, role: &str, text: &str) -> usize {
    logged(home, role).matches(text).count()
}

/// Waits until `home`'s `role` logs say `text` `count` times.
pub fn says(home: &Home, role: &str, text: &str, count: usize) {
    let deadline = Instant::now() + TIMEOUT;
    while times(home, role, text) < count {
        assert!(
            Instant::now() < deadline,
            "{text:?} logged {} times, not {count}:\n{}",
            times(home, role, text),
            logged(home, role)
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// The file `name` of `home`'s `links\` folder, parsed, if it exists.
pub fn links_file(home: &Home, name: &str) -> Option<Value> {
    let text = fs::read(home.home().join("links").join(name)).ok()?;
    Some(serde_json::from_slice(&text).unwrap())
}

/// The key fingerprint of the key written as 64 hexadecimal digits: the
/// first 16 bytes of its SHA-256, as colon-joined groups of four lowercase
/// hexadecimal digits.
pub fn fingerprint(hex: &str) -> String {
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect();
    let digest = Sha256::digest(&bytes);
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let groups: Vec<_> = hex
        .as_bytes()
        .chunks(4)
        .map(|group| std::str::from_utf8(group).unwrap())
        .collect();
    groups.join(":")
}

/// This machine's DNS host name, which both sides suggest as their name.
pub fn host_name() -> String {
    let output = Command::new("hostname").output().unwrap();
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

/// The pairing messages in `bytes`: each a big-endian `u16` length and that
/// many bytes, as the pairing pages lay them out. `bytes` must hold whole
/// messages only.
pub fn messages(mut bytes: &[u8]) -> Vec<usize> {
    let mut lengths = Vec::new();
    while let [high, low, rest @ ..] = bytes {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        assert!(rest.len() >= length, "a partial message: {bytes:?}");
        lengths.push(length);
        bytes = &rest[length..];
    }
    assert!(bytes.is_empty(), "a stray byte");
    lengths
}
