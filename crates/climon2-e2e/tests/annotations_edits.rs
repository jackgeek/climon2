//! What the annotations editor does to the field being edited (#1496;
//! docs/for-humans/behaviour/monitor/annotations.md) through the packaged
//! product, against real daemons: Revert field and its cue, the colour
//! preview, the limits, another monitor's change, the wheel over the note,
//! and saves the daemon refuses or is slow to answer (#2068). [`Saves`]
//! stands before the daemon and tells what each monitor sends it. Nothing
//! here needs a test hook, so every test also runs against a release
//! archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{AnsiColor, Color, Mouse, MouseButton, Terminal, give_up, look};
use serde_json::json;
use std::fs;
use support::{NO_TIPS, Package, remote::kept_with, saves::Saves};

const ROWS: u16 = 30;
const COLS: u16 = 120;
/// The editor's first row on the host, its heading's.
const TOP: usize = 24;
/// Escape, then a focus-in report, so the monitor need not wait for a byte
/// after it to tell it from the start of a key.
const ESCAPE: &str = "\x1b\x1b[I";
const CUE: &str = "Ctrl+R: Revert field";

/// A package whose monitors have patient deadlines, no first-run toast and
/// `config` besides.
fn configured(config: &str) -> Package {
    let package = Package::new();
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        "version = 1\nfirst_run_hint_shown = true\n",
    )
    .unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 600000"))
        .join("\n");
    let config = format!("{NO_TIPS}{config}\n[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
    package
}

/// A kept session titled `title`, started with `options` of `c2 exec` and
/// held at Running, that appends every byte it receives to `$HOME/got`,
/// until `$HOME/finish` exists; and what stands before its daemon.
fn session(package: &Package, title: &str, options: &[&str]) -> Saves {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;{title}\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/got\" & \
         until [ -e \"$HOME/finish\" ]; do sleep 0.05; done"
    );
    Saves::of(package, &kept_with(package, options, &script))
}

/// `c2 monitor` showing `label` on the band, controlling.
fn monitor(package: &Package, label: &str) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    let terminal = Terminal::spawn(command, ROWS, COLS).unwrap();
    shows(&terminal, "the session controlled", |screen| {
        labelled(screen, label) && row(screen, 0).contains("Controlling")
    });
    terminal
}

/// Waits until the screen satisfies `shown`. Each screen seen on the way is
/// told, for a failure to show.
fn shows(terminal: &Terminal, what: &str, shown: impl Fn(&str) -> bool) {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{what}:\n{screen}");
            last.clone_from(&screen);
        }
        shown(&screen).then_some(())
    });
}

/// Row `row` of `screen`.
fn row(screen: &str, row: usize) -> &str {
    screen.lines().nth(row).unwrap_or_default()
}

/// Whether the band's label is `label`.
fn labelled(screen: &str, label: &str) -> bool {
    look::header(screen).starts_with(&format!("{label} "))
}

/// Whether the heading is `label` and at its right `cue`, which may be
/// empty, on its row without a message.
fn heading(screen: &str, label: &str, cue: &str) -> bool {
    let start = format!("  Annotations  {label}");
    let shown = row(screen, TOP).trim_end();
    // The cue ends over the note's closing bracket, a cell before the last.
    let end = shown.chars().count() == usize::from(COLS) - 1;
    match cue {
        "" => shown == start,
        cue => {
            end && shown.starts_with(&format!("{start}  ")) && shown.ends_with(&format!("  {cue}"))
        }
    }
}

/// Whether the name field holds `name`.
fn named(screen: &str, name: &str) -> bool {
    row(screen, TOP + 2).starts_with(&format!("  [ {name:<20} ]  ["))
}

/// The text of row `at` of the note field, from 0.
fn noted(screen: &str, at: usize) -> String {
    let shown: String = row(screen, TOP + 2 + at).chars().skip(30).collect();
    let end = shown.rfind(" ]").unwrap_or_default();
    shown[..end].trim_end().to_owned()
}

/// Whether the picker names its choice `colour`.
fn chosen(screen: &str, colour: &str) -> bool {
    let caption: String = row(screen, TOP + 3).chars().take(26).collect();
    caption == format!("  Colour{colour:>18}")
}

/// Whether the editor is closed.
fn closed(screen: &str) -> bool {
    !screen.contains("Annotations")
}

/// The caption of `field` is bold, as only the focused one's is.
fn focused(terminal: &Terminal, field: &str) -> bool {
    [("Name", 1, 2), ("Colour", 3, 2), ("Note", 1, 28)]
        .iter()
        .all(|(name, row, column)| {
            let cell = &terminal.cells(TOP + row)[*column];
            cell.text == name[..1] && cell.rendition.bold == (*name == field)
        })
}

/// A left click on the cell at 0-based `row` and `column`.
fn click(terminal: &mut Terminal, (row, column): (usize, usize)) {
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), row, column).unwrap();
    terminal.mouse(Mouse::Release(left), row, column).unwrap();
}

/// `text` as a host pastes it.
fn pasted(text: &str) -> String {
    format!("\x1b[200~{text}\x1b[201~")
}

/// Exits the monitor with prefix+x.
fn exited(mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Ends the session and checks the package is left clean.
fn finished(package: &Package, saves: Saves) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    give_up::wait_for("the session to end", || {
        let entries = fs::read_dir(&sessions).ok()?;
        let live = entries
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "pty"));
        (!live).then_some(())
    });
    drop(saves);
    package.assert_clean();
}

/// ANN-02 and ANN-04 (Monitor, #1496): the Revert cue is at the heading's
/// right only while the focused field differs from its value when focused.
/// Ctrl+R and a click on the cue each restore that value: the name and the
/// note with nothing sent, the colour with one save. With key hints off the
/// cue names no key.
#[test]
fn ann_04_revert_by_key_and_by_a_click_on_the_cue() {
    for (config, cue) in [("", CUE), ("tui.show_key_hints = false\n", "Revert field")] {
        let package = configured(config);
        let options = ["--name", "api", "--color", "cyan", "--note", "kept"];
        let saves = session(&package, "paint", &options);
        let mut terminal = monitor(&package, "api • paint");
        let label = "api • paint";
        terminal.send("\x12").unwrap();
        // The cue's middle cell.
        let on_cue = (TOP, usize::from(COLS) - 8);
        for field in ["Name", "Colour", "Note"] {
            shows(&terminal, "the field focused, no cue", |screen| {
                heading(screen, label, "") && focused(&terminal, field)
            });
            for by_key in [true, false] {
                let typed = if field == "Colour" { "\x1b[C" } else { "!" };
                terminal.send(typed).unwrap();
                shows(&terminal, "the cue", |screen| {
                    let changed = match field {
                        "Name" => named(screen, "api!"),
                        "Colour" => chosen(screen, "white"),
                        _ => noted(screen, 0).contains('!'),
                    };
                    changed && heading(screen, label, cue)
                });
                if by_key {
                    terminal.send("\x12").unwrap();
                } else {
                    click(&mut terminal, on_cue);
                }
                shows(&terminal, "reverted", |screen| {
                    heading(screen, label, "")
                        && named(screen, "api")
                        && chosen(screen, "cyan")
                        && noted(screen, 0) == "kept"
                        && focused(&terminal, field)
                });
            }
            if field != "Note" {
                terminal.send("\r").unwrap();
            }
        }
        terminal.send(ESCAPE).unwrap();
        shows(&terminal, "closed", closed);
        // A colour chosen while another is unanswered waits, and one that
        // is stored by then is not sent: every save is of a colour, and
        // the last put cyan back.
        let sets = saves.sets();
        assert!(
            sets.iter().all(|set| set.get("color").is_some()),
            "{sets:?}"
        );
        assert_eq!(sets.first(), Some(&json!({"color": "white"})), "{sets:?}");
        assert_eq!(sets.last(), Some(&json!({"color": "cyan"})), "{sets:?}");
        terminal.send("\x12").unwrap();
        shows(&terminal, "stored as before", |screen| {
            heading(screen, label, "") && chosen(screen, "cyan") && noted(screen, 0) == "kept"
        });
        terminal.send(ESCAPE).unwrap();
        exited(terminal);
        finished(&package, saves);
    }
}

/// ANN-03 (Monitor, Fault, #1496, #2068): while a save is unanswered the
/// colour being picked shows at once on the session's frame, the selected
/// row's frame and name, the band's label and the editor's heading, and no
/// other is sent; once it is answered only the latest choice is. The
/// preview ends when the picker loses the keys. A refused save puts the
/// picker and all of those back on the stored colour, says so without
/// naming the colour, and one Escape closes the editor.
#[test]
fn ann_03_the_colour_picked_previews_and_a_failed_save_takes_it_back() {
    let package = configured("");
    let options = ["--name", "api", "--color", "green"];
    let saves = session(&package, "paint", &options);
    let mut terminal = monitor(&package, "api • paint");
    terminal.send(format!("\x13{ESCAPE}\x15")).unwrap();
    // The session frame's side and top beside the 30-column drawer, the
    // drawer row's frame and name, the band's label and the heading's.
    let painted = |terminal: &Terminal, top: usize, colour: AnsiColor, picked: &str| {
        shows(terminal, picked, |screen| {
            let cells = [
                (1, 30, "▄"),
                (2, 30, "█"),
                (2, 0, "█"),
                (2, 2, "a"),
                (0, 31, "a"),
                (top, 45, "a"),
            ];
            let caption: String = row(screen, top + 3).chars().skip(30).take(26).collect();
            caption == format!("  Colour{picked:>18}")
                && cells.iter().all(|(row, column, text)| {
                    let cell = &terminal.cells(*row)[*column];
                    cell.text == *text && cell.foreground == Color::Ansi(colour)
                })
        });
    };
    painted(&terminal, TOP, AnsiColor::Green, "green");
    saves.hold();
    terminal.send("\x1b[C").unwrap();
    painted(&terminal, TOP, AnsiColor::Yellow, "yellow");
    saves.sent(1);
    terminal.send("\x1b[C\x1b[C\x1b[C").unwrap();
    painted(&terminal, TOP, AnsiColor::Cyan, "cyan");
    // The note takes the keys: the stored colour shows, and the picker
    // still has the choice that waits.
    terminal.send("\r").unwrap();
    shows(&terminal, "the stored colour", |_| {
        [(2, 30), (2, 0), (0, 31), (TOP, 45)]
            .iter()
            .all(|(row, column)| {
                terminal.cells(*row)[*column].foreground == Color::Ansi(AnsiColor::Green)
            })
    });
    terminal.send("\x1b[Z").unwrap();
    painted(&terminal, TOP, AnsiColor::Cyan, "cyan");
    let yellow = json!({"color": "yellow"});
    assert_eq!(saves.sets(), std::slice::from_ref(&yellow), "one at a time");
    saves.release();
    saves.sent(2);
    let cyan = json!({"color": "cyan"});
    assert_eq!(saves.sets(), [yellow.clone(), cyan.clone()], "the latest");
    painted(&terminal, TOP, AnsiColor::Cyan, "cyan");

    saves.refuse("color", "session_terminating");
    terminal.send("\x1b[D").unwrap();
    let failed = |screen: &str| {
        let message: String = row(screen, 29).chars().skip(30).collect();
        message.starts_with("  Colour not saved: ") && !message.contains("magenta")
    };
    shows(&terminal, "why it is not saved", failed);
    painted(&terminal, TOP - 1, AnsiColor::Cyan, "cyan");
    let magenta = json!({"color": "magenta"});
    assert_eq!(saves.sets(), [yellow, cyan, magenta]);
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "closed by one Escape", closed);
    assert_eq!(saves.sets().len(), 3, "nothing more was sent");
    exited(terminal);
    finished(&package, saves);
}

/// ANN-05 (Monitor, #1496): a key past the name's 64 characters or the
/// note's 4,096 bytes is ignored, and a paste is cleaned for its field and
/// then cut to the longest start that fits, on whole characters, both with
/// no message; the daemon is sent exactly that.
#[test]
fn ann_05_past_a_limit_text_is_cut_with_no_message() {
    let package = configured("");
    let saves = session(&package, "long", &[]);
    let mut terminal = monitor(&package, "long");
    let quiet =
        |screen: &str| row(screen, TOP).starts_with("  Annotations") && !screen.contains("at most");
    terminal.send("\x12").unwrap();
    terminal.send(" ".repeat(2) + &"n".repeat(54)).unwrap();
    // Cleaned, `a b cd` and two spaces more take 8 characters of which the
    // last is wide; the rest does not fit, though `z` alone would.
    terminal.send(pasted("a\r\nb\tc\x07d\r界界z")).unwrap();
    terminal.send("yy").unwrap();
    shows(&terminal, "the end of the name", |screen| {
        quiet(screen) && row(screen, TOP + 2).contains("nna b cd 界 ")
    });
    terminal.send("\t").unwrap();
    saves.sent(1);
    let name = format!("  {}a b cd 界", "n".repeat(54));
    assert_eq!(name.chars().count(), 64);
    assert_eq!(saves.sets()[0], json!({ "name": name }));

    terminal.send("\r").unwrap();
    // The last character that fits ends at byte 4,095, and the next takes
    // three; a letter typed then takes the byte left.
    let line = "é".repeat(20) + "\r\n";
    let filled = line.repeat(99) + "a\tb\r" + &"m".repeat(32);
    let clean = filled.replace("\r\n", "\n").replace('\r', "\n");
    assert_eq!(clean.len(), 41 * 99 + 36);
    terminal.send(pasted(&(filled + "\x07界界z"))).unwrap();
    shows(&terminal, "the note's end", |screen| {
        quiet(screen) && noted(screen, 3).ends_with("m")
    });
    terminal.send("zé").unwrap();
    shows(&terminal, "the note full", |screen| {
        quiet(screen) && noted(screen, 3).ends_with("mz")
    });
    terminal.send("\ry").unwrap();
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "closed", closed);
    let note = clean + "z";
    assert_eq!(saves.sets().last(), Some(&json!({ "note": note })));
    assert_eq!(saves.sets().len(), 2);
    exited(terminal);
    finished(&package, saves);
}

/// ANN-06 (Monitor, Fault, #2068): a save of the name or the note that the
/// daemon refuses, as a value it rejects or because the session is being
/// terminated, keeps the draft, the focus and the keys, with an error that
/// names the field and not its value. The first Escape warns, and the
/// second discards the draft and closes the editor, nothing stored. A
/// draft the daemon takes later is saved.
#[test]
fn ann_06_a_refused_save_keeps_the_draft_until_a_second_escape() {
    let package = configured("");
    let saves = session(&package, "refused", &[]);
    let mut terminal = monitor(&package, "refused");
    // Whether `field` holds `text` and has the keys, the message row under
    // it starting with `message` and not telling the text.
    let drafted = |terminal: &Terminal, field: &str, text: &str, message: &str| {
        let column = [2, 28][usize::from(field == "Note")];
        shows(terminal, message, |screen| {
            // The editor is a row higher while it has a message.
            let caption = &terminal.cells(TOP)[column];
            let shown: String = row(screen, TOP + 1).chars().skip(column).collect();
            let said = row(screen, 29);
            shown.starts_with(&format!("[ {text} "))
                && caption.text == field[..1]
                && caption.rendition.bold
                && said.starts_with(message)
                && !said.contains(text)
        });
    };
    let warning = "  Not saved. Esc again discards it";
    let mut sent = 0;
    for (key, field, member) in [("\x12", "Name", "name"), ("\x1dn", "Note", "note")] {
        let error = format!("  {field} not saved: ");
        for code in ["invalid_argument", "session_terminating"] {
            saves.refuse(member, code);
            terminal.send(key).unwrap();
            terminal.send("draft\t").unwrap();
            drafted(&terminal, field, "draft", &error);
            // The keys still edit the field.
            terminal.send("s\t").unwrap();
            drafted(&terminal, field, "drafts", &error);
            terminal.send(ESCAPE).unwrap();
            drafted(&terminal, field, "drafts", warning);
            terminal.send(ESCAPE).unwrap();
            shows(&terminal, "closed, unnamed", |screen| {
                closed(screen) && labelled(screen, "refused")
            });
            sent += 2;
            let sets = saves.sets();
            assert_eq!(sets.len(), sent, "the draft discarded is not sent");
            assert_eq!(sets[sent - 1], json!({ member: "drafts" }));
        }
        terminal.send(key).unwrap();
        shows(&terminal, "nothing stored", |screen| {
            heading(screen, "refused", "") && named(screen, "") && noted(screen, 0).is_empty()
        });
        terminal.send("later\t").unwrap();
        drafted(&terminal, field, "later", &error);
        saves.accept();
        terminal.send(ESCAPE).unwrap();
        drafted(&terminal, field, "later", warning);
        terminal.send("\t").unwrap();
        shows(&terminal, "stored, the next field focused", |screen| {
            row(screen, TOP).starts_with("  Annotations")
                && screen.contains("[ later ")
                && !focused(&terminal, field)
        });
        sent += 2;
        assert_eq!(saves.sets()[sent - 1..], [json!({ member: "later" })]);
        // Unset again, for the other field.
        terminal.send(ESCAPE).unwrap();
        shows(&terminal, "closed", closed);
        terminal.send(key).unwrap();
        terminal.send("\x1b[F\x7f\x7f\x7f\x7f\x7f").unwrap();
        shows(&terminal, "erased", |screen| {
            heading(
                screen,
                ["later • refused", "refused"][usize::from(field == "Note")],
                CUE,
            )
        });
        terminal.send(ESCAPE).unwrap();
        shows(&terminal, "closed, unnamed", |screen| {
            closed(screen) && labelled(screen, "refused")
        });
        sent += 1;
        saves.sent(sent);
        assert_eq!(saves.sets()[sent - 1..], [json!({ member: null })]);
    }
    exited(terminal);
    finished(&package, saves);
}

/// ANN-04 (Monitor, #1496): a notch of the wheel over the note scrolls it a
/// row, to its last and first rows and no further, while the name has the
/// keys, while the session has them, and while the note has them, when the
/// cursor stays where it is and does not show out of view; the next key
/// edits at it, back in view. Over the rest of the editor the wheel does
/// nothing. It moves no keys and reaches no program.
#[test]
fn ann_04_the_wheel_over_the_note_scrolls_it() {
    let package = configured("");
    let lines = "one\ntwo\nthree\nfour\nfive\nsix\nseven";
    let saves = session(&package, "wheeled", &["--note", lines]);
    let mut terminal = monitor(&package, "wheeled");
    let words: Vec<&str> = lines.lines().collect();
    // Whether the note's four rows are those from `top`.
    let from = |terminal: &Terminal, top: usize| {
        shows(terminal, words[top], |screen| {
            (0..4).all(|at| noted(screen, at) == words[top + at])
        });
    };
    let note = (TOP + 3, 60);
    let wheel = |terminal: &mut Terminal, notches: &[Mouse], (row, column): (usize, usize)| {
        for notch in notches {
            terminal.mouse(*notch, row, column).unwrap();
        }
    };
    let (up, down) = (Mouse::WheelUp, Mouse::WheelDown);
    terminal.send("\x12").unwrap();
    from(&terminal, 0);
    wheel(&mut terminal, &[down], note);
    from(&terminal, 1);
    wheel(&mut terminal, &[down; 9], note);
    from(&terminal, 3);
    // Over the heading, the name, the picker and the scroll bar: a notch
    // up over the note after them scrolls it by its own row alone.
    let bar = usize::from(COLS) - 1;
    for elsewhere in [(TOP, 20), (TOP + 2, 10), (TOP + 4, 10), (TOP + 3, bar)] {
        wheel(&mut terminal, &[up, up], elsewhere);
    }
    wheel(&mut terminal, &[up], note);
    from(&terminal, 2);
    terminal.send("x").unwrap();
    shows(&terminal, "the name still has the keys", |screen| {
        named(screen, "x") && focused(&terminal, "Name")
    });
    terminal.send("\x12").unwrap();
    click(&mut terminal, (10, 10));
    shows(&terminal, "the session has the keys", |_| {
        !terminal.cells(TOP + 1)[2].rendition.bold
    });
    from(&terminal, 0);
    wheel(&mut terminal, &[down, down], note);
    from(&terminal, 2);
    terminal.send(".").unwrap();
    give_up::wait_for("the key in the session", || {
        let got = fs::read(package.isolation.home().join("got")).ok()?;
        (got == b".").then_some(())
    });

    terminal.send("\x1dn").unwrap();
    shows(&terminal, "the note has the keys", |_| {
        focused(&terminal, "Note") && terminal.cursor().visible
    });
    terminal.send("\x1b[5~\x1b[5~\x1b[H").unwrap();
    let cursor = |terminal: &Terminal| {
        let cursor = terminal.cursor();
        cursor.visible.then_some((cursor.row, cursor.column))
    };
    from(&terminal, 0);
    shows(&terminal, "the cursor at the start", |_| {
        cursor(&terminal) == Some((TOP + 2, 30))
    });
    wheel(&mut terminal, &[down], note);
    from(&terminal, 1);
    shows(&terminal, "no cursor", |_| cursor(&terminal).is_none());
    terminal.send("\x1b[C").unwrap();
    from(&terminal, 0);
    shows(&terminal, "the cursor a character on", |_| {
        cursor(&terminal) == Some((TOP + 2, 31))
    });
    terminal.send(ESCAPE).unwrap();
    shows(&terminal, "closed", closed);
    assert!(saves.sets().is_empty(), "nothing was changed");
    let got = fs::read(package.isolation.home().join("got")).unwrap();
    assert_eq!(got, b".", "no report reached the program");
    exited(terminal);
    finished(&package, saves);
}

/// ANN-07 (Monitor, #1496): another monitor's change to the name or the
/// note being edited replaces the draft at once, with no message and no
/// cue, the cursor where it was or at the end of a shorter value; leaving
/// the field then sends nothing. Changed again, Revert restores the new
/// value, and a field left is saved. The fields not being edited show their
/// new values in place.
#[test]
fn ann_07_a_change_elsewhere_replaces_the_draft() {
    let package = configured("");
    let options = ["--name", "first", "--note", "first"];
    let saves = session(&package, "shared", &options);
    let mut other = monitor(&package, "first • shared");
    let mut terminal = monitor(&package, "first • shared");
    // The other monitor gives `field` the value `text`, and closes its
    // editor once that is stored.
    let stores = |other: &mut Terminal, field: &str, text: &str| {
        let key = ["\x12", "\x1dn"][usize::from(field == "Note")];
        other.send(key).unwrap();
        shows(other, "the other's editor", |_| focused(other, field));
        other.send("\x1b[F").unwrap();
        other.send("\x7f".repeat(12)).unwrap();
        other.send(text).unwrap();
        other.send(ESCAPE).unwrap();
        shows(other, "the other's saved", closed);
    };
    let mut sent = 0;
    for (key, field, member) in [("\x12", "Name", "name"), ("\x1dn", "Note", "note")] {
        let holds = |terminal: &Terminal, text: &str, cue: bool| {
            shows(terminal, text, |screen| {
                let heading = row(screen, TOP);
                let shown = match field {
                    "Name" => named(screen, text),
                    _ => noted(screen, 0) == text,
                };
                shown
                    && focused(terminal, field)
                    && heading.starts_with("  Annotations")
                    && heading.contains("Revert field") == cue
            });
        };
        terminal.send(key).unwrap();
        terminal.send("\x1b[F!\x1b[D\x1b[D\x1b[D").unwrap();
        holds(&terminal, "first!", true);
        stores(&mut other, field, "second");
        holds(&terminal, "second", false);
        // Inside the new value the cursor kept its place, after `fir`.
        terminal.send("|").unwrap();
        holds(&terminal, "sec|ond", true);
        terminal.send("\x12").unwrap();
        holds(&terminal, "second", false);
        terminal.send("\x1b[Fs").unwrap();
        holds(&terminal, "seconds", true);
        stores(&mut other, field, "me");
        holds(&terminal, "me", false);
        sent += 2;
        // At the end of the shorter value; left, the field sends nothing.
        terminal.send("|\x7f\t").unwrap();
        shows(&terminal, "the next field", |_| !focused(&terminal, field));
        terminal.send("\x1b[Z").unwrap();
        holds(&terminal, "me", false);
        assert_eq!(saves.sets().len(), sent, "{:?}", saves.sets());
        // A field not being edited, in place, the draft kept.
        terminal.send("\x1b[F+").unwrap();
        holds(&terminal, "me+", true);
        other.send(format!("\x15\x1b[C{ESCAPE}")).unwrap();
        let colour = ["black", "red"][usize::from(field == "Note")];
        shows(&terminal, colour, |screen| chosen(screen, colour));
        holds(&terminal, "me+", true);
        terminal.send(ESCAPE).unwrap();
        shows(&terminal, "closed", closed);
        sent += 2;
        assert_eq!(saves.sets()[sent - 1..], [json!({ member: "me+" })]);
    }
    exited(terminal);
    exited(other);
    finished(&package, saves);
}
