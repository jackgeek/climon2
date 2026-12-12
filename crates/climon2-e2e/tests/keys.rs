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
        "version = 1\nfirst_run_hint_shown = true\nchrome = false\n",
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
    let fields = ["Running", "Controlling", mode];
    let expected = support::status_bar(usize::from(COLS), "Alpha", fields, None, Some(hint));
    terminal
        .wait_for_screen(TIMEOUT, |screen| {
            screen.lines().next() == Some(expected.as_str()) && screen.contains("RAW")
        })
        .unwrap_or_else(|_| panic!("never showed {expected:?}:\n{}", terminal.screen()));
}

/// Waits until the open session list shows Alpha, then closes it.
fn listed_then_closed(terminal: &mut Terminal) {
    let shows = |screen: &str| {
        let large = support::drawer::large(screen);
        large.is_some_and(|large| large.texts().iter().any(|row| row.contains("Alpha")))
    };
    terminal
        .wait_for_screen(TIMEOUT, shows)
        .unwrap_or_else(|_| panic!("no session list:\n{}", terminal.screen()));
    terminal.send("\x1b\x1b[I").unwrap();
    support::drawer::wait_closed(terminal);
}

/// Ends the recording session, waits until it has ended, and checks the
/// package is left clean.
fn finished(package: &Package) {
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
    let mut terminal = monitor(&package, "Direct", "Ctrl+P: commands");
    terminal.send("\x1d2").unwrap();
    let prefixed = "Ctrl+5 then P: commands";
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
    top_row(&mut terminal, "Direct", "Ctrl+P: commands");
    terminal.send("\x07").unwrap();
    listed_then_closed(&mut terminal);
    // Closing widens Alpha again, and keys wait until the restoration that
    // brings is ready (#858).
    top_row(&mut terminal, "Direct", "Ctrl+P: commands");
    terminal.send("\x1d\x07").unwrap();
    received(&package, b"\x07a\x07");
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    drop(terminal);
    finished(&package);
}

/// The left border's column of the command palette: 60% of the host's
/// width, centred.
const PALETTE_LEFT: usize = 24;

/// The palette's entries on `screen`, trimmed: each row below the query
/// line inside its border.
fn palette_entries(screen: &str) -> Vec<String> {
    let inner = usize::from(COLS) * 3 / 5 - 2;
    screen
        .lines()
        .skip(3)
        .map(|line| line.chars().skip(PALETTE_LEFT).collect::<Vec<_>>())
        .take_while(|cells| cells.first() == Some(&'│'))
        .map(|cells| {
            cells[1..=inner]
                .iter()
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .collect()
}

/// Waits until the palette is open with `query` and its first entries are
/// `first`.
fn palette_shows(terminal: &mut Terminal, query: &str, first: &[&str]) {
    terminal
        .wait_for_screen(TIMEOUT, |screen| {
            let lines: Vec<&str> = screen.lines().collect();
            let titled = lines
                .get(1)
                .is_some_and(|line| line.contains("┌ commands "));
            let typed = lines.get(2).is_some_and(|line| {
                let cells: String = line.chars().skip(PALETTE_LEFT + 1).collect();
                cells.trim_end_matches([' ', '│']) == query
            });
            let entries = palette_entries(screen);
            titled && typed && entries.len() >= first.len() && entries[..first.len()] == *first
        })
        .unwrap_or_else(|_| panic!("never showed {query:?} {first:?}:\n{}", terminal.screen()));
}

/// Waits until the palette is gone.
fn palette_closed(terminal: &mut Terminal) {
    terminal
        .wait_for_screen(TIMEOUT, |screen| !screen.contains("┌ commands "))
        .unwrap_or_else(|_| panic!("the palette stayed:\n{}", terminal.screen()));
}

fn entry(name: &str, keys: &str) -> String {
    let inner = usize::from(COLS) * 3 / 5 - 2;
    format!(
        "{name}{}{keys}",
        " ".repeat(inner - name.len() - keys.len())
    )
}

/// KEY-07 (Monitor): Ctrl+P opens the palette below the top row, every
/// command in table order with its keys. A typed query lists the names it
/// matches; Enter on Take control, which cannot run while the monitor
/// controls the session, does nothing. A pasted query is one line; Enter
/// runs the highlighted entry as its key does, here switching the mode.
/// With an empty query the commands run come first, the most recent
/// first. A click outside does nothing, one on an entry runs it. Send next
/// key to session sends the next key, a command's included, to the
/// session unchanged.
#[test]
fn key_07_the_palette_finds_and_runs_commands() {
    let package = Package::new();
    configure(&package);
    recording(&package);
    let mut terminal = monitor(&package, "Direct", "Ctrl+P: commands");
    terminal.send("\x10").unwrap();
    let palette = entry("Command palette", "Ctrl+P, Ctrl+5 then P");
    let direct = entry("Direct keys mode", "Ctrl+5 then 1");
    let prefixed = entry("Prefixed keys mode", "Ctrl+5 then 2");
    palette_shows(&mut terminal, "", &[&palette, &direct, &prefixed]);
    terminal.send("take").unwrap();
    let take = entry("Take control", "You already have control");
    palette_shows(&mut terminal, "take", &[&take]);
    terminal.send("\r\x7f\x7f\x7f\x7f").unwrap();
    palette_shows(&mut terminal, "", &[&palette]);
    terminal.send("\x1b[200~keys\r\nmode\x1b[201~").unwrap();
    palette_shows(&mut terminal, "keys mode", &[&direct, &prefixed]);
    terminal.send("\x1b[B\r").unwrap();
    palette_closed(&mut terminal);
    let hint = "Ctrl+5 then P: commands";
    top_row(&mut terminal, "Prefixed", hint);

    terminal.send("\x1dp").unwrap();
    let prefixed = entry("Prefixed keys mode", "Ctrl+5 then 2");
    let palette = entry("Command palette", "Ctrl+5 then P, Ctrl+5 then Ctrl+P");
    let direct = entry("Direct keys mode", "Ctrl+5 then 1");
    palette_shows(&mut terminal, "", &[&prefixed, &palette, &direct]);
    terminal.send("\x1b[<0;2;26M\x1b[<0;2;26m").unwrap();
    terminal.send("\x1b[<0;40;6M\x1b[<0;40;6m").unwrap();
    palette_closed(&mut terminal);
    top_row(&mut terminal, "Direct", "Ctrl+P: commands");

    terminal.send("\x10send next").unwrap();
    palette_shows(&mut terminal, "send next", &["Send next key to session"]);
    terminal.send("\r").unwrap();
    palette_closed(&mut terminal);
    terminal.send("\x10").unwrap();
    received(&package, b"\x10");
    terminal.send("\x10").unwrap();
    let direct = entry("Direct keys mode", "Ctrl+5 then 1");
    palette_shows(
        &mut terminal,
        "",
        &["Send next key to session", &direct, &prefixed],
    );
    terminal.send("exit\r").unwrap();
    assert_eq!(terminal.wait_exit(TIMEOUT).unwrap(), 0);
    drop(terminal);
    finished(&package);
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
    climon2_test_term::give_up::wait_for("exit's key saved", || {
        let text = fs::read_to_string(&saved).unwrap_or_default();
        text.contains("exit = [\"X\", \"Ctrl+O\"]").then_some(())
    });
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
