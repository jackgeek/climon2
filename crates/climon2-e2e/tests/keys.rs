//! The key modes (#851) through the packaged product: in Direct mode a
//! command's Ctrl key runs it, in Prefixed mode it reaches the session and
//! runs only after the prefix. Nothing here needs a test hook, so every
//! test also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::Terminal;
use std::{
    fs,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};
use support::{Package, TIMEOUT, scripted_to};

const ROWS: u16 = 30;
const COLS: u16 = 120;

/// Saves Don't show again, so the monitor opens without the key
/// introduction, and gives a loaded host patient deadlines.
fn configure(package: &Package) {
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        "version = 1\nfirst_run_hint_shown = true\n",
    )
    .unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `Alpha`, held at Running, its terminal raw and
/// silent, that appends every byte it receives to `$HOME/got` until
/// `$HOME/finish` exists.
fn recording(package: &Package) {
    let script = "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;Alpha\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/got\" & printf RAW; \
         until [ -e \"$HOME/finish\" ] || [ \"$SECONDS\" -ge 120 ]; do sleep 0.05; done; kill $!";
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Waits until the session has received exactly `expected`.
fn received(package: &Package, expected: &[u8]) {
    let path = package.isolation.home().join("got");
    let deadline = Instant::now() + TIMEOUT;
    while fs::read(&path).unwrap_or_default() != expected {
        assert!(
            Instant::now() < deadline,
            "received {:?}",
            fs::read(&path)
                .unwrap_or_default()
                .escape_ascii()
                .to_string()
        );
        thread::sleep(Duration::from_millis(20));
    }
}

/// `c2 monitor` on its own host, once it controls Alpha in `mode` and its
/// top row ends with `hint`.
fn monitor(package: &Package, mode: &str, hint: &str) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    let mut terminal = Terminal::spawn(command, ROWS, COLS).unwrap();
    top_row(&mut terminal, mode, hint);
    terminal
}

/// Waits until the top row shows Alpha controlled in `mode` with `hint`.
fn top_row(terminal: &mut Terminal, mode: &str, hint: &str) {
    let slots = format!(" | Running            | Controlling     | {mode:<8} | {hint}");
    let width = usize::from(COLS) - slots.chars().count();
    let expected = format!("{:<width$}{slots}", "Alpha");
    terminal
        .wait_for_screen(TIMEOUT, |screen| {
            screen.lines().next() == Some(expected.as_str()) && screen.contains("RAW")
        })
        .unwrap_or_else(|_| panic!("never showed {expected:?}:\n{}", terminal.screen()));
}

/// Waits until the open session list shows Alpha, then closes it.
fn listed_then_closed(terminal: &mut Terminal) {
    terminal
        .wait_for_screen(TIMEOUT, |screen| screen.contains('║'))
        .unwrap_or_else(|_| panic!("no session list:\n{}", terminal.screen()));
    terminal.send("\x1b\x1b[I").unwrap();
    terminal
        .wait_for_screen(TIMEOUT, |screen| !screen.contains('║'))
        .unwrap_or_else(|_| panic!("the session list stayed:\n{}", terminal.screen()));
}

/// KEY-06 (Monitor) and KEY-01 (Monitor, Ctrl+G): prefix+2 switches to
/// Prefixed mode at once, shown in the top row's key-mode slot and hint;
/// Ctrl+G then reaches the session and opens the session list only after
/// the prefix. The mode is saved, so a restart opens in it; prefix+2 again
/// changes nothing, and prefix+1 switches back, where Ctrl+G opens the list
/// alone and after the prefix reaches the session.
#[test]
fn key_06_the_key_mode_switches_at_once_and_is_kept_across_a_restart() {
    let package = Package::new();
    configure(&package);
    recording(&package);
    let mut terminal = monitor(&package, "Direct", "Ctrl+G: sessions");
    terminal.send("\x1d2").unwrap();
    let prefixed = "Ctrl+5 then G: sessions";
    top_row(&mut terminal, "Prefixed", prefixed);
    terminal.send("\x07").unwrap();
    received(&package, b"\x07");
    terminal.send("\x1d\x07").unwrap();
    listed_then_closed(&mut terminal);
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    drop(terminal);

    let mut terminal = monitor(&package, "Prefixed", prefixed);
    terminal.send("\x1d2a").unwrap();
    received(&package, b"\x07a");
    top_row(&mut terminal, "Prefixed", prefixed);
    terminal.send("\x1d1").unwrap();
    top_row(&mut terminal, "Direct", "Ctrl+G: sessions");
    terminal.send("\x07").unwrap();
    listed_then_closed(&mut terminal);
    terminal.send("\x1d\x07").unwrap();
    received(&package, b"\x07a\x07");
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    drop(terminal);
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    let deadline = Instant::now() + TIMEOUT;
    while fs::read_dir(&sessions).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "pty"))
    }) {
        assert!(Instant::now() < deadline, "the session never ended");
        thread::sleep(Duration::from_millis(50));
    }
    package.assert_clean();
}

/// `c2 monitor` on its own host with no session, once it shows the empty
/// screen.
fn empty_monitor(package: &Package) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    let mut terminal = Terminal::spawn(command, ROWS, COLS).unwrap();
    waits_for(&mut terminal, "No sessions");
    terminal
}

fn waits_for(terminal: &mut Terminal, text: &str) {
    terminal
        .wait_for_text(text, TIMEOUT)
        .unwrap_or_else(|_| panic!("never showed {text:?}:\n{}", terminal.screen()));
}

/// KEY-08 and SET-08 (Monitor, #853): prefix+? opens the key bindings
/// screen, which names the host's keys and the prefix and shows the saved
/// file's problem; a key captured there for exit acts at once, is saved to
/// `keybindings.toml`, and survives a restart, where the bad entry still
/// falls back with its notice.
#[test]
fn key_08_a_rebinding_survives_a_restart() {
    let package = Package::new();
    configure(&package);
    let saved = package.isolation.climon2_home().join("keybindings.toml");
    fs::write(
        &saved,
        "version = 1\n[bindings]\n\"session.take_control\" = [\"U\"]\n",
    )
    .unwrap();
    let mut terminal = empty_monitor(&package);
    terminal.send("\x1d?").unwrap();
    waits_for(&mut terminal, " key bindings ");
    waits_for(&mut terminal, "Legacy keys  Prefix Ctrl+5");
    waits_for(
        &mut terminal,
        "Saved key bindings: session.take_control: set client.take_control_key instead",
    );
    // Exit is the ninth command.
    for _ in 0..8 {
        terminal.send("\x1b[B").unwrap();
    }
    waits_for(&mut terminal, "Exit the monitor");
    terminal.send("\r").unwrap();
    waits_for(
        &mut terminal,
        "Press a key for Exit the monitor; Escape cancels",
    );
    terminal.send("\x0f").unwrap();
    let deadline = Instant::now() + TIMEOUT;
    while !fs::read_to_string(&saved)
        .unwrap_or_default()
        .contains("exit = [\"X\", \"Ctrl+O\"]")
    {
        assert!(
            Instant::now() < deadline,
            "{:?}",
            fs::read_to_string(&saved)
        );
        thread::sleep(Duration::from_millis(20));
    }
    waits_for(&mut terminal, "Your terminal sends this as Ctrl+O");
    terminal.send("\x1b\x1b[I").unwrap();
    terminal
        .wait_for_screen(TIMEOUT, |screen| !screen.contains(" key bindings "))
        .unwrap_or_else(|_| panic!("the screen stayed:\n{}", terminal.screen()));
    terminal.send("\x0f").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    drop(terminal);

    let mut terminal = empty_monitor(&package);
    terminal.send("\x1d?").unwrap();
    waits_for(&mut terminal, "Saved key bindings: session.take_control");
    terminal.send("\x1b\x1b[I").unwrap();
    terminal
        .wait_for_screen(TIMEOUT, |screen| !screen.contains(" key bindings "))
        .unwrap();
    terminal.send("\x0f").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    package.assert_clean();
}
