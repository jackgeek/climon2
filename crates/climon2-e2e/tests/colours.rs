//! #848: the packaged monitor draws each session state's label in its
//! colour and style (STA-09), takes bright black labels to the default
//! foreground once the host's colour replies show bright black unreadable
//! (CHR-09), and draws no colour under `NO_COLOR` (CHR-10). Real sessions
//! in real PTYs, read through the terminal oracle's cells. Nothing here
//! needs a test hook, so every test also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{AnsiColor, Cell, Color, Options, Terminal, give_up};
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use support::{Package, TIMEOUT, selected};

const ROWS: u16 = 30;
const COLS: u16 = 120;
/// Escape for a modal, then a focus report that nothing takes: a lone
/// Escape waits for the byte after it, so the report makes it take effect
/// at once.
const ESCAPE: &str = "\x1b\x1b[I";
/// A low-contrast host: bright black `#303030` on a black background.
const UNREADABLE: &str = "\x1b]4;8;rgb:3030/3030/3030\x1b\\\x1b]11;rgb:0000/0000/0000\x07";

/// How the state table draws each label: its colour, bold and inverted
/// (docs/tui/colours.md, "Session state colours").
fn drawn(label: &str) -> (Color, bool, bool) {
    let ansi = Color::Ansi;
    match label {
        "Needs attention" => (ansi(AnsiColor::Yellow), true, true),
        "Acknowledged" => (ansi(AnsiColor::Cyan), false, true),
        "Running" => (ansi(AnsiColor::Blue), false, true),
        "Idle" => (Color::Default, false, true),
        "Succeeded" => (ansi(AnsiColor::Green), false, false),
        "Unavailable" | "Link lost" | "Terminating" => (ansi(AnsiColor::Red), false, false),
        failed if failed.starts_with("Failed (") => (ansi(AnsiColor::Red), false, false),
        _ => (ansi(AnsiColor::BrightBlack), false, false),
    }
}

/// A cell's colour, bold and inverted.
fn style(cell: &Cell) -> (Color, bool, bool) {
    (cell.foreground, cell.rendition.bold, cell.rendition.inverse)
}

/// Saves Don't show again and patient deadlines, as `monitor.rs` does, so
/// the monitor opens on its empty state on a loaded host.
fn without_introduction(package: &Package) {
    configured(package, json!({}));
}

/// [`without_introduction`], with `tui` as the `tui` settings.
fn configured(package: &Package, tui: Value) {
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        "version = 1\nfirst_run_hint_shown = true\nchrome = false\n",
    )
    .unwrap();
    let deadlines = json!({
        "load_ms": 60_000, "start_ms": 60_000, "operation_ms": 60_000,
        "restoration_stall_ms": 60_000, "delivery_stall_ms": 60_000,
    });
    let config = json!({"monitor": {"limits": {"deadlines": deadlines}}, "tui": tui});
    fs::write(home.join("config.toml"), toml::to_string(&config).unwrap()).unwrap();
}

/// A detached session titled `name` that runs `then` once `$HOME/<name>.1`
/// exists, and otherwise waits for `$HOME/finish`, however long that
/// takes; returns its session ID.
fn kept(package: &Package, name: &str, before: &str, then: &str) -> String {
    let script = format!(
        "printf '\\033]2;{name}\\007'; {before}\n\
         until [ -e \"$HOME/{name}.1\" ] || [ -e \"$HOME/finish\" ]; \
         do sleep 0.05; done; {then}\n\
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done"
    );
    let output = support::scripted(
        package,
        "c2",
        &["exec", "--detached", "/bin/bash", "-c", &script],
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Lets the session [`kept`] named `name` run its step.
fn step(package: &Package, name: &str) {
    fs::write(package.isolation.home().join(format!("{name}.1")), b"").unwrap();
}

/// Kills the daemon of session `id`, so the monitor loses it.
fn lose(package: &Package, id: &str) {
    let path = package
        .isolation
        .climon2_home()
        .join("sessions")
        .join(format!("{id}.pty"));
    let metadata: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let pid = i32::try_from(metadata["daemon_pid"].as_i64().unwrap()).unwrap();
    kill(Pid::from_raw(pid), Signal::SIGKILL).unwrap();
}

/// `c2 monitor` in an outer shell, with `environment` set before it.
fn monitor(package: &Package, environment: &str) -> Terminal {
    let command = format!("{environment} c2 monitor");
    support::outer(package, Path::new("/bin/bash"), &command, ROWS, COLS)
}

/// The open large sessions drawer's row titled `title`: its host row, and
/// the column and text of its status label.
fn row_of(terminal: &Terminal, title: &str) -> Option<(usize, usize, String)> {
    let screen = terminal.screen();
    let large = support::drawer::large(&screen)?;
    large.rows.iter().find_map(|(row, text)| {
        let (status, _) = text.split_once(&format!(" {title}"))?;
        let status = status.trim();
        // An inverted label's padding cell comes before it.
        let line: Vec<char> = screen.lines().nth(*row)?.chars().collect();
        let first = status.chars().next()?;
        let lead = line[large.columns.0..]
            .iter()
            .position(|cell| *cell == first)?;
        Some((*row, large.columns.0 + lead, status.to_owned()))
    })
}

/// Waits until `check` holds of `terminal`, giving up after [`TIMEOUT`];
/// `what` names it for a failure.
fn until(terminal: &Terminal, what: &str, check: impl Fn(&Terminal) -> bool) {
    until_found(terminal, what, |terminal| check(terminal).then_some(()));
}

/// What `find` finds on `terminal`, waited for as [`until`] waits. It
/// comes from the very read the wait ended on: a second read could show a
/// later redraw, half painted on a slow machine (#1170).
fn until_found<T>(terminal: &Terminal, what: &str, find: impl Fn(&Terminal) -> Option<T>) -> T {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(found) = find(terminal) {
            return found;
        }
        assert!(
            Instant::now() < deadline,
            "{what} never held:\n{}",
            terminal.screen()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

/// Whether the label `status` at `row`, `column` of `terminal` is drawn as
/// `wanted` says, an inverted label with a cell of its style on each side
/// when `padded`, and the cell after it not in its colour, unless that is
/// the default.
fn labelled(
    terminal: &Terminal,
    (row, column): (usize, usize),
    status: &str,
    (wanted, padded): ((Color, bool, bool), bool),
) -> bool {
    let cells = terminal.cells(row);
    let width = status.chars().count();
    let pad = usize::from(padded && wanted.2);
    let start = column - pad;
    let own = cells[start..column + width + pad]
        .iter()
        .all(|cell| style(cell) == wanted);
    let after = cells.get(column + width + pad).map(|cell| cell.foreground);
    own && (wanted.0 == Color::Default || after != Some(wanted.0))
}

/// Waits until the open large drawer lists `title` with a status that
/// `shown` accepts, drawn as the state table says, an inverted one padded
/// with a cell of its style on each side, and returns that status.
fn label_drawn(terminal: &Terminal, title: &str, shown: impl Fn(&str) -> bool) -> String {
    let drawn_as = |terminal: &Terminal| {
        let (row, column, status) = row_of(terminal, title)?;
        let ok =
            shown(&status) && labelled(terminal, (row, column), &status, (drawn(&status), true));
        ok.then_some(status)
    };
    until_found(terminal, &format!("{title}'s label"), drawn_as)
}

/// Whether no cell on `terminal`'s screen is dim.
fn nothing_dim(terminal: &Terminal) -> bool {
    (0..usize::from(ROWS)).all(|row| terminal.cells(row).iter().all(|cell| !cell.rendition.dim))
}

/// A live daemon status: what a session reporting `working` shows, or,
/// once a heuristic of a release archive's daemon took over, another
/// inverted one.
fn live(status: &str) -> bool {
    ["Running", "Idle", "Needs attention", "Acknowledged"].contains(&status)
}

/// Ends the monitor and every session, and checks the host was released.
fn leave(package: &Package, terminal: &mut Terminal) {
    terminal.send("\x1dx").unwrap();
    support::assert_released(package, terminal, 0);
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    // Listing removes a lost session's stale metadata.
    let sessions = package.isolation.climon2_home().join("sessions");
    let left = || {
        fs::read_dir(&sessions).map_or(0, |entries| {
            let pty = |entry: &std::io::Result<fs::DirEntry>| {
                entry
                    .as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "pty")
            };
            entries.filter(pty).count()
        })
    };
    let deadline = Instant::now() + TIMEOUT;
    while left() > 0 {
        // Not `package.list()`, which checks a session it saw in the table
        // is still running when it lists them again.
        let listed = support::scripted(package, "c2", &["list", "--json"]);
        assert_eq!(listed.status.code(), Some(0), "{listed:?}");
        assert!(Instant::now() < deadline, "sessions never ended");
        thread::sleep(Duration::from_millis(20));
    }
    package.assert_clean();
}

/// STA-09 (Monitor; the sessions list, the top row and the Delete
/// confirmation, #848): only each status label's own cells take its
/// state's colour and style: a live status inverted, Succeeded green,
/// Failed (exit 2) red and Disconnected bright black, none dim. In the
/// Delete confirmation an inverted label has a space each side in its
/// style.
#[test]
fn sta_09_each_label_is_drawn_in_its_states_colour_and_style() {
    let package = Package::new();
    without_introduction(&package);
    let working = "printf '\\033]7501;state=working\\033\\\\'";
    kept(&package, "alive", working, ":");
    kept(&package, "done", ":", "exit 0");
    kept(&package, "failed", ":", "exit 2");
    let lost = kept(&package, "lost", ":", ":");
    let mut terminal = monitor(&package, "");
    selected(&terminal, &["alive", "done", "failed", "lost"]);
    terminal.send("\x1dg").unwrap();
    for title in ["done", "failed", "lost"] {
        until(&terminal, title, |terminal| {
            row_of(terminal, title).is_some()
        });
        step(&package, title);
    }
    lose(&package, &lost);
    let alive = label_drawn(&terminal, "alive", live);
    label_drawn(&terminal, "done", |status| status == "Succeeded");
    label_drawn(&terminal, "failed", |status| status == "Failed (exit 2)");
    label_drawn(&terminal, "lost", |status| status == "Disconnected");
    assert!(nothing_dim(&terminal), "{}", terminal.screen());

    // The status bar: the selected session's status, in its slot.
    let top = |terminal: &Terminal| {
        let line = terminal.screen().lines().next()?.to_owned();
        // After the label and its gap; an inverted label has a cell of
        // its style each side (#855).
        let at = line.find("   ")? + 3;
        let slot = line[at..].split("   ").next()?;
        let status = slot.trim().to_owned();
        let column = line[..at].chars().count() + slot.len() - slot.trim_start().len();
        labelled(terminal, (0, column), &status, (drawn(&status), true)).then_some(status)
    };
    until(&terminal, "the top row's label", |terminal| {
        top(terminal).is_some()
    });

    // The Delete confirmation, on the live row the list starts with.
    terminal.send("\x1b[A".repeat(8)).unwrap();
    terminal.send("\x1b[3~").unwrap();
    let asked = |terminal: &Terminal| {
        let screen = terminal.screen();
        let lines: Vec<_> = screen.lines().collect();
        let at = lines
            .iter()
            .position(|line| line.contains("┌ Delete session"))?;
        let line = lines[at + 2];
        let status = alive.as_str();
        let column = line.find(&format!(" {status} "))? + 1;
        let column = line[..column].chars().count();
        labelled(terminal, (at + 2, column), status, (drawn(status), true)).then_some(())
    };
    until(&terminal, "the confirmation's label", |terminal| {
        asked(terminal).is_some()
    });
    terminal.send(ESCAPE).unwrap();
    leave(&package, &mut terminal);
}

/// The monitor's general log so far.
fn monitor_log(package: &Package) -> String {
    let logs = package.logs().into_iter().filter(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        name.starts_with("monitor-")
    });
    logs.map(|path| fs::read_to_string(path).unwrap()).collect()
}

/// A host whose bright black, `#303030`, is unreadable on its black
/// background, and one whose bright black, `#909090`, reads on it.
const UNREADABLE_HOST: &[(usize, [u8; 3])] = &[(8, [0x30; 3]), (257, [0; 3])];
const READABLE_HOST: &[(usize, [u8; 3])] = &[(8, [0x90; 3]), (257, [0; 3])];

/// A monitor on a host answering its colour queries with `colours`,
/// listing a live session and a lost one; once the host's answers are in,
/// `late` arrives, then a search for the lost one. Its `Disconnected`
/// label is then drawn in `wanted`, and the live one in its own colour,
/// with nothing dim.
fn lost_label_drawn(colours: &'static [(usize, [u8; 3])], late: &str, wanted: Color) {
    lost_label_drawn_with(json!({}), colours, late, wanted);
}

/// [`lost_label_drawn`] with `tui` as the `tui` settings.
fn lost_label_drawn_with(
    tui: Value,
    colours: &'static [(usize, [u8; 3])],
    late: &str,
    wanted: Color,
) {
    let package = Package::new();
    configured(&package, tui);
    let working = "printf '\\033]7501;state=working\\033\\\\'";
    kept(&package, "alive", working, ":");
    let lost = kept(&package, "lost", ":", ":");
    let options = Options {
        colours,
        ..Options::default()
    };
    let bash = Path::new("/bin/bash");
    let mut terminal = support::outer_with(&package, bash, "c2 monitor", (ROWS, COLS), options);
    selected(&terminal, &["alive", "lost"]);
    give_up::wait_for("the host's answers", || {
        monitor_log(&package)
            .contains("host queries answered")
            .then_some(())
    });
    terminal.send("\x1dg").unwrap();
    until(&terminal, "lost", |terminal| {
        row_of(terminal, "lost").is_some()
    });
    lose(&package, &lost);
    let alive = label_drawn(&terminal, "alive", live);
    until(&terminal, "lost disconnected", |terminal| {
        row_of(terminal, "lost").is_some_and(|(_, _, status)| status == "Disconnected")
    });
    terminal.send(format!("{late}lost")).unwrap();
    until(&terminal, "lost alone", |terminal| {
        row_of(terminal, "alive").is_none() && row_of(terminal, "lost").is_some()
    });
    until(&terminal, &format!("lost in {wanted:?}"), |terminal| {
        row_of(terminal, "lost").is_some_and(|(row, column, status)| {
            let drawn = ((wanted, false, false), false);
            status == "Disconnected" && labelled(terminal, (row, column), &status, drawn)
        })
    });
    assert!(nothing_dim(&terminal), "{}", terminal.screen());
    terminal.send("\x7f".repeat(4)).unwrap();
    label_drawn(&terminal, "alive", |status| status == alive || live(status));
    leave(&package, &mut terminal);
}

/// CHR-09 and TRM-07 (Monitor, #848, #854): the first frame paints at once
/// in bright black; a host whose answers show bright black unreadable on
/// its background has the bright black label drawn in the default
/// foreground, leaving other labels alone; a readable answer, no answer,
/// and an unreadable one after the wait for the answers ended, which turns
/// nothing on, leave it bright black. No cell is ever dim.
#[test]
fn chr_09_an_unreadable_bright_black_label_takes_the_default_foreground() {
    let gray = Color::Ansi(AnsiColor::BrightBlack);
    lost_label_drawn(UNREADABLE_HOST, "", Color::Default);
    lost_label_drawn(READABLE_HOST, "", gray);
    lost_label_drawn(&[], UNREADABLE, gray);
}

/// CHR-09 and TRM-07 (Monitor, #1469): with animations off and the drawer
/// tint set to a colour the monitor still asks for the host's colours, so
/// an unreadable bright black label takes the default foreground and a
/// readable one stays bright black.
#[test]
fn chr_09_the_check_runs_with_animations_and_the_tint_off() {
    let still = || json!({"animations": false, "theme": {"drawer": {"background": "red"}}});
    let gray = Color::Ansi(AnsiColor::BrightBlack);
    lost_label_drawn_with(still(), UNREADABLE_HOST, "", Color::Default);
    lost_label_drawn_with(still(), READABLE_HOST, "", gray);
}

/// CHR-10 (Monitor, `NO_COLOR`, #848): set and not empty, no cell has a
/// colour, while a live status stays inverted; set and empty, it is
/// ignored and Failed is red.
#[test]
fn chr_10_no_color_draws_no_colour_unless_it_is_empty() {
    let package = Package::new();
    without_introduction(&package);
    let working = "printf '\\033]7501;state=working\\033\\\\'";
    kept(&package, "alive", working, ":");
    kept(&package, "done", ":", "exit 0");
    let mut terminal = monitor(&package, "NO_COLOR=1");
    selected(&terminal, &["alive", "done"]);
    terminal.send("\x1dg").unwrap();
    until(&terminal, "done", |terminal| {
        row_of(terminal, "done").is_some()
    });
    step(&package, "done");
    let plain = |terminal: &Terminal, title: &str, inverted: bool| {
        row_of(terminal, title).is_some_and(|(row, column, status)| {
            let bold = status == "Needs attention";
            let wanted = ((Color::Default, bold, inverted), false);
            labelled(terminal, (row, column), &status, wanted)
                && (title != "done" || status == "Succeeded")
        })
    };
    until(&terminal, "colourless labels", |terminal| {
        plain(terminal, "alive", true) && plain(terminal, "done", false)
    });
    // No monitor cell has a colour.
    let coloured = (0..usize::from(ROWS)).any(|row| {
        terminal
            .cells(row)
            .iter()
            .any(|cell| cell.foreground != Color::Default)
    });
    assert!(!coloured, "{}", terminal.screen());
    terminal.send("\x1dx").unwrap();
    support::assert_released(&package, &mut terminal, 0);

    // The first monitor's final rows went with it.
    kept(&package, "failed", ":", "exit 2");
    let mut terminal = monitor(&package, "NO_COLOR=");
    selected(&terminal, &["alive", "failed"]);
    terminal.send("\x1dg").unwrap();
    until(&terminal, "failed", |terminal| {
        row_of(terminal, "failed").is_some()
    });
    step(&package, "failed");
    label_drawn(&terminal, "failed", |status| status == "Failed (exit 2)");
    label_drawn(&terminal, "alive", live);
    leave(&package, &mut terminal);
}
