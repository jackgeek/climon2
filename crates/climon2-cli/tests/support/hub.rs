//! A hub monitor on Windows (#549): the installed product in a home of its
//! own, paired by `c2 monitor pair` with link peer stand-ins, and run as
//! `c2 m` from `pwsh` in a qualified host. Every wait reads what it needs
//! from the very screen it matched: a pseudoconsole may repaint between two
//! reads.
use super::{Home, Package, drawer, enter, wait};
#[allow(unused_imports)]
pub use climon2_test_term::dialog::LINKS;
use climon2_test_term::{
    HostModel, HostSettings, JobShape, Key, Modifiers, Options, Terminal, controlled_pwsh,
};
use std::{
    cell::RefCell,
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
};

/// A hub monitor's terminal: wide enough that its status bar shows the
/// control beside a remote session's machine and long command label
/// (#855: a bar too narrow drops its items from the end), and that its
/// large sessions drawer is as wide as it gets, 110 cells (#1484), and
/// shows those labels whole. The packaged suites' hub monitor is as wide.
const ROWS: u16 = 30;
const COLS: u16 = 300;

/// The line a remote session prints once sized to a hub monitor's whole
/// host but its status bar.
pub fn hub_size() -> String {
    format!("SIZE {} {COLS}", ROWS - 1)
}

/// The cells inside a framed hub monitor's links dialog, between the
/// spaces beside its line: at most 92 cells wide (#1484).
pub fn dialog_room() -> usize {
    usize::from(COLS - 2).min(92) - 4
}

/// A links table row whose cells are `cells`, padded as a framed hub
/// monitor's dialog pads them: NAME takes 20 cells, STATE 14, VERSION 14
/// and LAST LINKED 11, two apart, and ADDRESS the rest. Every state but
/// `Linked` is a status label, padded one space each side (#1473).
pub fn table_row(cells: &[&str]) -> String {
    let widths = [20, 14, 14, dialog_room() - (20 + 14 + 14 + 11 + 4 * 2), 11];
    let shown = |(at, (cell, width)): (usize, (&&str, usize))| {
        let label = at == 1 && !["Linked", "STATE"].contains(cell);
        let pad = ["", " "][usize::from(label)];
        format!("{:width$}", format!("{pad}{cell}{pad}"))
    };
    let padded: Vec<_> = cells.iter().zip(widths).enumerate().map(shown).collect();
    padded.join("  ").trim_end().to_owned()
}

/// The preference file a release writes once Don't show again is checked,
/// with chrome off, or on for a framed hub monitor.
const SUPPRESSED: [&str; 2] = [
    "version = 1\nfirst_run_hint_shown = true\nchrome = false\n",
    "version = 1\nfirst_run_hint_shown = true\n",
];

/// A local session program: it reports `working`, titles itself `$Name`,
/// says `$Name READY`, and runs until `$Dir\finish` exists.
const LOCAL: &str = r#"param($Name, $Dir)
$e = [char]27; $b = [char]7
[Console]::Write("$e]7501;state=working$e\")
[Console]::Write("$e]2;$Name$b")
[Console]::Write("$Name READY`r`n")
while (-not (Test-Path "$Dir\finish")) { Start-Sleep -Milliseconds 100 }
"#;

/// Presses a bare Escape, which a modal takes once the next byte arrives:
/// here a focus report, which is never a key. ConPTY drops a raw Escape
/// byte when a focus report is right behind it in one read (#1853), so the
/// Escape goes as a sequence of its own, as each real host sends it to the
/// monitor: Windows Terminal as win32-input-mode key records, and VS Code
/// as the kitty keyboard protocol's `CSI 27 u`, once the monitor has turned
/// that on. Until then, or if the host's answer came after the monitor's
/// 1 second wait for it, VS Code's goes as key records too, so a slow
/// machine loses none. Nothing waits for the pseudoconsole to read the
/// Escape: a host that asks its input pipe how much is unread waits as long
/// as the pseudoconsole's own read of that pipe does, which with nothing
/// more sent is forever.
pub fn escape(terminal: &mut Terminal) {
    if terminal.disambiguates_escape() {
        terminal.press(Key::Escape, Modifiers::NONE).unwrap();
    } else {
        terminal
            .press_as_record(Key::Escape, Modifiers::NONE)
            .unwrap();
    }
    terminal.send("\x1b[I").unwrap();
}

/// A hub monitor's product, home and the controlled `pwsh`.
pub struct Hub {
    pub package: Package,
    pub home: Home,
    pwsh: PathBuf,
    /// The `monitor` settings each monitor started here is given.
    monitor: RefCell<serde_json::Value>,
}

impl Hub {
    /// A hub monitor without its first-run toast, with chrome and key
    /// hints off, its `monitor` settings `monitor` adds; `None` where
    /// `pwsh` is missing locally.
    pub fn new(monitor: serde_json::Value) -> Option<Self> {
        Self::new_in(monitor, Home::new())
    }

    /// [`Hub::new`] in the home `home`.
    pub fn new_in(monitor: serde_json::Value, home: Home) -> Option<Self> {
        let pwsh = controlled_pwsh()?;
        let package = Package::new();
        fs::create_dir_all(home.home()).unwrap();
        fs::create_dir_all(work(&home)).unwrap();
        fs::write(work(&home).join("local.ps1"), LOCAL).unwrap();
        let hub = Self {
            package,
            home,
            pwsh,
            monitor: RefCell::new(monitor),
        };
        hub.configure(false);
        Some(hub)
    }

    /// Gives each monitor started from now on the `monitor` settings
    /// `monitor`, in place of those the hub was made with.
    pub fn reconfigure(&self, monitor: serde_json::Value) {
        *self.monitor.borrow_mut() = monitor;
        self.configure(false);
    }

    /// Writes the home's preferences and `config.toml` for a monitor with
    /// chrome and key hints on if `chrome`, and off otherwise: the links
    /// dialog has its frame and key bar only with both on (#863).
    fn configure(&self, chrome: bool) {
        let home = self.home.home();
        let preferences = SUPPRESSED[usize::from(chrome)];
        fs::write(home.join("monitor-preferences.toml"), preferences).unwrap();
        let tui = serde_json::json!({ "show_key_hints": chrome, "show_tips": false });
        let config = serde_json::json!({ "monitor": *self.monitor.borrow(), "tui": tui });
        fs::write(home.join("config.toml"), toml::to_string(&config).unwrap()).unwrap();
    }

    /// `c2 <args>` in the hub's home, outside any session, with `stdin` on
    /// a pipe.
    pub fn c2(&self, args: &[&str], stdin: &str) -> Output {
        self.c2_with(args, stdin, &[])
    }

    /// [`Hub::c2`], with the environment `env` adds.
    pub fn c2_with(&self, args: &[&str], stdin: &str, env: &[(&str, &str)]) -> Output {
        let mut command = Command::new(self.package.launcher());
        climon2_test_term::process_outside_any_session(&mut command)
            .args(args)
            .envs(env.iter().copied())
            .env("CLIMON2_HOME", self.home.home())
            .env("LOCALAPPDATA", self.home.local())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let ended = climon2_test_term::give_up::poll_for(|| child.try_wait().unwrap());
        if ended.is_none() {
            child.kill().unwrap();
            panic!("c2 {args:?} was still running when the test gave up");
        }
        child.wait_with_output().unwrap()
    }

    /// `c2 <args>`, which must succeed; what it printed.
    pub fn ran(&self, args: &[&str]) -> String {
        let output = self.c2(args, "");
        assert_eq!(output.status.code(), Some(0), "c2 {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Pairs with the relay at `address` from `pin`, as `c2 monitor pair`
    /// does with the PIN piped; what it printed.
    pub fn pair(&self, address: &str, pin: &str) -> String {
        let output = self.c2(&["monitor", "pair", address], &format!("{pin}\n"));
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    /// Pairs with the stand-in relay at `address` from `pin`, then names it
    /// `name` in place of the `stand-in` it suggests.
    pub fn paired(&self, address: &str, pin: &str, name: &str) {
        self.pair(address, pin);
        self.ran(&["monitor", "edit", "stand-in", "--name", name]);
    }

    /// The store's `relays.json`.
    pub fn relays(&self) -> serde_json::Value {
        let text = fs::read_to_string(self.home.home().join(r"links\relays.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    /// Starts a local kept session titled `name`, and returns its id.
    pub fn local(&self, name: &str) -> String {
        let mut command = Command::new(self.package.launcher());
        let output = climon2_test_term::process_outside_any_session(&mut command)
            .args(["exec", "--detached"])
            .arg(&self.pwsh)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(work(&self.home).join("local.ps1"))
            .arg(name)
            .arg(work(&self.home))
            .env("CLIMON2_HOME", self.home.home())
            .env("LOCALAPPDATA", self.home.local())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}\n{}", self.home.logs());
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// `c2 m` from `pwsh` under `model`, with chrome and key hints off and
    /// its large sessions drawer open.
    pub fn monitor(&self, model: HostModel) -> Terminal {
        self.monitor_logging(model, None)
    }

    /// [`Hub::monitor`] with chrome and key hints on, so the links dialog
    /// has its frame and key bar and a test can find them (#863).
    pub fn framed(&self, model: HostModel) -> Terminal {
        self.framed_with(model, &[])
    }

    /// [`Hub::framed`], with the environment `env` adds.
    pub fn framed_with(&self, model: HostModel, env: &[(&str, &str)]) -> Terminal {
        self.configure(true);
        self.spawn(model, env)
    }

    /// [`Hub::monitor`], logging at `level` (`CLIMON2_LOG`) when one is
    /// given.
    pub fn monitor_logging(&self, model: HostModel, level: Option<&str>) -> Terminal {
        let level = level.map(|level| ("CLIMON2_LOG", level));
        self.monitor_with(model, level.as_slice())
    }

    /// [`Hub::monitor`], with the environment `env` adds, such as a test
    /// hook the monitor reads.
    pub fn monitor_with(&self, model: HostModel, env: &[(&str, &str)]) -> Terminal {
        self.configure(false);
        self.spawn(model, env)
    }

    /// `c2 m` from `pwsh` under `model` as the home is configured, with
    /// the environment `env` adds, once its large sessions drawer is open.
    fn spawn(&self, model: HostModel, env: &[(&str, &str)]) -> Terminal {
        let mut shell = self.home.pwsh(&self.package, &self.pwsh, "OUTER");
        for (name, value) in env {
            shell.env(name, value);
        }
        let settings = HostSettings {
            model,
            job: JobShape::None,
        };
        let mut terminal =
            Terminal::spawn_hosted(shell, ROWS, COLS, Options::default(), settings).unwrap();
        wait(&mut terminal, &self.home, "OUTER> ");
        enter(&mut terminal, "c2 m; \"OUTER-STATUS=$LASTEXITCODE\"");
        // Keys typed before the monitor owns the console would reach the shell.
        let opened = terminal.wait_for_screen(owns_the_console);
        if let Err(error) = opened {
            panic!("{error}\nLOGS:\n{}", self.home.logs());
        }
        drawer::open(&mut terminal);
        terminal
    }

    /// Leaves the monitor with prefix+x, which ends with status 0, and
    /// checks its terminal output for secrets (SEC-10).
    pub fn leave(&self, mut terminal: Terminal) {
        terminal.send("\x1dx").unwrap();
        wait(&mut terminal, &self.home, "OUTER-STATUS=0");
        climon2_test_term::blanket::check_output(&self.home.home(), &terminal.received());
    }

    /// Every general log the home holds.
    pub fn general_logs(&self) -> String {
        let general = self.home.home().join(r"logs\general");
        let logs = fs::read_dir(general).into_iter().flatten();
        logs.map(|log| fs::read_to_string(log.unwrap().path()).unwrap())
            .collect()
    }

    /// Ends every local session program; their daemons end with them.
    pub fn finish(&self) {
        fs::write(work(&self.home).join("finish"), b"").unwrap();
        climon2_test_term::give_up::poll_for(|| self.home.sessions().is_empty().then_some(()));
    }
}

/// Whether `screen` is a monitor's: its status bar, or with chrome on its
/// status drawer's inside row, shows the key mode, which it always does
/// (#855), and which no shell line here says.
pub fn owns_the_console(screen: &str) -> bool {
    let mode = |row: &str| row.contains("   Direct") || row.contains("   Prefixed");
    screen.lines().take(2).any(mode)
}

/// Where the local session programs keep their files.
fn work(home: &Home) -> PathBuf {
    home.0.path().join("work")
}

/// The large sessions drawer's rows on `screen` once it is drawn whole,
/// without the hub monitor's status strip; none while it is closed or half
/// drawn.
pub fn rows(screen: &str) -> Option<Vec<String>> {
    drawer::large(screen).map(|large| large.texts())
}

/// The status strip of a hub monitor's large drawer on `screen`, once it
/// is drawn whole: its last line, which starts with a relay's state mark
/// (#511).
pub fn strip(screen: &str) -> Option<String> {
    drawer::large(screen)?.strip
}

/// Whether the status bar or drawer title `top` starts with the session
/// label `label`, after the `machine: ` a remote session's label takes
/// (#855).
pub fn names(top: &str, label: &str) -> bool {
    let remote = top
        .split_once(": ")
        .is_some_and(|(machine, rest)| !machine.contains(' ') && rest.starts_with(label));
    top.starts_with(label) || remote
}

/// Whether `row` holds each of `texts`, the last one first.
fn holds(row: &str, texts: &[&str]) -> bool {
    let mut rest = row;
    texts.iter().rev().all(|text| match rest.find(text) {
        Some(at) => {
            rest = &rest[at + text.len()..];
            true
        }
        None => false,
    })
}

/// Waits until the large drawer lists exactly one row with each of `wanted`'s
/// texts and no other row, and gives the rows of the screen that listed them
/// (#1170). A row's texts are its status, its machine and its title, those
/// that matter: the row draws them the other way about, from its title to
/// its status (#1490).
pub fn lists(terminal: &mut Terminal, wanted: &[&[&str]]) -> Vec<String> {
    let listed = |screen: &str| {
        rows(screen).filter(|rows| {
            rows.len() == wanted.len()
                && wanted
                    .iter()
                    .all(|texts| rows.iter().filter(|row| holds(row, texts)).count() == 1)
        })
    };
    // The links dialog does not open over the large drawer (KEY-04, #851),
    // so once it closes the drawer is opened again; over an open drawer or
    // dialog Ctrl+G does nothing.
    if rows(&terminal.screen()).is_none() {
        terminal.send("\x07").unwrap();
    }
    super::found(terminal, listed).unwrap_or_else(|_| {
        panic!(
            "wanted {wanted:?}, listed:\n{}\nLOGS:\n{}",
            terminal.screen(),
            super::evidence()
        )
    })
}

/// Waits until the large drawer's strip starts with `said`.
pub fn strip_says(terminal: &mut Terminal, said: &str) {
    let explained = |screen: &str| strip(screen).is_some_and(|strip| strip.starts_with(said));
    if terminal.wait_for_screen(explained).is_err() {
        panic!(
            "{said:?} never in the strip:\n{}\nLOGS:\n{}",
            terminal.screen(),
            super::evidence()
        );
    }
}

/// Waits until `text` shows.
pub fn shows(terminal: &mut Terminal, text: &str) {
    if terminal.wait_for_text(text).is_err() {
        panic!(
            "{text:?} never shown:\n{}\nLOGS:\n{}",
            terminal.screen(),
            super::evidence()
        );
    }
}

/// The lines inside the box on `screen` whose top border starts with
/// `title`, without its borders or the spaces that pad them; none while it
/// is not drawn whole. The links dialog ([`LINKS`]) has a rounded border
/// and its forms are inside it; the forget confirmation's is square.
pub fn boxed(screen: &str, title: &str) -> Option<Vec<String>> {
    climon2_test_term::dialog::boxed(screen, title)
}

/// Whether `screen` shows the links dialog's top border.
pub fn dialog_shown(screen: &str) -> bool {
    screen.contains("╭─ links ")
}

/// Waits until the box titled `title` holds a line starting with each of
/// `wanted`, and gives its lines from the very screen that did.
pub fn in_box(terminal: &mut Terminal, title: &str, wanted: &[&str]) -> Vec<String> {
    let matched = RefCell::new(Vec::new());
    let found = |screen: &str| {
        let Some(lines) = boxed(screen, title) else {
            return false;
        };
        let all = wanted
            .iter()
            .all(|text| lines.iter().any(|line| line.starts_with(text)));
        if all {
            *matched.borrow_mut() = lines;
        }
        all
    };
    if terminal.wait_for_screen(found).is_err() {
        panic!(
            "{wanted:?} never in {title:?}:\n{}\nLOGS:\n{}",
            terminal.screen(),
            super::evidence()
        );
    }
    matched.into_inner()
}
