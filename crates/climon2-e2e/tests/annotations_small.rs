//! The annotations editor where the session is short of room (#1494;
//! docs/for-humans/behaviour/monitor/annotations.md, "Layout" and "Where
//! rows run short") through the packaged product, against real daemons: one
//! row a field on small hosts, the host's whole width under a drawer that
//! leaves it too few cells, the drawer tint or a `─` edge with no session
//! frame, and a host that shrinks under it. Nothing here needs a test hook,
//! so every test also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{AnsiColor, Color, Options, Terminal, give_up};
use std::{fs, process::Stdio};
use support::{NO_TIPS, Package, saves::Saves, scripted_to, sized, sizes};

/// Escape, then a focus-in report, so the monitor need not wait for a byte
/// after it to tell it from the start of a key.
const ESCAPE: &str = "\x1b\x1b[I";
/// What the message row starts with once a colour was not saved.
const FAILED: &str = "  Colour not saved: ";
const EDITOR: u16 = 4;

/// A package whose monitor starts with `preferences` saved and `config`
/// after its patient deadlines.
fn configured(preferences: &str, config: &str) -> Package {
    let package = Package::new();
    prefer(&package, preferences);
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    fs::write(
        package.isolation.climon2_home().join("config.toml"),
        format!("{NO_TIPS}[monitor.limits.deadlines]\n{deadlines}\n{config}"),
    )
    .unwrap();
    package
}

/// The next monitor starts with `preferences` and no first-run toast.
fn prefer(package: &Package, preferences: &str) {
    let saved = format!("version = 1\nfirst_run_hint_shown = true\n{preferences}");
    let home = package.isolation.climon2_home();
    fs::write(home.join("monitor-preferences.toml"), saved).unwrap();
}

/// A kept session titled `title`, started with `options` of `c2 exec`, held
/// at Running, that writes its sizes to `$HOME/<title>.sizes` until
/// `$HOME/finish` exists. Gives its ID.
fn session(package: &Package, title: &str, options: &[&str]) -> String {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; p=; \
         until [ -e \"$HOME/finish\" ]; do \
         s=$(stty size </dev/tty); if [ \"$s\" != \"$p\" ]; then \
         echo \"$s\" >> \"$HOME/{title}.sizes\"; p=$s; fi; sleep 0.05; done"
    );
    let command = ["--detached", "/bin/bash", "-c", &script];
    let args = [&["exec"], options, &command].concat();
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// `c2 monitor` on a host `rows` by `cols` that answers the colour queries
/// with `colours`, `env` added to its environment.
fn monitor(
    package: &Package,
    (rows, cols): (u16, u16),
    colours: &'static [(usize, [u8; 3])],
    env: &[(&str, &str)],
) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    for (name, value) in env {
        command.env(name, value);
    }
    let options = Options {
        colours,
        ..Options::default()
    };
    Terminal::spawn_with(command, rows, cols, options).unwrap()
}

/// Waits until the screen satisfies `shown`. Each screen seen on the way
/// is told, for a failure to show.
fn shows(terminal: &Terminal, what: &str, shown: impl Fn(&[&str]) -> bool) {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{what}:\n{screen}");
            last.clone_from(&screen);
        }
        shown(&screen.lines().collect::<Vec<_>>()).then_some(())
    });
}

/// Row `row` of `screen` from column `column`.
fn from(screen: &[&str], row: usize, column: usize) -> String {
    let row = screen.get(row).copied().unwrap_or_default();
    row.chars().skip(column).collect()
}

/// Whether the compact editor's fields show from row `top` and column
/// `left` of `screen`, with the note's row while `noted`.
fn compact(screen: &[&str], (top, left): (usize, usize), noted: bool) -> bool {
    let row = |row: usize| from(screen, top + row, left);
    row(0).starts_with("  Name   [ ")
        && row(1).starts_with("  Colour ∅ █ █ █ █ █ █[█]█")
        && row(2).starts_with("           █ █ █ █ █ █ █ █")
        && row(3).starts_with("  Note   [ ") == noted
        && !screen.iter().any(|row| row.contains("Annotations"))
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

/// ANN-02 (Monitor, #1494): beside the drawer, which these narrow
/// hosts show collapsed, the full form needs 60
/// cells; with 59 each field has a row of its own beside its label, the
/// colour's name after the name; with 39 the editor takes the host's whole
/// width and the drawer ends above it, with the session's frame. A message
/// takes a row more, the next key gives it back, the note's one row
/// scrolls to its cursor, Ctrl+R reverts with no cue shown, and closing gives the drawer and
/// the session their rows back. Each change resizes the session once.
#[test]
fn ann_02_a_narrow_host_shows_a_row_a_field_then_the_whole_width() {
    let package = configured("sessions_drawer = \"small\"\n", "");
    let note = "first words of a note that one row of its field cannot show whole";
    let options = ["--name", "api", "--color", "cyan", "--note", note];
    let saves = Saves::of(&package, &session(&package, "narrow", &options));
    saves.refuse("color", "invalid_argument");
    let mut terminal = monitor(&package, (30, 65), &[], &[]);
    sized(&package, "narrow", 25, 65 - 5 - 4);
    terminal.send("\x12").unwrap();
    shows(&terminal, "the full form in 60 cells", |screen| {
        from(screen, 24, 5).starts_with("  Annotations  api • narrow")
    });
    sized(&package, "narrow", 25 - 6, 65 - 5 - 4);
    terminal.resize(30, 64).unwrap();
    shows(&terminal, "a row a field in 59 cells", |screen| {
        compact(screen, (26, 5), true)
            && from(screen, 26, 5).starts_with("  Name   [ api                ]  cyan")
            && from(screen, 25, 5).starts_with("▀▀▀▀")
            && !from(screen, 29, 0).starts_with("  Note")
    });
    sized(&package, "narrow", 25 - EDITOR, 64 - 5 - 4);
    terminal.resize(30, 44).unwrap();
    let whole = |screen: &[&str]| {
        compact(screen, (26, 0), true)
            && from(screen, 26, 0).starts_with("  Name   [ api                ]  cyan")
            && from(screen, 25, 5) == "▀".repeat(39)
            // The note's scroll bar is after its bracket: the thumb fills
            // the one row's track, as the note is longer than the row.
            && from(screen, 29, 0).trim_end().ends_with("]█")
    };
    shows(&terminal, "the whole width in 39 cells", whole);
    let cols = 44 - 5 - 4;
    sized(&package, "narrow", 25 - EDITOR, cols);
    let before = sizes(&package, "narrow").len();
    terminal.send("x").unwrap();
    shows(&terminal, "the name changed, no cue", |screen| {
        compact(screen, (26, 0), true)
            && from(screen, 26, 0).starts_with("  Name   [ apix ")
            && !screen.iter().any(|row| row.contains("Revert field"))
    });
    terminal.send("\x12").unwrap();
    shows(&terminal, "the name reverted", whole);
    terminal.send("\t\x1b[C").unwrap();
    shows(&terminal, "the message on its own row", |screen| {
        compact(screen, (25, 0), true)
            && from(screen, 24, 5) == "▀".repeat(39)
            && from(screen, 29, 0).starts_with(FAILED)
    });
    sized(&package, "narrow", 25 - EDITOR - 1, cols);
    terminal.send("\x12").unwrap();
    shows(&terminal, "the message gone", whole);
    sized(&package, "narrow", 25 - EDITOR, cols);
    terminal.send("\t").unwrap();
    shows(&terminal, "the note's row", |screen| {
        whole(screen) && from(screen, 29, 0).starts_with("  Note   [ ")
    });
    terminal.send("\x1b[B\x1b[B\x1b[B\x1b[F").unwrap();
    shows(&terminal, "the note's end", |screen| {
        from(screen, 29, 0).contains("whole") && !from(screen, 29, 0).contains("first")
    });
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "the editor closed", |screen| {
        from(screen, 29, 5) == "▀".repeat(39) && !screen.iter().any(|row| row.contains("Colour"))
    });
    sized(&package, "narrow", 25, cols);
    let rows = [25 - EDITOR - 1, 25 - EDITOR, 25].map(|rows| format!("{rows} {cols}"));
    assert_eq!(sizes(&package, "narrow")[before..], rows, "once a change");
    exited(terminal);
    drop(saves);
    finished(&package);
}

/// ANN-02 (Monitor, #1494): on hosts of 15 rows down to 5, with chrome on
/// and off and no tint, every field shows, a message is on the last row and
/// goes at the next key, and the session has the rows left. The session
/// frame shows from 10 rows, 11 with a message; without it a bright black
/// `─` edge has a row where the session keeps one too. At 5 rows the
/// message takes the note's row.
#[test]
fn ann_02_a_short_host_shows_every_field() {
    let package = configured("", "");
    let options = ["--name", "api", "--color", "cyan"];
    let saves = Saves::of(&package, &session(&package, "short", &options));
    saves.refuse("color", "invalid_argument");
    for chrome in [true, false] {
        prefer(&package, &format!("chrome = {chrome}\n"));
        let mut terminal = monitor(&package, (15, 100), &[], &[]);
        sized(
            &package,
            "short",
            if chrome { 10 } else { 14 },
            if chrome { 96 } else { 100 },
        );
        terminal.send("\x15").unwrap();
        // The rows of the host, then without and with a message the rows
        // of the session above the editor with chrome on and off.
        for (rows, framed, bare) in [
            (15, [6, 5], [9, 8]),
            (11, [2, 1], [5, 4]),
            (10, [1, 3], [4, 3]),
            (9, [3, 2], [3, 2]),
            (8, [2, 1], [2, 1]),
            (7, [1, 1], [1, 1]),
            (6, [1, 1], [1, 1]),
            (5, [1, 1], [1, 1]),
        ] {
            terminal.resize(rows, 100).unwrap();
            for (message, session) in [bare, framed][usize::from(chrome)].into_iter().enumerate() {
                let taken = (EDITOR + message as u16).min(rows - 1);
                let top = usize::from(rows - taken);
                let framed = chrome && rows >= 10 + message as u16;
                let above = match (framed, rows > taken + 2) {
                    (true, _) => "▀".repeat(100),
                    (false, true) => "─".repeat(100),
                    (false, false) => String::new(),
                };
                let what = format!("{rows} rows, chrome {chrome}, message {message}");
                if message == 1 {
                    terminal.send("\x1b[C").unwrap();
                }
                // Of the same wait as the text: a host that lost a row can
                // show the last frame a row up, with all its text in place,
                // until the next one is painted over it (#2496).
                let edged = |row: usize| {
                    let edge = &terminal.cells(row)[50];
                    edge.foreground == Color::Ansi(AnsiColor::BrightBlack)
                };
                shows(&terminal, &what, |screen| {
                    let last = from(screen, usize::from(rows) - 1, 0);
                    let over = from(screen, top - 1, 0);
                    compact(screen, (top, 0), rows > 5 || message == 0)
                        && last.starts_with(["  Note   [ ", FAILED][message])
                        && if above.is_empty() {
                            !over.contains(['─', '▀'])
                        } else {
                            over == above
                        }
                        && (!above.starts_with('─') || edged(top - 1))
                });
                let cols = if framed { 96 } else { 100 };
                sized(&package, "short", session, cols);
            }
            terminal.send("\x12").unwrap();
            shows(&terminal, "the message gone", |screen| {
                !screen.iter().any(|row| row.contains("not saved"))
                    && from(screen, usize::from(rows) - 1, 0).starts_with("  Note")
            });
        }
        terminal.send(ESCAPE).unwrap();
        shows(&terminal, "the editor closed", |screen| {
            !screen.iter().any(|row| row.contains("Colour"))
        });
        exited(terminal);
    }
    drop(saves);
    finished(&package);
}

/// CHR-08 and ANN-02 (Monitor, #1494): with chrome off the editor, full or
/// of one row a field, sits on the drawers' tint: the background 8% toward
/// the foreground, or the colour set. Where neither can be made, on a host
/// that answers no colour queries or in monochrome, a `─` edge runs along
/// its top instead, on a row more. The drawer over an editor of the whole
/// width keeps its own tint or `│` edge. The note's scroll bar (#1497), in
/// the cells after its bracket, is on its own track: the background 30%
/// toward the foreground, or bright black, or none in monochrome.
#[test]
fn chr_08_without_chrome_the_editor_is_on_the_tint_or_under_an_edge() {
    const REPLIES: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [0, 0, 0])];
    let auto = Color::Rgb(16, 16, 16);
    let truecolor = &[("COLORTERM", "truecolor")][..];
    let red = "[tui.theme.drawer]\nbackground = \"red\"\n";
    let gray = Color::Ansi(AnsiColor::BrightBlack);
    let mixed = Color::Rgb(60, 60, 60);
    let plain = Color::Default;
    for (config, colours, env, tint, (line, track)) in [
        ("", REPLIES, truecolor, Some(auto), (gray, mixed)),
        (
            red,
            &[][..],
            &[][..],
            Some(Color::Ansi(AnsiColor::Red)),
            (gray, gray),
        ),
        ("", &[][..], &[][..], None, (gray, gray)),
        (red, REPLIES, &[("NO_COLOR", "1")][..], None, (plain, plain)),
    ] {
        let package = configured("chrome = false\nsessions_drawer = \"small\"\n", config);
        session(&package, "bare", &["--color", "cyan"]);
        // The full form beside the drawer's 30 columns, then the whole
        // width under the collapsed one's 5.
        let mut terminal = monitor(&package, (20, 100), colours, env);
        sized(&package, "bare", 19, 70);
        terminal.send("\x12").unwrap();
        let edge = u16::from(tint.is_none());
        for (cols, editor, left, first) in [
            (100, 6, 30, "  Annotations  bare"),
            (44, EDITOR, 0, "  Name   [ "),
        ] {
            terminal.resize(20, cols).unwrap();
            let top = usize::from(20 - editor);
            shows(&terminal, "the editor", |screen| {
                from(screen, top, left).starts_with(first)
            });
            let drawer = [5, 30][usize::from(cols == 100)];
            sized(&package, "bare", 19 - editor - edge, cols - drawer);
            let background = tint.unwrap_or(Color::Default);
            // The drawer's last column too: at start-up the drawer slides
            // in, and until it stops that column is not yet its own
            // (#2019).
            give_up::wait_for("the tint or the edge, and the drawer's", || {
                let rows: Vec<_> = (top..20).map(|row| terminal.cells(row)).collect();
                // The bar is after the note's bracket, the last of the
                // editor's bottom row.
                let bar = 1 + rows.last()?.iter().rposition(|cell| cell.text == "]")?;
                let editor = rows.iter().all(|row| {
                    (left..usize::from(cols)).all(|column| {
                        let barred = column == bar && row[bar - 1].text == "]";
                        row[column].background == [background, track][usize::from(barred)]
                    })
                });
                let over = terminal.cells(top - 1);
                let edged = over[left..]
                    .iter()
                    .all(|cell| cell.text == "─" && cell.foreground == line);
                let beside = &terminal.cells(8)[usize::from(drawer) - 1];
                let drawn =
                    beside.background == background && (beside.text == "│") == tint.is_none();
                (editor && drawn && edged == tint.is_none()).then_some(())
            });
        }
        terminal.send(ESCAPE).unwrap();
        sized(&package, "bare", 19, 44 - 5);
        exited(terminal);
        finished(&package);
    }
}

/// ANN-09 (Monitor, #1494): with chrome on and off, a host that shrinks
/// from 5 rows to 4, or to 3, closes the editor and saves the draft of the
/// name or the note; a `Host too small` toast says why, at once or, under
/// the too-small screen, once the host has grown back; and the palette hint
/// returns.
#[test]
fn ann_09_a_host_that_shrinks_saves_the_name_or_the_note() {
    let package = configured("", "");
    session(&package, "tiny", &[]);
    let mut saved = 0;
    for chrome in [true, false] {
        for rows in [4, 3] {
            for (key, field) in [("\x12", 1), ("\x1dn", 4)] {
                prefer(&package, &format!("chrome = {chrome}\n"));
                let mut terminal = monitor(&package, (5, 120), &[], &[]);
                let hinted = |screen: &[&str]| from(screen, 0, 0).contains("Commands");
                shows(&terminal, "the hint", |screen| {
                    hinted(screen) && from(screen, 0, 0).contains("Controlling")
                });
                terminal.send(key).unwrap();
                saved += 1;
                // It joins the text the monitors before it saved.
                let draft = format!("draft{saved} ");
                terminal.send(&draft).unwrap();
                shows(&terminal, "the draft", |screen| {
                    from(screen, field, 0).contains(&draft) && !hinted(screen)
                });
                terminal.resize(rows, 120).unwrap();
                if rows == 3 {
                    shows(&terminal, "the too-small screen alone", |screen| {
                        from(screen, 0, 0).starts_with("Terminal too small")
                            && !screen.iter().any(|row| row.contains("Host too small"))
                    });
                    terminal.resize(5, 120).unwrap();
                }
                shows(&terminal, "the toast", |screen| {
                    hinted(screen)
                        && screen.iter().any(|row| row.contains("Host too small"))
                        && !screen.iter().any(|row| row.contains("Colour"))
                });
                if rows == 4 {
                    // The size the 4-row host leaves it, recorded: the
                    // size of 5 rows is the one it had before the editor
                    // opened too, and a session that had recorded none
                    // since would pass for one the monitor has grown back
                    // (#2019).
                    sized(&package, "tiny", 3, 120);
                }
                terminal.resize(5, 120).unwrap();
                sized(&package, "tiny", 4, 120);
                terminal.send(key).unwrap();
                shows(&terminal, "the draft saved", |screen| {
                    from(screen, field, 0).contains(&draft)
                });
                terminal.send(ESCAPE).unwrap();
                shows(&terminal, "the editor closed", |screen| {
                    !screen.iter().any(|row| row.contains("Colour"))
                });
                exited(terminal);
            }
        }
    }
    finished(&package);
}
