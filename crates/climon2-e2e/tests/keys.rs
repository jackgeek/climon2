//! The key modes (#851) through the packaged product: in Direct mode a
//! command's Ctrl key runs it, in Prefixed mode it reaches the session and
//! runs only after the prefix. Nothing here needs a test hook, so every
//! test also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Cell, Color, Mouse, MouseButton, Options, Terminal, dialog::palette as open_palette,
};
use std::{fs, process::Stdio};
use support::{Package, scripted_to};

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

/// A kept session titled `Alpha`, held at Running, its terminal raw, that
/// shows `RAW` and its terminal's rows and columns, again each time they
/// change, and appends every byte it receives to `$HOME/got` until
/// `$HOME/finish` exists. It clears its history with its screen, so the
/// size it showed before is nowhere once it shows the next: a terminal
/// that grows a row takes its top row back from history, and would show
/// an old size again before the program has seen the new one (#2000).
fn recording(package: &Package) {
    let script = "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;Alpha\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/got\" & p=; \
         until [ -e \"$HOME/finish\" ]; do \
         s=$(stty size </dev/tty); if [ \"$s\" != \"$p\" ]; then \
         printf '\\033[H\\033[2J\\033[3JRAW %s' \"$s\"; p=$s; fi; \
         sleep 0.05; done; kill $!";
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Waits until the session has received exactly `expected`.
fn received(package: &Package, expected: &[u8]) {
    let path = package.isolation.home().join("got");
    let reached = climon2_test_term::give_up::poll_for(|| {
        (fs::read(&path).unwrap_or_default() == expected).then_some(())
    });
    assert!(
        reached.is_some(),
        "received {:?}",
        fs::read(&path)
            .unwrap_or_default()
            .escape_ascii()
            .to_string()
    );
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

/// Waits until the top row shows Alpha controlled in `mode` with `hint`,
/// and Alpha shows its size under it, as [`resized`] says.
fn top_row(terminal: &mut Terminal, mode: &str, hint: &str) {
    let fields = ["Running", "Controlling", mode];
    let expected = support::status_bar(usize::from(COLS), "Alpha", fields, None, Some(hint));
    let size = shown_size(ROWS - 1, COLS);
    terminal
        .wait_for_screen(|screen| {
            screen.lines().next() == Some(expected.as_str()) && screen.contains(&size)
        })
        .unwrap_or_else(|_| panic!("never showed {expected:?}:\n{}", terminal.screen()));
}

/// What Alpha shows once its terminal is `rows` by `cols`.
fn shown_size(rows: u16, cols: u16) -> String {
    format!("RAW {rows} {cols} ")
}

/// Waits until Alpha shows that its terminal is `rows` by `cols`. Alpha
/// keeps no size it showed before ([`recording`]), so the host shows this
/// one only once Alpha has seen it: as part of the restoration the resize
/// brought, or after it. That restoration can then no longer have a
/// waiting prefix forgotten (#1919). A key typed for the session also
/// needs `Controlling` in the top row after it, which says that the
/// restoration takes input.
fn resized(terminal: &Terminal, rows: u16, cols: u16) {
    let size = shown_size(rows, cols);
    climon2_test_term::give_up::wait_for(&format!("{size:?}"), || {
        terminal.screen().contains(&size).then_some(())
    });
}

/// Waits until the open session list shows Alpha, then closes it.
fn listed_then_closed(terminal: &mut Terminal) {
    let shows = |screen: &str| {
        let large = support::drawer::large(screen);
        large.is_some_and(|large| large.texts().iter().any(|row| row.contains("Alpha")))
    };
    terminal
        .wait_for_screen(shows)
        .unwrap_or_else(|_| panic!("no session list:\n{}", terminal.screen()));
    terminal.send("\x1b\x1b[I").unwrap();
    support::drawer::wait_closed(terminal);
}

/// Ends the recording session, waits until it has ended, and checks the
/// package is left clean.
fn finished(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    climon2_test_term::give_up::wait_for("the session to end", || {
        let running = fs::read_dir(&sessions).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().extension().is_some_and(|ext| ext == "pty"))
        });
        (!running).then_some(())
    });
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
    let mut terminal = monitor(&package, "Direct", "Ctrl+P: Commands");
    terminal.send("\x1d2").unwrap();
    let prefixed = "Ctrl+5 then Ctrl+P: Commands";
    top_row(&mut terminal, "Prefixed", prefixed);
    terminal.send("\x07").unwrap();
    received(&package, b"\x07");
    terminal.send("\x1d\x07").unwrap();
    listed_then_closed(&mut terminal);
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    drop(terminal);

    let mut terminal = monitor(&package, "Prefixed", prefixed);
    terminal.send("\x1d2a").unwrap();
    received(&package, b"\x07a");
    top_row(&mut terminal, "Prefixed", prefixed);
    terminal.send("\x1d1").unwrap();
    top_row(&mut terminal, "Direct", "Ctrl+P: Commands");
    terminal.send("\x07").unwrap();
    listed_then_closed(&mut terminal);
    terminal.send("\x1d\x07").unwrap();
    received(&package, b"\x07a\x07");
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    drop(terminal);
    finished(&package);
}

/// Each default Ctrl key that opens an element, with text only that
/// element shows.
const OPENERS: [(&str, &str); 6] = [
    ("\x0b", "Delete session"),
    ("\x05", "  Annotations  "),
    ("\x12", "  Annotations  "),
    ("\x15", "  Annotations  "),
    ("\x0c", " links "),
    ("\x02", " key bindings "),
];

/// KEY-11, KEY-01 and KEY-05 (Monitor, #1498): each new default runs its
/// command alone in Direct mode and after the prefix in Prefixed mode, and
/// the other way round the session gets the key; with the small sessions
/// drawer focused the prefix twice, and the prefix then a bound key in
/// Direct mode, still reach the session.
#[test]
fn key_11_each_default_runs_its_command_in_both_modes() {
    let package = Package::new();
    configure(&package);
    recording(&package);
    let mut terminal = monitor(&package, "Direct", "Ctrl+P: Commands");
    let mut got = Vec::new();
    for (mode, before, other) in [("Direct", "", "\x1d"), ("Prefixed", "\x1d", "")] {
        let hint = ["Ctrl+P: Commands", "Ctrl+5 then Ctrl+P: Commands"];
        let hint = hint[usize::from(mode == "Prefixed")];
        top_row(&mut terminal, mode, hint);
        for (key, shown) in OPENERS {
            terminal.send(format!("{before}{key}")).unwrap();
            waits_for(&mut terminal, shown);
            terminal.send("\x1b\x1b[I").unwrap();
            terminal
                .wait_for_screen(|screen| !screen.contains(shown))
                .unwrap_or_else(|_| panic!("{shown:?} stayed:\n{}", terminal.screen()));
            top_row(&mut terminal, mode, hint);
        }
        // Hide all drawers: the bar goes, and comes back.
        terminal.send(format!("{before}\x0f")).unwrap();
        resized(&terminal, ROWS, COLS);
        terminal.send(format!("{before}\x0f")).unwrap();
        top_row(&mut terminal, mode, hint);
        // The jump has nowhere to go and is not the session's.
        terminal.send(format!("{before}\x06")).unwrap();
        for key in [
            "\x06", "\x0f", "\x0b", "\x05", "\x12", "\x15", "\x0c", "\x02",
        ] {
            terminal.send(format!("{other}{key}")).unwrap();
            got.extend_from_slice(key.as_bytes());
        }
        received(&package, &got);
        terminal.send("\x1d2").unwrap();
    }
    terminal.send("\x1d1").unwrap();
    top_row(&mut terminal, "Direct", "Ctrl+P: Commands");
    terminal.send("\x13").unwrap();
    terminal
        .wait_for_screen(|screen| {
            let narrowed = format!("RAW {} ", ROWS - 1);
            screen.contains(&narrowed)
                && !screen.contains(&shown_size(ROWS - 1, COLS))
                && screen.contains("Controlling")
        })
        .unwrap_or_else(|_| panic!("no drawer:\n{}", terminal.screen()));
    terminal.send("a\x1d\x1d\x1d\x0c").unwrap();
    got.extend_from_slice(b"\x1d\x0c");
    received(&package, &got);
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    drop(terminal);
    finished(&package);
}

/// Waits until the palette is open with `query` and its first entries are
/// `first`.
fn palette_shows(terminal: &mut Terminal, query: &str, first: &[&str]) {
    terminal
        .wait_for_screen(|screen| {
            let Some(palette) = open_palette(screen) else {
                return false;
            };
            let entries: Vec<_> = palette.entries.iter().map(|(_, text)| text).collect();
            palette.query == query
                && entries.len() >= first.len()
                && entries[..first.len()] == *first
        })
        .unwrap_or_else(|_| panic!("never showed {query:?} {first:?}:\n{}", terminal.screen()));
}

/// Waits until the palette is gone.
fn palette_closed(terminal: &mut Terminal) {
    terminal
        .wait_for_screen(|screen| open_palette(screen).is_none())
        .unwrap_or_else(|_| panic!("the palette stayed:\n{}", terminal.screen()));
}

/// The palette's text cells with chrome off: 72 less a cell each side.
const PALETTE: usize = 70;

fn entry(name: &str, keys: &str) -> String {
    let gap = " ".repeat(PALETTE - name.len() - keys.len());
    format!("{name}{gap}{keys}")
}

/// KEY-07 (Monitor): Ctrl+P opens the palette, untitled and centred, its
/// field `[  Type a command ]` over a rule, then every command in table
/// order with its keys. A typed query lists the names it
/// matches; Enter on Take control, which cannot run while the monitor
/// controls the session, does nothing, and a query matching none says so. A pasted query is one line; Enter
/// runs the highlighted entry as its key does, here switching the mode.
/// With an empty query the commands run come first, the most recent
/// first. A click outside closes it and does nothing else, one on an entry
/// runs it. Send next
/// key to session sends the next key, a command's included, to the
/// session unchanged.
#[test]
fn key_07_the_palette_finds_and_runs_commands() {
    let package = Package::new();
    configure(&package);
    recording(&package);
    let mut terminal = monitor(&package, "Direct", "Ctrl+P: Commands");
    terminal.send("\x10").unwrap();
    let palette = entry("Command palette", "Ctrl+P");
    let direct = entry("Direct keys mode", "Ctrl+5 then 1");
    let prefixed = entry("Prefixed keys mode", "Ctrl+5 then 2");
    palette_shows(&mut terminal, "", &[&palette, &direct, &prefixed]);
    terminal.send("take").unwrap();
    let take = entry("Take control", "Only on the take control screen");
    palette_shows(&mut terminal, "take", &[&take]);
    terminal.send("\r\x7f\x7f\x7f\x7f").unwrap();
    palette_shows(&mut terminal, "", &[&palette]);
    // No command matches: the list says so, and Enter runs nothing.
    terminal.send("zzz").unwrap();
    palette_shows(&mut terminal, "zzz", &["No command matches"]);
    terminal.send("\r\x7f\x7f\x7f").unwrap();
    palette_shows(&mut terminal, "", &[&palette]);
    terminal.send("\x1b[200~keys\r\nmode\x1b[201~").unwrap();
    palette_shows(&mut terminal, "keys mode", &[&direct, &prefixed]);
    terminal.send("\x1b[B\r").unwrap();
    palette_closed(&mut terminal);
    let hint = "Ctrl+5 then Ctrl+P: Commands";
    top_row(&mut terminal, "Prefixed", hint);

    terminal.send("\x1d\x10").unwrap();
    let prefixed = entry("Prefixed keys mode", "Ctrl+5 then 2");
    let palette = entry("Command palette", "Ctrl+5 then Ctrl+P");
    let direct = entry("Direct keys mode", "Ctrl+5 then 1");
    palette_shows(&mut terminal, "", &[&prefixed, &palette, &direct]);
    terminal.send("\x1b[<0;2;26M\x1b[<0;2;26m").unwrap();
    palette_closed(&mut terminal);
    top_row(&mut terminal, "Prefixed", hint);
    terminal.send("\x1d\x10").unwrap();
    palette_shows(&mut terminal, "", &[&prefixed, &palette, &direct]);
    let row = open_palette(&terminal.screen()).unwrap().entries[2].0 + 1;
    terminal
        .send(format!("\x1b[<0;40;{row}M\x1b[<0;40;{row}m"))
        .unwrap();
    palette_closed(&mut terminal);
    top_row(&mut terminal, "Direct", "Ctrl+P: Commands");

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
    assert_eq!(terminal.wait_exit().unwrap(), 0);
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
        .wait_for_text(text)
        .unwrap_or_else(|_| panic!("never showed {text:?}:\n{}", terminal.screen()));
}

/// KEY-08 and SET-08 (Monitor, #853): Ctrl+B opens the key bindings
/// screen, which names the host's keys and the prefix and shows the saved
/// file's problem; a key captured there for exit acts at once, is saved to
/// `keybindings.toml`, and survives a restart, where the bad entry still
/// falls back with its notice. The file is a later release's, and the write
/// keeps every other byte of it (#975).
#[test]
fn key_08_a_rebinding_survives_a_restart() {
    let package = Package::new();
    configure(&package);
    let saved = package.isolation.climon2_home().join("keybindings.toml");
    let later = "version = 9 # later\n[bindings]\n'some.later' = 'F13'\n\
                 'session.take_control' = [ 'U' ]\n";
    fs::write(&saved, later).unwrap();
    let mut terminal = empty_monitor(&package);
    terminal.send("\x02").unwrap();
    waits_for(&mut terminal, " key bindings ");
    waits_for(&mut terminal, "Legacy keys · Prefix Ctrl+5");
    waits_for(
        &mut terminal,
        "Saved key bindings: session.take_control: set client.take_control_key instead",
    );
    // Exit is the fifth command.
    for _ in 0..4 {
        terminal.send("\x1b[B").unwrap();
    }
    waits_for(&mut terminal, "Exit the monitor");
    terminal.send("\r").unwrap();
    waits_for(
        &mut terminal,
        "Press a key for Exit the monitor; Escape cancels",
    );
    terminal.send("\x01").unwrap();
    let rebound = format!("{later}exit = [\"X\", \"Ctrl+A\"]\n");
    climon2_test_term::give_up::wait_for("exit's key saved", || {
        let text = fs::read_to_string(&saved).unwrap_or_default();
        (text == rebound).then_some(())
    });
    waits_for(&mut terminal, "Your terminal sends this as Ctrl+A");
    terminal.send("\x1b\x1b[I").unwrap();
    terminal
        .wait_for_screen(|screen| !screen.contains(" key bindings "))
        .unwrap_or_else(|_| panic!("the screen stayed:\n{}", terminal.screen()));
    terminal.send("\x01").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    drop(terminal);

    let mut terminal = empty_monitor(&package);
    terminal.send("\x02").unwrap();
    waits_for(&mut terminal, "Saved key bindings: session.take_control");
    terminal.send("\x1b\x1b[I").unwrap();
    terminal
        .wait_for_screen(|screen| !screen.contains(" key bindings "))
        .unwrap();
    terminal.send("\x01").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    package.assert_clean();
}

/// The cells of `text` on the first host row that has it, once one does.
fn drawn(terminal: &Terminal, text: &str) -> (usize, usize, Vec<Cell>) {
    climon2_test_term::give_up::wait_for(&format!("{text:?} drawn"), || {
        let screen = terminal.screen();
        let mut lines = screen.lines().enumerate();
        let (row, line) = lines.find(|(_, line)| line.contains(text))?;
        let column = line[..line.find(text)?].chars().count();
        let cells = terminal.cells(row);
        let cells = cells.get(column..column + text.chars().count())?;
        let same = cells.iter().map(|cell| cell.text.as_str());
        (same.collect::<String>() == text).then(|| (row, column, cells.to_vec()))
    })
}

/// KEY-08 and KEY-09 (Monitor, #1501): the key bindings screen opens on an
/// empty search with its placeholder. What is typed filters the list, `r`
/// and `R` too, its matched letters bold yellow, under the headings that
/// still have a command, bold bright white on their band; a query with no
/// match says so. Tab, Space, Enter and a click reach the buttons: Change
/// captures, where Tab is refused and not a move, Remove and Reset act on
/// the highlighted command, Reset all asks first with Cancel focused, and
/// Close closes. Each change is saved to `keybindings.toml`.
#[test]
fn key_08_the_screen_is_searched_and_its_buttons_act() {
    let package = Package::new();
    configure(&package);
    let saved = package.isolation.climon2_home().join("keybindings.toml");
    let holds = |wanted: &str| {
        climon2_test_term::give_up::wait_for(&format!("saved {wanted:?}"), || {
            let text = fs::read_to_string(&saved).unwrap_or_default();
            (text == format!("version = 1\n\n[bindings]\n{wanted}")).then_some(())
        });
    };
    let mut command = package.command("c2");
    command.arg("monitor");
    command.env("COLORTERM", "truecolor");
    let options = Options {
        colours: &[(256, [200, 200, 200]), (257, [0, 0, 0])],
        ..Options::default()
    };
    let mut terminal = Terminal::spawn_with(command, ROWS, COLS, options).unwrap();
    waits_for(&mut terminal, "Ctrl+P: Commands");
    terminal.send("\x02").unwrap();
    let (_, _, placeholder) = drawn(&terminal, "Search commands");
    assert!(placeholder.iter().all(|cell| cell.rendition.italic));
    // Black is 8% toward 200 as the tint and 22% as the highlight: 16 and
    // 44, the band between them 30.
    let band = Color::Rgb(30, 30, 30);
    climon2_test_term::give_up::wait_for("the heading on its band", || {
        let (row, column, _) = drawn(&terminal, "Command palette");
        let heading = &terminal.cells(row.checked_sub(1)?)[column..column + 7];
        let white = Color::Ansi(AnsiColor::BrightWhite);
        let bright = |cell: &Cell| {
            (cell.foreground, cell.background, cell.rendition.bold) == (white, band, true)
        };
        let text: String = heading.iter().map(|cell| cell.text.as_str()).collect();
        (text == "Monitor" && heading.iter().all(bright)).then_some(())
    });

    terminal.send("Rr").unwrap();
    waits_for(&mut terminal, "[ Rr ");
    waits_for(&mut terminal, "Forget relay");
    let filtered = |screen: &str| !screen.contains("Command palette");
    terminal.wait_for_screen(filtered).unwrap();
    terminal.send("zz").unwrap();
    let (_, _, none) = drawn(&terminal, "No command matches");
    assert!(none.iter().all(|cell| cell.rendition.italic));
    terminal
        .send(format!("{}toggle b", "\x7f".repeat(4)))
        .unwrap();
    let (row, column, letters) = drawn(&terminal, "Toggle bell");
    assert_eq!(terminal.row(row - 1).trim(), "Screen");
    let yellow = |cell: &Cell| cell.foreground == Color::Ansi(AnsiColor::Yellow);
    let marked: String = letters
        .iter()
        .filter(|cell| yellow(cell))
        .map(|cell| cell.text.as_str())
        .collect();
    assert_eq!(marked, "Toggle b", "{letters:?}");
    assert!(column > 0);

    let capturing = "Press a key for Toggle bell; Escape cancels";
    terminal.send("\t ").unwrap();
    waits_for(&mut terminal, capturing);
    terminal.send("\t").unwrap();
    waits_for(&mut terminal, "press another key");
    terminal.send("\x01").unwrap();
    holds("\"bell.toggle\" = [\"Ctrl+A\"]\n");
    // The focus is still on Change: Right is Remove.
    terminal.send("\x1b[C\r").unwrap();
    holds("\"bell.toggle\" = []\n");
    let (row, column, _) = drawn(&terminal, "[ Reset ]");
    terminal
        .mouse(Mouse::Press(MouseButton::Left), row, column + 1)
        .unwrap();
    holds("");
    // Left is Change again; then Delete removes, as Remove did.
    terminal.send("\x1b[D ").unwrap();
    waits_for(&mut terminal, capturing);
    terminal.send("\x01").unwrap();
    holds("\"bell.toggle\" = [\"Ctrl+A\"]\n");
    terminal.send("\x1b[3~").unwrap();
    holds("\"bell.toggle\" = []\n");
    let asks = "Reset every command's keys to their defaults?";
    let all = |terminal: &mut Terminal, keys: &str| {
        terminal.send("\x1b[C\x1b[C\x1b[C ").unwrap();
        waits_for(terminal, asks);
        terminal.send(keys).unwrap();
        terminal
            .wait_for_screen(|screen| !screen.contains(asks))
            .unwrap_or_else(|_| panic!("still asks:\n{}", terminal.screen()));
    };
    all(&mut terminal, "\r");
    holds("\"bell.toggle\" = []\n");
    // The focus is on Reset all still: back to Change.
    terminal.send("\x1b[D\x1b[D\x1b[D").unwrap();
    all(&mut terminal, "\t\r");
    holds("");
    terminal.send("\x1b[C\r").unwrap();
    terminal
        .wait_for_screen(|screen| !screen.contains(" key bindings "))
        .unwrap_or_else(|_| panic!("the screen stayed:\n{}", terminal.screen()));
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    package.assert_clean();
}

/// KEY-04, KEY-09, KEY-14, SET-03 and CHR-11 (Monitor, #1499): a saved
/// entry that binds `Tab` is ignored with its reason while the entry beside
/// it holds; the key bindings screen shows a focus command's key as fixed;
/// the palette opens over that screen, with a search of its own that says
/// when no command matches (#1489), but its key is captured while the
/// screen captures, where `Tab` and `Shift+Tab` are refused with their
/// reasons; and under each dialog prefix `Tab` and prefix `Shift+Tab` do
/// nothing and reach no session. Alone, both reach it.
#[test]
fn key_04_the_focus_commands_wait_under_a_dialog_and_tab_is_never_bound() {
    let package = Package::new();
    configure(&package);
    let saved = package.isolation.climon2_home().join("keybindings.toml");
    let text =
        "version = 1\n[bindings]\n\"exit\" = [\"Q\", \"Tab\"]\n\"bell.toggle\" = \"Ctrl+T\"\n";
    fs::write(&saved, text).unwrap();
    recording(&package);
    let hint = "Ctrl+P: Commands";
    let mut terminal = monitor(&package, "Direct", hint);
    let closed = |terminal: &mut Terminal, shown: &str| {
        terminal.send("\x1b\x1b[I").unwrap();
        terminal
            .wait_for_screen(|screen| !screen.contains(shown))
            .unwrap_or_else(|_| panic!("{shown:?} stayed:\n{}", terminal.screen()));
    };
    terminal.send("\x02").unwrap();
    waits_for(
        &mut terminal,
        "exit: Tab cannot be bound: Tab moves between areas",
    );
    terminal.send("toggle b").unwrap();
    let (row, ..) = drawn(&terminal, "Toggle bell");
    let bell = terminal.row(row);
    assert!(bell.contains("Ctrl+T") && bell.contains("saved"), "{bell}");
    terminal.send("\x10").unwrap();
    waits_for(&mut terminal, "[  Type a command");
    // The palette's search is its own (#1489): what is typed there matches
    // no command, and the screen under it keeps its search and its rows.
    terminal.send("zzz").unwrap();
    waits_for(&mut terminal, "No command matches");
    closed(&mut terminal, "No command matches");
    waits_for(&mut terminal, "[ toggle b");
    let (kept, ..) = drawn(&terminal, "Toggle bell");
    assert_eq!(kept, row, "the key bindings screen's rows stayed");
    terminal
        .send(format!("{}focus next", "\x7f".repeat(8)))
        .unwrap();
    let (row, ..) = drawn(&terminal, "Focus next area");
    let focus = terminal.row(row);
    assert_eq!(focus.matches("Ctrl+5 then Tab").count(), 2, "{focus}");
    assert!(focus.contains("fixed"), "{focus}");
    terminal
        .send(format!("{}toggle b\r", "\x7f".repeat(10)))
        .unwrap();
    waits_for(&mut terminal, "Press a key for Toggle bell; Escape cancels");
    for (key, why) in [
        ("\t", "Tab moves between areas"),
        ("\x1b[Z", "Shift+Tab moves between areas"),
    ] {
        terminal.send(key).unwrap();
        waits_for(&mut terminal, &format!("{why}; press another key"));
    }
    terminal.send("\x10").unwrap();
    waits_for(&mut terminal, "Ctrl+P is bound to Command palette");
    terminal.send("\x10").unwrap();
    closed(&mut terminal, "Ctrl+P is bound to Command palette");
    assert!(!terminal.screen().contains("Type a command"));
    closed(&mut terminal, " key bindings ");
    assert_eq!(fs::read_to_string(&saved).unwrap(), text);

    for (opens, shown) in [
        ("\x10", "Type a command"),
        ("\x02", "Search commands"),
        ("\x0c", " links "),
        ("\x0b", "Delete session"),
        ("\x07", "Unnamed"),
    ] {
        terminal.send(opens).unwrap();
        waits_for(&mut terminal, shown);
        terminal.send("\x1d\t\x1d\x1b[Z").unwrap();
        closed(&mut terminal, shown);
        // Neither the drawer nor its cue: the session has the keys.
        top_row(&mut terminal, "Direct", hint);
    }
    assert!(!terminal.screen().contains("Keys go to"));
    terminal.send("\t\x1b[Z").unwrap();
    received(&package, b"\t\x1b[Z");
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    drop(terminal);
    finished(&package);
}

/// Waits until the palette's highlight, reversed, is on the entry at
/// `index` alone.
fn palette_highlights(terminal: &Terminal, index: usize) {
    climon2_test_term::give_up::wait_for(&format!("entry {index} highlighted"), || {
        let entries = open_palette(&terminal.screen())?.entries;
        let reversed = |row: usize| {
            terminal
                .cells(row)
                .iter()
                .any(|cell| cell.rendition.inverse)
        };
        let lit: Vec<_> = (0..entries.len())
            .filter(|at| reversed(entries[*at].0))
            .collect();
        (lit == [index]).then_some(())
    });
}

/// KEY-07 and KEY-08 (Monitor, #1488): each wheel notch over the palette
/// moves its highlight one entry, stopping at the ends and running nothing,
/// until Enter runs the highlighted one; over the key bindings screen it
/// moves the highlight one command. Outside either, while a key is being
/// captured and over the Reset all confirmation it does nothing.
#[test]
fn key_07_the_wheel_moves_the_highlight_and_never_acts() {
    const OUTSIDE: (usize, usize) = (25, 1);
    const OVER: (usize, usize) = (14, 60);
    let package = Package::new();
    configure(&package);
    recording(&package);
    let mut terminal = monitor(&package, "Direct", "Ctrl+P: Commands");
    let turn = |terminal: &mut Terminal, notch: Mouse, (row, column): (usize, usize)| {
        terminal.mouse(notch, row, column).unwrap();
    };
    terminal.send("\x10keys mode").unwrap();
    let direct = entry("Direct keys mode", "Ctrl+5 then 1");
    let prefixed = entry("Prefixed keys mode", "Ctrl+5 then 2");
    palette_shows(&mut terminal, "keys mode", &[&direct, &prefixed]);
    let first = open_palette(&terminal.screen()).unwrap().entries[0].0;
    turn(&mut terminal, Mouse::WheelDown, (first, 60));
    palette_highlights(&terminal, 1);
    turn(&mut terminal, Mouse::WheelDown, (first, 60));
    turn(&mut terminal, Mouse::WheelUp, OUTSIDE);
    // Enter runs the second entry: the end did not wrap, and the notch
    // outside moved nothing.
    terminal.send("\r").unwrap();
    palette_closed(&mut terminal);
    top_row(&mut terminal, "Prefixed", "Ctrl+5 then Ctrl+P: Commands");

    // The first command is the palette, the second Direct keys mode.
    terminal.send("\x1d\x02").unwrap();
    waits_for(&mut terminal, "Legacy keys · Prefix Ctrl+5");
    turn(&mut terminal, Mouse::WheelDown, OUTSIDE);
    turn(&mut terminal, Mouse::WheelUp, OVER);
    turn(&mut terminal, Mouse::WheelDown, OVER);
    let capturing = "Press a key for Direct keys mode; Escape cancels";
    let captures = |terminal: &mut Terminal| {
        terminal.send("\r").unwrap();
        waits_for(terminal, capturing);
    };
    let cancelled = |terminal: &mut Terminal, prompt: &str| {
        terminal.send("\x1b\x1b[I").unwrap();
        terminal
            .wait_for_screen(|screen| !screen.contains(prompt))
            .unwrap_or_else(|_| panic!("still {prompt:?}:\n{}", terminal.screen()));
    };
    captures(&mut terminal);
    turn(&mut terminal, Mouse::WheelDown, OVER);
    cancelled(&mut terminal, capturing);
    captures(&mut terminal);
    cancelled(&mut terminal, capturing);
    // Tab four times to Reset all, and two more round to the list.
    terminal.send("\t\t\t\t ").unwrap();
    let asks = "Reset every command's keys to their defaults?";
    waits_for(&mut terminal, asks);
    turn(&mut terminal, Mouse::WheelDown, OVER);
    cancelled(&mut terminal, asks);
    terminal.send("\t\t").unwrap();
    captures(&mut terminal);
    cancelled(&mut terminal, capturing);
    terminal.send("\x1b\x1b[I").unwrap();
    terminal
        .wait_for_screen(|screen| !screen.contains(" key bindings "))
        .unwrap();
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    drop(terminal);
    received(&package, b"");
    finished(&package);
}

/// Waits until the host's top row holds `cue` in bold, and no other
/// `prefix…`.
fn cued(terminal: &Terminal, cue: &str) {
    climon2_test_term::give_up::wait_for(&format!("the cue {cue:?}"), || {
        let cells = terminal.cells(0);
        let bold = cells.iter().filter(|cell| cell.rendition.bold);
        let bold: String = bold.map(|cell| cell.text.as_str()).collect();
        let row = terminal.row(0);
        (bold == cue && row.matches("prefix…").count() == 1).then_some(())
    });
}

/// Waits until the host's top row says `mode` in its slot and no cue.
fn uncued(terminal: &Terminal, mode: &str) {
    climon2_test_term::give_up::wait_for(&format!("{mode} with no cue"), || {
        let row = terminal.row(0);
        (row.contains(&format!("   {mode}  ")) && !row.contains("prefix…")).then_some(())
    });
}

/// KEY-15 and CHR-02 (Monitor, #1482): with chrome on and off, in both key
/// modes, the key mode's slot says `Direct · prefix…` or `Prefixed ·
/// prefix…` in bold from the prefix's press until a command's key runs it,
/// an unbound key goes to the session with the prefix, or the prefix again
/// sends one; on a narrow host the header drops its other items and the
/// cue is `prefix…`, beside the label; and with every drawer hidden
/// nothing says it.
#[test]
fn key_15_the_band_says_the_prefix_waits_for_its_key() {
    let package = Package::new();
    configure(&package);
    recording(&package);
    let preferences = package
        .isolation
        .climon2_home()
        .join("monitor-preferences.toml");
    let mut got = Vec::new();
    // The rows and columns the band and frame, or the status bar, take.
    for (chrome, (over, beside)) in [(true, (5, 4)), (false, (1, 0))] {
        let set = format!("version = 1\nfirst_run_hint_shown = true\nchrome = {chrome}\n");
        fs::write(&preferences, set).unwrap();
        let mut command = package.command("c2");
        command.arg("monitor");
        let mut terminal = Terminal::spawn(command, ROWS, COLS).unwrap();
        resized(&terminal, ROWS - over, COLS - beside);
        waits_for(&mut terminal, "Controlling");
        for (mode, key) in [("Direct", "2"), ("Prefixed", "1")] {
            uncued(&terminal, mode);
            let cue = format!("{mode} · prefix…");
            for (next, sent) in [("f", &b"\x1df"[..]), ("\x1d", b"\x1d")] {
                terminal.send("\x1d").unwrap();
                cued(&terminal, &cue);
                terminal.send(next).unwrap();
                uncued(&terminal, mode);
                got.extend_from_slice(sent);
                received(&package, &got);
            }
            terminal.send("\x1d").unwrap();
            cued(&terminal, &cue);
            terminal.send(key).unwrap();
        }
        uncued(&terminal, "Direct");

        // A session being resized takes no input, so from here the prefix's
        // key is a command that changes nothing.
        terminal.resize(ROWS, 24).unwrap();
        climon2_test_term::give_up::wait_for("the narrow header", || {
            (terminal.row(0).trim() == "Alpha").then_some(())
        });
        resized(&terminal, ROWS - over, 24 - beside);
        terminal.send("\x1d").unwrap();
        cued(&terminal, "prefix…");
        assert_eq!(terminal.row(0).trim(), "Alpha   prefix…");
        terminal.send("1").unwrap();
        climon2_test_term::give_up::wait_for("the cue gone", || {
            (terminal.row(0).trim() == "Alpha").then_some(())
        });

        terminal.send("\x0f").unwrap();
        climon2_test_term::give_up::wait_for("no band", || {
            (!terminal.row(0).contains("Alpha")).then_some(())
        });
        resized(&terminal, ROWS, 24);
        let before = terminal.received_total();
        terminal.send("\x1d").unwrap();
        terminal.send("1").unwrap();
        terminal.send("\x0f").unwrap();
        waits_for(&mut terminal, "Alpha");
        let painted = usize::try_from(terminal.received_total() - before).unwrap();
        let painted = terminal.received_tail(painted);
        let painted = String::from_utf8_lossy(&painted).into_owned();
        assert!(!painted.contains("prefix"), "{painted:?}");
        terminal.send("\x1dx").unwrap();
        assert_eq!(terminal.wait_exit().unwrap(), 0);
    }
    finished(&package);
}
