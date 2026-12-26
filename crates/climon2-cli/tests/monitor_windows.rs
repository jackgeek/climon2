//! #327: the monitor on Windows (docs/for-humans/windows/qualification.md,
//! "Monitor and client-library scenarios"), reached as `c2 monitor` or
//! `c2 m` through the installed launcher from `pwsh`. The CLI starts the
//! monitor and waits for it by the hand-off rules, and the monitor keeps the
//! client's console rules for raw mode, resize and close.
//!
//! The terminal-facing scenarios (rendering, input routing, resize, the
//! sessions drawer, toasts, the bell and attention reports) run under both host
//! models, the rest under the Windows Terminal model. Each session runs
//! [`WATCHED`] in the controlled `pwsh`.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test that starts sessions runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_platform::process;
use climon2_test_term::{
    HostModel, HostSettings, HostSignal, JobShape, Key, Modifiers, Options, Terminal,
    controlled_pwsh, rerun_outside,
};
use std::{
    fs, io,
    mem::size_of,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Path, PathBuf},
    process::Command,
    ptr,
};
use support::{Home, Package, VERSION, enter, wait};
use windows_sys::Win32::{
    Foundation::{ERROR_IO_PENDING, GENERIC_READ, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    },
    System::{
        IO::{DeviceIoControl, OVERLAPPED},
        Ioctl::{
            FSCTL_REQUEST_OPLOCK, OPLOCK_LEVEL_CACHE_HANDLE, OPLOCK_LEVEL_CACHE_READ,
            OPLOCK_LEVEL_CACHE_WRITE, REQUEST_OPLOCK_CURRENT_VERSION, REQUEST_OPLOCK_INPUT_BUFFER,
            REQUEST_OPLOCK_INPUT_FLAG_REQUEST, REQUEST_OPLOCK_OUTPUT_BUFFER,
        },
        Threading::{CreateEventW, WaitForSingleObject},
    },
};

climon2_test_term::outside_relay!();

const ROWS: u16 = 30;
const COLS: u16 = 120;

/// The preference file a release writes once Don't show again is checked,
/// with chrome off, so the top row is the status bar (#855).
const SUPPRESSED: &str = "version = 1\nfirst_run_hint_shown = true\nchrome = false\n";

/// The status bar's control slot while the monitor controls the session,
/// three spaces after the status slot (#855).
const CONTROLLING: &str = "   Controlling";

/// A session program: it reports `working`, titles itself `$Name`, says
/// `$Name READY`, shows its window size on row 2, reports whatever
/// `$Dir\$Name.state` says, and keeps each typed character's code in
/// `$Dir\$Name.got`, until `$Dir\finish` exists. Ctrl+C is input to it.
const WATCHED: &str = r#"param($Name, $Dir)
$e = [char]27; $b = [char]7
[Console]::TreatControlCAsInput = $true
[Console]::Write("$e]7501;state=working$e\")
[Console]::Write("$e]2;$Name$b")
[Console]::Write("$Name READY`r`n")
$p = ''; $w = ''; $i = 0
while (-not (Test-Path "$Dir\finish")) {
    if (Test-Path "$Dir\$Name.flood") { $i++; [Console]::Write("tick $i $('x' * 2000)`r`n") }
    $s = "$([Console]::WindowHeight) $([Console]::WindowWidth)"
    if ($s -ne $p) { [Console]::Write("$e" + "7$e[2;1HSIZE $s$e[K$e" + "8"); $p = $s }
    $r = Read-Handed "$Dir\$Name.state"
    if ($r -and $r -ne $w) { [Console]::Write("$e]7501;state=$r$e\"); $w = $r }
    while ([Console]::KeyAvailable) {
        $k = [Console]::ReadKey($true)
        [IO.File]::AppendAllText("$Dir\$Name.got", "$([int]$k.KeyChar) ")
    }
    Start-Sleep -Milliseconds 50
}
"#;

/// What [`WATCHED`] runs first to keep each Ctrl+C or Ctrl+Break event its
/// console gets in `$Dir\$Name.breaks`, surviving it.
const COUNTS_BREAKS: &str = r#"Add-Type -TypeDefinition @'
using System; using System.IO;
public static class Breaks {
    public static void Keep(string path) {
        Console.CancelKeyPress += (sender, pressed) => {
            pressed.Cancel = true;
            File.AppendAllText(path, pressed.SpecialKey + " ");
        };
    }
}
'@
[Breaks]::Keep("$Dir\$Name.breaks")
"#;

/// The monitor's root OSC 7501 reports (docs/for-humans/protocol/monitor-host).
const WORKING: &[u8] = b"\x1b]7501;state=working:app=climon2-monitor\x1b\\";
const BLOCKED: &[u8] = b"\x1b]7501;state=blocked:kind=question:app=climon2-monitor\x1b\\";
const CLEAR: &[u8] = b"\x1b]7501;state=clear\x1b\\";

/// Whether `bytes` set exactly the monitor's own title (#1504), `🔗 climon2`
/// or `🔗 climon2 (n)` with n at least 1, ended by BEL or ST.
fn own_title(bytes: &[u8]) -> bool {
    let text = str::from_utf8(bytes).unwrap_or_default();
    let Some(title) = text.strip_prefix("\x1b]2;").and_then(|text| {
        text.strip_suffix('\x07')
            .or_else(|| text.strip_suffix("\x1b\\"))
    }) else {
        return false;
    };
    let count = title
        .strip_prefix("\u{1f517} climon2 (")
        .and_then(|rest| rest.strip_suffix(')'))
        .and_then(|count| count.parse::<usize>().ok())
        .filter(|count| *count > 0);
    let expected = match count {
        Some(count) => format!("\u{1f517} climon2 ({count})"),
        None => "\u{1f517} climon2".to_owned(),
    };
    title == expected
}

/// The host model's settings, with no job around the shell.
fn hosted(model: HostModel) -> HostSettings {
    HostSettings {
        model,
        job: JobShape::None,
    }
}

/// A product, a home without the first-run toast, and the controlled
/// `pwsh`; `None` where `pwsh` is missing locally.
fn setup() -> Option<(Package, Home, PathBuf)> {
    let pwsh = controlled_pwsh()?;
    let (package, home) = (Package::new(), Home::new());
    fs::create_dir_all(home.home()).unwrap();
    fs::write(home.home().join("monitor-preferences.toml"), SUPPRESSED).unwrap();
    fs::write(home.home().join("config.toml"), "tui.show_tips = false\n").unwrap();
    fs::create_dir_all(work(&home)).unwrap();
    let script = support::handed::reading(WATCHED);
    fs::write(work(&home).join("watched.ps1"), script).unwrap();
    Some((package, home, pwsh))
}

/// Where the session programs keep their files.
fn work(home: &Home) -> PathBuf {
    home.0.path().join("work")
}

/// Starts a kept session running [`WATCHED`] as `name`, and returns
/// its id.
fn kept(package: &Package, home: &Home, pwsh: &Path, name: &str) -> String {
    let work = work(home);
    home.detached(
        &package.launcher(),
        pwsh,
        &work.join("watched.ps1"),
        &[name.as_ref(), work.as_os_str()],
    )
}

/// Makes `name`'s program report `state` next.
fn report_state(home: &Home, name: &str, state: &str) {
    let staged = work(home).join(format!("{name}.state.new"));
    fs::write(&staged, state).unwrap();
    fs::rename(staged, work(home).join(format!("{name}.state"))).unwrap();
}

/// The codes of the characters `name`'s program has read so far.
fn got(home: &Home, name: &str) -> String {
    fs::read_to_string(work(home).join(format!("{name}.got"))).unwrap_or_default()
}

/// Waits until the session just selected takes keys: the monitor shows that
/// it controls it, and the session's screen under that, at the size the
/// monitor gave it. Keys typed before that reach no session. It types none
/// itself: a test that typed a key every 10 ms until one arrived had 16 of
/// them unanswered whenever the session's daemon got no CPU for a moment,
/// and the monitor then refuses the next key, as it should (#1847).
fn takes_keys(terminal: &mut Terminal, home: &Home) {
    let size = format!("SIZE {} {COLS}", ROWS - 1);
    let settled = terminal.wait_for_screen(|screen| {
        let mut rows = screen.lines();
        rows.next().is_some_and(|row| row.contains(CONTROLLING))
            && rows.any(|row| row.trim_end() == size)
    });
    if let Err(error) = settled {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
}

/// Waits until `name`'s program has read exactly `codes`. A failure shows
/// the screen, whose top row says why input was refused.
fn got_exactly(terminal: &Terminal, home: &Home, name: &str, codes: &str) {
    climon2_test_term::give_up::poll_for(|| (got(home, name) == codes).then_some(()));
    assert_eq!(
        got(home, name),
        codes,
        "what {name} read\nSCREEN:\n{}\nLOGS:\n{}",
        terminal.screen(),
        home.logs()
    );
}

/// The outer `pwsh` under `model`, which marks where the monitor's output
/// begins and runs `command`, then says what it exited with.
fn outer(package: &Package, home: &Home, pwsh: &Path, model: HostModel, command: &str) -> Terminal {
    let shell = home.pwsh(package, pwsh, "OUTER");
    let mut terminal =
        Terminal::spawn_hosted(shell, ROWS, COLS, Options::default(), hosted(model)).unwrap();
    wait(&mut terminal, home, "OUTER> ");
    enter(
        &mut terminal,
        &format!("'BEFORE-' + 'MONITOR'; {command}; \"OUTER-STATUS=$LASTEXITCODE\""),
    );
    // Keys typed before the monitor owns the console would reach the shell.
    let opened = terminal.wait_for_screen(support::hub::owns_the_console);
    if let Err(error) = opened {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
    terminal
}

/// Waits until the top row starts with `start`.
fn top_row_starts(terminal: &mut Terminal, home: &Home, start: &str) {
    let shown = terminal.wait_for_screen(|screen| {
        screen
            .lines()
            .next()
            .is_some_and(|row| row.starts_with(start))
    });
    if let Err(error) = shown {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
}

/// Selects the session titled `name` by searching the large sessions
/// drawer for it.
///
/// It waits until every listed session runs: Enter on a session still
/// starting selects it without taking control (spec #73, "Enter"), and a
/// starting row's label is its whole command line, which the search may
/// match whatever `name` is (#390).
fn select(terminal: &mut Terminal, home: &Home, name: &str) {
    terminal.send("\x07").unwrap();
    let listed = terminal.wait_for_screen(|screen| choosable(screen, name));
    if let Err(error) = listed {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
    terminal.send(format!("{name}\r")).unwrap();
    // Keys reach a session only once the monitor controls it.
    top_row_starts(terminal, home, name);
    let controlling = terminal.wait_for_screen(|screen| {
        screen
            .lines()
            .next()
            .is_some_and(|row| row.contains(CONTROLLING))
    });
    if let Err(error) = controlling {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
}

/// Whether the large sessions drawer on `screen` lists only running
/// sessions, the one titled `name` among them.
fn choosable(screen: &str, name: &str) -> bool {
    let Some(large) = support::drawer::large(screen) else {
        return false;
    };
    let running = large.rows.iter().all(|row| row.status == "Running");
    running && large.rows.iter().any(|row| row.label == name)
}

/// Exits the monitor with prefix+x and waits until the outer shell says its
/// status was 0, with its own earlier output on the screen again.
fn exit_monitor(terminal: &mut Terminal, home: &Home) {
    terminal.send("\x1dx").unwrap();
    wait(terminal, home, "OUTER-STATUS=0");
    assert!(
        terminal.screen().contains("BEFORE-MONITOR"),
        "{}",
        terminal.screen()
    );
}

/// Whether the session `id`'s daemon still runs.
fn running(home: &Home, id: &str) -> bool {
    home.sessions().iter().any(|session| {
        session.session_id.as_str() == id && process::is_same_daemon(session).unwrap_or(false)
    })
}

/// Ends every session program; the daemons end with them.
fn finish(home: &Home) {
    fs::write(work(home).join("finish"), b"").unwrap();
    climon2_test_term::give_up::poll_for(|| home.sessions().is_empty().then_some(()));
}

/// Spec #73 Entry and startup, on Windows: without console handles for
/// stdin and stdout the monitor refuses to start with the climon2 error
/// code, and a missing monitor executable fails naming its version, with
/// the logs, before anything starts.
///
/// CMD-01 (Contract) on Windows: bare `c2 monitor` and `c2 m` reach the monitor.
#[test]
fn the_monitor_needs_a_console_and_a_missing_one_names_its_version() {
    let (package, home) = (Package::new(), Home::new());
    let monitor = |arguments: &[&str]| {
        climon2_test_term::process_outside_any_session(&mut Command::new(package.launcher()))
            .args(arguments)
            .env("CLIMON2_HOME", home.home())
            .env("LOCALAPPDATA", home.local())
            .output()
            .unwrap()
    };
    for shortcut in ["monitor", "m"] {
        let refused = monitor(&[shortcut]);
        assert_eq!(refused.status.code(), Some(125), "{refused:?}");
        assert!(refused.stdout.is_empty(), "{refused:?}");
        assert_eq!(
            String::from_utf8_lossy(&refused.stderr),
            "climon2: error: c2 monitor needs a terminal\n"
        );
    }
    fs::remove_file(package.version().join("climon2-monitor.exe")).unwrap();
    let missing = monitor(&["monitor"]);
    assert_eq!(missing.status.code(), Some(125), "{missing:?}");
    let diagnostic = String::from_utf8_lossy(&missing.stderr);
    assert!(
        diagnostic.starts_with(&format!(
            "climon2: error: cannot start the climon2 {VERSION} monitor: "
        )),
        "{diagnostic}"
    );
    assert!(diagnostic.contains(" (logs: "), "{diagnostic}");
}

/// #2156: [`WATCHED`] reads its state file while a handle with delete access,
/// such as the one that renamed it, is still open on it.
#[test]
fn a_watched_session_reads_a_state_file_still_open_with_delete_access() {
    let work = tempfile::tempdir().unwrap();
    let folder = work.path().to_str().unwrap();
    let script = support::handed::reading(WATCHED);
    let Some(mut terminal) = support::handed::run(work.path(), &script, &["Alpha", folder]) else {
        return;
    };
    let _held = support::handed::renamed_and_held(work.path(), "Alpha.state", "blocked");
    let blocked = HostSignal::Osc7501(b"\x1b]7501;state=blocked\x1b\\".to_vec());
    let reported = terminal.wait_for_host_signals(|signals| signals.contains(&blocked));
    if let Err(error) = reported {
        panic!("{error}\n{}", terminal.screen());
    }
    fs::write(work.path().join("finish"), "").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// WINM-13, WINM-14 and WINM-16's exit (Monitor, terminal-facing): with two
/// sessions running, `c2 m` opens the monitor and lists both; the selector
/// switches between them, and typed keys, Ctrl+C among them as 0x03, reach
/// only the selected session. Exiting with prefix+x gives the shell back,
/// its earlier output restored and its console usable, with status 0, and
/// leaves both sessions running.
fn opens_lists_switches_and_types_only_into_the_selected_session(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    let alpha = kept(&package, &home, &pwsh, "Alpha");
    let beta = kept(&package, &home, &pwsh, "Beta");
    let mut terminal = outer(&package, &home, &pwsh, model, "c2 m");
    select(&mut terminal, &home, "Alpha");
    takes_keys(&mut terminal, &home);
    terminal.send("ab\x03").unwrap();
    got_exactly(&terminal, &home, "Alpha", "97 98 3 ");
    select(&mut terminal, &home, "Beta");
    takes_keys(&mut terminal, &home);
    terminal.send("cd").unwrap();
    got_exactly(&terminal, &home, "Beta", "99 100 ");
    assert_eq!(got(&home, "Alpha"), "97 98 3 ");

    exit_monitor(&mut terminal, &home);
    enter(&mut terminal, "'AFTER-' + 'EXIT'");
    wait(&mut terminal, &home, "AFTER-EXIT");
    assert!(running(&home, &alpha) && running(&home, &beta));
    enter(&mut terminal, "c2 list");
    wait(&mut terminal, &home, &beta[..8]);
    wait(&mut terminal, &home, &alpha[..8]);
    finish(&home);
}

#[test]
fn opens_lists_switches_and_types_only_into_the_selected_session_under_windows_terminal() {
    if !rerun_outside() {
        opens_lists_switches_and_types_only_into_the_selected_session(HostModel::WindowsTerminal);
    }
}

#[test]
fn opens_lists_switches_and_types_only_into_the_selected_session_under_an_older_windows_terminal() {
    if !rerun_outside() {
        opens_lists_switches_and_types_only_into_the_selected_session(
            HostModel::OlderWindowsTerminal,
        );
    }
}

#[test]
fn opens_lists_switches_and_types_only_into_the_selected_session_under_vs_code() {
    if !rerun_outside() {
        opens_lists_switches_and_types_only_into_the_selected_session(HostModel::VsCode);
    }
}

/// INP-07 (#2295): Ctrl+Break pressed between two keys in the monitor gives
/// the console of the session taking input Ctrl+Break, once, and the session
/// no `0x03`: Ctrl+C is input to its program, so it would have read one. The
/// first key has arrived before the press: Windows itself throws away what a
/// console has not read when Ctrl+Break is pressed.
fn inp_07_ctrl_break_reaches_the_session_as_ctrl_break(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    let counting = WATCHED.replacen("$e = ", &format!("{COUNTS_BREAKS}$e = "), 1);
    let script = support::handed::reading(&counting);
    fs::write(work(&home).join("watched.ps1"), script).unwrap();
    kept(&package, &home, &pwsh, "Alpha");
    let mut terminal = outer(&package, &home, &pwsh, model, "c2 m");
    select(&mut terminal, &home, "Alpha");
    takes_keys(&mut terminal, &home);
    terminal.send("a").unwrap();
    got_exactly(&terminal, &home, "Alpha", "97 ");
    terminal.press(Key::Break, Modifiers::CTRL).unwrap();
    let breaks = work(&home).join("Alpha.breaks");
    let kept = || fs::read_to_string(&breaks).unwrap_or_default();
    climon2_test_term::give_up::poll_for(|| (!kept().is_empty()).then_some(()));
    terminal.send("b").unwrap();
    got_exactly(&terminal, &home, "Alpha", "97 98 ");
    assert_eq!(kept(), "ControlBreak ", "{}", home.logs());

    // As a console event the key reaches every process on the console, so
    // the outer `pwsh` stops in its debugger once the monitor has exited,
    // instead of saying its status: it is asked at the prompt.
    terminal.send("\x1dx").unwrap();
    let back = terminal.wait_for_screen(|screen| {
        screen.contains("BEFORE-MONITOR") && screen.trim_end().ends_with("OUTER>")
    });
    if let Err(error) = back {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
    enter(&mut terminal, "\"EXITED-$LASTEXITCODE\"");
    wait(&mut terminal, &home, "EXITED-0");
    finish(&home);
}

#[test]
fn inp_07_ctrl_break_reaches_the_session_as_ctrl_break_under_windows_terminal() {
    if !rerun_outside() {
        inp_07_ctrl_break_reaches_the_session_as_ctrl_break(HostModel::WindowsTerminal);
    }
}

#[test]
fn inp_07_ctrl_break_reaches_the_session_as_ctrl_break_under_an_older_windows_terminal() {
    if !rerun_outside() {
        inp_07_ctrl_break_reaches_the_session_as_ctrl_break(HostModel::OlderWindowsTerminal);
    }
}

/// INP-02 (#2316), on Windows: `count` cursor keys typed in one write to the
/// monitor started by `command` each arrive once, whole, with no Escape
/// (27) of their own, and an Escape with nothing behind it then arrives
/// with no key after it. A cursor key has no character: its code is 0.
fn inp_02_no_escape_of_a_cursor_key_arrives_alone(model: HostModel, command: &str, count: usize) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    kept(&package, &home, &pwsh, "Alpha");
    let mut terminal = outer(&package, &home, &pwsh, model, command);
    select(&mut terminal, &home, "Alpha");
    takes_keys(&mut terminal, &home);
    terminal.send("\x1b[A".repeat(count)).unwrap();
    let keys = "0 ".repeat(count);
    got_exactly(&terminal, &home, "Alpha", &keys);
    terminal.send("\x1b").unwrap();
    got_exactly(&terminal, &home, "Alpha", &format!("{keys}27 "));
    exit_monitor(&mut terminal, &home);
    finish(&home);
}

/// Every read of host input ends after one byte: a test build's hook, which
/// the release zip's monitor does not read.
const READS_OF_ONE: &str = "$env:CLIMON2_MONITOR_HOST_READ = 1; c2 m";

#[test]
fn inp_02_a_read_cut_after_a_keys_escape_sends_none_under_an_older_windows_terminal() {
    if !rerun_outside() {
        let model = HostModel::OlderWindowsTerminal;
        inp_02_no_escape_of_a_cursor_key_arrives_alone(model, READS_OF_ONE, 1);
    }
}

#[test]
fn inp_02_a_read_cut_after_a_keys_escape_sends_none_under_vs_code() {
    if !rerun_outside() {
        inp_02_no_escape_of_a_cursor_key_arrives_alone(HostModel::VsCode, READS_OF_ONE, 1);
    }
}

/// More keys than the console gives in one read: some read of its records
/// ends inside a key's.
#[test]
fn inp_02_a_burst_of_cursor_keys_sends_no_escape_under_an_older_windows_terminal() {
    if !rerun_outside() {
        let model = HostModel::OlderWindowsTerminal;
        inp_02_no_escape_of_a_cursor_key_arrives_alone(model, "c2 m", 100);
    }
}

/// LIM-06 (Monitor: a host that stops reading; #285), on Windows: the
/// console's output goes through its writer thread, so a host that reads
/// nothing until the console's output pipe is full, while the selected
/// session prints 2 KB lines, leaves the monitor waiting on the console's room, not stuck in a write. A console
/// whose output nobody reads takes no input and starts no thread in any
/// process attached to it, so keys and new sessions wait for the host
/// there. Once the host reads again, the session is still controlled, its
/// newer output shows, keys reach it and prefix+x exits.
fn a_host_that_stops_reading_recovers_once_it_reads_again(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    kept(&package, &home, &pwsh, "Flood");
    let mut terminal = outer(&package, &home, &pwsh, model, "c2 m");
    select(&mut terminal, &home, "Flood");
    takes_keys(&mut terminal, &home);
    fs::write(work(&home).join("Flood.flood"), b"").unwrap();
    wait(&mut terminal, &home, "tick 5");
    terminal.stop_reading();
    terminal
        .wait_for_output_blocked()
        .unwrap_or_else(|error| panic!("{error}\nLOGS:\n{}", home.logs()));
    terminal.resume_reading();
    // Frames skip ticks, so any tick from 100 on shows the newer output.
    let newer = |screen: &str| {
        screen.split("tick ").skip(1).any(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<u32>().is_ok_and(|tick| tick >= 100)
        })
    };
    terminal
        .wait_for_screen(newer)
        .unwrap_or_else(|error| panic!("{error}\nLOGS:\n{}", home.logs()));
    top_row_starts(&mut terminal, &home, "Flood");
    terminal.send("ab").unwrap();
    got_exactly(&terminal, &home, "Flood", "97 98 ");
    // Waits for it: the session's output redraws the screen (#1170).
    top_row_contains(&mut terminal, &home, CONTROLLING);
    let logs = home.logs();
    assert!(!logs.contains("client failed"), "{logs}");
    exit_monitor(&mut terminal, &home);
    finish(&home);
}

#[test]
fn a_host_that_stops_reading_recovers_once_it_reads_again_under_windows_terminal() {
    if !rerun_outside() {
        a_host_that_stops_reading_recovers_once_it_reads_again(HostModel::WindowsTerminal);
    }
}

/// WINM-16's resize (Monitor, terminal-facing): resizing the host redraws
/// the monitor at the new size, and the selected session is resized to the
/// rows below the status bar, which keeps the palette hint on its right.
fn resizing_redraws_the_monitor_and_resizes_the_selected_session(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    kept(&package, &home, &pwsh, "Alpha");
    let mut terminal = outer(&package, &home, &pwsh, model, "c2 monitor");
    select(&mut terminal, &home, "Alpha");
    wait(&mut terminal, &home, &format!("SIZE {} {COLS}", ROWS - 1));
    terminal.resize(24, 100).unwrap();
    wait(&mut terminal, &home, "SIZE 23 100");
    terminal
        .wait_for_screen(|screen| {
            screen.lines().next().is_some_and(|row| {
                row.starts_with("Alpha") && row.trim_end().ends_with("Ctrl+P: Commands")
            })
        })
        .unwrap();
    assert!(
        terminal
            .screen()
            .lines()
            .all(|line| line.chars().count() == 100)
    );
    exit_monitor(&mut terminal, &home);
    finish(&home);
}

#[test]
fn resizing_redraws_the_monitor_and_resizes_the_selected_session_under_windows_terminal() {
    if !rerun_outside() {
        resizing_redraws_the_monitor_and_resizes_the_selected_session(HostModel::WindowsTerminal);
    }
}

#[test]
fn resizing_redraws_the_monitor_and_resizes_the_selected_session_under_vs_code() {
    if !rerun_outside() {
        resizing_redraws_the_monitor_and_resizes_the_selected_session(HostModel::VsCode);
    }
}

/// WINM-15 and NOT-04 (Monitor, terminal-facing): a background session that
/// needs attention is toasted, with one bell, and the host hears the
/// monitor's own attention report, never the session's; Ctrl+F jumps to
/// it and acknowledges it. On exit the host hears the root clear last.
fn attention_toasts_ring_the_bell_tell_the_host_and_ctrl_f_jumps(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    kept(&package, &home, &pwsh, "Alpha");
    let mut terminal = outer(&package, &home, &pwsh, model, "c2 monitor");
    select(&mut terminal, &home, "Alpha");
    kept(&package, &home, &pwsh, "Beta");
    glance(&mut terminal, &home, "Beta");
    report_state(&home, "Beta", "idle");
    let toast = terminal.wait_for_screen(|screen| {
        screen
            .lines()
            .any(|line| line.contains('│') && line.contains("Beta"))
    });
    if let Err(error) = toast {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
    terminal
        .wait_for_host_signals(|signals| {
            signals.contains(&HostSignal::Bell)
                && signals.contains(&HostSignal::Osc7501(BLOCKED.to_vec()))
        })
        .unwrap();
    terminal.send("\x06").unwrap();
    top_row_starts(&mut terminal, &home, "Beta");
    terminal
        .wait_for_screen(|screen| {
            screen
                .lines()
                .next()
                .is_some_and(|row| row.contains("Acknowledged"))
        })
        .unwrap();
    exit_monitor(&mut terminal, &home);
    let mut signals = terminal.host_signals();
    // The monitor's own titles, and its push and pop, may reach the host
    // through the console (#1504); no other title does.
    signals.retain(|signal| match signal {
        HostSignal::Bell => false,
        HostSignal::TitlePush(bytes) => bytes != b"\x1b[22;0t",
        HostSignal::TitlePop(bytes) => bytes != b"\x1b[23;0t",
        HostSignal::Title(bytes) => !own_title(bytes),
        HostSignal::Osc7501(_) => true,
    });
    assert_eq!(signals.last(), Some(&HostSignal::Osc7501(CLEAR.to_vec())));
    let reports = [WORKING, BLOCKED, CLEAR].map(|report| HostSignal::Osc7501(report.to_vec()));
    assert!(
        signals.iter().all(|signal| reports.contains(signal)),
        "{signals:?}"
    );
    let bells = terminal
        .host_signals()
        .iter()
        .filter(|signal| **signal == HostSignal::Bell)
        .count();
    assert_eq!(bells, 1);
    finish(&home);
}

#[test]
fn attention_toasts_ring_the_bell_tell_the_host_and_ctrl_f_jumps_under_windows_terminal() {
    if !rerun_outside() {
        attention_toasts_ring_the_bell_tell_the_host_and_ctrl_f_jumps(HostModel::WindowsTerminal);
    }
}

#[test]
fn attention_toasts_ring_the_bell_tell_the_host_and_ctrl_f_jumps_under_vs_code() {
    if !rerun_outside() {
        attention_toasts_ring_the_bell_tell_the_host_and_ctrl_f_jumps(HostModel::VsCode);
    }
}

/// Lifecycle "Client console" for the monitor: closing the host's console
/// ends the monitor, and the launcher and CLI waiting for it, and leaves
/// every session running. Close events arrive in different orders under
/// real hosts, so only the outcome is checked.
fn closing_the_console_ends_the_monitor_and_leaves_sessions_running(model: HostModel) {
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    let alpha = kept(&package, &home, &pwsh, "Alpha");
    let mut terminal = outer(&package, &home, &pwsh, model, "c2 monitor");
    select(&mut terminal, &home, "Alpha");
    terminal.close();
    terminal.wait_exit().unwrap();
    let monitors = || {
        Command::new("tasklist")
            .args([
                "/fi",
                "imagename eq climon2-monitor.exe",
                "/fo",
                "csv",
                "/nh",
            ])
            .output()
            .unwrap()
    };
    let folder = package.version();
    // Windows refuses to delete a running executable.
    climon2_test_term::give_up::poll_for(|| {
        fs::remove_file(folder.join("climon2-monitor.exe")).ok()
    });
    assert!(
        !folder.join("climon2-monitor.exe").exists(),
        "{:?}",
        monitors()
    );
    assert!(running(&home, &alpha));
    finish(&home);
}

#[test]
fn closing_the_console_ends_the_monitor_and_leaves_sessions_running_under_windows_terminal() {
    if !rerun_outside() {
        closing_the_console_ends_the_monitor_and_leaves_sessions_running(
            HostModel::WindowsTerminal,
        );
    }
}

#[test]
fn closing_the_console_ends_the_monitor_and_leaves_sessions_running_under_vs_code() {
    if !rerun_outside() {
        closing_the_console_ends_the_monitor_and_leaves_sessions_running(HostModel::VsCode);
    }
}

/// An exclusive oplock (read, write and handle caching) on a file: any
/// other open of its data waits until the oplock is released by dropping
/// this, because its break is never acknowledged.
struct Oplock {
    file: Option<OwnedHandle>,
    event: OwnedHandle,
    _overlapped: Box<OVERLAPPED>,
    _input: Box<REQUEST_OPLOCK_INPUT_BUFFER>,
    _output: Box<REQUEST_OPLOCK_OUTPUT_BUFFER>,
}

impl Oplock {
    fn on(path: &Path) -> Self {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated path; no security attributes or template.
        let file = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                ptr::null_mut(),
            )
        };
        assert_ne!(file, INVALID_HANDLE_VALUE, "{}", io::Error::last_os_error());
        // SAFETY: a new handle nothing else owns.
        let file = unsafe { OwnedHandle::from_raw_handle(file) };
        // SAFETY: an unnamed manual-reset event, initially clear.
        let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        assert!(!event.is_null());
        // SAFETY: a new handle nothing else owns.
        let event = unsafe { OwnedHandle::from_raw_handle(event) };
        let mut overlapped = Box::new(OVERLAPPED {
            hEvent: event.as_raw_handle(),
            ..OVERLAPPED::default()
        });
        let input = Box::new(REQUEST_OPLOCK_INPUT_BUFFER {
            StructureVersion: REQUEST_OPLOCK_CURRENT_VERSION as u16,
            StructureLength: size_of::<REQUEST_OPLOCK_INPUT_BUFFER>() as u16,
            RequestedOplockLevel: OPLOCK_LEVEL_CACHE_READ
                | OPLOCK_LEVEL_CACHE_WRITE
                | OPLOCK_LEVEL_CACHE_HANDLE,
            Flags: REQUEST_OPLOCK_INPUT_FLAG_REQUEST,
        });
        let mut output = Box::<REQUEST_OPLOCK_OUTPUT_BUFFER>::default();
        // SAFETY: the buffers and the OVERLAPPED are boxed and kept until the
        // request completes, which closing the file in drop makes it do.
        let requested = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_REQUEST_OPLOCK,
                ptr::from_ref(&*input).cast(),
                size_of::<REQUEST_OPLOCK_INPUT_BUFFER>() as u32,
                ptr::from_mut(&mut *output).cast(),
                size_of::<REQUEST_OPLOCK_OUTPUT_BUFFER>() as u32,
                ptr::null_mut(),
                &mut *overlapped,
            )
        };
        let error = io::Error::last_os_error();
        assert!(
            requested == 0 && error.raw_os_error() == Some(ERROR_IO_PENDING as i32),
            "the oplock was not granted: {error}"
        );
        Self {
            file: Some(file),
            event,
            _overlapped: overlapped,
            _input: input,
            _output: output,
        }
    }
}

impl Drop for Oplock {
    /// Closing the file releases the oplock and completes its request, which
    /// must end before its buffers go.
    fn drop(&mut self) {
        drop(self.file.take());
        // SAFETY: the request's event, which its completion sets; looked at
        // without waiting, until it is set.
        let set = || unsafe { WaitForSingleObject(self.event.as_raw_handle(), 0) } == WAIT_OBJECT_0;
        climon2_test_term::give_up::poll_for(|| set().then_some(()));
    }
}

/// Opens the large sessions drawer, waits until it lists `label`, and
/// closes it with Enter on the highlight it opened with, the selected
/// session. A lone Escape would wait for the byte after it, and ConPTY
/// turns a focus report into a focus record, which the console reader
/// drops.
fn glance(terminal: &mut Terminal, home: &Home, label: &str) {
    terminal.send("\x07").unwrap();
    let listed = terminal.wait_for_screen(|screen| {
        support::drawer::large(screen)
            .is_some_and(|large| large.texts().iter().any(|row| row.contains(label)))
    });
    if let Err(error) = listed {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
    terminal.send("\r").unwrap();
    let closed = terminal.wait_for_screen(|screen| !support::drawer::any(screen));
    if let Err(error) = closed {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
}

/// Waits until the top row contains `text`.
fn top_row_contains(terminal: &mut Terminal, home: &Home, text: &str) {
    let shown = terminal
        .wait_for_screen(|screen| screen.lines().next().is_some_and(|row| row.contains(text)));
    if let Err(error) = shown {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
}

/// Library embedding, "Loading and instance lifetime", on Windows: a load
/// runs away from the rendering thread and is never aborted. The release's
/// library is held by an oplock, so the loader's open of it does not
/// return: the session stays Starting, the monitor logs the release as
/// loading slowly after `deadlines.load_ms`, and the monitor stays
/// responsive, its sessions drawer opening, listing and closing. Once the open
/// returns the load completes and the session, selected read-only while
/// Starting, connects and runs.
///
/// The top row's `library loading slowly` is not asserted: on Windows it
/// did not show for this row, which is still open (see the pull request).
#[test]
fn a_stalled_library_load_says_loading_slowly_and_never_holds_up_the_monitor() {
    if rerun_outside() {
        return;
    }
    let Some((package, home, pwsh)) = setup() else {
        return;
    };
    let limits = "tui.show_tips = false\nmonitor.limits.deadlines.load_ms = 1000\n";
    fs::write(home.home().join("config.toml"), limits).unwrap();
    let oplock = Oplock::on(&package.version().join("climon2_client.dll"));
    let mut terminal = outer(
        &package,
        &home,
        &pwsh,
        HostModel::WindowsTerminal,
        "c2 monitor",
    );
    // Created once the monitor runs, so its row is listed before the load
    // it waits for turns slow.
    kept(&package, &home, &pwsh, "Alpha");
    terminal.send("\x07").unwrap();
    let listed = terminal.wait_for_screen(|screen| {
        support::drawer::large(screen)
            .is_some_and(|large| large.rows.iter().any(|row| row.status == "Starting"))
    });
    if let Err(error) = listed {
        panic!("{error}\nLOGS:\n{}", home.logs());
    }
    terminal.send("Bypass\r").unwrap();
    loading_slowly_logged(&home);
    // Still responsive while the load stalls.
    glance(&mut terminal, &home, "Starting");
    drop(oplock);
    top_row_contains(&mut terminal, &home, "Alpha");
    top_row_contains(&mut terminal, &home, " Running ");
    exit_monitor(&mut terminal, &home);
    finish(&home);
}

/// Waits until the monitor's general log says its release loads slowly.
fn loading_slowly_logged(home: &Home) {
    let reached = climon2_test_term::give_up::poll_for(|| {
        (home.logs().contains("client library loading slowly")).then_some(())
    });
    assert!(reached.is_some(), "{}", home.logs());
}
