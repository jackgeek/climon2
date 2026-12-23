//! The annotations editor (#861;
//! docs/for-humans/behaviour/monitor/annotations.md) through the packaged
//! product, against real daemons: Ctrl+R, Ctrl+U and prefix+n open it
//! under the session, which it resizes (#1493), on their field; a colour is saved the moment
//! it is chosen (#1203), and the name and note when the focus leaves them
//! and when the editor closes, and another monitor sees it at once; a change
//! from another monitor to the focused name or note keeps the draft and says
//! so; and a host too small refuses, or closes, the editor with a `Host too
//! small` toast. Nothing here needs a test hook, so every test also runs
//! against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{AnsiColor, Color, Mouse, MouseButton, Terminal, give_up, look};
use std::{fs, process::Stdio};
use support::{NO_TIPS, Package, scripted_to, sized, sizes};

const ROWS: u16 = 30;
/// Escape, then a focus-in report, so the monitor need not wait for a byte
/// after it to tell it from the start of a key.
const ESCAPE: &str = "\x1b\x1b[I";
const COLS: u16 = 120;

/// Saves Don't show again and gives a loaded host patient deadlines.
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
    let config = format!("{NO_TIPS}[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `title`, held at Running, that appends every
/// byte it receives to `$HOME/<title>.got` and its sizes to
/// `$HOME/<title>.sizes`. It ends once `$HOME/finish` exists.
fn session(package: &Package, title: &str) {
    session_with(package, title, &[]);
}

/// Like [`session`], started with `options` of `c2 exec`.
fn session_with(package: &Package, title: &str, options: &[&str]) {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & p=; \
         until [ -e \"$HOME/finish\" ]; do \
         s=$(stty size </dev/tty); if [ \"$s\" != \"$p\" ]; then \
         echo \"$s\" >> \"$HOME/{title}.sizes\"; p=$s; fi; sleep 0.05; done"
    );
    let command = ["--detached", "/bin/bash", "-c", &script];
    let args = [&["exec"], options, &command].concat();
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// `c2 monitor` on its own host, `rows` by [`COLS`].
fn monitor(package: &Package, rows: u16) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, rows, COLS).unwrap()
}

/// What `title` has received.
fn got(package: &Package, title: &str) -> Vec<u8> {
    let path = package.isolation.home().join(format!("{title}.got"));
    fs::read(path).unwrap_or_default()
}

/// Waits until the screen satisfies `shown`, and returns that screen: one
/// read after the wait may already be another. Each screen seen on the way
/// is told, for a failure to show.
fn shows(terminal: &Terminal, what: &str, shown: impl Fn(&str) -> bool) -> String {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{screen}");
            last.clone_from(&screen);
        }
        shown(&screen).then_some(screen)
    })
}

/// Row `row` of `screen`.
fn row(screen: &str, row: usize) -> &str {
    screen.lines().nth(row).unwrap_or_default()
}

/// Whether the band's label is `label`.
fn labelled(screen: &str, label: &str) -> bool {
    look::header(screen).starts_with(&format!("{label} "))
}

/// Row `row` of the open editor on `screen`, from 0, its heading; empty
/// while it is closed.
fn edited(screen: &str, row: usize) -> &str {
    let mut rows = screen.lines();
    rows.position(|line| line.starts_with("  Annotations  "))
        .and_then(|top| screen.lines().nth(top + row))
        .unwrap_or_default()
}

/// Whether the editor is open with `label` in its heading.
fn editing(screen: &str, label: &str) -> bool {
    edited(screen, 0).trim_end() == format!("  Annotations  {label}")
}

/// Whether the name field holds `name`.
fn named(screen: &str, name: &str) -> bool {
    edited(screen, 2).starts_with(&format!("  [ {name:<20} ]  ["))
}

/// Whether row `row` of the note field, from 0, holds `text`.
fn noted(screen: &str, row: usize, text: &str) -> bool {
    let shown = edited(screen, 2 + row).chars().skip(28);
    shown.collect::<String>().trim_end() == format!("[ {text:<87} ]")
}

/// Waits for a monitor showing `title`, selected.
fn started(terminal: &Terminal, title: &str) {
    shows(terminal, &format!("{title} selected"), |screen| {
        labelled(screen, title)
    });
}

/// A left click on the cell at 0-based `row` and `column`.
fn click(terminal: &mut Terminal, row: usize, column: usize) {
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), row, column).unwrap();
    terminal.mouse(Mouse::Release(left), row, column).unwrap();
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
        let entries = fs::read_dir(&sessions).ok()?;
        let live = entries
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "pty"));
        (!live).then_some(())
    });
    package.assert_clean();
}

/// ANN-01, ANN-02, ANN-03, ANN-04 and ANN-05 (Monitor, #861, #1493):
/// Ctrl+R opens the editor under the session's frame, the band keeping
/// its label and hiding its palette hint, and nothing typed reaches the
/// session, which is resized once as it opens and once as it closes; the
/// name typed and Tab save only the name, which the band and the heading
/// then show as `name • title`; moving right in the picker saves the
/// colour, which the frame then takes, and Enter moves to the note; a note
/// typed over two lines is saved by Escape, which closes the editor and
/// brings the hint back. A second monitor started afterwards shows them
/// all, as stored by the daemon.
#[test]
fn ann_01_each_field_is_saved_and_shown() {
    let package = Package::new();
    configure(&package);
    session(&package, "editee");
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "editee");
    shows(&terminal, "the hint", |screen| {
        row(screen, 0).contains("Commands")
    });
    // The session records its size on its own clock: the count is taken
    // once it has recorded the monitor's.
    sized(&package, "editee", ROWS - 5, COLS - 4);
    let before = sizes(&package, "editee").len();
    terminal.send("\x12").unwrap();
    shows(&terminal, "the editor on the name", |screen| {
        editing(screen, "editee")
            && labelled(screen, "editee")
            && !row(screen, 0).contains("Commands")
            && row(screen, 23).starts_with("▀▀▀▀")
            && row(screen, 24).starts_with("  Annotations")
            && edited(screen, 1).starts_with("  Name                      Note")
            && named(screen, "")
            && chosen(screen, "none")
            && edited(screen, 4).starts_with("  [∅]█ █ █ █ █ █ █ █        [ ")
            && edited(screen, 5).starts_with("     █ █ █ █ █ █ █ █        [ ")
    });
    sized(&package, "editee", ROWS - 5 - 6, COLS - 4);
    terminal.send("api").unwrap();
    shows(&terminal, "the name typed", |screen| named(screen, "api"));
    terminal.send("\t").unwrap();
    shows(&terminal, "the name saved", |screen| {
        editing(screen, "api • editee")
    });
    terminal.send("\x1b[C\x1b[C\x1b[D\x1b[C\x1b[C").unwrap();
    shows(&terminal, "green chosen", |screen| {
        edited(screen, 4).contains("[█]") && chosen(screen, "green")
    });
    shows(&terminal, "the frame in the green saved", |_| {
        terminal.cells(1)[0].foreground == Color::Ansi(AnsiColor::Green)
    });
    terminal.send("\r").unwrap();
    terminal.send("first\rsecond").unwrap();
    shows(&terminal, "two note lines", |screen| {
        noted(screen, 0, "first") && noted(screen, 1, "second")
    });
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "the editor closed", |screen| {
        labelled(screen, "api • editee")
            && row(screen, 0).contains("Commands")
            && !screen.contains("Colour")
    });
    assert!(
        got(&package, "editee").is_empty(),
        "nothing typed reached the session"
    );
    // The session samples its size, so each one is waited for before the
    // next change could hide it.
    sized(&package, "editee", ROWS - 5, COLS - 4);
    let mut other = monitor(&package, ROWS);
    started(&other, "api • editee");
    shows(&other, "the green frame", |_| {
        other.cells(1)[0].foreground == Color::Ansi(AnsiColor::Green)
    });
    other.send("\x1dn").unwrap();
    shows(&other, "the note stored", |screen| {
        editing(screen, "api • editee") && noted(screen, 0, "first") && noted(screen, 1, "second")
    });
    // The second monitor took control of the session as it started, so its
    // editor resizes the session too.
    sized(&package, "editee", ROWS - 5 - 6, COLS - 4);
    other.send(ESCAPE).unwrap();
    shows(&other, "the second editor closed", |screen| {
        labelled(screen, "api • editee")
    });
    sized(&package, "editee", ROWS - 5, COLS - 4);
    let rows = [6, 0, 6, 0].map(|editor| format!("{} {}", ROWS - 5 - editor, COLS - 4));
    assert_eq!(
        sizes(&package, "editee")[before..],
        rows,
        "once as each editor opens and once as it closes"
    );
    exited(other);
    exited(terminal);
    finished(&package);
}

/// ANN-02 (Monitor, #2068): a name and a note typed with letters of two,
/// three and four bytes, one of them split between two reads, are shown and
/// saved as typed, and Backspace takes a whole letter off.
#[test]
fn ann_02_letters_outside_ascii_are_saved_as_typed() {
    let package = Package::new();
    configure(&package);
    session(&package, "editee");
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "editee");
    terminal.send("\x12").unwrap();
    shows(&terminal, "the editor", |screen| editing(screen, "editee"));
    let (first, rest) = "Zoë".as_bytes().split_at(3);
    terminal.send(first).unwrap();
    terminal.wait_for_unread_input(0).unwrap();
    terminal.send(rest).unwrap();
    shows(&terminal, "the name typed", |screen| named(screen, "Zoë"));
    terminal.send("é\x7f\t").unwrap();
    shows(&terminal, "the name saved", |screen| {
        editing(screen, "Zoë • editee")
    });
    terminal.send("\tnaïve 界🦀").unwrap();
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "the editor closed", |screen| {
        !screen.contains("Colour")
    });
    give_up::wait_for("the note saved", || {
        let listed = package.list();
        (listed[0]["note"].as_str() == Some("naïve 界🦀")).then_some(())
    });
    assert_eq!(package.list()[0]["name"].as_str(), Some("Zoë"));
    assert_eq!(got(&package, "editee"), b"", "nothing reached the session");
    exited(terminal);
    finished(&package);
}

/// #600: a session `c2 exec` started with a name, a colour and a note has
/// them in `c2 list` and in the first monitor to attach, as if a monitor had
/// set them.
#[test]
fn annotations_given_to_exec_are_listed_and_shown() {
    let package = Package::new();
    configure(&package);
    let given = ["--name", "api", "--color", "green", "--note", "Ask Sam."];
    session_with(&package, "started", &given);
    let listed = package.list();
    let annotations = ["name", "color", "note"].map(|key| listed[0][key].as_str().unwrap());
    assert_eq!(annotations, ["api", "green", "Ask Sam."]);
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "api • started");
    shows(&terminal, "the green frame", |_| {
        terminal.cells(1)[0].foreground == Color::Ansi(AnsiColor::Green)
    });
    terminal.send("\x1dn").unwrap();
    shows(&terminal, "the note", |screen| noted(screen, 0, "Ask Sam."));
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "the editor closed", |screen| {
        labelled(screen, "api • started")
    });
    exited(terminal);
    finished(&package);
}

/// DRW-02 (Monitor, #1490): the sessions list has the name, the title and
/// the status in columns, the name bold and in its session's colour and an
/// unnamed session's blank, two cells apart where the list has 80 cells
/// inside and one under that; `▶`, in the colour of its frame, marks the
/// selected session, whose title alone is bold. On a host that leaves the
/// title under 10 cells the name and title share a column.
#[test]
fn drw_02_the_sessions_list_shows_columns_and_joins_them_on_a_narrow_host() {
    let package = Package::new();
    configure(&package);
    session_with(
        &package,
        "titled",
        &["--name", "api-server", "--color", "green"],
    );
    session(&package, "plain");
    let columns = |name: &str, title: &str, widths: [usize; 2]| {
        let [named, titled] = widths;
        format!("{name:named$}{title:titled$} Running  ")
    };
    let (apart, near) = ([12, 71], [11, 16]);
    for (cols, rows) in [
        (
            COLS,
            [
                columns("api-server", "titled", apart),
                columns("", "plain", apart),
            ],
        ),
        (
            50,
            [
                columns("api-server", "titled", near),
                columns("", "plain", near),
            ],
        ),
        (
            43,
            [
                columns("api-server • titled", "", [20, 0]),
                columns("plain", "", [20, 0]),
            ],
        ),
    ] {
        let mut command = package.command("c2");
        command.arg("monitor");
        let mut terminal = Terminal::spawn(command, ROWS, cols).unwrap();
        shows(&terminal, "a session selected", |screen| {
            screen.contains("titled") || screen.contains("plain")
        });
        terminal.send("\x07").unwrap();
        shows(&terminal, "the columns", |screen| {
            let Some(large) = support::drawer::large(screen) else {
                return false;
            };
            let drawn = |at: usize| {
                let line = screen.lines().nth(at).unwrap_or_default().chars();
                let width = large.columns.1 - large.columns.0;
                line.skip(large.columns.0).take(width).collect::<String>()
            };
            let found = |wanted: &String| large.rows.iter().find(|row| drawn(row.at) == *wanted);
            let (Some(titled), Some(plain)) = (found(&rows[0]), found(&rows[1])) else {
                return false;
            };
            let green = Color::Ansi(AnsiColor::Green);
            let cells = |at: usize| terminal.cells(at)[large.columns.0..].to_vec();
            let named = cells(titled.at);
            let first = |text: &str, cells: &[climon2_test_term::Cell], line: &str| {
                let at = line.find(text).map(|at| line[..at].chars().count());
                cells[at.unwrap()].clone()
            };
            let mark = |at: usize| terminal.cells(at)[large.columns.0 - 1].clone();
            let title = first("titled", &named, &rows[0]);
            let other = first("plain", &cells(plain.at), &rows[1]);
            let selected = if titled.marked { titled } else { plain };
            // The label Running is green too, a space after the last column.
            named[..10]
                .iter()
                .all(|cell| cell.foreground == green && cell.rendition.bold)
                && title.foreground == Color::Default
                && title.rendition.bold == titled.marked
                && other.rendition.bold == plain.marked
                && titled.marked != plain.marked
                && mark(selected.at).text == "▶"
                && (mark(selected.at).foreground == green) == titled.marked
        });
        terminal.send(ESCAPE).unwrap();
        exited(terminal);
    }
    finished(&package);
}

/// DRW-02 and DRW-04 (Monitor, #1491): under the sessions list a pane shows
/// the highlighted session's name in its colour, its colour's name and its
/// wrapped note, cut with `…`, or `Unnamed` and `No note` in italic; Up,
/// Down and a wheel notch over the pane move it with the highlight, and the
/// selected session stays. On a host of 17 rows, where it leaves the list 6
/// lines, it shows; on one of 16 it is gone.
#[test]
fn drw_02_the_annotations_pane_follows_the_highlight() {
    let package = Package::new();
    configure(&package);
    let note = format!("Ask Sam before killing it.\n{}", "日本語 ".repeat(60));
    let options = ["--name", "api", "--color", "green", "--note", &note];
    session_with(&package, "titled", &options);
    session(&package, "plain");
    let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    let pane = |screen: &str| support::drawer::large(screen).and_then(|large| large.pane);
    let named = |screen: &str| {
        pane(screen).is_some_and(|pane| {
            pane.len() == 4
                && words(&pane[0]) == "Name api Colour green"
                && pane[1] == "Note    Ask Sam before killing it."
                && pane[2].starts_with("        日")
                && pane[3].ends_with('…')
        })
    };
    let unnamed = |screen: &str| {
        pane(screen).is_some_and(|pane| {
            words(&pane[0]) == "Name Unnamed Colour none"
                && pane[1..] == ["Note    No note", "", ""]
        })
    };
    // Both rows once each says its session's own name or title: a session
    // not yet loaded is listed by its command, and its row may yet move.
    let listing = |screen: &str| {
        support::drawer::large(screen).filter(|large| {
            let named = |label: &str| label.starts_with("api") && label.ends_with("titled");
            let labels = large.rows.iter().map(|row| row.label.as_str());
            let mut labels: Vec<&str> = labels.collect();
            labels.sort_unstable();
            matches!(labels[..], [api, "plain"] if named(api))
        })
    };
    // The pane's cell that starts `text`, on its first line.
    let at = |terminal: &Terminal, text: &str| {
        let screen = terminal.screen();
        let mut lines = screen.lines().enumerate();
        let (row, line) = lines.find(|(_, line)| line.contains("│ Name    ")).unwrap();
        (row, line[..line.find(text).unwrap()].chars().count())
    };

    let mut terminal = monitor(&package, 17);
    // The band is taken once it says Controlling, as it does from then on:
    // one taken while the session is acquired or restored says so, and the
    // band never says that again (#2019).
    let controlled = shows(&terminal, "a session selected and controlled", |screen| {
        let selected = labelled(screen, "api • titled") || labelled(screen, "plain");
        selected && row(screen, 0).contains("Controlling")
    });
    let header = row(&controlled, 0);
    terminal.send("\x07").unwrap();
    let listed = shows(&terminal, "the list", |screen| listing(screen).is_some());
    let list = listing(&listed).unwrap();
    let first = list.rows[0].label.starts_with("api");
    let [up, down] = ["\x1b[A", "\x1b[B"];
    let [to, back] = [[down, up], [up, down]][usize::from(first)];
    terminal.send(to).unwrap();
    shows(&terminal, "the named session's", named);
    let (row_at, column) = at(&terminal, "api");
    let name = terminal.cells(row_at)[column].clone();
    assert_eq!(name.foreground, Color::Ansi(AnsiColor::Green));
    assert!(name.rendition.bold);
    // Its rule is the list's seventh line.
    assert_eq!(row_at, list.rows[0].at + 7);
    terminal.send(back).unwrap();
    shows(&terminal, "the unnamed session's", unnamed);
    let (row_at, column) = at(&terminal, "Unnamed");
    assert!(terminal.cells(row_at)[column].rendition.italic);
    let notch = [Mouse::WheelDown, Mouse::WheelUp][usize::from(first)];
    terminal.mouse(notch, row_at, column).unwrap();
    shows(&terminal, "the named session's by the wheel", named);
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "the same session selected", |screen| {
        support::drawer::large(screen).is_none() && row(screen, 0) == header
    });
    exited(terminal);

    let mut terminal = monitor(&package, 16);
    shows(&terminal, "a session selected", |screen| {
        labelled(screen, "api • titled") || labelled(screen, "plain")
    });
    terminal.send("\x07").unwrap();
    shows(&terminal, "the list", |screen| listing(screen).is_some());
    let screen = terminal.screen();
    assert_eq!(pane(&screen), None, "{screen}");
    assert!(!screen.contains("Colour"), "{screen}");
    terminal.send(ESCAPE).unwrap();
    exited(terminal);
    finished(&package);
}

/// CHR-10 (Monitor, #1210, #1475): a session coloured black has its name
/// and title in bright black on the band, and its name in the sessions
/// drawer, while the session frame and its row's are black; bright black,
/// one Down from it in the picker, has bright black for all.
#[test]
fn chr_10_a_black_session_is_named_in_bright_black() {
    let package = Package::new();
    configure(&package);
    session(&package, "night");
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "night");
    let (black, gray) = (AnsiColor::Black, AnsiColor::BrightBlack);
    terminal.send("\x12api\r\x1b[C").unwrap();
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "named", |screen| labelled(screen, "api • night"));
    terminal.send("\x13").unwrap();
    for lines in [black, gray] {
        // The band's label after the drawer's 30 columns and a cell, the
        // session frame beside the drawer, and the drawer's row in
        // its own frame.
        let cells = [
            (1, 30, "▄", lines),
            (2, 30, "█", lines),
            (0, 31, "a", gray),
            (0, 37, "n", gray),
            (2, 0, "█", lines),
            (3, 1, "▶", lines),
            (2, 2, "a", gray),
        ];
        shows(&terminal, "the text and the lines", |screen| {
            labelled(screen, "api • night")
                && cells.iter().all(|(row, column, text, colour)| {
                    let cell = &terminal.cells(*row)[*column];
                    cell.text == *text && cell.foreground == Color::Ansi(*colour)
                })
        });
        terminal.send(format!("\x15\x1b[B{ESCAPE}")).unwrap();
    }
    exited(terminal);
    finished(&package);
}

/// Whether the picker in `screen` names its choice `colour`.
fn chosen(screen: &str, colour: &str) -> bool {
    let caption: String = edited(screen, 3).chars().take(26).collect();
    caption == format!("  Colour{colour:>18}")
}

/// ANN-03 and ANN-07 (Monitor, #1203, #1210): with the picker focused on two
/// monitors, each choice on the first, by key past either end of both rows
/// and between them, and by a click on a swatch of each row, is saved at
/// once: the second's picker moves to it in place, with no `Changed on
/// another monitor`, while the first is still in its picker. Revert field saves the colour the first's picker got the
/// focus with; Enter and Escape change nothing more.
#[test]
fn ann_03_each_colour_chosen_is_saved_at_once() {
    let package = Package::new();
    configure(&package);
    session(&package, "painted");
    let mut first = monitor(&package, ROWS);
    started(&first, "painted");
    let mut second = monitor(&package, ROWS);
    started(&second, "painted");
    for terminal in [&mut first, &mut second] {
        terminal.send("\x15").unwrap();
        shows(terminal, "the picker on none", |screen| {
            editing(screen, "painted") && chosen(screen, "none")
        });
    }
    let both = |first: &Terminal, second: &Terminal, colour: &str| {
        for terminal in [first, second] {
            shows(terminal, colour, |screen| chosen(screen, colour));
            assert!(!terminal.screen().contains("Changed on another monitor"));
        }
    };
    for (key, colour) in [
        ("\x1b[D", "white"),
        ("\x1b[B", "bright white"),
        ("\x1b[C", "bright black"),
        ("\x1b[D", "bright white"),
        ("\x1b[A", "white"),
        ("\x1b[C", "none"),
        ("\x1b[C", "black"),
        ("\x1b[A", "bright black"),
        ("\x1b[B", "black"),
    ] {
        first.send(key).unwrap();
        both(&first, &second, colour);
    }
    // Cyan is the eighth swatch, 2 cells apart from a cell in, and bright
    // cyan is under it, on the host's last row.
    click(&mut first, 29, 2 + 1 + 7 * 2);
    both(&first, &second, "bright cyan");
    click(&mut first, 28, 2 + 1 + 7 * 2);
    both(&first, &second, "cyan");
    shows(&first, "the frame in the cyan saved", |_| {
        first.cells(1)[0].foreground == Color::Ansi(AnsiColor::Cyan)
    });
    first.send("\x12").unwrap();
    both(&first, &second, "none");
    first.send("\x1b[C\x1b[C").unwrap();
    both(&first, &second, "red");
    first.send(format!("\r{ESCAPE}")).unwrap();
    shows(&first, "closed", |screen| labelled(screen, "painted"));
    second.send(ESCAPE).unwrap();
    shows(&second, "closed", |screen| labelled(screen, "painted"));
    for terminal in [&first, &second] {
        shows(terminal, "the frame still red", |_| {
            terminal.cells(1)[0].foreground == Color::Ansi(AnsiColor::Red)
        });
    }
    exited(second);
    exited(first);
    finished(&package);
}

/// ANN-07 (Monitor, #861): while one monitor edits the name, another
/// renames the session: the first keeps its draft and says `Changed on
/// another monitor`; Ctrl+R then restores the new name; a colour changed
/// elsewhere meanwhile shows in place without a message.
#[test]
fn ann_07_a_change_elsewhere_keeps_the_draft() {
    let package = Package::new();
    configure(&package);
    session(&package, "shared");
    let mut first = monitor(&package, ROWS);
    started(&first, "shared");
    let mut second = monitor(&package, ROWS);
    started(&second, "shared");
    first.send("\x12").unwrap();
    first.send("mine").unwrap();
    shows(&first, "the draft", |screen| named(screen, "mine"));
    second.send("\x12").unwrap();
    second.send(format!("theirs{ESCAPE}")).unwrap();
    shows(&second, "renamed", |screen| {
        labelled(screen, "theirs • shared")
    });
    shows(&first, "the conflict", |screen| {
        named(screen, "mine") && screen.contains("Changed on another monitor")
    });
    second.send(format!("\x15\x1b[C\x1b[C{ESCAPE}")).unwrap();
    shows(&first, "red in place", |screen| chosen(screen, "red"));
    first.send("\x12").unwrap();
    shows(&first, "the new name restored", |screen| {
        named(screen, "theirs") && !screen.contains("Changed on another monitor")
    });
    first.send(ESCAPE).unwrap();
    shows(&first, "closed", |screen| {
        labelled(screen, "theirs • shared")
    });
    exited(second);
    exited(first);
    finished(&package);
}

/// ANN-01 and ANN-09 (Monitor, #861): on a 4-row host Ctrl+R does
/// nothing; on a 5-row host it opens below the status bar; shrinking the
/// host to 4 rows with a draft closes the editor as Escape does, saving
/// the draft, and a `Host too small` toast says why.
#[test]
fn ann_09_a_host_too_small_closes_the_editor() {
    let package = Package::new();
    configure(&package);
    session(&package, "tiny");
    let mut terminal = monitor(&package, 4);
    // Keys reach the session only once the monitor controls it.
    shows(&terminal, "the bar, controlling", |screen| {
        row(screen, 0).contains("tiny") && row(screen, 0).contains("Controlling")
    });
    // A resize is a signal, outside the stream of keys: a monitor that
    // finds both waiting takes the resize first, and one woken by the keys
    // reads them first. So each step waits for the monitor to have acted
    // on the one before (#1102). The monitor takes keys in order: the dot
    // reaching the session shows that both Ctrl+R went to a 4-row
    // monitor, which passed neither on.
    terminal.send("\x12\x12.").unwrap();
    give_up::wait_for("the keys taken at 4 rows", || {
        (!got(&package, "tiny").is_empty()).then_some(())
    });
    assert_eq!(got(&package, "tiny"), b".");
    terminal.resize(5, COLS).unwrap();
    // The monitor resizes the session once it has taken the resize.
    sized(&package, "tiny", 4, COLS);
    shows(&terminal, "the bar on 5 rows", |screen| {
        row(screen, 0).contains("tiny") && !screen.contains("Name ")
    });
    terminal.send("\x12").unwrap();
    shows(&terminal, "the editor below the bar", |screen| {
        row(screen, 1).starts_with("  Name   [ ")
    });
    terminal.send("kept").unwrap();
    shows(&terminal, "the draft", |screen| {
        row(screen, 1).contains("kept")
    });
    terminal.resize(4, COLS).unwrap();
    shows(&terminal, "closed and saved, saying why", |screen| {
        row(screen, 0).contains("kept • tiny") && screen.contains("Host too small")
    });
    exited(terminal);
    finished(&package);
}

/// ANN-01, ANN-03, ANN-04 and ANN-08 (Monitor, #861): a click on the
/// band's label opens the editor on the name; a click on the
/// note saves the name typed and focuses the note; a click on the picker's
/// red swatch focuses the picker and saves red, which the frame then
/// takes; a click in the session gives it the keys (#1495), and what is
/// typed next, until a click on the note gives the editor the keys back;
/// prefix+x with the note unsaved saves it first, as a second monitor then
/// shows.
#[test]
fn ann_04_clicks_focus_and_choose_and_exit_saves_first() {
    let package = Package::new();
    configure(&package);
    session(&package, "clicked");
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "clicked");
    click(&mut terminal, 0, 4);
    shows(&terminal, "the editor on the name", |screen| {
        editing(screen, "clicked") && named(screen, "")
    });
    terminal.send("web").unwrap();
    click(&mut terminal, 27, 40);
    shows(&terminal, "the name saved", |screen| {
        editing(screen, "web • clicked")
    });
    // The picker's swatches are 2 cells apart from a cell in: red is the
    // third.
    click(&mut terminal, 28, 2 + 1 + 2 * 2);
    shows(&terminal, "red chosen", |screen| chosen(screen, "red"));
    shows(&terminal, "the frame in the red saved", |_| {
        terminal.cells(1)[0].foreground == Color::Ansi(AnsiColor::Red)
    });
    click(&mut terminal, 10, 10);
    // The picker's caption is bold only while it has the keys.
    shows(&terminal, "the keys back", |_| {
        !terminal.cells(27)[2].rendition.bold
    });
    terminal.send("\r").unwrap();
    give_up::wait_for("the key in the session", || {
        (got(&package, "clicked") == b"\r").then_some(())
    });
    click(&mut terminal, 27, 40);
    terminal.send("noted\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
    let mut other = monitor(&package, ROWS);
    started(&other, "web • clicked");
    shows(&other, "the red frame", |_| {
        (other.cells(1)[0].foreground == Color::Ansi(AnsiColor::Red))
            .then_some(())
            .is_some()
    });
    other.send("\x1dn").unwrap();
    shows(&other, "the note saved on exit", |screen| {
        noted(screen, 0, "noted")
    });
    other.send(ESCAPE).unwrap();
    shows(&other, "the second editor closed", |screen| {
        labelled(screen, "web • clicked")
    });
    assert_eq!(got(&package, "clicked"), b"\r", "nothing else reached it");
    exited(other);
    finished(&package);
}

/// ANN-08 (Monitor, #861): the editor opens on a session that has ended,
/// read-only, saying `The session has ended`; typing changes nothing and
/// Escape closes it. The session ends only once the monitor has selected
/// it: initial selection never takes a final row, and a monitor that
/// connects after the session ended never learns its outcome (#1082).
#[test]
fn ann_08_an_ended_session_is_read_only() {
    let package = Package::new();
    configure(&package);
    let script = "printf '\\033]2;ended\\007'; \
                  until [ -e \"$HOME/finish\" ]; do sleep 0.05; done";
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let output = scripted_to(&package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "ended");
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    shows(&terminal, "the session ended", |screen| {
        labelled(screen, "ended") && row(screen, 0).contains("Succeeded")
    });
    terminal.send("\x12").unwrap();
    shows(&terminal, "read-only", |screen| {
        editing(screen, "ended") && screen.contains("The session has ended")
    });
    terminal.send("typed").unwrap();
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "closed unchanged", |screen| {
        labelled(screen, "ended") && !screen.contains("Name")
    });
    exited(terminal);
    package.assert_clean();
}

/// ANN-02 and CHR-04 (Monitor, #1493): beside the small sessions drawer the
/// editor starts at its edge, and the drawer still runs to the bottom of
/// the host. A key past the name's limit shows its message on a row of its
/// own, which takes a row more from the session, and the next key gives it
/// back. A long note wraps in the note's four rows, which never grow, and
/// scrolls to the cursor. "Hide all drawers" does nothing while the editor
/// is open. Closing gives the session its rows back.
#[test]
fn ann_02_the_editor_resizes_the_session_and_its_note_scrolls() {
    let package = Package::new();
    configure(&package);
    session(&package, "beside");
    let mut terminal = monitor(&package, ROWS);
    started(&terminal, "beside");
    terminal.send("\x13\x1b\x1b[I").unwrap();
    // The drawer takes its least, 30 cells: 15% of 120 is fewer.
    let cols = COLS - 30 - 4;
    sized(&package, "beside", ROWS - 5, cols);
    let before = sizes(&package, "beside").len();
    terminal.send("\x12").unwrap();
    let beside = |screen: &str, row: usize| -> String {
        let line = screen.lines().nth(row).unwrap_or_default();
        line.chars().skip(30).collect()
    };
    let opens = |screen: &str, top: usize, label: &str| {
        beside(screen, top - 1).starts_with("▀▀▀▀")
            && beside(screen, top).trim_end() == format!("  Annotations  {label}")
            && beside(screen, top + 2).starts_with("  [ ")
    };
    shows(&terminal, "the editor beside the drawer", |screen| {
        opens(screen, 24, "beside")
    });
    sized(&package, "beside", ROWS - 5 - 6, cols);
    terminal.send("n".repeat(65)).unwrap();
    shows(&terminal, "the message on its own row", |screen| {
        opens(screen, 23, "beside")
            && beside(screen, 29).starts_with("  Names are at most 64 characters")
    });
    sized(&package, "beside", ROWS - 5 - 7, cols);
    terminal.send("\x7f").unwrap();
    shows(&terminal, "the message gone", |screen| {
        opens(screen, 24, "beside") && !screen.contains("Names are at most")
    });
    sized(&package, "beside", ROWS - 5 - 6, cols);
    // Ctrl+O, then on to the note: the drawers stay. Leaving the name
    // saves it, so the heading ends up naming the session by it.
    terminal.send("\x0f\t\r").unwrap();
    let words: Vec<String> = (10..80).map(|word| format!("word{word}")).collect();
    terminal.send(words.join(" ")).unwrap();
    let saved = format!("{} • beside", "n".repeat(63));
    shows(&terminal, "the end of the note", |screen| {
        opens(screen, 24, &saved)
            && !screen.contains("word10 ")
            && beside(screen, 29).contains("word79 ")
            && !screen.lines().next().unwrap_or_default().trim().is_empty()
    });
    terminal.send("\x1b[5~\x1b[5~").unwrap();
    shows(&terminal, "the start of the note", |screen| {
        beside(screen, 26).contains("[ word10 word11 ") && !screen.contains("word79")
    });
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "the editor closed", |screen| {
        !screen.contains("Annotations")
    });
    sized(&package, "beside", ROWS - 5, cols);
    let rows = [6, 7, 6, 0].map(|editor| format!("{} {cols}", ROWS - 5 - editor));
    assert_eq!(sizes(&package, "beside")[before..], rows, "once a change");
    assert!(got(&package, "beside").is_empty(), "nothing reached it");
    exited(terminal);
    finished(&package);
}

/// CHR-12 (Monitor, #911, #1493): with a one-second slide, on a host that
/// answers the colour queries, Ctrl+R opens the editor with no slide of
/// its own and the name typed after it goes to its name field; Escape saves
/// the name and closes it. The session is resized once for each, and gets
/// none of the keys.
#[test]
fn chr_12_the_editor_opens_and_closes_without_a_slide() {
    let package = Package::new();
    configure(&package);
    let path = package.isolation.climon2_home().join("config.toml");
    let config = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        format!("{config}[tui.animation_ms]\ndrawer_slide = 1000\n"),
    )
    .unwrap();
    session(&package, "editee");
    let mut command = package.command("c2");
    command.arg("monitor");
    let options = climon2_test_term::Options {
        colours: &[(256, [200, 200, 200]), (257, [0, 0, 0])],
        ..climon2_test_term::Options::default()
    };
    let mut terminal = Terminal::spawn_with(command, ROWS, COLS, options).unwrap();
    started(&terminal, "editee");
    sized(&package, "editee", ROWS - 5, COLS - 4);
    let before = sizes(&package, "editee").len();
    terminal.send("\x12api").unwrap();
    shows(&terminal, "the editor open on the name typed", |screen| {
        editing(screen, "editee") && named(screen, "api")
    });
    sized(&package, "editee", ROWS - 5 - 6, COLS - 4);
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "the editor closed", |screen| {
        labelled(screen, "api • editee") && !screen.contains("Colour")
    });
    sized(&package, "editee", ROWS - 5, COLS - 4);
    assert_eq!(sizes(&package, "editee").len(), before + 2, "once a change");
    assert!(got(&package, "editee").is_empty(), "nothing reached it");
    exited(terminal);
    finished(&package);
}
