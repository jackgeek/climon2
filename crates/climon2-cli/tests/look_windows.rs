//! #1509: the Windows forms of the monitor's new look
//! (docs/for-humans/windows/qualification.md, "The look's Windows forms").
//! Each scenario here is one whose outcome Windows could decide
//! differently: what the monitor writes and reads crosses ConPTY, its input
//! arrives as console records, and its files live in the Windows home. The
//! other scenarios of the look are shared code, which the Linux suites and
//! the monitor's own tests prove.
//!
//! The monitor is reached as `c2 m` through the installed launcher from
//! `pwsh`, under both host models where a scenario faces the terminal.
//! Chrome is on, as in a home with nothing saved.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Color, HostModel, HostSettings, JobShape, Options, Terminal, controlled_pwsh,
    give_up, rerun_outside,
};
use std::{fs, path::PathBuf, process::Command};
use support::{Home, Package, enter, wait};

climon2_test_term::outside_relay!();

const ROWS: u16 = 30;
const COLS: u16 = 120;

/// A preference file that only keeps the first-run toast away: chrome is
/// on, as in a home with nothing saved.
const INTRODUCED: &str = "version = 1\nfirst_run_hint_shown = true\n";

/// A session program: it reports `working`, says `$Name READY` and waits
/// until `$Dir\finish` exists.
const WAITING: &str = r#"param($Name, $Dir)
[Console]::Write("$([char]27)]7501;state=working$([char]27)\")
Write-Host "$Name READY"
while (-not (Test-Path "$Dir\finish")) { Start-Sleep -Milliseconds 50 }
"#;

/// A product, a home with chrome on and no first-run toast or tips, and
/// the controlled `pwsh`.
struct Look {
    package: Package,
    home: Home,
    pwsh: PathBuf,
}

impl Look {
    /// `None` where `pwsh` is missing locally.
    fn new() -> Option<Self> {
        let pwsh = controlled_pwsh()?;
        let (package, home) = (Package::new(), Home::new());
        fs::create_dir_all(home.home()).unwrap();
        fs::write(home.home().join("monitor-preferences.toml"), INTRODUCED).unwrap();
        fs::write(home.home().join("config.toml"), "tui.show_tips = false\n").unwrap();
        let look = Self {
            package,
            home,
            pwsh,
        };
        fs::create_dir_all(look.work()).unwrap();
        fs::write(look.work().join("waiting.ps1"), WAITING).unwrap();
        Some(look)
    }

    /// Where the session programs keep their files.
    fn work(&self) -> PathBuf {
        self.home.0.path().join("work")
    }

    /// Starts a kept session named `name` running `script` from the work
    /// folder, `c2 exec`'s `options` before the command.
    fn kept(&self, name: &str, options: &[&str], script: &str) {
        let launcher = self.package.launcher();
        let output = climon2_test_term::process_outside_any_session(&mut Command::new(launcher))
            .args(["exec", "--detached", "--name", name])
            .args(options)
            .arg(&self.pwsh)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(self.work().join(script))
            .arg(name)
            .arg(self.work())
            .env("CLIMON2_HOME", self.home.home())
            .env("LOCALAPPDATA", self.home.local())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}\n{}", self.home.logs());
    }

    /// `c2 m` in an outer `pwsh` under `model`, on a host with `options`
    /// and, for `COLORTERM`, `colorterm`. It waits until the monitor owns
    /// the console.
    fn monitor(&self, model: HostModel, options: Options, colorterm: Option<&str>) -> Terminal {
        let mut shell = self.home.pwsh(&self.package, &self.pwsh, "OUTER");
        match colorterm {
            Some(value) => shell.env("COLORTERM", value),
            None => shell.env_remove("COLORTERM"),
        }
        let settings = HostSettings {
            model,
            job: JobShape::None,
        };
        let mut terminal = Terminal::spawn_hosted(shell, ROWS, COLS, options, settings).unwrap();
        wait(&mut terminal, &self.home, "OUTER> ");
        enter(&mut terminal, "c2 m; \"OUTER-STATUS=$LASTEXITCODE\"");
        let opened = terminal.wait_for_screen(support::hub::owns_the_console);
        if let Err(error) = opened {
            panic!("{error}\nLOGS:\n{}", self.home.logs());
        }
        terminal
    }

    /// Waits until the monitor's log holds `text`.
    fn logged(&self, text: &str) {
        give_up::wait_for(text, || self.home.logs().contains(text).then_some(()));
    }

    /// Exits the monitor with prefix+x, waits until the outer shell says
    /// its status was 0, and ends every session.
    fn leave(&self, terminal: &mut Terminal) {
        terminal.send("\x1dx").unwrap();
        wait(terminal, &self.home, "OUTER-STATUS=0");
        fs::write(self.work().join("finish"), b"").unwrap();
        give_up::poll_for(|| self.home.sessions().is_empty().then_some(()));
    }
}

/// The foreground of each cell of `text` where the band, the host's first
/// row, shows it; none while it does not.
fn band_foregrounds(terminal: &Terminal, text: &str) -> Option<Vec<Color>> {
    let cells = terminal.cells(0);
    let row: String = cells.iter().map(|cell| cell.text.as_str()).collect();
    // The band's cells before a label are one byte each.
    let at = row.find(text)?;
    let label = cells.get(at..at + text.len())?;
    Some(label.iter().map(|cell| cell.foreground).collect())
}

/// A host whose bright black, `#303030`, is unreadable on its black
/// background, and one whose bright black, `#909090`, reads on it.
const UNREADABLE_HOST: &[(usize, [u8; 3])] = &[(8, [0x30; 3]), (257, [0; 3])];
const READABLE_HOST: &[(usize, [u8; 3])] = &[(8, [0x90; 3]), (257, [0; 3])];

/// A bright black session's label in the band of a monitor on a host that
/// answers its colour queries with `colours`: drawn in `wanted` once the
/// monitor has the host's answers, and still after a later frame.
fn bright_black_label_drawn(model: HostModel, colours: &'static [(usize, [u8; 3])], wanted: Color) {
    let Some(look) = Look::new() else {
        return;
    };
    look.kept("Alpha", &["--color", "bright-black"], "waiting.ps1");
    let options = Options {
        colours,
        ..Options::default()
    };
    let mut terminal = look.monitor(model, options, None);
    look.logged("host queries answered");
    // The queries crossed ConPTY to the host, whatever it answered.
    let asked = terminal.host_requests();
    for index in [8, 257] {
        let query = format!("ColorRequest({index})");
        assert!(asked.contains(&query), "{query} not among {asked:?}");
    }
    let drawn = |terminal: &Terminal| {
        band_foregrounds(terminal, "Alpha").is_some_and(|label| label == [wanted; 5])
    };
    let shown = give_up::poll_for(|| drawn(&terminal).then_some(()));
    assert!(
        shown.is_some(),
        "Alpha not in {wanted:?}: {:?}\n{}",
        band_foregrounds(&terminal, "Alpha"),
        terminal.screen()
    );
    // A frame drawn after the answers keeps it: the sessions list opens
    // over the session, and closes again.
    support::drawer::open(&mut terminal);
    assert!(drawn(&terminal), "{}", terminal.screen());
    terminal.send("\r").unwrap();
    support::drawer::wait_closed(&mut terminal);
    assert!(drawn(&terminal), "{}", terminal.screen());
    look.leave(&mut terminal);
}

/// CHR-09 (Monitor, terminal-facing) on Windows: the monitor's OSC 4, 10
/// and 11 queries reach the host through ConPTY, and the host's answers
/// come back through the console's input. So a bright black session's
/// label is drawn in the default foreground on a host whose bright black
/// is unreadable on its background, and stays bright black on a host
/// where it reads and on one that answers no colour.
fn chr_09_the_hosts_colour_answers_cross_conpty_both_ways(model: HostModel) {
    let gray = Color::Ansi(AnsiColor::BrightBlack);
    bright_black_label_drawn(model, UNREADABLE_HOST, Color::Default);
    bright_black_label_drawn(model, READABLE_HOST, gray);
    bright_black_label_drawn(model, &[], gray);
}

#[test]
fn chr_09_the_hosts_colour_answers_cross_conpty_both_ways_under_windows_terminal() {
    if !rerun_outside() {
        chr_09_the_hosts_colour_answers_cross_conpty_both_ways(HostModel::WindowsTerminal);
    }
}

#[test]
fn chr_09_the_hosts_colour_answers_cross_conpty_both_ways_under_vs_code() {
    if !rerun_outside() {
        chr_09_the_hosts_colour_answers_cross_conpty_both_ways(HostModel::VsCode);
    }
}
