//! Scroll bars (#1497; docs/for-humans/behaviour/monitor/chrome.md,
//! "Scroll bars") through the packaged product: a session scrolled into
//! its history, and the sessions list with more sessions than it shows,
//! each with its thumb drawn in eighth blocks at its place on a quiet
//! track, on hosts with and without the colour replies and 24-bit colour;
//! and the row a narrower host's reflow moves into history (#2031).
//! Nothing here needs a test hook, so every test also runs against a
//! release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{AnsiColor, Color, Options, Terminal, give_up};
use std::{fs, ops::Range, process::Stdio};
use support::{NO_TIPS, Package, scripted_to};

const COLS: u16 = 120;
/// Escape, then a focus report that nothing takes: a lone Escape waits for
/// the byte after it.
const ESCAPE: &str = "\x1b\x1b[I";
/// A wheel notch up over the session, in SGR form at column 60, row 10.
const WHEEL_UP: &str = "\x1b[<64;60;10M";

/// A host that answers its default colours: gray on black.
const ANSWERS: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [0, 0, 0])];
/// On that host, black moved 30% toward the gray.
const MIXED: Color = Color::Rgb(60, 60, 60);
const BRIGHT_BLACK: Color = Color::Ansi(AnsiColor::BrightBlack);

/// Whether chrome is on, whether the host answers its colours, and whether
/// it says it takes 24-bit colour.
#[derive(Clone, Copy, Debug)]
struct Host {
    chrome: bool,
    answers: bool,
    direct: bool,
}

impl Host {
    /// The track a scroll bar has on it.
    fn track(self) -> Color {
        [BRIGHT_BLACK, MIXED][usize::from(self.answers && self.direct)]
    }
}

/// `chrome`, no sessions drawer beside the session, and patient deadlines.
fn configure(package: &Package, chrome: bool) {
    let home = package.isolation.climon2_home();
    let preferences = "version = 1\nfirst_run_hint_shown = true\nsessions_drawer = \"hidden\"\n";
    let preferences = format!("{preferences}chrome = {chrome}\n");
    fs::write(home.join("monitor-preferences.toml"), preferences).unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{NO_TIPS}[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `title`, held at Running, that runs `script` and
/// ends once `$HOME/finish` exists.
fn session(package: &Package, title: &str, script: &str) {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\\\033]2;{title}\\007'; {script} \
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done"
    );
    let command = ["exec", "--detached", "/bin/bash", "-c", &script];
    let output = scripted_to(package, "c2", &command, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// The monitor of `package` on `host`, `rows` tall.
fn monitor(package: &Package, host: Host, rows: u16) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    if host.direct {
        command.env("COLORTERM", "truecolor");
    }
    let colours = [&[][..], ANSWERS][usize::from(host.answers)];
    let options = Options {
        colours,
        ..Options::default()
    };
    Terminal::spawn_with(command, rows, COLS, options).unwrap()
}

/// Waits until `shown`; a failure shows the screens seen on the way.
fn until(terminal: &Terminal, what: &str, shown: impl Fn(&str) -> bool) {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{screen}");
            last.clone_from(&screen);
        }
        shown(&screen).then_some(())
    });
}

/// The scroll bar in host column `column` on `rows`, top first: each
/// cell's character, with `~` after one whose colours are swapped. None
/// unless every cell is in the default foreground on `track`.
fn bar(terminal: &Terminal, column: usize, rows: Range<usize>, track: Color) -> Option<String> {
    let mut bar = String::new();
    for row in rows {
        let cell = terminal.cells(row).get(column)?.clone();
        if (cell.foreground, cell.background) != (Color::Default, track) {
            return None;
        }
        bar.push_str(&cell.text);
        bar.push_str(["", "~"][usize::from(cell.rendition.inverse)]);
    }
    Some(bar)
}

/// Exits the monitor with prefix+x.
fn exited(mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Ends the sessions and checks the package is left clean.
fn finished(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    give_up::wait_for("the sessions to end", || {
        let mut entries = fs::read_dir(&sessions).ok()?.flatten();
        let live = entries.any(|entry| entry.path().extension().is_some_and(|ext| ext == "pty"));
        (!live).then_some(())
    });
    package.assert_clean();
}

/// TRM-05 (Monitor, #1497), on `host`, 30 rows tall: a session of 100
/// lines and the row its cursor is on, scrolled 38 rows into its history,
/// reads `History` and shows its scroll bar in `column` on the session's
/// `rows`, the thumb where `thumbs.0` says, its ends at eighths of a cell;
/// scrolled to its oldest row the thumb is at the track's top (`thumbs.1`);
/// a key returns it live, and the bar is gone.
fn history_bar(host: Host, (column, rows): (usize, Range<usize>), thumbs: (&str, &str)) {
    let package = Package::new();
    configure(&package, host.chrome);
    let lines = "for i in $(seq -w 1 100); do echo line$i; done;";
    session(&package, "Hist", lines);
    let mut terminal = monitor(&package, host, 30);
    let top = rows.start;
    let first = |screen: &str, line: &str| {
        let row = screen.lines().nth(top).unwrap_or_default();
        row.trim_start_matches(['█', ' ']).starts_with(line)
    };
    let barred = |terminal: &Terminal, thumb: &str| {
        bar(terminal, column, rows.clone(), host.track()).as_deref() == Some(thumb)
    };
    let live = 101 - rows.len() + 1;
    until(&terminal, "the session live", |screen| {
        first(screen, &format!("line{live:03}")) && screen.contains("Controlling")
    });
    assert_eq!(bar(&terminal, column, rows.clone(), host.track()), None);
    terminal.send(WHEEL_UP.repeat(live - 39)).unwrap();
    until(&terminal, "38 rows above, and the bar", |screen| {
        first(screen, "line039") && screen.contains("History") && barred(&terminal, thumbs.0)
    });
    terminal.send(WHEEL_UP.repeat(38)).unwrap();
    until(&terminal, "the oldest row, and the bar", |screen| {
        first(screen, "line001") && barred(&terminal, thumbs.1)
    });
    terminal.send("k").unwrap();
    until(&terminal, "the session live again, with no bar", |screen| {
        let track = |row| terminal.cells(row)[column].background == host.track();
        first(screen, &format!("line{live:03}")) && !rows.clone().any(track)
    });
    exited(terminal);
    finished(&package);
}

/// With the session frame the bar is in the padding inside its right
/// side, beside the session's 25 rows: 50 eighths of its 200 for 25 rows
/// of 101, 75 down with 38 of the 76 hidden rows above.
#[test]
fn trm_05_the_history_bar_is_in_the_frames_padding_on_a_mixed_track() {
    let host = Host {
        chrome: true,
        answers: true,
        direct: true,
    };
    let thumbs = (
        format!("{0:9}▅█████▃~{0:9}", ""),
        format!("██████▆~{:18}", ""),
    );
    history_bar(host, (118, 3..28), (&thumbs.0, &thumbs.1));
}

/// A host that does not answer its colours has a bright black track.
#[test]
fn trm_05_the_history_bar_has_a_bright_black_track_without_colour_replies() {
    let host = Host {
        chrome: true,
        answers: false,
        direct: true,
    };
    let thumbs = (
        format!("{0:9}▅█████▃~{0:9}", ""),
        format!("██████▆~{:18}", ""),
    );
    history_bar(host, (118, 3..28), (&thumbs.0, &thumbs.1));
}

/// With chrome off the bar is over the last column of the session's 29
/// rows, and a host that answers its colours but takes no 24-bit colour
/// has a bright black track: 67 eighths of its 232, 87 down.
#[test]
fn trm_05_the_history_bar_covers_the_last_column_with_chrome_off() {
    let host = Host {
        chrome: false,
        answers: true,
        direct: false,
    };
    let thumbs = (
        format!("{:10}▁████████▆~{:9}", "", ""),
        format!("████████▅~{:20}", ""),
    );
    history_bar(host, (119, 1..30), (&thumbs.0, &thumbs.1));
}

/// DRW-02 (Monitor, #1497), on `host`, 12 rows tall: the sessions list
/// shows `shown` of 8 sessions, and its scroll bar, in the last column
/// inside the dialog beside those rows, has its thumb at the top (`top`)
/// and then, after each count of Down keys, where `moves` say: it follows
/// the highlight down the list, its ends at eighths of a cell. Searched
/// down to one session, only the track shows.
fn list_bar(host: Host, (shown, top): (usize, &str), moves: &[(usize, &str)]) {
    let package = Package::new();
    configure(&package, host.chrome);
    for title in ["s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8"] {
        session(&package, title, "");
    }
    let mut terminal = monitor(&package, host, 12);
    until(&terminal, "a session selected", |screen| {
        screen.contains("Controlling")
    });
    terminal.send("\x07").unwrap();
    let listed = |screen: &str| {
        let list = support::drawer::large(screen)?;
        let rows: Vec<usize> = list.rows.iter().map(|row| row.at).collect();
        Some((list.columns.1 - 1, rows))
    };
    let barred = |terminal: &Terminal, screen: &str, shown: usize, thumb: &str| {
        listed(screen).is_some_and(|(column, rows)| {
            let beside = rows[0]..rows[0] + rows.len();
            let bar = bar(terminal, column, beside, host.track());
            rows.len() == shown && bar.as_deref() == Some(thumb)
        })
    };
    // The highlight starts on the selected session, wherever it is listed.
    terminal.send("\x1b[5~\x1b[5~").unwrap();
    until(
        &terminal,
        "the first rows, the thumb at the top",
        |screen| barred(&terminal, screen, shown, top),
    );
    for (downs, thumb) in moves {
        terminal.send("\x1b[B".repeat(*downs)).unwrap();
        until(&terminal, &format!("the thumb as {thumb:?}"), |screen| {
            barred(&terminal, screen, shown, thumb)
        });
    }
    terminal.send("s3").unwrap();
    until(&terminal, "one session, and only the track", |screen| {
        barred(&terminal, screen, 1, " ")
    });
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the list closed", |screen| {
        !support::drawer::any(screen)
    });
    exited(terminal);
    finished(&package);
}

/// With chrome on the list shows 6 of the 8: a thumb of 36 eighths of the
/// 48, 6 down with one of the 2 hidden rows above, and at the end with both.
#[test]
fn drw_02_the_sessions_lists_bar_follows_the_highlight_on_a_mixed_track() {
    let host = Host {
        chrome: true,
        answers: true,
        direct: true,
    };
    list_bar(host, (6, "████▄~ "), &[(6, "▂████▆~"), (1, " ▄████")]);
}

/// With chrome off the list shows 7 of the 8: a thumb of 49 eighths of the
/// 56. A host that does not answer its colours has a bright black track.
#[test]
fn drw_02_the_sessions_lists_bar_has_a_bright_black_track_with_chrome_off() {
    let host = Host {
        chrome: false,
        answers: false,
        direct: true,
    };
    list_bar(host, (7, "██████▇~"), &[(7, "▁██████")]);
}

/// TRM-03 and TRM-05 (Monitor, #2031), with chrome off, 30 rows: a host
/// made narrower, 120 columns to 100, wraps the session's second line, 116
/// characters, into two rows. The session reflows as a terminal does, its
/// rows keeping their distance from its last row: the first row moves into
/// history, though the rows below the cursor are free, and one notch of
/// the wheel shows it again. The host made wide again shows it live.
#[test]
fn trm_03_a_line_wrapped_by_a_narrower_host_moves_the_first_row_into_history() {
    let host = Host {
        chrome: false,
        answers: true,
        direct: false,
    };
    let package = Package::new();
    configure(&package, host.chrome);
    let lines = "printf 'one two\\n'; printf 'w%.0s' $(seq 113); printf 'END\\nTAIL\\n';";
    session(&package, "Wrap", lines);
    let mut terminal = monitor(&package, host, 30);
    // The session's rows from its first: each one's first 99 columns, which
    // the history bar never covers, without its trailing blanks.
    let rows = |screen: &str| -> Vec<String> {
        let rows = screen.lines().skip(1).take(4);
        let clear = |row: &str| row.chars().take(99).collect::<String>();
        rows.map(|row| clear(row).trim_end().to_owned()).collect()
    };
    let long = "w".repeat(113) + "END";
    let live = |screen: &str| screen.contains("Controlling") && !screen.contains("History");
    until(&terminal, "the session live", |screen| {
        rows(screen) == ["one two", &long[..99], "TAIL", ""]
            && screen.contains(&long)
            && live(screen)
    });
    terminal.resize(30, 100).unwrap();
    let wrapped = [&long[..99], &long[100..], "TAIL", ""];
    until(&terminal, "the long line wrapped", |screen| {
        rows(screen) == wrapped && live(screen)
    });
    terminal.send(WHEEL_UP).unwrap();
    until(&terminal, "the first row, in history", |screen| {
        rows(screen) == ["one two", wrapped[0], wrapped[1], "TAIL"] && screen.contains("History")
    });
    // A key returns the session live and reaches it: its terminal echoes
    // the key on the cursor's row, the fourth.
    terminal.send("k").unwrap();
    until(&terminal, "the session live again", |screen| {
        rows(screen) == [wrapped[0], wrapped[1], "TAIL", "k"] && live(screen)
    });
    terminal.resize(30, 120).unwrap();
    until(&terminal, "the long line whole again", |screen| {
        rows(screen) == ["one two", &long[..99], "TAIL", "k"]
            && screen.contains(&long)
            && live(screen)
    });
    exited(terminal);
    finished(&package);
}
