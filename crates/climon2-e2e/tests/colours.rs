//! #848, #1473: the packaged monitor draws each session state's label in
//! its colour and style, padded one space each side, `Running` on a quiet
//! fill where the host allows (STA-09); the contrast check covers only the
//! bright black labels left at their default (CHR-09); and it draws no
//! colour under `NO_COLOR` or `tui.color = "never"` (CHR-10). Real sessions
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
use std::{fs, path::Path};
use support::{Package, selected};

const ROWS: u16 = 30;
const COLS: u16 = 120;
/// Escape for a modal, then a focus report that nothing takes: a lone
/// Escape waits for the byte after it, so the report makes it take effect
/// at once.
const ESCAPE: &str = "\x1b\x1b[I";

/// How the state table draws each label: its colour, bold and inverted
/// (docs/tui/colours.md, "Session state colours"). Only `Needs attention`
/// is solid (#1473).
fn drawn(label: &str) -> (Color, bool, bool) {
    let ansi = Color::Ansi;
    match label {
        "Needs attention" => (ansi(AnsiColor::Yellow), true, true),
        "Acknowledged" => (ansi(AnsiColor::Cyan), false, false),
        "Running" | "Succeeded" => (ansi(AnsiColor::Green), false, false),
        "Idle" | "Disconnected" | "Dialling" | "Pair again" => {
            (ansi(AnsiColor::White), false, false)
        }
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
fn configured(package: &Package, mut tui: Value) {
    tui["show_tips"] = json!(false);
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
    kept_with(package, name, (before, then), &[])
}

/// Like [`kept`], started with `options` of `c2 exec`.
fn kept_with(
    package: &Package,
    name: &str,
    (before, then): (&str, &str),
    options: &[&str],
) -> String {
    let script = format!(
        "printf '\\033]2;{name}\\007'; {before}\n\
         until [ -e \"$HOME/{name}.1\" ] || [ -e \"$HOME/finish\" ]; \
         do sleep 0.05; done; {then}\n\
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done"
    );
    let command = ["--detached", "/bin/bash", "-c", &script];
    let args = [&["exec"], options, &command].concat();
    let output = support::scripted(package, "c2", &args);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Lets the session [`kept`] named `name` run its step.
fn step(package: &Package, name: &str) {
    fs::write(package.isolation.home().join(format!("{name}.1")), b"").unwrap();
}

/// Kills the daemon of session `id`, so the monitor loses it. The caller
/// first waits until the monitor lists it with a [`live`] status: a row is
/// listed before the monitor connects to its session, and one never
/// connected goes away with its daemon (#1975).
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
    let row = large.rows.into_iter().find(|row| row.label == title)?;
    // The label is the last of the dialog's text on the row.
    let line: Vec<char> = screen.lines().nth(row.at)?.chars().collect();
    let line: String = line[..large.columns.1].iter().collect();
    let before = &line[..line.rfind(&row.status)?];
    Some((row.at, before.chars().count(), row.status))
}

/// Waits until `check` holds of `terminal`, giving up as
/// [`give_up::wait_for`] does; `what` names it for a failure.
fn until(terminal: &Terminal, what: &str, check: impl Fn(&Terminal) -> bool) {
    until_found(terminal, what, |terminal| check(terminal).then_some(()));
}

/// What `find` finds on `terminal`, waited for as [`until`] waits. It
/// comes from the very read the wait ended on: a second read could show a
/// later redraw, half painted on a slow machine (#1170).
fn until_found<T>(terminal: &Terminal, what: &str, find: impl Fn(&Terminal) -> Option<T>) -> T {
    climon2_test_term::give_up::until(|gave_up| {
        if let Some(found) = find(terminal) {
            return Some(found);
        }
        assert!(!gave_up, "{what} never held:\n{}", terminal.screen());
        None
    })
}

/// Whether the label `status` at `row`, `column` of `terminal` is drawn as
/// `wanted` says, with a cell of its style on each side when `padded`, and
/// the cell after it not in its colour, unless that is the default.
fn labelled(
    terminal: &Terminal,
    (row, column): (usize, usize),
    status: &str,
    (wanted, padded): ((Color, bool, bool), bool),
) -> bool {
    let cells = terminal.cells(row);
    let width = status.chars().count();
    let pad = usize::from(padded);
    let start = column - pad;
    let own = cells[start..column + width + pad]
        .iter()
        .all(|cell| style(cell) == wanted);
    let after = cells.get(column + width + pad).map(|cell| cell.foreground);
    own && (wanted.0 == Color::Default || after != Some(wanted.0))
}

/// The background of each cell of the label `status` at `row`, `column`
/// of `terminal`, with the cell of padding on each side.
fn behind(terminal: &Terminal, (row, column): (usize, usize), status: &str) -> Vec<Color> {
    let cells = terminal.cells(row);
    let width = status.chars().count();
    let own = &cells[column - 1..=column + width];
    own.iter().map(|cell| cell.background).collect()
}

/// Waits until the open large drawer lists `title` with a status that
/// `shown` accepts, drawn as the state table says, padded with a cell of
/// its style on each side, and returns that status.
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

/// A live daemon status, which only a session the monitor has connected to
/// shows: what a session reporting `working` shows, or,
/// once a heuristic of a release archive's daemon took over, another one.
fn live(status: &str) -> bool {
    ["Running", "Idle", "Needs attention", "Acknowledged"].contains(&status)
}

/// Waits until the open large drawer shows that the monitor has connected
/// to the session titled `title`.
fn connected(terminal: &Terminal, title: &str) {
    until(terminal, &format!("{title} connected"), |terminal| {
        row_of(terminal, title).is_some_and(|(_, _, status)| live(&status))
    });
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
    let reached = climon2_test_term::give_up::poll_for(|| {
        if left() == 0 {
            return Some(());
        }
        // Not `package.list()`, which checks a session it saw in the table
        // is still running when it lists them again.
        let listed = support::scripted(package, "c2", &["list", "--json"]);
        assert_eq!(listed.status.code(), Some(0), "{listed:?}");
        None
    });
    assert!(reached.is_some(), "sessions never ended");
    package.assert_clean();
}

/// STA-09 (Monitor; the sessions list, the status bar and the Delete
/// confirmation, #848, #1473): only each status label's own cells, and a
/// cell of padding each side, take its state's colour and style: Running
/// green, Succeeded green, Failed (exit 2) red and Disconnected white, only
/// Needs attention solid, none dim.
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
    terminal.send("\x07").unwrap();
    for title in ["done", "failed", "lost"] {
        connected(&terminal, title);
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
        // After the label and its gap; a status label has a cell of its
        // style each side (#855, #1473).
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
            .position(|line| line.contains(" Delete session "))?;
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

/// STA-09 (Monitor; the small drawer, #1476): each row's label, at the right
/// of its first line, has its state's colour and style in its own cells and
/// a cell of padding each side, and only there: `Needs attention` alone is
/// solid, whatever colour its session has, and a setting changes one.
#[test]
fn sta_09_the_small_drawer_draws_only_each_label_in_its_states_style() {
    const COLUMNS: usize = 40;
    let package = Package::new();
    let blue = json!({"color": "blue", "bold": true});
    configured(&package, json!({"theme": {"status": {"succeeded": blue}}}));
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        "version = 1\nfirst_run_hint_shown = true\nchrome = false\n\
         sessions_drawer = \"small\"\nsmall_width = 40\n",
    )
    .unwrap();
    let states = |state: &str| format!("printf '\\033]7501;state={state}\\033\\\\'");
    kept(&package, "alive", &states("working"), ":");
    let mut terminal = monitor(&package, "");
    let magenta = ["--name", "asks", "--color", "magenta"];
    kept_with(&package, "titled", (&states("blocked"), ":"), &magenta);
    kept(&package, "done", ":", "exit 0");
    kept(&package, "failed", ":", "exit 2");
    let lost = kept(&package, "lost", ":", ":");
    let small =
        |terminal: &Terminal| climon2_test_term::look::small_rows(&terminal.screen(), COLUMNS);
    until(&terminal, "every row connected", |terminal| {
        let rows = small(terminal);
        rows.len() == 5 && rows.iter().all(|row| live(&row.status))
    });
    step(&package, "done");
    step(&package, "failed");
    lose(&package, &lost);
    let wanted = [
        ("asks", "Needs attention"),
        ("done", "Succeeded"),
        ("failed", "Failed (exit 2)"),
        ("lost", "Disconnected"),
    ];
    until(&terminal, "each label in its style", |terminal| {
        let rows = small(terminal);
        let ok = |row: &climon2_test_term::look::SmallRow| {
            let known = wanted.iter().find(|(label, _)| *label == row.label);
            let shown =
                known.map_or_else(|| live(&row.status), |(_, status)| row.status == *status);
            // The drawer's edge, a blank cell and the padding follow it, and
            // the selected row's frame moves it in by one cell more.
            let end = COLUMNS - 3 - usize::from(row.selected);
            let start = end - row.status.chars().count();
            let style = match row.status.as_str() {
                "Succeeded" => (Color::Ansi(AnsiColor::Blue), true, false),
                status => drawn(status),
            };
            let solid = terminal.cells(row.at)[..start - 1]
                .iter()
                .any(|cell| cell.rendition.inverse);
            shown && !solid && labelled(terminal, (row.at, start), &row.status, (style, true))
        };
        rows.len() == 5 && rows.iter().all(ok)
    });
    assert!(nothing_dim(&terminal), "{}", terminal.screen());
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
/// a search for the lost one. Its `Disconnected` label is then drawn in
/// `wanted`, and the live one in its own colour, with nothing dim.
fn lost_label_drawn(colours: &'static [(usize, [u8; 3])], wanted: Color) {
    lost_label_drawn_with(json!({}), colours, wanted);
}

/// [`lost_label_drawn`] with `tui` as the `tui` settings.
fn lost_label_drawn_with(tui: Value, colours: &'static [(usize, [u8; 3])], wanted: Color) {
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
    terminal.send("\x07").unwrap();
    connected(&terminal, "lost");
    lose(&package, &lost);
    let alive = label_drawn(&terminal, "alive", live);
    until(&terminal, "lost disconnected", |terminal| {
        row_of(terminal, "lost").is_some_and(|(_, _, status)| status == "Disconnected")
    });
    terminal.send("lost").unwrap();
    until(&terminal, "lost alone", |terminal| {
        row_of(terminal, "alive").is_none() && row_of(terminal, "lost").is_some()
    });
    until(&terminal, &format!("lost in {wanted:?}"), |terminal| {
        row_of(terminal, "lost").is_some_and(|(row, column, status)| {
            let drawn = ((wanted, false, false), true);
            status == "Disconnected" && labelled(terminal, (row, column), &status, drawn)
        })
    });
    assert!(nothing_dim(&terminal), "{}", terminal.screen());
    terminal.send("\x7f".repeat(4)).unwrap();
    label_drawn(&terminal, "alive", |status| status == alive || live(status));
    leave(&package, &mut terminal);
}

/// CHR-09 (Monitor, #848, #1473): the contrast check no longer covers
/// `Disconnected`, white by default, which stays white on a host whose
/// bright black is unreadable; set to bright black, it is not left at its
/// default, so it stays bright black on that host and on a readable one.
/// No cell is ever dim.
#[test]
fn chr_09_the_check_covers_no_disconnected_label_nor_a_set_colour() {
    let gray = Color::Ansi(AnsiColor::BrightBlack);
    let white = Color::Ansi(AnsiColor::White);
    lost_label_drawn(UNREADABLE_HOST, white);
    let set = || json!({"theme": {"status": {"disconnected": {"color": "bright-black"}}}});
    lost_label_drawn_with(set(), UNREADABLE_HOST, gray);
    lost_label_drawn_with(set(), READABLE_HOST, gray);
}

/// A host that answers green as `#00c864` on a black background.
const FILL_HOST: &[(usize, [u8; 3])] = &[(2, [0, 200, 100]), (257, [0; 3])];
/// Running's quiet fill on [`FILL_HOST`]: black moved 30% toward green.
const FILL: Color = Color::Rgb(0, 60, 30);

/// `tui` settings that give every live status but `Running`, which keeps
/// its default, the default `Running` look, green on a fill, so a release
/// archive's heuristics cannot change what a live label shows; with
/// `inverted`, every live status is inverted too.
fn live_filled(inverted: bool) -> Value {
    let filled = || json!({"color": "green", "fill": true, "inverted": inverted});
    let mut status = json!({
        "needs_attention": filled(),
        "acknowledged": filled(),
        "idle": filled(),
    });
    if inverted {
        status["running"] = filled();
    }
    json!({"theme": {"status": status}})
}

/// A monitor with `tui` as its settings, run with `environment` set, on a
/// host answering its colour queries with `colours`, listing a live
/// session: once the host's answers are in, the live label and a cell each
/// side of it are drawn on `wanted`, green, inverted as `tui` says.
fn live_label_on(
    tui: Value,
    colours: &'static [(usize, [u8; 3])],
    environment: &str,
    wanted: Color,
) {
    let package = Package::new();
    let inverted = tui["theme"]["status"]["running"]["inverted"] == json!(true);
    configured(&package, tui);
    let working = "printf '\\033]7501;state=working\\033\\\\'";
    kept(&package, "alive", working, ":");
    let options = Options {
        colours,
        ..Options::default()
    };
    let bash = Path::new("/bin/bash");
    let command = format!("{environment} c2 monitor");
    let mut terminal = support::outer_with(&package, bash, &command, (ROWS, COLS), options);
    selected(&terminal, &["alive"]);
    give_up::wait_for("the host's answers", || {
        monitor_log(&package)
            .contains("host queries answered")
            .then_some(())
    });
    terminal.send("\x07").unwrap();
    let green = (Color::Ansi(AnsiColor::Green), false, inverted);
    until(&terminal, &format!("alive on {wanted:?}"), |terminal| {
        row_of(terminal, "alive").is_some_and(|(row, column, status)| {
            live(&status)
                && labelled(terminal, (row, column), &status, (green, true))
                && behind(terminal, (row, column), &status)
                    .iter()
                    .all(|background| *background == wanted)
        })
    });
    assert!(nothing_dim(&terminal), "{}", terminal.screen());
    leave(&package, &mut terminal);
}

/// STA-09 and SET-01 (Monitor, #1473): `Running`, and a live status whose
/// settings give it `fill`, is green on its colour mixed 30% into the
/// host's background, padding included, where the host answered both
/// colours and `COLORTERM` says it takes 24-bit colour, or it is Windows
/// Terminal, which only sets `WT_SESSION` (#1509); without 24-bit
/// colour or without the answers it is plain green; `inverted` wins over
/// `fill`.
#[test]
fn sta_09_running_is_green_on_a_quiet_fill_where_the_host_allows() {
    let direct = "COLORTERM=truecolor";
    live_label_on(live_filled(false), FILL_HOST, direct, FILL);
    live_label_on(live_filled(false), FILL_HOST, "WT_SESSION=8f1c", FILL);
    live_label_on(live_filled(false), FILL_HOST, "COLORTERM=", Color::Default);
    live_label_on(live_filled(false), &[], direct, Color::Default);
    live_label_on(
        live_filled(true),
        FILL_HOST,
        "COLORTERM=24bit",
        Color::Default,
    );
}

/// TRM-07 (Monitor, #1469, #1473): with animations off and the drawer tint
/// set to a colour the monitor still asks for the host's colours, so
/// `Running` takes its quiet fill.
#[test]
fn trm_07_the_colours_are_asked_for_with_animations_and_the_tint_off() {
    let mut still = live_filled(false);
    still["animations"] = json!(false);
    still["theme"]["drawer"] = json!({"background": "red"});
    live_label_on(still, FILL_HOST, "COLORTERM=truecolor", FILL);
}

/// CHR-10 (Monitor, `NO_COLOR`, #848, #1473): set and not empty, no cell
/// has a colour, while bold and inverted still apply, so only `Needs
/// attention` would stand out; set and empty, it is ignored and Failed is
/// red.
#[test]
fn chr_10_no_color_draws_no_colour_unless_it_is_empty() {
    let package = Package::new();
    without_introduction(&package);
    let working = "printf '\\033]7501;state=working\\033\\\\'";
    kept(&package, "alive", working, ":");
    kept(&package, "done", ":", "exit 0");
    let mut terminal = monitor(&package, "NO_COLOR=1");
    selected(&terminal, &["alive", "done"]);
    terminal.send("\x07").unwrap();
    until(&terminal, "done", |terminal| {
        row_of(terminal, "done").is_some()
    });
    step(&package, "done");
    let plain = |terminal: &Terminal, title: &str| {
        row_of(terminal, title).is_some_and(|(row, column, status)| {
            let solid = status == "Needs attention";
            let wanted = ((Color::Default, solid, solid), true);
            labelled(terminal, (row, column), &status, wanted)
                && (title != "done" || status == "Succeeded")
        })
    };
    until(&terminal, "colourless labels", |terminal| {
        plain(terminal, "alive") && plain(terminal, "done")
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
    terminal.send("\x07").unwrap();
    until(&terminal, "failed", |terminal| {
        row_of(terminal, "failed").is_some()
    });
    step(&package, "failed");
    label_drawn(&terminal, "failed", |status| status == "Failed (exit 2)");
    label_drawn(&terminal, "alive", live);
    leave(&package, &mut terminal);
}

/// CHR-10 (Monitor, #1473): with `tui.color = "never"` no cell has a
/// colour or a fill, on a host that answers its colours and takes 24-bit
/// colour too.
#[test]
fn chr_10_color_never_draws_no_colour() {
    let package = Package::new();
    configured(&package, json!({"color": "never"}));
    let working = "printf '\\033]7501;state=working\\033\\\\'";
    kept(&package, "alive", working, ":");
    let options = Options {
        colours: FILL_HOST,
        ..Options::default()
    };
    let bash = Path::new("/bin/bash");
    let command = "COLORTERM=truecolor c2 monitor";
    let mut terminal = support::outer_with(&package, bash, command, (ROWS, COLS), options);
    selected(&terminal, &["alive"]);
    terminal.send("\x07").unwrap();
    until(&terminal, "alive", |terminal| {
        row_of(terminal, "alive").is_some_and(|(_, _, status)| live(&status))
    });
    let coloured = (0..usize::from(ROWS)).any(|row| {
        terminal
            .cells(row)
            .iter()
            .any(|cell| cell.foreground != Color::Default || cell.background != Color::Default)
    });
    assert!(!coloured, "{}", terminal.screen());
    leave(&package, &mut terminal);
}

/// How the top row's cells from the key mode's `Direct` on are drawn: the
/// mode's, and those of the error slot after it, as far as three blank
/// cells, with its text.
fn mode_and_error(terminal: &Terminal) -> Option<(Vec<Cell>, Vec<Cell>)> {
    let row = terminal.row(0);
    let at = row[..row.find("   Direct   ")? + 3].chars().count();
    let cells = terminal.cells(0);
    // The slot is eight cells and the gap three.
    let after = &cells[at + 11..];
    let blank = |three: &[Cell]| three.iter().all(|cell| cell.text.trim().is_empty());
    let end = after.windows(3).position(blank)?;
    Some((cells[at..at + 6].to_vec(), after[..end].to_vec()))
}

/// SET-01, CHR-02 and CHR-08 (Monitor, #2054): the status bar draws the key
/// mode in cyan and a lost session's error in red, or as `tui.theme.bar`'s
/// `mode` and `error` say, each in its own style alone on the reversed bar;
/// a session with no error shows none.
#[test]
fn set_01_the_key_mode_is_cyan_and_an_error_red_unless_set() {
    let set = json!({
        "mode": {"color": "magenta", "bold": true},
        "error": {"color": "blue"},
    });
    let ansi = Color::Ansi;
    for (bar, mode, error) in [
        (
            json!({}),
            (ansi(AnsiColor::Cyan), false, false),
            (ansi(AnsiColor::Red), false, false),
        ),
        (
            set,
            (ansi(AnsiColor::Magenta), true, false),
            (ansi(AnsiColor::Blue), false, false),
        ),
    ] {
        let package = Package::new();
        configured(&package, json!({"theme": {"bar": bar}}));
        let id = kept(&package, "alone", ":", ":");
        let mut terminal = monitor(&package, "");
        selected(&terminal, &["alone"]);
        let drawn = |terminal: &Terminal, failed: bool| {
            mode_and_error(terminal).is_some_and(|(shown, slot)| {
                shown.iter().all(|cell| style(cell) == mode)
                    && slot.is_empty() != failed
                    && slot.iter().all(|cell| style(cell) == error)
            })
        };
        until(&terminal, "the key mode alone", |terminal| {
            terminal.row(0).contains("Controlling") && drawn(terminal, false)
        });
        lose(&package, &id);
        until(&terminal, "the error", |terminal| drawn(terminal, true));
        leave(&package, &mut terminal);
    }
}
