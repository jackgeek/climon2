//! Windows's platform scenarios of a console and its programs (#1588,
//! #1661): whole-product scenarios that only Windows has, each cut down to
//! the chain of shipped programs, the other programs or the facts of
//! Windows itself that no climon2 source decides. Platform facts a unit test
//! can hold are proved in `climon2-platform`, not here. They run against the
//! final archive when `CLIMON2_E2E_ARCHIVE` names it, at release and when a
//! change affects Windows.
//!
//! The rows of #1588's table this file holds, by scenario:
//!
//! - A closed console (`WIN-01`): a client's host closing ends it with 129,
//!   and a detached session outlives its host. The relay's half,
//!   `RLY-02-W`, is in `scenarios_windows_relays.rs`.
//! - The shell subset and close statuses (`WIN-02`): Windows PowerShell and
//!   `cmd.exe` as outer and session shell, and the close status `c2 kill`
//!   gives each shell and full-screen app.
//! - Ctrl+Break through the whole chain (`WIN-09`).
//! - Full-width exit statuses through the whole chain (`WIN-10`).
//! - vim and Edit in a session (`WIN-12`: the Windows forms of "real vim edits and saves" and "real `less`
//!   navigates and resizes").
//! - The whole-run privacy sweep (`WIN-13`: log privacy and ADR 0003's private files and folders).
//!
//! They run beside the old tests they were cut from (`packaged_windows.rs`,
//! `shells_windows.rs`, `fullscreen_windows.rs`, `sessions_windows.rs`)
//! until the Windows switch. Every wait is give-up code or a terminal wait
//! that only ends a hung test: no step depends on how fast the machine runs.
//!
//! cargo runs tests in a job that refuses breakaway, and so does the CI
//! runner, so each test runs again outside every job
//! (`climon2_test_term::rerun_outside`).
#![cfg(windows)]
// Each test binary uses part of it.
#[allow(dead_code)]
mod support;

use climon2_core::metadata::SessionMetadata;
use climon2_platform::process;
use climon2_test_term::{App, Key, Modifiers, Terminal, controlled_pwsh, give_up, rerun_outside};
use portable_pty::CommandBuilder;
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use support::{Home, Package, pwsh_arguments, quoted, wait};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

climon2_test_term::outside_relay!();

/// The escape prefix, Ctrl+], then `d`.
const DETACH: &[u8] = b"\x1dd";
/// `0xC000013A`, `STATUS_CONTROL_C_EXIT`: how each shell, and Edit, ends
/// when its console closes.
const CONTROL_C_EXIT: u32 = 0xC000_013A;
/// [`CONTROL_C_EXIT`] as both shells show a status: a signed 32-bit number.
const CLOSED: &str = "-1073741510";
/// The polls of [`give_up::wait_for`] between two tries of
/// [`typed_until_shown`]: retyping more often only floods the shell.
const POLLS_PER_TRY: u32 = 200;

/// `System32` of this Windows.
fn system32() -> PathBuf {
    Path::new(&env::var_os("SystemRoot").unwrap()).join("System32")
}

/// Windows PowerShell 5.1, which every Windows 11 has, by absolute path.
fn windows_powershell() -> PathBuf {
    system32().join(r"WindowsPowerShell\v1.0\powershell.exe")
}

/// The session's shell: the controlled `pwsh`, or locally, where it is
/// missing, Windows PowerShell 5.1 in its place. CI requires the MSI `pwsh`.
fn session_shell() -> PathBuf {
    controlled_pwsh().unwrap_or_else(windows_powershell)
}

/// `c2 <arguments>` from the package with this home, for a terminal.
fn c2(package: &Package, home: &Home, arguments: &[&OsStr]) -> CommandBuilder {
    let mut command = CommandBuilder::new(package.launcher());
    climon2_test_term::outside_any_session(&mut command);
    command.args(arguments);
    command.env("CLIMON2_HOME", home.home());
    command.env("LOCALAPPDATA", home.local());
    command
}

/// `c2 <arguments>` run to its end without a console, with this home.
fn run(package: &Package, home: &Home, arguments: &[&str]) -> Output {
    climon2_test_term::process_outside_any_session(&mut Command::new(package.launcher()))
        .args(arguments)
        .env("CLIMON2_HOME", home.home())
        .env("LOCALAPPDATA", home.local())
        .output()
        .unwrap()
}

fn borrowed(arguments: &[OsString]) -> Vec<&OsStr> {
    arguments.iter().map(OsString::as_os_str).collect()
}

/// `c2 <arguments>` hosted in a terminal of its own under the Windows
/// Terminal model, once `text` shows.
fn hosted(package: &Package, home: &Home, arguments: &[OsString], text: &str) -> Terminal {
    let command = c2(package, home, &borrowed(arguments));
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    wait(&mut terminal, home, text);
    terminal
}

/// `exec <shell>` with the shell profile's start-up at the prompt `INNER> `.
fn exec_arguments(shell: &Path) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = vec!["exec".into(), shell.into()];
    arguments.extend(pwsh_arguments("INNER").into_iter().map(OsString::from));
    arguments
}

/// `attach <id>`, by the id's first eight characters.
fn attach_arguments(id: &str) -> Vec<OsString> {
    vec!["attach".into(), id[..8].into()]
}

/// The home's one session, once its metadata is written.
fn one_session(home: &Home) -> SessionMetadata {
    give_up::wait_for("the home's one session", || {
        <[_; 1]>::try_from(home.sessions())
            .ok()
            .map(|[session]| session)
    })
}

/// Waits until the home lists no session.
fn no_sessions(home: &Home) {
    give_up::wait_for("no session left", || {
        home.sessions().is_empty().then_some(())
    });
}

/// Waits until no session is left and `session`'s daemon has ended.
fn ended(home: &Home, session: &SessionMetadata) {
    give_up::wait_for("the session and its daemon to end", || {
        let gone = home.sessions().is_empty() && !process::is_same_daemon(session).unwrap();
        gone.then_some(())
    });
}

/// Types `line(1)`, and again with the next try's number every
/// [`POLLS_PER_TRY`] polls, until the screen shows `shown` of a try: keys
/// typed before a client reading its console starts, or while a shell
/// redraws after a full-screen app, do not reach the shell. Only a hung
/// test ends the wait; a slow one types more lines, which show numbers too.
fn typed_until_shown(
    terminal: &mut Terminal,
    line: impl Fn(u32) -> String,
    shown: impl Fn(u32) -> String,
) {
    let (mut polls, mut tried) = (0, 0);
    give_up::wait_for("typed input to reach the shell", || {
        if polls % POLLS_PER_TRY == 0 {
            tried += 1;
            support::enter(terminal, &line(tried));
        }
        polls += 1;
        let screen = terminal.screen();
        (1..=tried)
            .any(|attempt| screen.contains(&shown(attempt)))
            .then_some(())
    });
}

/// `WIN-01`, a closed console, Windows Terminal model: closing the host
/// while attached ends the client with 129, the close event's status, and
/// the ordinary session, whose last client is lost, hangs up and ends.
#[test]
fn win_01_closing_the_host_ends_the_client_with_129_and_the_ordinary_session_with_it() {
    if rerun_outside() {
        return;
    }
    let (package, home) = (Package::new(), Home::new());
    let mut host = hosted(
        &package,
        &home,
        &exec_arguments(&session_shell()),
        "INNER> ",
    );
    let session = one_session(&home);

    host.close();
    assert_eq!(host.wait_exit().unwrap(), 129, "{}", host.screen());
    ended(&home, &session);
}

/// `WIN-01`, a closed console, Windows Terminal model: a session detached
/// from its host has no console to lose, so it outlives the host closing,
/// and attaching again restores its screen. How long a session waits once
/// its last client is lost is the daemon's own policy, proved on Linux.
#[test]
fn win_01_a_detached_session_survives_its_host_closing_and_reattaches_restored() {
    if rerun_outside() {
        return;
    }
    let shell = session_shell();
    let (package, home) = (Package::new(), Home::new());
    let mut host = Terminal::spawn(home.pwsh(&package, &shell, "OUTER"), 30, 120).unwrap();
    wait(&mut host, &home, "OUTER> ");
    let inner: Vec<String> = pwsh_arguments("INNER")
        .iter()
        .map(|argument| quoted(argument))
        .collect();
    support::enter(
        &mut host,
        &format!(
            "c2 exec {} {}; \"EXEC-STATUS=$LASTEXITCODE\"",
            quoted(&shell.to_string_lossy()),
            inner.join(" ")
        ),
    );
    wait(&mut host, &home, "INNER> ");
    support::enter(&mut host, "\"$(6*7)-ok\"");
    wait(&mut host, &home, "42-ok");
    let session = one_session(&home);
    let id = session.session_id.to_string();
    host.send(DETACH).unwrap();
    wait(&mut host, &home, "EXEC-STATUS=0");

    host.close();
    host.wait_exit().unwrap();
    drop(host);
    assert!(
        process::is_same_daemon(&session).unwrap(),
        "{}",
        home.logs()
    );

    let mut again = hosted(&package, &home, &attach_arguments(&id), "42-ok");
    support::enter(&mut again, "exit 7");
    assert_eq!(again.wait_exit().unwrap(), 7, "{}", again.screen());
    ended(&home, &session);
}

/// A shell of the subset, by its qualified profile
/// (docs/for-humans/windows/qualification.md, "Shell profiles").
#[derive(Clone, Copy, Debug)]
enum Shell {
    PowerShell,
    Cmd,
}

impl Shell {
    fn path(self) -> PathBuf {
        match self {
            Self::PowerShell => windows_powershell(),
            Self::Cmd => system32().join("cmd.exe"),
        }
    }

    /// Interactive start-up with the prompt `<name>> `.
    fn arguments(self, name: &str) -> Vec<String> {
        match self {
            Self::PowerShell => pwsh_arguments(name),
            Self::Cmd => vec!["/D".into(), "/K".into(), format!("prompt {name}$G$S")],
        }
    }

    /// `line`, then the status it left shown as `<label>=<status>`.
    fn with_status(self, line: &str, label: &str) -> String {
        match self {
            Self::PowerShell => format!("{line}; \"{label}=$LASTEXITCODE\""),
            // `call` expands the status once the line before it has run.
            Self::Cmd => format!("{line} & call echo {label}=%^ERRORLEVEL%"),
        }
    }

    /// A line that shows `base + addend`, which the line itself does not
    /// contain.
    fn sum(self, base: u32, addend: u32) -> String {
        match self {
            Self::PowerShell => format!("{base} + {addend}"),
            Self::Cmd => format!("set /a {base}+{addend}"),
        }
    }

    /// Clears the screen, then runs `line`.
    fn cleared(self, line: &str) -> String {
        match self {
            Self::PowerShell => format!("Clear-Host; {line}"),
            Self::Cmd => format!("cls & {line}"),
        }
    }

    /// `c2 exec` of this shell at the prompt `INNER> `, typed into itself.
    fn exec_line(self) -> String {
        let arguments: Vec<String> = self
            .arguments("INNER")
            .iter()
            .map(|argument| self.quote(argument))
            .collect();
        format!(
            "c2 exec {} {}",
            self.quote(&self.path().to_string_lossy()),
            arguments.join(" ")
        )
    }

    /// `text` as one argument on this shell's command line.
    fn quote(self, text: &str) -> String {
        match self {
            Self::PowerShell => quoted(text),
            // None of the arguments holds a double quote.
            Self::Cmd => format!("\"{text}\""),
        }
    }
}

/// `shell` at the prompt `OUTER> `, hosted under the Windows Terminal model,
/// with the package on `PATH`.
fn outer(package: &Package, home: &Home, shell: Shell) -> Terminal {
    let mut command = CommandBuilder::new(shell.path());
    climon2_test_term::outside_any_session(&mut command);
    command.args(shell.arguments("OUTER"));
    let path = env::var_os("PATH").unwrap_or_default();
    let mut paths = vec![package.folder.clone()];
    paths.extend(env::split_paths(&path));
    command.env("PATH", env::join_paths(paths).unwrap());
    command.env("CLIMON2_HOME", home.home());
    command.env("LOCALAPPDATA", home.local());
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    wait(&mut terminal, home, "OUTER> ");
    terminal
}

/// `WIN-02`, the shell subset (qualification.md, "Coverage") for `shell`,
/// as the outer shell and the session's: it starts and shows its prompt in
/// a session; a command's status reaches it; Ctrl+C interrupts a running
/// command; it detaches and reattaches restored; `exit 7` reaches the outer
/// shell; and `c2 kill` closes it with its measured close status, which
/// the outer shell sees.
fn the_shell_subset(shell: Shell) {
    let (package, home) = (Package::new(), Home::new());
    let mut terminal = outer(&package, &home, shell);

    // Start and prompt.
    support::enter(
        &mut terminal,
        &shell.with_status(&shell.exec_line(), "EXEC-STATUS"),
    );
    wait(&mut terminal, &home, "INNER> ");
    let id = one_session(&home).session_id.to_string();
    support::enter(&mut terminal, &shell.sum(1_000_000, 42));
    wait(&mut terminal, &home, "1000042");

    // A command's status reaches the session's shell.
    support::enter(
        &mut terminal,
        &shell.with_status("cmd /d /c exit 3", "COMMAND-STATUS"),
    );
    wait(&mut terminal, &home, "COMMAND-STATUS=3");

    // Ctrl+C interrupts a running command and the shell takes input again.
    // `ping` shows `Reply from` (on an English Windows, as CI runs) once it
    // runs, so Ctrl+C reaches it rather than the shell starting it. `-t`
    // pings until stopped: a count could run out first on a loaded machine
    // (#1760).
    support::enter(&mut terminal, "ping -t 127.0.0.1");
    wait(&mut terminal, &home, "Reply from");
    terminal.press(Key::Char('c'), Modifiers::CTRL).unwrap();
    // Windows PowerShell drops what was typed before its prompt is back.
    terminal
        .wait_for_screen(|screen| {
            screen
                .lines()
                .map(str::trim)
                .rev()
                .find(|line| !line.is_empty())
                == Some("INNER>")
        })
        .unwrap_or_else(|error| panic!("{error}"));
    support::enter(&mut terminal, &shell.sum(1_000_000, 43));
    wait(&mut terminal, &home, "1000043");

    // Detach, then reattach with the screen restored.
    terminal.send(DETACH).unwrap();
    wait(&mut terminal, &home, "EXEC-STATUS=0");
    support::enter(
        &mut terminal,
        &shell.with_status(&shell.cleared(&format!("c2 attach {id}")), "ATTACH-STATUS"),
    );
    wait(&mut terminal, &home, "1000042");
    typed_until_shown(
        &mut terminal,
        |attempt| shell.sum(3_000_000, attempt),
        |attempt| (3_000_000 + attempt).to_string(),
    );

    // `exit 7` reaches the outer shell.
    support::enter(&mut terminal, "exit 7");
    wait(&mut terminal, &home, "ATTACH-STATUS=7");

    // A kill closes the shell with its measured status, which the outer
    // shell sees.
    support::enter(
        &mut terminal,
        &shell.with_status(&shell.cleared(&shell.exec_line()), "KILLED-STATUS"),
    );
    let session = one_session(&home);
    wait(&mut terminal, &home, "INNER> ");
    let killed = run(&package, &home, &["kill", session.session_id.as_str()]);
    assert_eq!(killed.status.code(), Some(0), "{killed:?}");
    wait(&mut terminal, &home, &format!("KILLED-STATUS={CLOSED}"));
    assert!(home.sessions().is_empty(), "{}", home.logs());
}

#[test]
fn win_02_windows_powershell_passes_the_shell_subset_as_outer_and_session_shell() {
    if rerun_outside() {
        return;
    }
    the_shell_subset(Shell::PowerShell);
}

#[test]
fn win_02_cmd_passes_the_shell_subset_as_outer_and_session_shell() {
    if rerun_outside() {
        return;
    }
    the_shell_subset(Shell::Cmd);
}

/// `WIN-02` for `pwsh`, the shell the subset leaves out: `c2 kill` hangs a
/// session up, and its attached client exits with the shell's status when
/// its console closes, through the client, the CLI and the launcher.
#[test]
fn win_02_kill_ends_a_pwsh_sessions_client_with_the_shells_close_status() {
    if rerun_outside() {
        return;
    }
    let Some(pwsh) = controlled_pwsh() else {
        return;
    };
    let (package, home) = (Package::new(), Home::new());
    let mut client = hosted(&package, &home, &exec_arguments(&pwsh), "INNER> ");
    let id = one_session(&home).session_id.to_string();

    let killed = run(&package, &home, &["kill", &id[..8]]);
    assert_eq!(killed.status.code(), Some(0), "{killed:?}");
    assert_eq!(
        client.wait_exit().unwrap(),
        CONTROL_C_EXIT,
        "{}",
        client.screen()
    );
    no_sessions(&home);
}

/// `WIN-09` (#326): Ctrl+Break pressed in the Windows Terminal model reaches
/// the program in the session through the client, the daemon and its break
/// helper. `ping -t` reports Ctrl+Break and carries on, where Ctrl+C would
/// stop it, so the key-up record carrying ETX that comes with Ctrl+Break
/// never reached the session as Ctrl+C. `timeout`, which keeps the default
/// handler, ends with `0xC000013A`, and `cmd`, the session's shell,
/// survives.
#[test]
fn win_09_ctrl_break_reaches_the_program_in_the_session_and_the_shell_survives() {
    if rerun_outside() {
        return;
    }
    let (package, home) = (Package::new(), Home::new());
    let arguments = ["exec", "cmd", "/d", "/k", "prompt INNER$G"].map(OsStr::new);
    let mut terminal = Terminal::spawn(c2(&package, &home, &arguments), 30, 120).unwrap();
    wait(&mut terminal, &home, "INNER>");

    support::enter(&mut terminal, "ping -t 127.0.0.1");
    wait(&mut terminal, &home, "Reply from");
    terminal.press(Key::Break, Modifiers::CTRL).unwrap();
    wait(&mut terminal, &home, "Control-Break");
    terminal
        .wait_for_screen(|screen| {
            screen
                .split("Control-Break")
                .nth(1)
                .is_some_and(|after| after.contains("Reply from"))
        })
        .unwrap_or_else(|error| panic!("{error}\nLOGS:\n{}", home.logs()));
    assert!(
        !terminal.screen().contains("Control-C"),
        "{}",
        terminal.screen()
    );
    // Ctrl+C, byte 0x03, stops it.
    terminal.send([0x03]).unwrap();
    wait(&mut terminal, &home, "Control-C");

    support::enter(&mut terminal, "cls");
    terminal
        .wait_for_screen(|screen| !screen.contains("Control-C"))
        .unwrap();
    // `timeout`'s longest wait, over a day: a short one could end before
    // Ctrl+Break reaches it on a loaded machine (#1760). Under `/t -1`, the
    // wait with no limit, it was still waiting after Ctrl+Break.
    support::enter(
        &mut terminal,
        &format!("{} /t 99999", climon2_test_term::WINDOWS_TIMEOUT),
    );
    wait(&mut terminal, &home, "press a key");
    terminal.press(Key::Break, Modifiers::CTRL).unwrap();
    // The prompt is back once Ctrl+Break has ended it: a key typed sooner
    // would end it first.
    terminal
        .wait_for_screen(|screen| {
            screen
                .split("press a key")
                .nth(1)
                .is_some_and(|after| after.contains("INNER>"))
        })
        .unwrap_or_else(|error| panic!("{error}\nLOGS:\n{}", home.logs()));
    support::enter(&mut terminal, "echo BREAK-STATUS=%ERRORLEVEL%");
    wait(&mut terminal, &home, "BREAK-STATUS=-1073741510");
    support::enter(&mut terminal, "exit 0");
    assert_eq!(terminal.wait_exit().unwrap(), 0, "{}", terminal.screen());
}

/// `WIN-10` (#322): a command's full 32-bit status, including 259, which
/// Windows also reports for a process still running, passes unchanged
/// through the daemon, the client, the CLI and the launcher.
#[test]
fn win_10_full_width_statuses_pass_through_the_client_the_cli_and_the_launcher() {
    if rerun_outside() {
        return;
    }
    let (package, home) = (Package::new(), Home::new());
    for status in [0xC000_013A_u32, 259, 0xFFFF_FFFF] {
        // cmd.exe takes the status as a signed 32-bit number.
        let exit = format!("exit {}", status as i32);
        let arguments = ["exec", "cmd", "/d", "/c", &exit].map(OsStr::new);
        let mut terminal = Terminal::spawn(c2(&package, &home, &arguments), 24, 80).unwrap();
        let ended = terminal
            .wait_exit()
            .unwrap_or_else(|error| panic!("{error}\nLOGS:\n{}", home.logs()));
        assert_eq!(ended, status, "{status:#x}: {}", terminal.screen());
    }
}

/// The document each app opens, and the line each adds to it.
const ORIGINAL: &str = "fullscreen-original";
const ADDED: &str = "added-through-session";
/// The host's size, and the size it is resized to while an app runs.
const SIZE: (u16, u16) = (30, 120);
const RESIZED: (u16, u16) = (40, 140);

/// How the scenario drives one app: vim for Windows or Microsoft Edit, the
/// pinned downloads verified by SHA-256 (`climon2_test_term::App`).
trait Driver {
    fn arguments(self, document: &Path) -> Vec<String>;
    fn add_line(self, terminal: &mut Terminal);
    fn shows_size(self, terminal: &mut Terminal, home: &Home, rows: u16, cols: u16);
    fn save_and_quit(self, terminal: &mut Terminal);
}

impl Driver for App {
    fn arguments(self, document: &Path) -> Vec<String> {
        let document = document.to_string_lossy().into_owned();
        match self {
            // No vimrc, plugins, viminfo or swap file.
            Self::Vim => vec!["--clean".into(), document],
            Self::Edit => vec![document],
        }
    }

    fn add_line(self, terminal: &mut Terminal) {
        match self {
            Self::Vim => {
                terminal.type_text(&format!("Go{ADDED}")).unwrap();
                terminal
                    .wait_for_screen(|screen| screen.contains("-- INSERT --"))
                    .unwrap_or_else(|error| panic!("{error}"));
                // A lone Escape, which the client passes on once no byte follows.
                terminal.press(Key::Escape, Modifiers::NONE).unwrap();
                terminal
                    .wait_for_screen(|screen| !screen.contains("-- INSERT --"))
                    .unwrap_or_else(|error| panic!("{error}"));
            }
            Self::Edit => {
                // The document ends with a line break, so its end starts a line.
                terminal.press(Key::End, Modifiers::CTRL).unwrap();
                terminal.type_text(ADDED).unwrap();
            }
        }
    }

    /// Fails unless the app shows it now has `rows` rows and `cols` columns.
    fn shows_size(self, terminal: &mut Terminal, home: &Home, rows: u16, cols: u16) {
        match self {
            Self::Vim => {
                terminal
                    .type_text(":echo 'size=' . &lines . 'x' . &columns")
                    .unwrap();
                terminal.press(Key::Enter, Modifiers::NONE).unwrap();
                wait(terminal, home, &format!("size={rows}x{cols}"));
            }
            // Edit draws its status bar on its last row.
            Self::Edit => {
                let last = usize::from(rows) - 1;
                let drawn = |screen: &str| {
                    screen
                        .lines()
                        .nth(last)
                        .is_some_and(|row| !row.trim().is_empty())
                };
                terminal
                    .wait_for_screen(drawn)
                    .unwrap_or_else(|error| panic!("no status bar on row {last}: {error}"));
            }
        }
    }

    fn save_and_quit(self, terminal: &mut Terminal) {
        match self {
            Self::Vim => {
                terminal.type_text(":wq").unwrap();
                terminal.press(Key::Enter, Modifiers::NONE).unwrap();
            }
            Self::Edit => {
                terminal.press(Key::Char('s'), Modifiers::CTRL).unwrap();
                terminal.press(Key::Char('q'), Modifiers::CTRL).unwrap();
            }
        }
    }
}

/// A folder for `APPDATA`, empty, so Edit starts with no settings.
fn appdata(home: &Home) -> PathBuf {
    let appdata = home.0.path().join("appdata");
    fs::create_dir_all(&appdata).unwrap();
    appdata
}

/// The document an app opens, holding [`ORIGINAL`].
fn document(home: &Home) -> PathBuf {
    let document = home.0.path().join("document.txt");
    fs::write(&document, format!("{ORIGINAL}\r\n")).unwrap();
    document
}

/// The app's command line for `pwsh`: its program by absolute path and its
/// arguments, each quoted.
fn app_line(app: App, document: &Path) -> String {
    let program = app.program().unwrap();
    let arguments: Vec<String> = app
        .arguments(document)
        .iter()
        .map(|argument| quoted(argument))
        .collect();
    format!(
        "& {} {}",
        quoted(&program.to_string_lossy()),
        arguments.join(" ")
    )
}

/// vim and Edit in a session, Windows Terminal model: enter `app` from a
/// session's shell, edit, detach, reattach and see its screen restored,
/// resize and see it redraw at the new size, save and quit, and see the
/// shell's main screen restored.
fn the_app_in_a_session(app: App) {
    let (package, home) = (Package::new(), Home::new());
    let document = document(&home);
    let shell = session_shell();
    let mut outer = home.pwsh(&package, &shell, "OUTER");
    outer.env("APPDATA", appdata(&home));
    let mut terminal = Terminal::spawn(outer, SIZE.0, SIZE.1).unwrap();
    wait(&mut terminal, &home, "OUTER> ");
    let inner: Vec<String> = pwsh_arguments("INNER")
        .iter()
        .map(|argument| quoted(argument))
        .collect();
    support::enter(
        &mut terminal,
        &format!(
            "c2 exec {} {}; \"EXEC-STATUS=$LASTEXITCODE\"",
            quoted(&shell.to_string_lossy()),
            inner.join(" ")
        ),
    );
    wait(&mut terminal, &home, "INNER> ");
    support::enter(&mut terminal, "\"before-$(6*7)\"");
    wait(&mut terminal, &home, "before-42");
    let id = one_session(&home).session_id.to_string();

    support::enter(&mut terminal, &app_line(app, &document));
    wait(&mut terminal, &home, ORIGINAL);
    app.add_line(&mut terminal);
    wait(&mut terminal, &home, ADDED);

    terminal.send(DETACH).unwrap();
    wait(&mut terminal, &home, "EXEC-STATUS=0");
    support::enter(
        &mut terminal,
        &format!("Clear-Host; c2 attach {id}; \"ATTACH-STATUS=$LASTEXITCODE\""),
    );
    wait(&mut terminal, &home, ADDED);
    let screen = terminal.screen();
    assert!(screen.contains(ORIGINAL), "not restored: {screen}");

    terminal.resize(RESIZED.0, RESIZED.1).unwrap();
    app.shows_size(&mut terminal, &home, RESIZED.0, RESIZED.1);

    app.save_and_quit(&mut terminal);
    wait(&mut terminal, &home, "before-42");
    terminal
        .wait_for_screen(|screen| !screen.contains(ADDED))
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(!terminal.modes().alternate_screen, "{}", terminal.screen());
    let saved = fs::read_to_string(&document).unwrap();
    assert_eq!(
        saved.lines().collect::<Vec<_>>(),
        [ORIGINAL, ADDED],
        "{saved:?}"
    );

    typed_until_shown(
        &mut terminal,
        |attempt| format!("4000000 + {attempt}"),
        |attempt| (4_000_000 + attempt).to_string(),
    );
    support::enter(&mut terminal, "exit 7");
    wait(&mut terminal, &home, "ATTACH-STATUS=7");
    assert!(home.sessions().is_empty(), "{}", home.logs());
}

/// `WIN-12`, vim and Edit in a session: vim leaves insert mode with a lone Escape,
/// which the client passes on once no byte follows it.
#[test]
fn win_12_vim_in_a_session_edits_detaches_reattaches_resizes_and_quits() {
    if rerun_outside() {
        return;
    }
    the_app_in_a_session(App::Vim);
}

/// `WIN-12`, vim and Edit in a session: Edit starts only once its first device
/// attributes request is answered through the session's pseudoconsole.
#[test]
fn win_12_edit_in_a_session_edits_detaches_reattaches_resizes_and_quits() {
    if rerun_outside() {
        return;
    }
    the_app_in_a_session(App::Edit);
}

/// `WIN-02` for the full-screen apps: `c2 kill` hangs up a session whose
/// command is the app, and its attached client exits with the app's close
/// status through the CLI and the launcher: vim's own `0x1` from its close
/// handler, which writes as it ends, and Edit's `0xC000013A`.
#[test]
fn win_02_kill_ends_an_apps_attached_client_with_the_apps_close_status() {
    if rerun_outside() {
        return;
    }
    for (app, status) in [(App::Vim, 0x1), (App::Edit, CONTROL_C_EXIT)] {
        let (package, home) = (Package::new(), Home::new());
        let document = document(&home);
        let mut command = c2(&package, &home, &[OsStr::new("exec")]);
        command.arg(app.program().unwrap());
        command.args(app.arguments(&document));
        command.env("APPDATA", appdata(&home));
        let mut terminal = Terminal::spawn(command, SIZE.0, SIZE.1).unwrap();
        wait(&mut terminal, &home, ORIGINAL);
        let session = one_session(&home);

        let killed = run(&package, &home, &["kill", session.session_id.as_str()]);
        assert_eq!(killed.status.code(), Some(0), "{app:?} {killed:?}");
        assert_eq!(
            terminal.wait_exit().unwrap(),
            status,
            "{app:?}: {}\nLOGS:\n{}",
            terminal.screen(),
            home.logs()
        );
        no_sessions(&home);
    }
}

/// The session's script in the privacy sweep: it shows the lengths of the
/// argument and environment secrets it got, reads a typed line and shows
/// its length, then exits 23.
const PRIVACY: &str = r#"param($Secret)
"argv-length=$($Secret.Length)"
"env-length=$($env:E2E_SECRET.Length)"
$typed = Read-Host 'input-ready'
"input-received=$($typed.Length)"
exit 23
"#;
const ARGV_SECRET: &str = "argv-secret ' literal spaces -- -78";
const ENV_SECRET: &str = "env-secret-not-for-logs-91b";
const INPUT_SECRET: &str = "input-secret-not-for-logs-72c";

/// `WIN-13`, the whole-run privacy sweep, driven through `pwsh`: with
/// `CLIMON2_LOG=trace`, a session's environment, argument and typed-input
/// secrets reach its command and appear in no log, and every log file,
/// metadata file and managed folder the whole run made carries exactly the
/// private descriptor and is no reparse point (ADR 0003, "Private files and
/// folders"). Each call that makes one is proved in `climon2-platform`; the
/// sweep over everything a real run made is proved only here.
#[test]
fn win_13_no_secret_reaches_a_log_and_every_file_and_folder_the_run_made_is_private() {
    if rerun_outside() {
        return;
    }
    let (package, home) = (Package::new(), Home::new());
    let script = home.0.path().join("privacy.ps1");
    fs::write(&script, PRIVACY).unwrap();
    let shell = session_shell();
    let arguments: [&OsStr; 9] = [
        "exec".as_ref(),
        shell.as_os_str(),
        "-NoLogo".as_ref(),
        "-NoProfile".as_ref(),
        "-ExecutionPolicy".as_ref(),
        "Bypass".as_ref(),
        "-File".as_ref(),
        script.as_os_str(),
        ARGV_SECRET.as_ref(),
    ];
    let mut command = c2(&package, &home, &arguments);
    command.env("CLIMON2_LOG", "trace");
    command.env("E2E_SECRET", ENV_SECRET);
    let mut terminal = Terminal::spawn(command, 30, 120).unwrap();
    wait(&mut terminal, &home, "input-ready");
    let screen = terminal.screen();
    assert!(
        screen.contains(&format!("argv-length={}", ARGV_SECRET.len())),
        "{screen}"
    );
    assert!(
        screen.contains(&format!("env-length={}", ENV_SECRET.len())),
        "{screen}"
    );
    // While the session runs: its metadata, the runtime directory and the
    // logs so far.
    let running = produced(&home);
    assert!(
        running
            .iter()
            .any(|path| path.extension().is_some_and(|extension| extension == "pty")),
        "no metadata among {running:?}"
    );
    assert_private(&running);

    terminal.send(format!("{INPUT_SECRET}\r")).unwrap();
    wait(
        &mut terminal,
        &home,
        &format!("input-received={}", INPUT_SECRET.len()),
    );
    assert_eq!(terminal.wait_exit().unwrap(), 23, "{}", terminal.screen());
    drop(terminal);
    no_sessions(&home);

    let logs = log_files(&home);
    assert!(!logs.is_empty());
    for path in &logs {
        let log = fs::read_to_string(path).unwrap();
        for secret in ["env-secret-not-for-logs", "argv-secret", INPUT_SECRET] {
            assert!(
                !log.contains(secret),
                "{}: secret leaked: {log}",
                path.display()
            );
        }
    }
    // After it ended: the logs it wrote since.
    assert_private(&produced(&home));
}

/// Every file under the home's `logs` folder.
fn log_files(home: &Home) -> Vec<PathBuf> {
    walk(&home.home().join("logs"))
        .into_iter()
        .filter(|path| path.is_file())
        .collect()
}

/// What climon2 manages in the home and the runtime root: the `logs` and
/// `sessions` folders and everything in them, and each runtime directory
/// with its contents but the sockets, which are reparse points of their own
/// kind (ADR 0003).
fn produced(home: &Home) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for folder in ["logs", "sessions"] {
        let folder = home.home().join(folder);
        if folder.exists() {
            paths.push(folder.clone());
            paths.extend(walk(&folder));
        }
    }
    let runtime = fs::read_dir(home.local().join("c2")).unwrap();
    for directory in runtime {
        let directory = directory.unwrap().path();
        paths.push(directory.clone());
        paths.extend(
            walk(&directory)
                .into_iter()
                .filter(|path| path.extension().is_none_or(|extension| extension != "sock")),
        );
    }
    paths
}

/// Everything under `folder`, depth first, without following links.
fn walk(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten() {
        let path = entry.unwrap().path();
        found.push(path.clone());
        if fs::symlink_metadata(&path).unwrap().is_dir() {
            found.extend(walk(&path));
        }
    }
    found
}

/// Fails unless each of `paths` is no reparse point and carries exactly the
/// private descriptor: owned by the user, with one ACE granting the user
/// full control, inherited by what a folder holds.
fn assert_private(paths: &[PathBuf]) {
    let expected = |folder: bool| private_descriptor(if folder { "OICI" } else { "" });
    let (file, folder) = (expected(false), expected(true));
    let found = descriptors(paths);
    for (path, found) in paths.iter().zip(found) {
        let metadata = fs::symlink_metadata(path).unwrap();
        assert_eq!(
            metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT,
            0,
            "{} is a reparse point",
            path.display()
        );
        let wanted = if metadata.is_dir() { &folder } else { &file };
        assert_eq!(&found, wanted, "{}", path.display());
    }
}

/// The private descriptor in SDDL, as `Get-Acl` writes it, with the ACE
/// flags `ace_flags`.
fn private_descriptor(ace_flags: &str) -> String {
    let [descriptor] = powershell(
        "$user = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value; \
         $sddl = \"O:${user}D:P(A;$env:CLIMON2_ACE_FLAGS;FA;;;$user)\"; \
         [Security.AccessControl.RawSecurityDescriptor]::new($sddl).GetSddlForm('Owner, Access')",
        &[("CLIMON2_ACE_FLAGS", OsStr::new(ace_flags))],
    )
    .try_into()
    .unwrap();
    descriptor
}

/// The owner and DACL of each of `paths` in SDDL, as `Get-Acl` reads them.
fn descriptors(paths: &[PathBuf]) -> Vec<String> {
    let joined = env::join_paths(paths).unwrap();
    let found = powershell(
        "foreach ($path in $env:CLIMON2_ACL_PATHS -split ';') { \
         (Get-Acl -LiteralPath $path).GetSecurityDescriptorSddlForm('Owner, Access') }",
        &[("CLIMON2_ACL_PATHS", &joined)],
    );
    assert_eq!(found.len(), paths.len(), "{found:?}");
    found
}

/// The lines Windows PowerShell 5.1 prints for `script`.
fn powershell(script: &str, environment: &[(&str, &OsStr)]) -> Vec<String> {
    let output = Command::new(windows_powershell())
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ])
        // A PowerShell 7 parent's module path would load its own modules here.
        .env_remove("PSModulePath")
        .envs(environment.iter().copied())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}
