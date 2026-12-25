//! Toasts about no session, where toasts sit and the bell's toggle (#859;
//! docs/for-humans/behaviour/monitor/toasts.md) through the packaged
//! product: the first-run toast names the command palette's key once per
//! climon2 home, toasts sit at their configured spot a margin from the
//! session's area, "Toggle bell" saves the choice and says so, and while the
//! drawers are hidden notices are toasts. Nothing here needs a test hook,
//! so every test also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{AnsiColor, Color, Terminal, dialog::palette as open_palette, give_up};
use std::fs;
use support::{NO_TIPS, Package};

const ROWS: u16 = 30;
const COLS: u16 = 120;
const FIRST_RUN: &str = "Press Ctrl+P for commands";

/// Writes the preferences file `saved`, if any, and the settings
/// `settings` after patient deadlines for a loaded host.
fn configure(package: &Package, saved: Option<&str>, settings: &str) {
    let home = package.isolation.climon2_home();
    if let Some(saved) = saved {
        fs::write(home.join("monitor-preferences.toml"), saved).unwrap();
    }
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{NO_TIPS}{settings}\n[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// `c2 monitor` on its own host, [`ROWS`] by [`COLS`].
fn monitor(package: &Package) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, ROWS, COLS).unwrap()
}

fn preferences(package: &Package) -> String {
    let home = package.isolation.climon2_home();
    fs::read_to_string(home.join("monitor-preferences.toml")).unwrap_or_default()
}

/// Exits the monitor with prefix+x.
fn exited(mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// A toast saying `text` as the host shows it: its border around the text,
/// one blank cell each side.
fn toast(text: &str) -> [String; 3] {
    let border = "─".repeat(text.chars().count() + 2);
    [
        format!("╭{border}╮"),
        format!("│ {text} │"),
        format!("╰{border}╯"),
    ]
}

/// Waits until the host shows the toast saying `text` whole, its top-left
/// corner at `(row, column)` from 0, its border in `colour`.
fn toast_at(terminal: &Terminal, text: &str, (row, column): (usize, usize), colour: AnsiColor) {
    let toast = toast(text);
    give_up::wait_for(&format!("the toast {text:?} at {row}, {column}"), || {
        let screen = terminal.screen();
        let lines: Vec<&str> = screen.lines().collect();
        let placed = toast.iter().enumerate().all(|(at, line)| {
            let shown = lines
                .get(row + at)
                .map(|shown| shown.chars().skip(column).collect::<String>());
            shown.is_some_and(|shown| shown.starts_with(line.as_str()))
        });
        let corner = terminal.cells(row).get(column).map(|cell| cell.foreground);
        (placed && corner == Some(Color::Ansi(colour))).then_some(())
    });
}

/// Waits until the host shows `text`.
fn shown(terminal: &Terminal, text: &str) {
    give_up::wait_for(&format!("{text:?} shown"), || {
        terminal.screen().contains(text).then_some(())
    });
}

/// Runs the command named `name` from the command palette.
fn palette(terminal: &mut Terminal, name: &str) {
    terminal.send("\x10").unwrap();
    give_up::wait_for("the command palette", || {
        open_palette(&terminal.screen()).map(|_| ())
    });
    terminal.send(format!("{name}\r")).unwrap();
    give_up::wait_for("the command palette to close", || {
        open_palette(&terminal.screen()).is_none().then_some(())
    });
}

/// KEY-10, TST-01 and TST-08 (Monitor): a fresh climon2 home with key
/// hints on shows one first-run toast, `Press Ctrl+P for commands`, with a
/// magenta border, at the bottom-right of the session's area 1 row and 2
/// columns from its edges; once it has shown, `first_run_hint_shown` is
/// saved and a restart shows none. Placed top-left, a toast keeps the
/// margin below the status drawer.
#[test]
fn key_10_the_first_run_toast_shows_once_at_its_spot() {
    let package = Package::new();
    configure(&package, None, "");
    let terminal = monitor(&package);
    let width = FIRST_RUN.len() + 4;
    let bottom_right = (usize::from(ROWS) - 4, usize::from(COLS) - 2 - width);
    toast_at(&terminal, FIRST_RUN, bottom_right, AnsiColor::Magenta);
    give_up::wait_for("first_run_hint_shown saved", || {
        preferences(&package)
            .contains("first_run_hint_shown = true")
            .then_some(())
    });
    exited(terminal);
    let saved = preferences(&package);
    let terminal = monitor(&package);
    shown(&terminal, "No sessions to show.");
    let quiet = toast(FIRST_RUN);
    assert!(
        !terminal.screen().contains(&quiet[1]),
        "{}",
        terminal.screen()
    );
    exited(terminal);

    let placed = Package::new();
    configure(&placed, None, "tui.toast.position = \"top-left\"");
    let terminal = monitor(&placed);
    toast_at(&terminal, FIRST_RUN, (4, 2), AnsiColor::Magenta);
    exited(terminal);
    assert!(saved.contains("first_run_hint_shown = true"), "{saved}");
    package.assert_clean();
    placed.assert_clean();
}

/// KEY-10 (Monitor): with key hints off there is no first-run toast and
/// nothing is saved; in Prefixed mode it names the prefix as its digit.
#[test]
fn key_10_no_first_run_toast_with_key_hints_off_and_prefixed_names_the_prefix() {
    let package = Package::new();
    configure(&package, None, "tui.show_key_hints = false");
    let terminal = monitor(&package);
    shown(&terminal, "No sessions to show.");
    assert!(!terminal.screen().contains("for commands"));
    exited(terminal);
    assert_eq!(preferences(&package), "");
    let prefixed = "version = 1\nkey_mode = \"prefixed\"\n";
    configure(&package, Some(prefixed), "");
    let terminal = monitor(&package);
    let width = "Press Ctrl+5 then Ctrl+P for commands".len() + 4;
    let at = (usize::from(ROWS) - 4, usize::from(COLS) - 2 - width);
    toast_at(
        &terminal,
        "Press Ctrl+5 then Ctrl+P for commands",
        at,
        AnsiColor::Magenta,
    );
    exited(terminal);
    package.assert_clean();
}

/// TST-07 (Monitor): "Toggle bell" in the palette turns the bell off,
/// says `Bell off` in a bright black notice toast, names the state in the
/// palette and saves it; the choice survives a restart.
#[test]
fn tst_07_toggle_bell_says_and_saves_the_choice() {
    let package = Package::new();
    configure(
        &package,
        Some("version = 1\nfirst_run_hint_shown = true\n"),
        "",
    );
    let mut terminal = monitor(&package);
    shown(&terminal, "No sessions to show.");
    palette(&mut terminal, "toggle bell");
    let at = (
        usize::from(ROWS) - 4,
        usize::from(COLS) - 2 - "Bell off".len() - 4,
    );
    toast_at(&terminal, "Bell off", at, AnsiColor::BrightBlack);
    give_up::wait_for("bell = false saved", || {
        preferences(&package).contains("bell = false").then_some(())
    });
    exited(terminal);
    let mut terminal = monitor(&package);
    shown(&terminal, "No sessions to show.");
    terminal.send("\x10").unwrap();
    terminal.send("toggle bell").unwrap();
    shown(&terminal, "Toggle bell (off)");
    terminal.send("\r").unwrap();
    toast_at(&terminal, "Bell on", (26, 107), AnsiColor::BrightBlack);
    exited(terminal);
    package.assert_clean();
}

/// CHR-04 and CHR-05 (Monitor): a monitor starting with its drawers
/// hidden and key hints on says how to show them in a notice toast at the
/// bottom-right of the whole host; Toggle chrome while hidden says what it
/// chose. A broken preferences file, with key hints off, is a notice toast
/// naming its problem, cut at 40% of the host's width (SET-06), and the
/// file is left as it was.
#[test]
fn chr_05_while_hidden_notices_are_toasts_and_a_broken_file_is_one() {
    let package = Package::new();
    let hidden = "version = 1\nfirst_run_hint_shown = true\ndrawers_hidden = true\n";
    configure(&package, Some(hidden), "");
    let mut terminal = monitor(&package);
    let said = "Drawers hidden: Ctrl+O shows them";
    let at = (
        usize::from(ROWS) - 4,
        usize::from(COLS) - 2 - said.len() - 4,
    );
    toast_at(&terminal, said, at, AnsiColor::BrightBlack);
    palette(&mut terminal, "toggle chrome");
    shown(&terminal, "│ Chrome off │");
    exited(terminal);

    let broken = "first_run_hint_shown = true\n";
    configure(&package, Some(broken), "tui.show_key_hints = false");
    let terminal = monitor(&package);
    // At most 40% of the host wide, the notice is cut with `…`.
    shown(
        &terminal,
        "│ Monitor preferences: version is missing or … │",
    );
    exited(terminal);
    assert_eq!(preferences(&package), broken);
    package.assert_clean();
}

/// TST-05 and TST-08 (Monitor, #1492): the toast of a named session's copy
/// has its name in the session's colour, then the rest of its line in the
/// colour of the toast's rounded border.
#[test]
fn tst_05_a_named_sessions_toast_has_its_name_in_its_colour() {
    let package = Package::new();
    configure(
        &package,
        Some("version = 1\nfirst_run_hint_shown = true\n"),
        "tui.animation_ms.toast_hold = 5000",
    );
    let script = "printf '\\033]2;vim\\007'; until [ -e \"$HOME/finish\" ]; do \
                  if [ -e \"$HOME/copy\" ]; then rm \"$HOME/copy\"; \
                  printf '\\033]52;c;SGVsbG8=\\007'; fi; sleep 0.05; done";
    let args = ["exec", "--detached", "--name", "api", "--color", "green"];
    let args = [&args[..], &["/bin/bash", "-c", script]].concat();
    let output = support::scripted_to(&package, "c2", &args, std::process::Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let terminal = monitor(&package);
    shown(&terminal, "api • vim");
    let home = package.isolation.home();
    fs::write(home.join("copy"), b"").unwrap();
    let said = "api • vim: copied 5 B";
    let width = said.chars().count() + 4;
    let at = (usize::from(ROWS) - 4, usize::from(COLS) - 2 - width);
    give_up::wait_for("the copy's toast, its name green", || {
        let row = terminal.cells(at.0 + 1);
        let line = &row[at.1..at.1 + width];
        let text: String = line.iter().map(|cell| cell.text.as_str()).collect();
        (text == toast(said)[1]).then_some(())?;
        let colours = line.iter().filter(|cell| cell.text != " ");
        let colours: Vec<_> = colours.map(|cell| cell.foreground).collect();
        let (name, rest) = (
            [Color::Ansi(AnsiColor::Green); 3],
            Color::Ansi(AnsiColor::Cyan),
        );
        let named = colours[0] == rest && colours[1..4] == name;
        let others = colours[4..].iter().all(|colour| *colour == rest);
        (named && others).then_some(())
    });
    // The session outlives the monitor: one that ended as the monitor left
    // it would leave that unconfirmed, and the monitor would exit with 125.
    exited(terminal);
    fs::write(home.join("finish"), b"").unwrap();
    package.assert_clean();
}
