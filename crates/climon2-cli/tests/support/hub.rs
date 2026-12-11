//! A hub monitor on Windows (#549): the installed product in a home of its
//! own, paired by `c2 monitor pair` with link peer stand-ins, and run as
//! `c2 m` from `pwsh` in a qualified host. Every wait reads what it needs
//! from the very screen it matched: a pseudoconsole may repaint between two
//! reads.
use super::{Home, Package, TIMEOUT, enter, wait};
use climon2_test_term::{HostModel, HostSettings, JobShape, Options, Terminal, controlled_pwsh};
use std::{
    cell::RefCell,
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

const ROWS: u16 = 30;
const COLS: u16 = 120;

/// The preference file a release writes once Don't show again is checked.
const SUPPRESSED: &str = "version = 1\nfirst_run_hint_shown = true\n";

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
/// here a focus report, which is never a key. The pseudoconsole parses its
/// input as it arrives, and reads an Escape with a sequence right behind it
/// in one write as something else, so the two go apart.
pub fn escape(terminal: &mut Terminal) {
    terminal.send("\x1b").unwrap();
    thread::sleep(Duration::from_millis(150));
    terminal.send("\x1b[I").unwrap();
}

/// A hub monitor's product, home and the controlled `pwsh`.
pub struct Hub {
    pub package: Package,
    pub home: Home,
    pwsh: PathBuf,
}

impl Hub {
    /// A hub monitor without its key introduction or key hints, its
    /// `monitor` settings `monitor` adds; `None` where `pwsh` is missing
    /// locally.
    pub fn new(monitor: serde_json::Value) -> Option<Self> {
        Self::new_in(monitor, Home::new())
    }

    /// [`Hub::new`] in the home `home`.
    pub fn new_in(monitor: serde_json::Value, home: Home) -> Option<Self> {
        let pwsh = controlled_pwsh()?;
        let package = Package::new();
        fs::create_dir_all(home.home()).unwrap();
        fs::write(home.home().join("monitor-preferences.toml"), SUPPRESSED).unwrap();
        let config = serde_json::json!({ "monitor": monitor, "tui": { "show_key_hints": false } });
        let config = toml::to_string(&config).unwrap();
        fs::write(home.home().join("config.toml"), config).unwrap();
        fs::create_dir_all(work(&home)).unwrap();
        fs::write(work(&home).join("local.ps1"), LOCAL).unwrap();
        Some(Self {
            package,
            home,
            pwsh,
        })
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
        let deadline = Instant::now() + TIMEOUT * 2;
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                child.kill().unwrap();
                panic!("c2 {args:?} was still running after {:?}", TIMEOUT * 2);
            }
            thread::sleep(Duration::from_millis(10));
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

    /// `c2 m` from `pwsh` under `model`, with its selector open.
    pub fn monitor(&self, model: HostModel) -> Terminal {
        self.monitor_logging(model, None)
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
        let opened = terminal.wait_for_screen(TIMEOUT, |screen| {
            screen.lines().next().is_some_and(|row| {
                row.starts_with("No session selected") || row.trim_end().ends_with("s: sessions")
            })
        });
        if let Err(error) = opened {
            panic!("{error}\nLOGS:\n{}", self.home.logs());
        }
        terminal.send("\x1dg").unwrap();
        wait(&mut terminal, &self.home, "╟");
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
        let deadline = Instant::now() + TIMEOUT;
        while !self.home.sessions().is_empty() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Where the local session programs keep their files.
fn work(home: &Home) -> PathBuf {
    home.0.path().join("work")
}

/// The selector's rows on `screen` once it is drawn whole, without the
/// hub monitor's status strip.
pub fn rows(screen: &str) -> Option<Vec<String>> {
    let lines = interior(screen)?;
    Some(
        lines
            .into_iter()
            .filter(|row| !row.is_empty() && !is_strip(row))
            .collect(),
    )
}

/// The status strip of a hub monitor's selector on `screen`, once it is
/// drawn whole: the line that starts with a relay's state mark (#511).
pub fn strip(screen: &str) -> Option<String> {
    interior(screen)?.into_iter().find(|line| is_strip(line))
}

/// Whether a line inside the selector is its status strip.
fn is_strip(line: &str) -> bool {
    line.starts_with(['●', '○'])
}

/// What lies inside the selector's side borders on each line between its
/// separator and its bottom border, once it is drawn whole.
fn interior(screen: &str) -> Option<Vec<String>> {
    let below = screen
        .lines()
        .skip_while(|line| !line.contains('╟'))
        .skip(1);
    let mut lines = Vec::new();
    for line in below {
        if line.contains('╚') {
            return Some(lines);
        }
        let Some(start) = line.find('║') else {
            continue;
        };
        let start = start + '║'.len_utf8();
        let end = line[start..].rfind('║')? + start;
        lines.push(line[start..end].trim_end().to_owned());
    }
    None
}

/// Whether `row` holds each of `texts`, in order.
fn holds(row: &str, texts: &[&str]) -> bool {
    let mut rest = row;
    texts.iter().all(|text| match rest.find(text) {
        Some(at) => {
            rest = &rest[at + text.len()..];
            true
        }
        None => false,
    })
}

/// Waits until the selector lists exactly one row with each of `wanted`'s
/// texts, each row's texts in order, and no other row.
pub fn lists(terminal: &mut Terminal, wanted: &[&[&str]]) {
    let listed = |screen: &str| {
        rows(screen).is_some_and(|rows| {
            rows.len() == wanted.len()
                && wanted
                    .iter()
                    .all(|texts| rows.iter().filter(|row| holds(row, texts)).count() == 1)
        })
    };
    // The links dialog no longer opens over the selector (KEY-04, #851), so
    // once it closes the selector is opened again; over an open selector or
    // dialog prefix+g does nothing.
    if rows(&terminal.screen()).is_none() {
        terminal.send("\x1dg").unwrap();
    }
    if terminal.wait_for_screen(TIMEOUT, listed).is_err() {
        panic!(
            "wanted {wanted:?}, listed:\n{}\nLOGS:\n{}",
            terminal.screen(),
            super::evidence()
        );
    }
}

/// Waits until the selector's strip starts with `said`.
pub fn strip_says(terminal: &mut Terminal, said: &str) {
    let explained = |screen: &str| strip(screen).is_some_and(|strip| strip.starts_with(said));
    if terminal.wait_for_screen(TIMEOUT, explained).is_err() {
        panic!(
            "{said:?} never in the strip:\n{}\nLOGS:\n{}",
            terminal.screen(),
            super::evidence()
        );
    }
}

/// Waits until `text` shows.
pub fn shows(terminal: &mut Terminal, text: &str) {
    if terminal.wait_for_text(text, TIMEOUT).is_err() {
        panic!(
            "{text:?} never shown:\n{}\nLOGS:\n{}",
            terminal.screen(),
            super::evidence()
        );
    }
}

/// The lines inside the box on `screen` whose top border starts with
/// `title`, without its borders or the spaces that pad them; none while it
/// is not drawn whole.
pub fn boxed(screen: &str, title: &str) -> Option<Vec<String>> {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    let top = format!("┌{title}");
    let (row, left) = screen.lines().enumerate().find_map(|(row, line)| {
        let at = line.find(&top)?;
        Some((row, line[..at].chars().count()))
    })?;
    let right = (left + 1..lines[row].len()).find(|column| lines[row][*column] == '┐')?;
    let mut inside = Vec::new();
    for line in &lines[row + 1..] {
        match line.get(left) {
            Some('└') => return Some(inside),
            Some('│') if line.get(right) == Some(&'│') => {
                let text: String = line[left + 1..right].iter().collect();
                inside.push(text.trim().to_owned());
            }
            _ => return None,
        }
    }
    None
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
    if terminal.wait_for_screen(TIMEOUT, found).is_err() {
        panic!(
            "{wanted:?} never in {title:?}:\n{}\nLOGS:\n{}",
            terminal.screen(),
            super::evidence()
        );
    }
    matched.into_inner()
}
