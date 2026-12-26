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
    AnsiColor, Color, HostModel, HostSettings, JobShape, Key, Modifiers, Mouse, MouseButton,
    Options, Terminal, controlled_pwsh, dialog, give_up, hook_clock::StillClock, rerun_outside,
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

/// A session program: it reports `working` and says `size <rows> <columns>`
/// on a new line each time its window's size changes, until `$Dir\finish`
/// exists.
const SIZED: &str = r#"param($Name, $Dir)
[Console]::Write("$([char]27)]7501;state=working$([char]27)\")
$p = ''
while (-not (Test-Path "$Dir\finish")) {
    $s = "size $([Console]::WindowHeight) $([Console]::WindowWidth)"
    if ($s -ne $p) { [Console]::Write("$s`r`n"); $p = $s }
    Start-Sleep -Milliseconds 50
}
"#;

/// A session program: it puts its console input in VT input mode alone, so
/// what a terminal sends arrives as bytes, writes what `$Dir\$Name.start`
/// holds, and appends each byte it reads to `$Dir\$Name.read` as two hex
/// digits and a space. While `$Dir\$Name.widths` exists it also shows, on its
/// fifth row, how many times it has read and how wide its console then was.
const READER: &str = r#"param($Name, $Dir)
$signatures = '[DllImport("kernel32.dll")] public static extern System.IntPtr GetStdHandle(int n);
[DllImport("kernel32.dll")] public static extern bool SetConsoleMode(System.IntPtr h, uint m);
[DllImport("kernel32.dll")] public static extern bool ReadFile(System.IntPtr h, byte[] b, uint n, out uint r, System.IntPtr o);'
Add-Type -Name Console -Namespace Climon2 -MemberDefinition $signatures
$in = [Climon2.Console]::GetStdHandle(-10)
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
# ENABLE_VIRTUAL_TERMINAL_INPUT, and nothing processed, echoed or by line.
[void][Climon2.Console]::SetConsoleMode($in, 0x200)
[Console]::Write("$([char]27)]7501;state=working$([char]27)\")
[Console]::Write([IO.File]::ReadAllText("$Dir\$Name.start"))
$buffer = [byte[]]::new(256)
$reads = 0
while ($true) {
    $read = 0
    if (-not [Climon2.Console]::ReadFile($in, $buffer, 256, [ref]$read, [IntPtr]::Zero) -or $read -eq 0) { break }
    $bytes = $buffer[0..($read - 1)]
    [IO.File]::AppendAllText("$Dir\$Name.read", -join ($bytes | ForEach-Object { $_.ToString('x2') + ' ' }))
    $reads += 1
    if (Test-Path "$Dir\$Name.widths") {
        [Console]::Write("$([char]27)7$([char]27)[5;1Hread $reads at $([Console]::WindowWidth)$([char]27)8")
    }
}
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
        fs::write(look.work().join("sized.ps1"), SIZED).unwrap();
        fs::write(look.work().join("reader.ps1"), READER).unwrap();
        Some(look)
    }

    /// Where the session programs keep their files.
    fn work(&self) -> PathBuf {
        self.home.0.path().join("work")
    }

    /// Starts a kept session named `name` running `script` from the work
    /// folder, `c2 exec`'s `options` before the command, and returns its id.
    fn kept(&self, name: &str, options: &[&str], script: &str) -> String {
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
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    /// Ends each session of `ids` with `c2 kill`, and waits until none is
    /// left.
    fn kill(&self, ids: &[String]) {
        for id in ids {
            let launcher = self.package.launcher();
            let mut kill = Command::new(launcher);
            let output = climon2_test_term::process_outside_any_session(&mut kill)
                .args(["kill", id])
                .env("CLIMON2_HOME", self.home.home())
                .env("LOCALAPPDATA", self.home.local())
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}\n{}", self.home.logs());
        }
        self.ended();
    }

    /// Waits until no session is left.
    fn ended(&self) {
        let ended = give_up::poll_for(|| self.home.sessions().is_empty().then_some(()));
        assert!(ended.is_some(), "sessions stayed\n{}", self.home.logs());
    }

    /// `c2 m` in an outer `pwsh` under `model`, on a host with `options`.
    /// It waits until the monitor owns the console.
    fn monitor(&self, model: HostModel, options: Options) -> Terminal {
        self.hooked(model, options, None)
    }

    /// [`Look::monitor`], with the interface's clock the still `clock`
    /// where there is one. In a test build the monitor's wait for the
    /// host's answers stands still, so it always turns on the kitty keyboard
    /// protocol where the host speaks it.
    fn hooked(&self, model: HostModel, options: Options, clock: Option<&StillClock>) -> Terminal {
        let mut shell = self.home.pwsh(&self.package, &self.pwsh, "OUTER");
        let answers = self.home.home().join("query-clock");
        fs::write(&answers, "=0").unwrap();
        shell.env("CLIMON2_MONITOR_QUERY_CLOCK", answers);
        if let Some(clock) = clock {
            shell.env("CLIMON2_MONITOR_INTERFACE_CLOCK", clock.file());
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

    /// Starts a kept session named `name` running [`READER`], which first
    /// writes `start`, and returns its id.
    fn reader(&self, name: &str, start: &str) -> String {
        fs::write(self.work().join(format!("{name}.start")), start).unwrap();
        self.kept(name, &[], "reader.ps1")
    }

    /// What `c2 list --json` says of the only session.
    fn listed(&self) -> serde_json::Value {
        let launcher = self.package.launcher();
        let output = climon2_test_term::process_outside_any_session(&mut Command::new(launcher))
            .args(["list", "--json"])
            .env("CLIMON2_HOME", self.home.home())
            .env("LOCALAPPDATA", self.home.local())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}\n{}", self.home.logs());
        let listed: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        listed[0].clone()
    }

    /// Waits until `c2 list --json` says the only session's `field` is
    /// `value`.
    fn saved(&self, terminal: &Terminal, field: &str, value: &serde_json::Value) {
        self.until(terminal, &format!("{field} saved as {value}"), |_| {
            self.listed()[field] == *value
        });
    }

    /// The bytes the session `name`'s program has read, as it wrote them.
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.work().join(format!("{name}.read"))).unwrap_or_default()
    }

    /// Waits until the session `name`'s program has read exactly `bytes`.
    fn read_exactly(&self, terminal: &Terminal, name: &str, bytes: &[u8]) {
        let expected: String = bytes.iter().map(|byte| format!("{byte:02x} ")).collect();
        // Read more, or other bytes, and it never comes right: stop at once.
        give_up::poll_for(|| {
            let read = self.read(name);
            (!expected.starts_with(&read) || read == expected).then_some(())
        });
        let (read, screen) = (self.read(name), terminal.screen());
        let logs = self.home.logs();
        assert_eq!(read, expected, "what {name} read\n{screen}\nLOGS:\n{logs}");
    }

    /// Waits until the monitor takes mouse reports for the session `name`
    /// at `width` columns, typing a `k` at a time, and returns what the
    /// program, which had read nothing, has read. A resize restores the
    /// session, and until that is done mouse reports are dropped while keys
    /// are kept (#1919), but a key typed before the resize proves nothing.
    /// Once the program's output at `width` shows, the monitor knows of the
    /// restoration, so the next key arrives only when that is done.
    fn takes_the_mouse(&self, terminal: &mut Terminal, name: &str, width: u16) -> Vec<u8> {
        fs::write(self.work().join(format!("{name}.widths")), "").unwrap();
        let mut read = Vec::new();
        let mut resized = false;
        while !resized {
            read.push(b'k');
            terminal.type_text("k").unwrap();
            self.read_exactly(terminal, name, &read);
            let shown = format!("read {} at ", read.len());
            self.until(terminal, "the width at the key", |terminal| {
                cell_of(terminal, &shown).is_some()
            });
            resized = terminal.screen().contains(&format!("{shown}{width} "));
        }
        read.push(b'k');
        terminal.type_text("k").unwrap();
        self.read_exactly(terminal, name, &read);
        read
    }

    /// What the preferences file holds.
    fn preferences(&self) -> String {
        fs::read_to_string(self.home.home().join("monitor-preferences.toml")).unwrap()
    }

    /// Waits until `seen` holds of the terminal; a failure says `what` was
    /// awaited, with the screen and the logs.
    fn until(&self, terminal: &Terminal, what: &str, seen: impl Fn(&Terminal) -> bool) {
        if give_up::poll_for(|| seen(terminal).then_some(())).is_none() {
            let (screen, logs) = (terminal.screen(), self.home.logs());
            let asked = terminal.host_requests();
            panic!("no {what}:\n{screen}\nHOST REQUESTS: {asked:?}\nLOGS:\n{logs}");
        }
    }

    /// Runs the command named `name` from the command palette.
    fn palette(&self, terminal: &mut Terminal, name: &str) {
        let open = |terminal: &Terminal| dialog::palette(&terminal.screen()).is_some();
        terminal.send("\x10").unwrap();
        self.until(terminal, "command palette", open);
        terminal.send(format!("{name}\r")).unwrap();
        self.until(terminal, "closed command palette", |terminal| {
            !open(terminal)
        });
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
        self.ended();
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
    let mut terminal = look.monitor(model, options);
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

/// Whether the band and the session frame show: under the header's row
/// the frame's top edge runs the host's width in lower half blocks of
/// `colour`, a full block stands at each end of the rows under it, and the
/// host's last row is the frame's bottom edge in upper half blocks.
fn framed(terminal: &Terminal, rows: u16, colour: Color) -> bool {
    let edge = |row: u16, block: &str| {
        let cells = terminal.cells(usize::from(row));
        cells.len() == usize::from(COLS)
            && cells
                .iter()
                .all(|cell| cell.text == block && cell.foreground == colour)
    };
    let sides = (2..rows - 1).all(|row| {
        let cells = terminal.cells(usize::from(row));
        let side = |cell: Option<&climon2_test_term::Cell>| {
            cell.is_some_and(|cell| cell.text == "█" && cell.foreground == colour)
        };
        side(cells.first()) && side(cells.last())
    });
    edge(1, "▄") && sides && edge(rows - 1, "▀")
}

/// Whether the status bar shows with no frame: the host's first row names
/// the session and its key mode, and no row draws a block.
fn barred(terminal: &Terminal) -> bool {
    let screen = terminal.screen();
    let first = screen.lines().next().unwrap_or_default();
    let blocks = |c: char| matches!(c, '▄' | '█' | '▀');
    first.starts_with("Alpha ") && first.contains("   Direct") && !screen.contains(blocks)
}

/// Whether the session last said its window is `rows` by `cols`.
fn sized(terminal: &Terminal, rows: u16, cols: u16) -> bool {
    let screen = terminal.screen();
    let mut said = screen.lines().filter_map(|line| {
        let at = line.find("size ")?;
        Some(line[at..].trim_end_matches(['█', ' ']).to_owned())
    });
    said.next_back() == Some(format!("size {rows} {cols}"))
}

/// CHR-03 (Monitor, terminal-facing) on Windows: a home with nothing
/// saved starts with chrome on, and the session frame's half blocks reach
/// the host through ConPTY whole and in the session's colour, with the
/// session four columns narrower than the host and, with the band, five
/// rows shorter. Toggle
/// chrome shows the status bar with no frame and gives the session the
/// host less one row; the choice is kept in the Windows home, so a restart
/// keeps it. Toggled back on, a size record for a host under 8 rows shows
/// the bar at once, 8 rows the band and the frame again, and under 4 rows
/// only that the terminal is too small.
fn chr_03_the_frame_crosses_conpty_and_the_choice_is_kept(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let cyan = Color::Ansi(AnsiColor::Cyan);
    look.kept("Alpha", &["--color", "cyan"], "sized.ps1");
    let mut terminal = look.monitor(model, Options::default());
    look.until(&terminal, "band and frame", |terminal| {
        framed(terminal, ROWS, cyan) && sized(terminal, ROWS - 5, COLS - 4)
    });
    look.palette(&mut terminal, "Toggle chrome");
    look.until(&terminal, "status bar", |terminal| {
        barred(terminal) && sized(terminal, ROWS - 1, COLS)
    });
    look.until(&terminal, "saved choice", |_| {
        look.preferences().contains("chrome = false")
    });
    terminal.send("\x1dx").unwrap();
    wait(&mut terminal, &look.home, "OUTER-STATUS=0");
    drop(terminal);

    let mut terminal = look.monitor(model, Options::default());
    look.until(&terminal, "status bar after a restart", |terminal| {
        barred(terminal) && sized(terminal, ROWS - 1, COLS)
    });
    look.palette(&mut terminal, "Toggle chrome");
    look.until(&terminal, "band and frame again", |terminal| {
        framed(terminal, ROWS, cyan) && sized(terminal, ROWS - 5, COLS - 4)
    });
    look.until(&terminal, "saved choice", |_| {
        look.preferences().contains("chrome = true")
    });
    terminal.resize(7, COLS).unwrap();
    look.until(&terminal, "status bar under 8 rows", |terminal| {
        barred(terminal) && sized(terminal, 6, COLS)
    });
    terminal.resize(8, COLS).unwrap();
    look.until(&terminal, "band and frame at 8 rows", |terminal| {
        framed(terminal, 8, cyan) && sized(terminal, 3, COLS - 4)
    });
    terminal.resize(3, COLS).unwrap();
    look.until(&terminal, "too-small screen", |terminal| {
        terminal.screen().starts_with("Terminal too small")
    });
    terminal.resize(ROWS, COLS).unwrap();
    look.until(&terminal, "band and frame at full size", |terminal| {
        framed(terminal, ROWS, cyan)
    });
    look.leave(&mut terminal);
}

#[test]
fn chr_03_the_frame_crosses_conpty_and_the_choice_is_kept_under_windows_terminal() {
    if !rerun_outside() {
        chr_03_the_frame_crosses_conpty_and_the_choice_is_kept(HostModel::WindowsTerminal);
    }
}

#[test]
fn chr_03_the_frame_crosses_conpty_and_the_choice_is_kept_under_vs_code() {
    if !rerun_outside() {
        chr_03_the_frame_crosses_conpty_and_the_choice_is_kept(HostModel::VsCode);
    }
}

/// A host that answers its foreground as `#c8c8c8`, its background as
/// black and green as `#00c864`.
const FILL_HOST: &[(usize, [u8; 3])] = &[(2, [0, 200, 100]), (256, [200; 3]), (257, [0; 3])];
/// Running's quiet fill on [`FILL_HOST`]: black moved 30% toward green.
const FILL: Color = Color::Rgb(0, 60, 30);

/// The cells of `text` where row `row` of the host first shows it.
fn cells_of(terminal: &Terminal, row: usize, text: &str) -> Option<Vec<climon2_test_term::Cell>> {
    let cells = terminal.cells(row);
    let shown: Vec<&str> = cells.iter().map(|cell| cell.text.as_str()).collect();
    let wanted: Vec<String> = text.chars().map(String::from).collect();
    let at = shown
        .windows(wanted.len())
        .position(|cells| cells == wanted)?;
    Some(cells[at..at + wanted.len()].to_vec())
}

/// CHR-11 and STA-09 (Monitor, terminal-facing) on Windows: each host is
/// known to take 24-bit colour as the real one says it, Windows Terminal
/// by `WT_SESSION` with no `COLORTERM` and VS Code by
/// `COLORTERM=truecolor`, which the host models set. So on a host that
/// answers its colours, at each model's own defaults, Running has its
/// quiet fill, and with the sessions list open the cells behind it are
/// darkened, the band's among them, and the highlighted row is brightened.
fn chr_11_each_hosts_own_defaults_draw_the_24_bit_look(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    look.kept("Alpha", &[], "waiting.ps1");
    let options = Options {
        colours: FILL_HOST,
        ..Options::default()
    };
    let mut terminal = look.monitor(model, options);
    let label = |terminal: &Terminal| cells_of(terminal, 0, " Running ");
    look.until(&terminal, "Running's quiet fill", |terminal| {
        label(terminal).is_some_and(|label| label.iter().all(|cell| cell.background == FILL))
    });
    support::drawer::open(&mut terminal);
    // Behind the list every cell moves 50% toward black: the fill, and
    // the band's text from the host's foreground.
    look.until(&terminal, "darkened band", |terminal| {
        let filled = label(terminal).is_some_and(|label| {
            let darkened = Color::Rgb(0, 30, 15);
            label.iter().all(|cell| cell.background == darkened)
        });
        let named = cells_of(terminal, 0, "Alpha").is_some_and(|name| {
            let darkened = Color::Rgb(100, 100, 100);
            name.iter().all(|cell| cell.foreground == darkened)
        });
        filled && named
    });
    // The highlighted row's fill is brighter than the list's own tint,
    // which is the background moved 8% toward the foreground, once the
    // list's text has faded in.
    let brighter = |cell: &climon2_test_term::Cell| matches!(cell.background, Color::Rgb(r, g, b) if r > 16 && g > 16 && b > 16);
    look.until(&terminal, "brightened row", |terminal| {
        (1..usize::from(ROWS)).any(|row| {
            cells_of(terminal, row, "Alpha").is_some_and(|name| name.iter().all(brighter))
        })
    });
    terminal.send("\r").unwrap();
    support::drawer::wait_closed(&mut terminal);
    look.leave(&mut terminal);
}

#[test]
fn chr_11_each_hosts_own_defaults_draw_the_24_bit_look_under_windows_terminal() {
    if !rerun_outside() {
        chr_11_each_hosts_own_defaults_draw_the_24_bit_look(HostModel::WindowsTerminal);
    }
}

#[test]
fn chr_11_each_hosts_own_defaults_draw_the_24_bit_look_under_vs_code() {
    if !rerun_outside() {
        chr_11_each_hosts_own_defaults_draw_the_24_bit_look(HostModel::VsCode);
    }
}

/// Whether the monitor controls the session it shows.
fn controlling(terminal: &Terminal) -> bool {
    terminal.row(0).contains("   Controlling")
}

/// DRW-05 (Monitor, terminal-facing) on Windows: a program in a session's
/// own pseudoconsole that turned focus reports on is told that it has the
/// keys, when they leave it and when they return. `Ctrl+S` gives the keys to the small
/// drawer, a focus-out, and `Ctrl+S` again collapses it, a focus-in; the
/// sessions list opening over the session is a focus-out, and Enter on
/// the row it opened with, which closes it, a focus-in. Nothing else
/// reaches the program.
fn drw_05_focus_reports_reach_a_program_in_a_sessions_pseudoconsole(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let id = look.reader("Alpha", "\x1b[?1004hFOCUSING");
    let mut terminal = look.monitor(model, Options::default());
    look.until(&terminal, "controlled, focusing session", |terminal| {
        controlling(terminal) && terminal.screen().contains("FOCUSING")
    });
    // The program asked while it had the keys, and is told so.
    look.read_exactly(&terminal, "Alpha", b"\x1b[I");
    terminal.send("\x13").unwrap();
    look.read_exactly(&terminal, "Alpha", b"\x1b[I\x1b[O");
    terminal.send("\x13").unwrap();
    look.read_exactly(&terminal, "Alpha", b"\x1b[I\x1b[O\x1b[I");
    support::drawer::open(&mut terminal);
    look.read_exactly(&terminal, "Alpha", b"\x1b[I\x1b[O\x1b[I\x1b[O");
    terminal.press(Key::Enter, Modifiers::NONE).unwrap();
    support::drawer::wait_closed(&mut terminal);
    look.read_exactly(&terminal, "Alpha", b"\x1b[I\x1b[O\x1b[I\x1b[O\x1b[I");
    terminal.send("\x1dx").unwrap();
    wait(&mut terminal, &look.home, "OUTER-STATUS=0");
    look.kill(&[id]);
}

#[test]
fn drw_05_focus_reports_reach_a_program_in_a_sessions_pseudoconsole_under_windows_terminal() {
    if !rerun_outside() {
        drw_05_focus_reports_reach_a_program_in_a_sessions_pseudoconsole(
            HostModel::WindowsTerminal,
        );
    }
}

#[test]
fn drw_05_focus_reports_reach_a_program_in_a_sessions_pseudoconsole_under_vs_code() {
    if !rerun_outside() {
        drw_05_focus_reports_reach_a_program_in_a_sessions_pseudoconsole(HostModel::VsCode);
    }
}

/// What the reading session shows: two short lines and `READY`, under a
/// short title, which leaves the band room for a notice.
const TEXT: &str = "\x1b]2;text\x07\x1b[2J\x1b[Hone two\r\nthree four\r\nREADY";
/// The notice a copy shows.
const SENT: &str = "Sent to your terminal's clipboard";

/// The host cell, row first, where `text` first shows under the band.
fn cell_of(terminal: &Terminal, text: &str) -> Option<(usize, usize)> {
    (1..usize::from(ROWS)).find_map(|row| {
        let shown: Vec<String> = terminal.cells(row).into_iter().map(|c| c.text).collect();
        let wanted: Vec<String> = text.chars().map(String::from).collect();
        let at = shown
            .windows(wanted.len())
            .position(|cells| cells == wanted)?;
        Some((row, at))
    })
}

/// A monitor controlling a reading session named `Alpha` that wrote
/// `start`, which ends in `READY`; with the session's id and the host cell
/// of `READY`.
fn reading(look: &Look, model: HostModel, start: &str) -> (Terminal, String, (usize, usize)) {
    let id = look.reader("Alpha", start);
    let terminal = look.monitor(model, Options::default());
    look.until(&terminal, "controlled, ready session", |terminal| {
        controlling(terminal) && cell_of(terminal, "READY").is_some()
    });
    let ready = cell_of(&terminal, "READY").unwrap();
    (terminal, id, ready)
}

/// Every text the host was asked to put on its clipboard.
fn stores(terminal: &Terminal) -> Vec<String> {
    let requests = terminal.host_requests().into_iter();
    let stored = requests.filter_map(|request| {
        let text = request.strip_prefix("ClipboardStore(Clipboard, ")?;
        Some(text.strip_suffix(')')?.to_owned())
    });
    stored.collect()
}

/// Presses the left button at host cell `from`, row first, drags to `to`
/// and releases.
fn drag(terminal: &mut Terminal, from: (usize, usize), to: (usize, usize)) {
    let left = MouseButton::Left;
    for (action, (row, column)) in [
        (Mouse::Press(left), from),
        (Mouse::Drag(left), to),
        (Mouse::Release(left), to),
    ] {
        terminal.mouse(action, row, column).unwrap();
    }
}

/// A right-click at host cell (`row`, `column`) as VS Code on Windows
/// sends it with `clipboard` on the clipboard: the right button's press
/// and the clipboard as one bracketed paste, then the release.
fn pasting_right_click(terminal: &mut Terminal, (row, column): (usize, usize), clipboard: &str) {
    let at = format!("{};{}", column + 1, row + 1);
    terminal
        .send(format!("\x1b[<2;{at}M\x1b[200~{clipboard}\x1b[201~"))
        .unwrap();
    terminal.send(format!("\x1b[<2;{at}m")).unwrap();
}

/// CLP-04 (Monitor, terminal-facing) on Windows: the monitor's mouse modes
/// reach the host through ConPTY and its reports come back as console
/// input, so a drag over a program that takes no mouse reports selects,
/// and a right-click writes the text selection as exactly one OSC 52,
/// which reaches the host. As VS Code on Windows sends a right-click, with
/// the clipboard as a bracketed paste between the press and the release,
/// the paste after a press that copied is dropped; a paste after the
/// release, and one within a right-click that copied nothing, reach the
/// session whole. Nothing else reaches the program.
fn clp_04_a_drag_copies_through_conpty_and_the_hosts_paste_is_dropped(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let (mut terminal, id, _) = reading(&look, model, TEXT);
    let (row, column) = cell_of(&terminal, "two").unwrap();
    drag(&mut terminal, (row, column), (row, column + 2));
    let right = MouseButton::Right;
    terminal
        .mouse(Mouse::Press(right), row + 1, column)
        .unwrap();
    terminal
        .mouse(Mouse::Release(right), row + 1, column)
        .unwrap();
    look.until(&terminal, "copy of the text selection", |terminal| {
        stores(terminal) == ["two"] && terminal.screen().contains(SENT)
    });

    drag(&mut terminal, (row, column + 2), (row, column));
    pasting_right_click(&mut terminal, (row + 1, column), "HOST");
    look.until(&terminal, "second copy", |terminal| {
        stores(terminal) == ["two", "two"]
    });
    terminal.paste("after").unwrap();
    look.read_exactly(&terminal, "Alpha", b"after");
    // Nothing is selected, so this right-click copies nothing.
    pasting_right_click(&mut terminal, (row + 1, column), "plain");
    look.read_exactly(&terminal, "Alpha", b"afterplain");
    assert_eq!(stores(&terminal), ["two", "two"]);
    terminal.send("\x1dx").unwrap();
    wait(&mut terminal, &look.home, "OUTER-STATUS=0");
    look.kill(&[id]);
}

#[test]
fn clp_04_a_drag_copies_through_conpty_and_the_hosts_paste_is_dropped_under_windows_terminal() {
    if !rerun_outside() {
        clp_04_a_drag_copies_through_conpty_and_the_hosts_paste_is_dropped(
            HostModel::WindowsTerminal,
        );
    }
}

#[test]
fn clp_04_a_drag_copies_through_conpty_and_the_hosts_paste_is_dropped_under_vs_code() {
    if !rerun_outside() {
        clp_04_a_drag_copies_through_conpty_and_the_hosts_paste_is_dropped(HostModel::VsCode);
    }
}

/// CLP-04 (Monitor, terminal-facing) on Windows: a program in a session's
/// own pseudoconsole that takes mouse reports gets every press over it,
/// at its own cell, and the monitor selects nothing.
fn clp_04_a_press_reaches_a_program_that_takes_the_mouse(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let (mut terminal, id, (row, column)) = reading(&look, model, "\x1b[?1000h\x1b[?1006hREADY");
    // Showing the session resized it. The third cell of its first row.
    let mut read = look.takes_the_mouse(&mut terminal, "Alpha", COLS - 4);
    left_click(&mut terminal, (row, column + 2));
    read.extend(b"\x1b[<0;3;1M\x1b[<0;3;1m");
    look.read_exactly(&terminal, "Alpha", &read);
    assert_eq!(stores(&terminal), Vec::<String>::new());
    terminal.send("\x1dx").unwrap();
    wait(&mut terminal, &look.home, "OUTER-STATUS=0");
    look.kill(&[id]);
}

#[test]
fn clp_04_a_press_reaches_a_program_that_takes_the_mouse_under_windows_terminal() {
    if !rerun_outside() {
        clp_04_a_press_reaches_a_program_that_takes_the_mouse(HostModel::WindowsTerminal);
    }
}

#[test]
fn clp_04_a_press_reaches_a_program_that_takes_the_mouse_under_vs_code() {
    if !rerun_outside() {
        clp_04_a_press_reaches_a_program_that_takes_the_mouse(HostModel::VsCode);
    }
}

/// CLP-05 (Monitor, terminal-facing) on Windows: in Snapshot mode a
/// right-click with no text selection copies the whole screen as one
/// OSC 52, which reaches the host through ConPTY; as VS Code on Windows
/// sends that right-click, the paste within it is dropped and the mode
/// stays on. A key meant for the session ends the mode and reaches the
/// session, alone.
fn clp_05_a_snapshot_copy_keeps_the_mode_and_drops_the_hosts_paste(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let (mut terminal, id, (row, column)) = reading(&look, model, TEXT);
    let snapshot = |terminal: &Terminal| terminal.row(0).contains("Snapshot");
    look.palette(&mut terminal, "Toggle snapshot mode");
    look.until(&terminal, "Snapshot mode", snapshot);
    pasting_right_click(&mut terminal, (row, column), "HOST");
    look.until(&terminal, "copy of the whole screen", |terminal| {
        let stored = stores(terminal);
        stored.len() == 1 && stored[0].contains("one two") && stored[0].contains("READY")
    });
    // A later frame still shows the mode: the palette opens and closes.
    terminal.send("\x10").unwrap();
    look.until(&terminal, "command palette", |terminal| {
        dialog::palette(&terminal.screen()).is_some()
    });
    terminal.press(Key::Escape, Modifiers::NONE).unwrap();
    terminal.type_text("Q").unwrap();
    look.until(&terminal, "the mode's end", |terminal| !snapshot(terminal));
    look.read_exactly(&terminal, "Alpha", b"Q");
    assert_eq!(stores(&terminal).len(), 1);
    terminal.send("\x1dx").unwrap();
    wait(&mut terminal, &look.home, "OUTER-STATUS=0");
    look.kill(&[id]);
}

#[test]
fn clp_05_a_snapshot_copy_keeps_the_mode_and_drops_the_hosts_paste_under_windows_terminal() {
    if !rerun_outside() {
        clp_05_a_snapshot_copy_keeps_the_mode_and_drops_the_hosts_paste(HostModel::WindowsTerminal);
    }
}

#[test]
fn clp_05_a_snapshot_copy_keeps_the_mode_and_drops_the_hosts_paste_under_vs_code() {
    if !rerun_outside() {
        clp_05_a_snapshot_copy_keeps_the_mode_and_drops_the_hosts_paste(HostModel::VsCode);
    }
}

/// What the band says while the small sessions drawer has the keys.
const DRAWER_KEYS: &str = "Keys go to the sessions drawer";

/// Waits until `terminal`, under `model`, sends Escape whole: at once for a
/// host without the kitty keyboard protocol, which never does, and for an
/// archive's monitor, whose wait for the host's answer is real.
fn whole_escapes(terminal: &Terminal, model: HostModel) {
    let archive = std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some();
    if model != HostModel::OlderWindowsTerminal && !archive {
        give_up::wait_for("the kitty keyboard protocol", || {
            terminal.disambiguates_escape().then_some(())
        });
    }
}

/// Presses Escape: alone, where the host sends it whole, and otherwise with
/// the focus report it takes effect with ([`support::hub::escape`]).
fn escape(terminal: &mut Terminal) {
    if terminal.disambiguates_escape() {
        terminal.press(Key::Escape, Modifiers::NONE).unwrap();
    } else {
        support::hub::escape(terminal);
    }
}

/// Whether the band names `name` as the selected session.
fn selected(terminal: &Terminal, name: &str) -> bool {
    terminal.row(0).contains(&format!(" {name} \u{2022} "))
}

/// Clicks the left button at host cell (`row`, `column`).
fn left_click(terminal: &mut Terminal, (row, column): (usize, usize)) {
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), row, column).unwrap();
    terminal.mouse(Mouse::Release(left), row, column).unwrap();
}

/// DRW-04 (Monitor, terminal-facing) on Windows: the host's mouse reports
/// reach the monitor as console input wherever they land. While the small
/// drawer has the keys a click on the session moves them and reaches no
/// program, and the next click reaches the program, which takes mouse
/// reports in its own pseudoconsole, at its own cell; a click on a drawer
/// row switches sessions; over the sessions list each wheel notch moves
/// the highlight one row and switches nothing; a click outside the list
/// closes it.
fn drw_04_clicks_and_the_wheel_reach_the_drawers_as_console_input(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let start = "\x1b]2;text\x07\x1b[?1000h\x1b[?1006hREADY";
    let ids = ["Alpha", "Beta"].map(|name| look.reader(name, start));
    let mut terminal = look.monitor(model, Options::default());
    look.until(&terminal, "controlled, ready session", |terminal| {
        controlling(terminal) && cell_of(terminal, "READY").is_some()
    });
    let names = ["Alpha", "Beta"];
    let first = usize::from(selected(&terminal, "Beta"));
    let (shown, other) = (names[first], names[1 - first]);

    terminal.send("\x13").unwrap();
    look.until(&terminal, "small drawer with the keys", |terminal| {
        terminal.screen().contains(DRAWER_KEYS) && cell_of(terminal, other).is_some()
    });
    let (row, column) = cell_of(&terminal, "READY").unwrap();
    left_click(&mut terminal, (row, column + 2));
    look.until(&terminal, "the session to have the keys", |terminal| {
        !terminal.screen().contains(DRAWER_KEYS)
    });
    // The drawer, 30 columns wide, narrowed the session.
    let mut read = look.takes_the_mouse(&mut terminal, shown, COLS - 30 - 4);
    let (row, column) = cell_of(&terminal, "READY").unwrap();
    left_click(&mut terminal, (row, column + 2));
    read.extend(b"\x1b[<0;3;1M\x1b[<0;3;1m");
    look.read_exactly(&terminal, shown, &read);

    let listed = cell_of(&terminal, other).unwrap();
    left_click(&mut terminal, listed);
    look.until(&terminal, "the click on a row to switch", |terminal| {
        selected(terminal, other)
    });

    support::drawer::open(&mut terminal);
    let large = support::drawer::large(&terminal.screen()).unwrap();
    assert_eq!(large.rows.len(), 2, "{large:?}");
    let over = (large.rows[0].at, large.columns.0);
    let lit = |terminal: &Terminal| climon2_test_term::drawer::highlighted(terminal, &large);
    let begun = usize::from(lit(&terminal) == [large.rows[1].at]);
    // From the first row down and back up, or from the second up and
    // back down.
    for notch in [1 - begun, begun] {
        let wheel = [Mouse::WheelUp, Mouse::WheelDown][notch];
        terminal.mouse(wheel, over.0, over.1).unwrap();
        look.until(&terminal, "the wheel to move the highlight", |terminal| {
            lit(terminal) == [large.rows[notch].at]
        });
    }
    assert!(selected(&terminal, other), "{}", terminal.screen());
    left_click(&mut terminal, (usize::from(ROWS) - 1, 0));
    support::drawer::wait_closed(&mut terminal);
    assert!(selected(&terminal, other), "{}", terminal.screen());
    assert_eq!(look.read(other), "", "no click of these was the program's");
    terminal.send("\x1dx").unwrap();
    wait(&mut terminal, &look.home, "OUTER-STATUS=0");
    look.kill(&ids);
}

#[test]
fn drw_04_clicks_and_the_wheel_reach_the_drawers_as_console_input_under_windows_terminal() {
    if !rerun_outside() {
        drw_04_clicks_and_the_wheel_reach_the_drawers_as_console_input(HostModel::WindowsTerminal);
    }
}

#[test]
fn drw_04_clicks_and_the_wheel_reach_the_drawers_as_console_input_under_vs_code() {
    if !rerun_outside() {
        drw_04_clicks_and_the_wheel_reach_the_drawers_as_console_input(HostModel::VsCode);
    }
}

/// Whether the small drawer highlights the row of the session `name`
/// alone among `names`, on a host that does not answer its colours: its
/// name is reversed.
fn lit(terminal: &Terminal, names: &[&str], name: &str) -> bool {
    names.iter().all(|listed| {
        let reversed = cell_of(terminal, listed)
            .map(|(row, column)| terminal.cells(row)[column].rendition.inverse);
        reversed == Some(listed == &name)
    })
}

/// DRW-03 (Monitor, terminal-facing) on Windows: each key of the sessions
/// drawer's table reaches the monitor as its own console record or
/// sequence and does what the table says. In the small drawer Home, End,
/// Up, Down, Page Up and Page Down move the highlight and switch nothing;
/// typed characters, Backspace, Left and Right do nothing; `+` and `-`
/// widen and narrow it; Delete asks about the highlighted row and Escape
/// cancels; Enter switches to the highlighted row and gives the session
/// the keys; `/` opens the sessions list, where Home, End, Left, Right and
/// Backspace edit the search, the arrows and page keys move the highlight
/// and Escape closes; and Escape in the small drawer gives the session the
/// keys. Where the host speaks the kitty keyboard protocol each Escape acts
/// alone, with no key after it. No session reads any of it.
fn drw_03_every_key_of_the_drawers_table_arrives_as_itself(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let names = ["Alpha", "Beta", "Gamma"];
    // Each session's title is its name in small letters.
    let titled = |name: &str| format!("\x1b]2;{}\x07READY", name.to_lowercase());
    let ids = names.map(|name| look.reader(name, &titled(name)));
    let mut terminal = look.monitor(model, Options::default());
    look.until(&terminal, "controlled, ready session", |terminal| {
        controlling(terminal) && cell_of(terminal, "READY").is_some()
    });
    whole_escapes(&terminal, model);
    let shown = *names.iter().find(|name| selected(&terminal, name)).unwrap();
    terminal.send("\x13").unwrap();
    look.until(&terminal, "small drawer with the keys", |terminal| {
        terminal.screen().contains(DRAWER_KEYS) && lit(terminal, &names, shown)
    });
    let mut order = names;
    order.sort_by_key(|name| cell_of(&terminal, name).unwrap().0);
    let press = |terminal: &mut Terminal, key: Key| {
        terminal.press(key, Modifiers::NONE).unwrap();
    };
    for (key, row) in [
        (Key::Home, 0),
        (Key::End, 2),
        (Key::Up, 1),
        (Key::Down, 2),
        (Key::PageUp, 0),
        (Key::PageDown, 2),
    ] {
        press(&mut terminal, key);
        look.until(
            &terminal,
            &format!("{key:?} to move the highlight"),
            |terminal| lit(terminal, &names, order[row]),
        );
    }
    assert!(selected(&terminal, shown), "{}", terminal.screen());

    terminal.type_text("q").unwrap();
    for key in [Key::Backspace, Key::Left, Key::Right] {
        press(&mut terminal, key);
    }
    terminal.type_text("+").unwrap();
    look.until(&terminal, "a wider drawer", |_| {
        look.preferences().contains("small_width = 31")
    });
    terminal.type_text("-").unwrap();
    look.until(&terminal, "the drawer as wide as before", |_| {
        look.preferences().contains("small_width = 30")
    });

    let asking = |terminal: &Terminal, name: &str| {
        let asked = dialog::boxed(&terminal.screen(), " Delete session");
        asked.is_some_and(|lines| lines[0] == name.to_lowercase())
    };
    press(&mut terminal, Key::Delete);
    look.until(
        &terminal,
        "question about the highlighted row",
        |terminal| asking(terminal, order[2]),
    );
    escape(&mut terminal);
    look.until(&terminal, "the question cancelled", |terminal| {
        !terminal.screen().contains("Delete session")
    });
    press(&mut terminal, Key::Up);
    look.until(&terminal, "the drawer to take Up", |terminal| {
        lit(terminal, &names, order[1])
    });

    let (key, target) =
        [(Key::Home, order[0]), (Key::End, order[2])][usize::from(shown == order[0])];
    press(&mut terminal, key);
    press(&mut terminal, Key::Enter);
    look.until(&terminal, "Enter to switch", |terminal| {
        selected(terminal, target) && !terminal.screen().contains(DRAWER_KEYS)
    });

    terminal.send("\x13").unwrap();
    look.until(&terminal, "small drawer with the keys", |terminal| {
        terminal.screen().contains(DRAWER_KEYS)
    });
    terminal.type_text("/").unwrap();
    support::drawer::wait_open(&mut terminal);
    let searched = |terminal: &mut Terminal, text: &str| {
        look.until(terminal, &format!("the search `{text}`"), |terminal| {
            support::drawer::large(&terminal.screen()).is_some_and(|large| large.search == text)
        });
    };
    terminal.type_text("ta").unwrap();
    searched(&mut terminal, "ta");
    press(&mut terminal, Key::Home);
    terminal.type_text("e").unwrap();
    searched(&mut terminal, "eta");
    press(&mut terminal, Key::End);
    press(&mut terminal, Key::Backspace);
    searched(&mut terminal, "et");
    press(&mut terminal, Key::Left);
    press(&mut terminal, Key::Backspace);
    searched(&mut terminal, "t");
    press(&mut terminal, Key::Right);
    press(&mut terminal, Key::Backspace);
    searched(&mut terminal, "");
    for (key, row) in [
        (Key::PageDown, 2),
        (Key::PageUp, 0),
        (Key::Down, 1),
        (Key::Up, 0),
    ] {
        press(&mut terminal, key);
        look.until(
            &terminal,
            &format!("{key:?} to move the list's highlight"),
            |terminal| {
                let large = support::drawer::large(&terminal.screen());
                large.is_some_and(|large| {
                    let rows = &large.rows;
                    rows.len() == 3
                        && climon2_test_term::drawer::highlighted(terminal, &large)
                            == [rows[row].at]
                })
            },
        );
    }
    // One Escape closes the list, which came from the small drawer with the
    // keys, and one more leaves that drawer.
    escape(&mut terminal);
    support::drawer::wait_closed(&mut terminal);
    look.until(&terminal, "the small drawer with the keys", |terminal| {
        terminal.screen().contains(DRAWER_KEYS)
    });
    escape(&mut terminal);
    look.until(&terminal, "the keys back with the session", |terminal| {
        !terminal.screen().contains(DRAWER_KEYS)
    });
    assert!(selected(&terminal, target), "{}", terminal.screen());
    terminal.send("\x1dx").unwrap();
    wait(&mut terminal, &look.home, "OUTER-STATUS=0");
    for name in names {
        assert_eq!(look.read(name), "", "what {name} read");
    }
    look.kill(&ids);
}

#[test]
fn drw_03_every_key_of_the_drawers_table_arrives_as_itself_under_windows_terminal() {
    if !rerun_outside() {
        drw_03_every_key_of_the_drawers_table_arrives_as_itself(HostModel::WindowsTerminal);
    }
}

#[test]
fn drw_03_every_key_of_the_drawers_table_arrives_as_itself_under_an_older_windows_terminal() {
    if !rerun_outside() {
        drw_03_every_key_of_the_drawers_table_arrives_as_itself(HostModel::OlderWindowsTerminal);
    }
}

#[test]
fn drw_03_every_key_of_the_drawers_table_arrives_as_itself_under_vs_code() {
    if !rerun_outside() {
        drw_03_every_key_of_the_drawers_table_arrives_as_itself(HostModel::VsCode);
    }
}

/// KEY-14 (Monitor, terminal-facing) on Windows: Tab and Shift+Tab reach
/// the monitor as console records, apart from each other. After the
/// prefix, each moves the keys from the session into the small drawer,
/// opening it and saving it as small in the Windows home, and back; the
/// program, which turned focus reports on in its own pseudoconsole, is
/// told each time. Plain Tab and Shift+Tab in the drawer reach no
/// session, and in the session they reach the program as themselves.
fn key_14_tab_and_shift_tab_move_the_keys_between_the_areas(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let (mut terminal, id, _) = reading(&look, model, "\x1b]2;text\x07\x1b[?1004hREADY");
    let mut read = b"\x1b[I".to_vec();
    look.read_exactly(&terminal, "Alpha", &read);
    let shift = Modifiers::SHIFT;
    for (held, in_drawer) in [
        (Modifiers::NONE, true),
        (shift, false),
        (shift, true),
        (Modifiers::NONE, false),
    ] {
        terminal.send("\x1d").unwrap();
        terminal.press(Key::Tab, held).unwrap();
        look.until(&terminal, "the keys to move", |terminal| {
            terminal.screen().contains(DRAWER_KEYS) == in_drawer
        });
        read.extend([b"\x1b[I", b"\x1b[O"][usize::from(in_drawer)]);
        look.read_exactly(&terminal, "Alpha", &read);
        if in_drawer {
            assert!(look.preferences().contains("sessions_drawer = \"small\""));
            terminal.press(Key::Tab, Modifiers::NONE).unwrap();
            terminal.press(Key::Tab, shift).unwrap();
        }
    }
    terminal.press(Key::Tab, Modifiers::NONE).unwrap();
    read.extend(b"\t");
    look.read_exactly(&terminal, "Alpha", &read);
    terminal.press(Key::Tab, shift).unwrap();
    read.extend(b"\x1b[Z");
    look.read_exactly(&terminal, "Alpha", &read);
    terminal.send("\x1dx").unwrap();
    wait(&mut terminal, &look.home, "OUTER-STATUS=0");
    look.kill(&[id]);
}

#[test]
fn key_14_tab_and_shift_tab_move_the_keys_between_the_areas_under_windows_terminal() {
    if !rerun_outside() {
        key_14_tab_and_shift_tab_move_the_keys_between_the_areas(HostModel::WindowsTerminal);
    }
}

#[test]
fn key_14_tab_and_shift_tab_move_the_keys_between_the_areas_under_vs_code() {
    if !rerun_outside() {
        key_14_tab_and_shift_tab_move_the_keys_between_the_areas(HostModel::VsCode);
    }
}

/// What the host's first row says while the host is too short for a
/// session.
const TOO_SMALL: &str = "Terminal too small";

/// Whether every cell of [`TOO_SMALL`] on the host's first row is
/// reversed, or none is; none while the row does not say it so.
fn too_small_reversed(terminal: &Terminal) -> Option<bool> {
    let cells = cells_of(terminal, 0, TOO_SMALL)?;
    let first = cells[0].rendition.inverse;
    let same = cells.iter().all(|cell| cell.rendition.inverse == first);
    same.then_some(first)
}

/// INP-06 (Monitor, terminal-facing) on Windows: on a host too short for
/// a session, which a size record says, a key record and a paste that no
/// session takes each flash `Terminal too small`, whose row turns plain,
/// for one beat of the interface's clock, and the program reads neither.
///
/// The interface's clock stands still and the test moves it, so the
/// release zip, whose programs read no hook, is not asked.
fn inp_06_a_dropped_key_record_flashes_the_reason_for_one_beat(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
        return;
    }
    let id = look.reader("Alpha", "\x1b]2;text\x07READY");
    let clock = StillClock::stopped(look.work().join("interface-clock"));
    let mut terminal = look.hooked(model, Options::default(), Some(&clock));
    // Whatever waits on the interface's clock goes on a tenth of a second
    // at a time until the host shows what is waited for.
    let now = std::cell::Cell::new(0);
    let moving = |terminal: &Terminal, what: &str, seen: &dyn Fn(&Terminal) -> bool| {
        look.until(terminal, what, |terminal| {
            let shown = seen(terminal);
            if !shown {
                now.set(now.get() + 100);
                clock.set(now.get());
            }
            shown
        });
    };
    moving(&terminal, "controlled, ready session", &|terminal| {
        controlling(terminal) && cell_of(terminal, "READY").is_some()
    });
    terminal.resize(3, COLS).unwrap();
    moving(&terminal, "the reason, reversed", &|terminal| {
        too_small_reversed(terminal) == Some(true)
    });
    for paste in [false, true] {
        if paste {
            terminal.paste("one").unwrap();
        } else {
            terminal.press(Key::Char('u'), Modifiers::NONE).unwrap();
        }
        look.until(&terminal, "the flash", |terminal| {
            too_small_reversed(terminal) == Some(false)
        });
        // Past the beat of 350 ms, and past when the next frame is due.
        now.set(now.get() + 449);
        clock.set(now.get());
        look.until(&terminal, "the flash's end", |terminal| {
            too_small_reversed(terminal) == Some(true)
        });
    }
    terminal.resize(ROWS, COLS).unwrap();
    moving(&terminal, "the session again", &|terminal| {
        controlling(terminal) && cell_of(terminal, "READY").is_some()
    });
    assert_eq!(look.read("Alpha"), "", "the program read a dropped key");
    terminal.send("\x1dx").unwrap();
    wait(&mut terminal, &look.home, "OUTER-STATUS=0");
    look.kill(&[id]);
}

#[test]
fn inp_06_a_dropped_key_record_flashes_the_reason_for_one_beat_under_windows_terminal() {
    if !rerun_outside() {
        inp_06_a_dropped_key_record_flashes_the_reason_for_one_beat(HostModel::WindowsTerminal);
    }
}

#[test]
fn inp_06_a_dropped_key_record_flashes_the_reason_for_one_beat_under_vs_code() {
    if !rerun_outside() {
        inp_06_a_dropped_key_record_flashes_the_reason_for_one_beat(HostModel::VsCode);
    }
}

/// The tip that is left with key hints off, as a host 120 columns wide
/// shows its second line, and the field that counts it.
const TIP: (&str, &str) = (
    "palette, freezes the screen to copy text",
    "tip_snapshot_mode_shown",
);

/// `c2 m` with no session, on a clock that stands still unless the release
/// zip, whose programs read no hook, is under test.
fn tipping(look: &Look, model: HostModel) -> (Terminal, Option<StillClock>) {
    let archive = std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some();
    let still = || StillClock::stopped(look.work().join("interface-clock"));
    let clock = (!archive).then(still);
    let terminal = look.hooked(model, Options::default(), clock.as_ref());
    (terminal, clock)
}

/// Exits the monitor with prefix+x.
fn exit(look: &Look, terminal: &mut Terminal) {
    terminal.send("\x1dx").unwrap();
    wait(terminal, &look.home, "OUTER-STATUS=0");
}

/// TST-10 (Monitor, Fault) on Windows: the count of a tip is saved in the
/// Windows home once its text shows, and kept across restarts with the
/// count of a tip this release does not know; a broken file counts as
/// none and is replaced, with a backup beside it; and where the file
/// cannot be read, as a folder at its name cannot whatever the reader's
/// privileges, the monitor says so, shows no tip and leaves it alone.
fn tst_10_a_tips_count_is_kept_in_the_windows_home(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    // Key hints off leave one tip and no first-run toast; without
    // animations a toast shows its whole text in its first frame.
    let settings = "tui.animations = false\ntui.show_key_hints = false\n";
    fs::write(look.home.home().join("config.toml"), settings).unwrap();
    let file = look.home.home().join("monitor-preferences.toml");
    let tipped = |terminal: &Terminal| terminal.screen().contains(TIP.0);
    let saved = format!("{INTRODUCED}tip_of_a_later_release_shown = 7 # kept\n");
    fs::write(&file, &saved).unwrap();
    for times in 1..=2 {
        let (mut terminal, _clock) = tipping(&look, model);
        let counted = format!("{saved}{} = {times}\n", TIP.1);
        look.until(&terminal, "the tip, counted", |terminal| {
            tipped(terminal) && look.preferences() == counted
        });
        exit(&look, &mut terminal);
        assert_eq!(look.preferences(), counted);
    }

    let (broken, backup) = ("not = [toml", file.with_extension("toml.1.bak"));
    fs::write(&file, broken).unwrap();
    let (mut terminal, clock) = tipping(&look, model);
    look.until(&terminal, "the notice", |terminal| {
        terminal.screen().contains("Monitor preferences: not TOML")
    });
    // The tip comes once the notice's hold is over, on a clock that
    // stands still a second at a time.
    let now = std::cell::Cell::new(0);
    look.until(&terminal, "the tip", |terminal| {
        let shown = tipped(terminal);
        if let Some(clock) = clock.as_ref().filter(|_| !shown) {
            now.set(now.get() + 1000);
            clock.set(now.get());
        }
        shown
    });
    look.until(&terminal, "the tip, counted anew", |_| {
        look.preferences().contains(&format!("{} = 1\n", TIP.1))
    });
    exit(&look, &mut terminal);
    assert_eq!(fs::read_to_string(&backup).unwrap(), broken);

    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    let (mut terminal, clock) = tipping(&look, model);
    let notice = "Monitor preferences: cannot read";
    look.until(&terminal, "the notice", |terminal| {
        terminal.screen().contains(notice)
    });
    if let Some(clock) = clock {
        // Past the notice's hold, where a tip would take its place; the
        // palette's frames come after those it would be in.
        clock.set(60_000);
        look.until(&terminal, "the notice gone", |terminal| {
            !terminal.screen().contains(notice)
        });
        terminal.send("\x10").unwrap();
        look.until(&terminal, "command palette", |terminal| {
            dialog::palette(&terminal.screen()).is_some()
        });
        assert!(!tipped(&terminal), "{}", terminal.screen());
    }
    exit(&look, &mut terminal);
    assert!(file.is_dir());
}

#[test]
fn tst_10_a_tips_count_is_kept_in_the_windows_home_under_windows_terminal() {
    if !rerun_outside() {
        tst_10_a_tips_count_is_kept_in_the_windows_home(HostModel::WindowsTerminal);
    }
}

#[test]
fn tst_10_a_tips_count_is_kept_in_the_windows_home_under_vs_code() {
    if !rerun_outside() {
        tst_10_a_tips_count_is_kept_in_the_windows_home(HostModel::VsCode);
    }
}

/// The annotations editor's first row on the host, its heading's.
const TOP: usize = 24;
/// The Revert cue with key hints on.
const CUE: &str = "Ctrl+R: Revert field";

/// Row `row` of `screen`.
fn line(screen: &str, row: usize) -> &str {
    screen.lines().nth(row).unwrap_or_default()
}

/// Whether the editor's heading is `label` and at its right `cue`, which
/// may be empty, on its row.
fn heading(screen: &str, label: &str, cue: &str) -> bool {
    let start = format!("  Annotations  {label}");
    let shown = line(screen, TOP).trim_end();
    // The cue ends over the note's closing bracket, a cell before the last.
    let end = shown.chars().count() == usize::from(COLS) - 1;
    match cue {
        "" => shown == start,
        cue => {
            end && shown.starts_with(&format!("{start}  ")) && shown.ends_with(&format!("  {cue}"))
        }
    }
}

/// Whether the name field holds `name`.
fn named(screen: &str, name: &str) -> bool {
    line(screen, TOP + 2).starts_with(&format!("  [ {name:<20} ]  ["))
}

/// The text of row `at` of the note field, from 0.
fn noted(screen: &str, at: usize) -> String {
    let shown: String = line(screen, TOP + 2 + at).chars().skip(30).collect();
    let end = shown.rfind(" ]").unwrap_or_default();
    shown[..end].trim_end().to_owned()
}

/// Whether the picker names its choice `colour`.
fn chosen(screen: &str, colour: &str) -> bool {
    let caption: String = line(screen, TOP + 3).chars().take(26).collect();
    caption == format!("  Colour{colour:>18}")
}

/// Whether the caption of `field` alone is bold, as only the focused
/// one's is; with `field` empty, whether the editor shows and none is.
fn focused(terminal: &Terminal, field: &str) -> bool {
    [("Name", 1, 2), ("Colour", 3, 2), ("Note", 1, 28)]
        .iter()
        .all(|(name, row, column)| {
            let cell = &terminal.cells(TOP + row)[*column];
            cell.text == name[..1] && cell.rendition.bold == (*name == field)
        })
}

/// A monitor controlling a reading session named `api`, titled `text`,
/// started with `options` of `c2 exec`; with the session's id.
fn annotating(look: &Look, model: HostModel, options: &[&str]) -> (Terminal, String) {
    fs::write(look.work().join("api.start"), "\x1b]2;text\x07READY").unwrap();
    let id = look.kept("api", options, "reader.ps1");
    let terminal = look.monitor(model, Options::default());
    look.until(&terminal, "controlled, ready session", |terminal| {
        controlling(terminal) && cell_of(terminal, "READY").is_some()
    });
    (terminal, id)
}

/// Presses `keys` in turn, then types `text`.
fn edit(terminal: &mut Terminal, keys: &[Key], text: &str) {
    for key in keys {
        terminal.press(*key, Modifiers::NONE).unwrap();
    }
    terminal.type_text(text).unwrap();
}

/// Closes the editor with Escape. The session's program then reads the `k`
/// typed next, and nothing else ever. While a save is
/// unanswered the editor stays open after Escape and ignores what is typed
/// (#2195), and `c2 list` can say a save before the monitor hears its
/// answer. So a click in the session has the keys leave first, which they
/// do only once every save is answered, and one on the name takes them back.
fn close(look: &Look, terminal: &mut Terminal) {
    left_click(terminal, (10, 10));
    look.until(terminal, "every save answered", |terminal| {
        focused(terminal, "")
    });
    left_click(terminal, (TOP + 2, 10));
    look.until(terminal, "the name focused to close", |terminal| {
        focused(terminal, "Name")
    });
    escape(terminal);
    look.until(terminal, "the editor closed", |terminal| {
        !terminal.screen().contains("Annotations")
    });
    terminal.type_text("k").unwrap();
    look.read_exactly(terminal, "api", b"k");
}

/// ANN-04 (Monitor, terminal-facing) on Windows: each key of the editor's
/// table reaches it as its own console record or sequence and does what
/// the table says in the name and in the note; `Ctrl+R` and a click on the
/// Revert cue restore a field; Enter saves the name; a click on the note
/// focuses it; the wheel over the note scrolls it without moving the
/// cursor; a click on the session saves the note and gives the keys back
/// with the editor open, and a click on the editor takes them again;
/// Shift+Tab from the name wraps to the note; Escape closes the editor.
/// What `c2 list` then says is what was edited.
fn ann_04_every_key_of_the_editors_table_arrives_as_itself(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let stored = "one\ntwo\nthree\nfour\nfive\nsix\nseven";
    let options = ["--color", "cyan", "--note", stored];
    let (mut terminal, id) = annotating(&look, model, &options);
    let ctrl = Modifiers::CTRL;
    let label = "api \u{2022} text";
    terminal.press(Key::Char('e'), ctrl).unwrap();
    look.until(&terminal, "the name focused", |terminal| {
        let screen = terminal.screen();
        heading(&screen, label, "") && named(&screen, "api") && focused(terminal, "Name")
    });
    let steps: [(&[Key], &str, &str); 5] = [
        (&[Key::End], "X", "apiX"),
        (&[Key::Home], "Y", "YapiX"),
        (&[Key::Right, Key::Delete], "", "YaiX"),
        (&[Key::Backspace], "", "YiX"),
        (&[Key::Left, Key::Delete], "", "iX"),
    ];
    for (keys, typed, name) in steps {
        edit(&mut terminal, keys, typed);
        look.until(&terminal, &format!("the name {name}"), |terminal| {
            let screen = terminal.screen();
            named(&screen, name) && heading(&screen, label, CUE)
        });
    }
    let reverted = |terminal: &Terminal| {
        let screen = terminal.screen();
        named(&screen, "api") && heading(&screen, label, "") && focused(terminal, "Name")
    };
    terminal.press(Key::Char('r'), ctrl).unwrap();
    look.until(&terminal, "the name reverted by key", reverted);
    terminal.type_text("!").unwrap();
    look.until(&terminal, "the cue", |terminal| {
        heading(&terminal.screen(), label, CUE)
    });
    // The cue's middle cell.
    left_click(&mut terminal, (TOP, usize::from(COLS) - 8));
    look.until(&terminal, "the name reverted by a click", reverted);
    edit(&mut terminal, &[], "2");
    edit(&mut terminal, &[Key::Enter], "");
    look.saved(&terminal, "name", &"api2".into());
    let label = "api2 \u{2022} text";

    left_click(&mut terminal, (TOP + 3, 60));
    look.until(&terminal, "the note focused", |terminal| {
        focused(terminal, "Note")
    });
    // From the end of the last line: a page is the field's four rows.
    let steps: [(&[Key], &str); 5] = [
        (&[Key::PageUp], "P"),
        (&[Key::Up, Key::Home], "h"),
        (&[Key::PageDown, Key::End], "e"),
        (&[Key::Down, Key::End], "d"),
        (
            &[
                Key::Left,
                Key::Delete,
                Key::Backspace,
                Key::Left,
                Key::Left,
                Key::Right,
                Key::Backspace,
                Key::Enter,
            ],
            "",
        ),
    ];
    for (keys, typed) in steps {
        edit(&mut terminal, keys, typed);
    }
    let rows = |terminal: &Terminal| {
        let screen = terminal.screen();
        [0, 1, 2, 3].map(|at| noted(&screen, at))
    };
    look.until(&terminal, "the note's last rows", |terminal| {
        rows(terminal) == ["five", "sixe", "se", "e"] && terminal.cursor().visible
    });
    let over = (TOP + 3, 60);
    for _ in 0..10 {
        terminal.mouse(Mouse::WheelUp, over.0, over.1).unwrap();
    }
    look.until(&terminal, "the note's first rows, no cursor", |terminal| {
        rows(terminal) == ["one", "htwo", "threeP", "four"] && !terminal.cursor().visible
    });
    terminal.mouse(Mouse::WheelDown, over.0, over.1).unwrap();
    look.until(&terminal, "the note a row on", |terminal| {
        rows(terminal) == ["htwo", "threeP", "four", "five"]
    });
    terminal.type_text("!").unwrap();
    look.until(&terminal, "the key at the cursor, in view", |terminal| {
        rows(terminal) == ["five", "sixe", "se", "!e"] && focused(terminal, "Note")
    });
    let note = "one\nhtwo\nthreeP\nfour\nfive\nsixe\nse\n!e";

    left_click(&mut terminal, (10, 10));
    look.saved(&terminal, "note", &note.into());
    look.until(&terminal, "the editor open without the keys", |terminal| {
        heading(&terminal.screen(), label, "") && focused(terminal, "")
    });
    left_click(&mut terminal, (TOP + 2, 10));
    look.until(&terminal, "the name focused by a click", |terminal| {
        focused(terminal, "Name")
    });
    terminal.press(Key::Tab, Modifiers::SHIFT).unwrap();
    look.until(&terminal, "the note focused from the name", |terminal| {
        focused(terminal, "Note")
    });
    terminal.type_text("zzz").unwrap();
    look.until(&terminal, "the cue", |terminal| {
        heading(&terminal.screen(), label, CUE)
    });
    terminal.press(Key::Char('r'), ctrl).unwrap();
    look.until(&terminal, "the note reverted", |terminal| {
        heading(&terminal.screen(), label, "") && focused(terminal, "Note")
    });
    close(&look, &mut terminal);
    let listed = look.listed();
    assert_eq!(listed["name"], "api2");
    assert_eq!(listed["note"], note);
    assert_eq!(listed["color"], "cyan");
    exit(&look, &mut terminal);
    look.kill(&[id]);
}

#[test]
fn ann_04_every_key_of_the_editors_table_arrives_as_itself_under_windows_terminal() {
    if !rerun_outside() {
        ann_04_every_key_of_the_editors_table_arrives_as_itself(HostModel::WindowsTerminal);
    }
}

#[test]
fn ann_04_every_key_of_the_editors_table_arrives_as_itself_under_vs_code() {
    if !rerun_outside() {
        ann_04_every_key_of_the_editors_table_arrives_as_itself(HostModel::VsCode);
    }
}

/// ANN-05 (Monitor, terminal-facing) on Windows: what a host pastes
/// reaches the editor whole through the console's input, line ends, tabs,
/// control characters, wide characters and one outside the basic plane
/// among it. Past the name's 64 characters or the note's 4,096 bytes a key
/// is ignored and a paste, cleaned for its field, is cut to the longest
/// start that fits on whole characters, with no message; nothing is
/// trimmed; and a cleared name is saved as unset. `c2 list` says exactly
/// that.
fn ann_05_a_paste_past_a_limit_is_cut_on_whole_characters(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let (mut terminal, id) = annotating(&look, model, &[]);
    terminal.press(Key::Char('e'), Modifiers::CTRL).unwrap();
    look.until(&terminal, "the name focused", |terminal| {
        named(&terminal.screen(), "api") && focused(terminal, "Name")
    });
    edit(
        &mut terminal,
        &[Key::Backspace; 3],
        &("  ".to_owned() + &"n".repeat(54)),
    );
    // Cleaned, `a b cd` and two spaces more take 8 characters of which the
    // last is wide; the rest does not fit, though `z` alone would.
    terminal.paste("a\r\nb\tc\x07d\r\u{754c}\u{754c}z").unwrap();
    edit(&mut terminal, &[], "yy");
    edit(&mut terminal, &[Key::Tab], "");
    let name = format!("  {}a b cd \u{754c}", "n".repeat(54));
    assert_eq!(name.chars().count(), 64);
    look.saved(&terminal, "name", &name.as_str().into());

    edit(&mut terminal, &[Key::Enter], "");
    look.until(&terminal, "the note focused", |terminal| {
        focused(terminal, "Note")
    });
    // The last character that fits ends at byte 4,095, and the next, a
    // surrogate pair to the console, takes four; a letter typed then
    // takes the byte left.
    let row = "\u{e9}".repeat(20) + "\r\n";
    let filled = row.repeat(99) + "a\tb\r\u{1f600}" + &"m".repeat(28);
    let clean = filled.replace("\r\n", "\n").replace('\r', "\n");
    assert_eq!(clean.len(), 4095);
    terminal.paste(filled + "\x07\u{1f600}\u{754c}z").unwrap();
    edit(&mut terminal, &[], "z\u{e9}");
    edit(&mut terminal, &[Key::Tab], "");
    let note = clean + "z";
    look.saved(&terminal, "note", &note.as_str().into());

    look.until(&terminal, "the name focused again", |terminal| {
        focused(terminal, "Name")
    });
    edit(&mut terminal, &[Key::Backspace; 64], "");
    edit(&mut terminal, &[Key::Tab], "");
    look.saved(&terminal, "name", &serde_json::Value::Null);
    let screen = terminal.screen();
    assert!(!screen.contains("at most"), "{screen}");
    assert_eq!(line(&screen, TOP + 6).trim(), "", "a message: {screen}");
    close(&look, &mut terminal);
    assert_eq!(look.listed()["note"], note.as_str());
    exit(&look, &mut terminal);
    look.kill(&[id]);
}

#[test]
fn ann_05_a_paste_past_a_limit_is_cut_on_whole_characters_under_windows_terminal() {
    if !rerun_outside() {
        ann_05_a_paste_past_a_limit_is_cut_on_whole_characters(HostModel::WindowsTerminal);
    }
}

#[test]
fn ann_05_a_paste_past_a_limit_is_cut_on_whole_characters_under_vs_code() {
    if !rerun_outside() {
        ann_05_a_paste_past_a_limit_is_cut_on_whole_characters(HostModel::VsCode);
    }
}

/// ANN-03 (Monitor, terminal-facing) on Windows: the arrow keys reach the
/// colour picker as console records and clicks on its swatches as mouse
/// reports. Left and Right wrap within the row, Up and Down each move
/// between a colour and its bright form and do nothing on none, and a
/// click chooses the swatch. The colour being picked shows at once on the
/// session's frame, the band's label and the editor's heading, through
/// ConPTY, and `c2 list` says each choice that was saved.
fn ann_03_the_picker_takes_arrow_records_and_clicks(model: HostModel) {
    let Some(look) = Look::new() else {
        return;
    };
    let (mut terminal, id) = annotating(&look, model, &["--color", "green"]);
    terminal.press(Key::Char('u'), Modifiers::CTRL).unwrap();
    // The session frame's top and side, the band's label and the
    // heading's.
    let painted = |terminal: &Terminal, colour: Option<AnsiColor>, picked: &str| {
        look.until(terminal, picked, |terminal| {
            let cells = [
                (1, 0, "\u{2584}"),
                (2, 0, "\u{2588}"),
                (0, 1, "a"),
                (TOP, 15, "a"),
            ];
            let shown = cells.iter().all(|(row, column, text)| {
                let cell = &terminal.cells(*row)[*column];
                cell.text == *text
                    && colour.is_none_or(|colour| cell.foreground == Color::Ansi(colour))
            });
            shown && chosen(&terminal.screen(), picked) && focused(terminal, "Colour")
        });
    };
    painted(&terminal, Some(AnsiColor::Green), "green");
    let steps = [
        (Key::Right, Some(AnsiColor::Yellow), "yellow"),
        (Key::Down, Some(AnsiColor::BrightYellow), "bright yellow"),
        (Key::Down, Some(AnsiColor::Yellow), "yellow"),
        (Key::Up, Some(AnsiColor::BrightYellow), "bright yellow"),
        (Key::Up, Some(AnsiColor::Yellow), "yellow"),
        (Key::Left, Some(AnsiColor::Green), "green"),
        (Key::Left, Some(AnsiColor::Red), "red"),
        // Black on this host's black fails the contrast check, so its
        // text is in the default foreground: only the picker is asked.
        (Key::Left, None, "black"),
        (Key::Left, None, "none"),
    ];
    for (key, colour, picked) in steps {
        edit(&mut terminal, &[key], "");
        painted(&terminal, colour, picked);
    }
    look.saved(&terminal, "color", &serde_json::Value::Null);
    // On none Up and Down do nothing: Left then wraps from it to white.
    edit(&mut terminal, &[Key::Up, Key::Down, Key::Left], "");
    painted(&terminal, Some(AnsiColor::White), "white");
    edit(&mut terminal, &[Key::Right], "");
    painted(&terminal, None, "none");
    edit(&mut terminal, &[Key::Right], "");
    painted(&terminal, None, "black");
    // Magenta's swatch, and bright blue's under blue's.
    left_click(&mut terminal, (TOP + 4, 15));
    painted(&terminal, Some(AnsiColor::Magenta), "magenta");
    look.saved(&terminal, "color", &"magenta".into());
    left_click(&mut terminal, (TOP + 5, 13));
    painted(&terminal, Some(AnsiColor::BrightBlue), "bright blue");
    look.saved(&terminal, "color", &"bright-blue".into());
    close(&look, &mut terminal);
    assert_eq!(look.listed()["color"], "bright-blue");
    exit(&look, &mut terminal);
    look.kill(&[id]);
}

#[test]
fn ann_03_the_picker_takes_arrow_records_and_clicks_under_windows_terminal() {
    if !rerun_outside() {
        ann_03_the_picker_takes_arrow_records_and_clicks(HostModel::WindowsTerminal);
    }
}

#[test]
fn ann_03_the_picker_takes_arrow_records_and_clicks_under_vs_code() {
    if !rerun_outside() {
        ann_03_the_picker_takes_arrow_records_and_clicks(HostModel::VsCode);
    }
}
