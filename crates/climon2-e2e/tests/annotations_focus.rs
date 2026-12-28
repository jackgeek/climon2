//! The annotations editor holding the keys and not (#1495;
//! docs/for-humans/behaviour/monitor/annotations.md, "Focus") through the
//! packaged product, against real daemons: a click in the session or on a
//! drawer row saves the focused field and gives the keys back while the
//! editor stays open and follows the selected session; a click on the
//! editor or its command takes them again; only while it has them is it
//! modal; and the focus commands, `Tab` and `Shift+Tab` move them between
//! the session, the small drawer and the editor (#1500). Nothing here needs a test hook, so every test also runs against a
//! release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{Mouse, MouseButton, Terminal, give_up, look};
use std::{fs, process::Stdio};
use support::{NO_TIPS, Package, scripted_to, sized, sizes};

const ROWS: u16 = 30;
/// The small drawer's columns on a host of 120, and collapsed on one of 80.
const DRAWER: usize = 30;
const COLLAPSED: usize = 5;
/// Escape, then a focus-in report, so the monitor need not wait for a byte
/// after it to tell it from the start of a key.
const ESCAPE: &str = "\x1b\x1b[I";
/// How far above the host's end the name field is, in both of the editor's
/// forms.
const NAME: usize = 4;

/// The small drawer open, and patient deadlines for a loaded host.
fn configure(package: &Package) {
    let home = package.isolation.climon2_home();
    let preferences = "version = 1\nfirst_run_hint_shown = true\nsessions_drawer = \"small\"\n";
    fs::write(home.join("monitor-preferences.toml"), preferences).unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{NO_TIPS}[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled and named `title`, held at Running, that appends
/// every byte it receives to `$HOME/<title>.got` and its sizes to
/// `$HOME/<title>.sizes`, and reports each state [`say`] names. It ends once
/// `$HOME/finish` exists.
fn session(package: &Package, title: &str) {
    prepared(package, title, "");
}

/// [`session`] whose program first writes `modes`, as `printf` spells them.
fn prepared(package: &Package, title: &str, modes: &str) {
    let script = format!(
        "printf '{modes}\\033]7501;state=working\\033\\\\\\033]2;{title}\\007'; \
         stty raw -echo; cat </dev/tty >\"$HOME/{title}.got\" & p=; \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/{title}.say\" ]; then \
         s=$(cat \"$HOME/{title}.say\"); rm \"$HOME/{title}.say\"; \
         printf '\\033]7501;state=%s\\033\\\\' \"$s\"; fi; \
         s=$(stty size </dev/tty); if [ \"$s\" != \"$p\" ]; then \
         echo \"$s\" >> \"$HOME/{title}.sizes\"; p=$s; fi; sleep 0.05; done"
    );
    let name = title.to_lowercase();
    let args = [
        "exec",
        "--name",
        &name,
        "--detached",
        "/bin/bash",
        "-c",
        &script,
    ];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Has the session `title` report `state`, after any it reported before.
fn say(package: &Package, title: &str, state: &str) {
    let home = package.isolation.home();
    let whole = home.join(format!("{title}.whole"));
    fs::write(&whole, state).unwrap();
    let said = home.join(format!("{title}.say"));
    fs::rename(whole, &said).unwrap();
    give_up::wait_for(&format!("{title} to say {state}"), || {
        (!said.exists()).then_some(())
    });
}

fn monitor(package: &Package, (rows, cols): (u16, u16)) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, rows, cols).unwrap()
}

/// Waits until `title` has received exactly `bytes`.
fn got(package: &Package, title: &str, bytes: &[u8]) {
    let path = package.isolation.home().join(format!("{title}.got"));
    give_up::wait_for(&format!("{title} to receive {bytes:x?}"), || {
        let received = fs::read(&path).unwrap_or_default();
        assert!(bytes.starts_with(&received), "{title} got {received:x?}");
        (received == bytes).then_some(())
    });
}

/// Waits until `shown`; each screen seen on the way is told.
fn until(terminal: &Terminal, what: &str, shown: impl Fn(&str) -> bool) {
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

/// The drawer's columns on `screen`: small, or collapsed.
fn drawer(screen: &str) -> usize {
    look::small_drawer(screen).unwrap_or(COLLAPSED)
}

/// Row `row` of `screen` beside the drawer.
fn beside(screen: &str, row: usize) -> String {
    let line = screen.lines().nth(row).unwrap_or_default();
    line.chars().skip(drawer(screen)).collect()
}

/// The host row, from 0, of the open editor's name field.
fn name_row(screen: &str) -> usize {
    screen.lines().count() - NAME
}

/// Whether the band names the selected session by `label` and the open
/// editor's name field holds `name`.
fn edits(screen: &str, label: &str, name: &str) -> bool {
    let field = beside(screen, name_row(screen));
    let field = field.strip_prefix("  Name ").unwrap_or(&field);
    look::names(screen, label) && field.trim_start().starts_with(&format!("[ {name} "))
}

/// Whether the host's cursor shows on a row of the editor.
fn cursor_in_editor(terminal: &Terminal) -> bool {
    let cursor = terminal.cursor();
    cursor.visible && cursor.row >= name_row(&terminal.screen())
}

/// Whether the host's cursor shows in the session, over the editor.
fn cursor_in_session(terminal: &Terminal) -> bool {
    let cursor = terminal.cursor();
    cursor.visible && cursor.row < name_row(&terminal.screen())
}

/// The host row, from 0, of the row named `label` in the drawer on
/// `screen`. The collapsed drawer shows no names: of its two sessions, it is
/// the one selected if the band names it, and the other if not.
fn drawer_row(screen: &str, label: &str) -> Option<usize> {
    if look::small_drawer(screen).is_some() {
        let rows = look::small_rows(screen, DRAWER);
        return Some(rows.into_iter().find(|row| row.label == label)?.at);
    }
    let blocks = look::blocks(screen).filter(|blocks| blocks.len() == 2)?;
    let selected = look::header(screen).starts_with(&format!("{label} "));
    let block = blocks.iter().find(|block| block.selected == selected)?;
    Some(block.at)
}

/// The drawer's row `label`'s status.
fn has_status(terminal: &Terminal, label: &str, status: &str) {
    until(terminal, &format!("{label} {status}"), |screen| {
        let rows = look::small_rows(screen, DRAWER);
        rows.iter()
            .any(|row| row.label == label && row.status == status)
    });
}

/// A left click on the cell at 0-based `row` and `column`.
fn click(terminal: &mut Terminal, row: usize, column: usize) {
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), row, column).unwrap();
    terminal.mouse(Mouse::Release(left), row, column).unwrap();
}

/// A click in the middle of the session's area.
fn click_session(terminal: &mut Terminal) {
    click(terminal, 5, DRAWER + 15);
}

/// Switches to the session named `label` by a click on its row.
fn select(terminal: &mut Terminal, label: &str) {
    until(terminal, "the drawer's rows", |screen| {
        beside(screen, 0).contains("Controlling") && drawer_row(screen, label).is_some()
    });
    let row = drawer_row(&terminal.screen(), label).unwrap();
    click(terminal, row, 2);
    until(terminal, &format!("{label} selected"), |screen| {
        look::names(screen, label) && beside(screen, 0).contains("Controlling")
    });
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

/// ANN-04 and KEY-05 on a host of `rows` and `cols`, where the editor is
/// `tall` rows, the drawer `drawer` columns, and the note's field and the
/// name's caption are at `note` and `caption` beside the drawer: the name
/// typed is saved by a click in the session, which itself reaches no program;
/// the editor stays open with no cursor, and what is typed next, Escape
/// included, is the session's. A click on the note takes the keys there, and
/// one on a drawer row saves it, switches session and has the editor show that
/// session's annotations. A click between the fields takes the keys on the
/// field it last had, and Rename on the name; only then does Escape close the
/// editor. The session is resized once as the editor opens, whoever has the
/// keys.
fn clicks_move_the_keys(
    (rows, cols): (u16, u16),
    (tall, drawer): (u16, usize),
    [note, caption]: [(usize, usize); 2],
) {
    let package = Package::new();
    configure(&package);
    session(&package, "Alpha");
    session(&package, "Beta");
    let mut terminal = monitor(&package, (rows, cols));
    select(&mut terminal, "beta");
    select(&mut terminal, "alpha");
    let width = cols - drawer as u16 - 4;
    sized(&package, "Alpha", rows - 5, width);
    let before = sizes(&package, "Alpha").len();

    terminal.send("\x122").unwrap();
    until(&terminal, "the editor on the name", |screen| {
        edits(screen, "alpha • Alpha", "alpha2") && cursor_in_editor(&terminal)
    });
    click_session(&mut terminal);
    until(&terminal, "the name saved, the keys back", |screen| {
        edits(screen, "alpha2 • Alpha", "alpha2") && cursor_in_session(&terminal)
    });
    terminal.send(format!("ls{ESCAPE}")).unwrap();
    got(&package, "Alpha", b"ls\x1b");
    until(&terminal, "the editor still open", |screen| {
        edits(screen, "alpha2 • Alpha", "alpha2")
    });
    assert!(!beside(&terminal.screen(), 0).contains("Commands"));

    click(&mut terminal, note.0, drawer + note.1);
    until(&terminal, "the keys on the note", |_| {
        cursor_in_editor(&terminal)
    });
    terminal.send("noted").unwrap();
    until(&terminal, "the note typed", |screen| {
        screen.contains("[ noted")
    });
    let row = drawer_row(&terminal.screen(), "beta").unwrap();
    click(&mut terminal, row, 2);
    until(
        &terminal,
        "the editor on Beta, without the keys",
        |screen| {
            edits(screen, "beta • Beta", "beta")
                && !screen.contains("[ noted")
                && cursor_in_session(&terminal)
                && beside(screen, 0).contains("Controlling")
        },
    );
    terminal.send("b").unwrap();
    got(&package, "Beta", b"b");
    let listed = package.list();
    let alpha = listed.iter().find(|session| session["name"] == "alpha2");
    assert_eq!(alpha.unwrap()["note"], "noted", "{listed:?}");

    // On the `Name` caption, which is no field.
    click(&mut terminal, caption.0, drawer + caption.1);
    until(&terminal, "the keys on the note again", |_| {
        cursor_in_editor(&terminal)
    });
    terminal.send("two").unwrap();
    until(&terminal, "Beta's note typed", |screen| {
        screen.contains("[ two") && edits(screen, "beta • Beta", "beta")
    });
    click_session(&mut terminal);
    until(&terminal, "the keys back in Beta", |_| {
        cursor_in_session(&terminal)
    });
    terminal.send("\x12").unwrap();
    until(&terminal, "Rename takes the keys", |_| {
        cursor_in_editor(&terminal)
    });
    terminal.send(format!("3{ESCAPE}")).unwrap();
    until(&terminal, "Escape closes it", |screen| {
        look::names(screen, "beta3 • Beta") && !screen.contains("Colour")
    });
    got(&package, "Alpha", b"ls\x1b");
    got(&package, "Beta", b"b");
    let sizes = &sizes(&package, "Alpha")[before..];
    assert_eq!(sizes, [format!("{} {width}", rows - 5 - tall)]);
    exited(terminal);
    finished(&package);
}

/// ANN-04 (Monitor, #1495): [`clicks_move_the_keys`] with the full form,
/// the note beside the name.
#[test]
fn ann_04_clicks_move_the_keys_out_of_the_editor_and_back() {
    clicks_move_the_keys((ROWS, 120), (6, DRAWER), [(27, 32), (25, 3)]);
}

/// ANN-04 (Monitor, #1495): [`clicks_move_the_keys`] on a host of 80
/// columns and 15 rows: a row a field, the note on the last, beside a
/// collapsed drawer.
#[test]
fn ann_04_clicks_move_the_keys_of_the_compact_editor() {
    clicks_move_the_keys((15, 80), (4, COLLAPSED), [(14, 12), (11, 3)]);
}

/// ANN-08 and ANN-04 (Monitor, #1495): attention the selected session asks
/// for while the editor holds the keys waits, and is acknowledged once a
/// click gives them back; a key typed then clears it, the editor still open.
/// The attention jump without the keys leaves the editor open, following it
/// to the other session, which it acknowledges; with them it saves the draft
/// and closes it. Exit without the keys ends the monitor.
#[test]
fn ann_08_the_session_is_viewed_while_the_editor_does_not_hold_the_keys() {
    let package = Package::new();
    configure(&package);
    session(&package, "A");
    session(&package, "B");
    let mut terminal = monitor(&package, (ROWS, 120));
    select(&mut terminal, "a");
    terminal.send("\x12").unwrap();
    until(&terminal, "the editor", |_| cursor_in_editor(&terminal));
    say(&package, "A", "blocked");
    has_status(&terminal, "a", "Needs attention");
    // A frame the monitor draws after the key shows the attention still.
    terminal.send("1").unwrap();
    until(&terminal, "a key more", |screen| {
        edits(screen, "a • A", "a1")
    });
    has_status(&terminal, "a", "Needs attention");
    click_session(&mut terminal);
    has_status(&terminal, "a1", "Acknowledged");
    terminal.send("k").unwrap();
    has_status(&terminal, "a1", "Running");

    say(&package, "B", "blocked");
    has_status(&terminal, "b", "Needs attention");
    terminal.send("\x06").unwrap();
    until(&terminal, "the editor follows the jump", |screen| {
        edits(screen, "b • B", "b") && cursor_in_session(&terminal)
    });
    has_status(&terminal, "b", "Acknowledged");

    say(&package, "A", "working");
    say(&package, "A", "blocked");
    has_status(&terminal, "a1", "Needs attention");
    terminal.send("\x122").unwrap();
    until(&terminal, "the draft", |screen| {
        edits(screen, "b • B", "b2")
    });
    terminal.send("\x06").unwrap();
    until(&terminal, "the jump saves and closes", |screen| {
        look::names(screen, "a1 • A") && !screen.contains("Colour")
    });
    has_status(&terminal, "b2", "Acknowledged");
    has_status(&terminal, "a1", "Acknowledged");
    terminal.send("\x12").unwrap();
    until(&terminal, "the editor again", |_| {
        cursor_in_editor(&terminal)
    });
    click_session(&mut terminal);
    until(&terminal, "the keys back", |_| cursor_in_session(&terminal));
    exited(terminal);
    finished(&package);
}

/// ANN-04 (Monitor, #1495, #1500, #1919): what is typed in the same burst as
/// a click or prefix `Tab` that gives the session the keys, and in and right after the one of
/// an Escape that closes the editor and so resizes the session, reaches it.
#[test]
fn ann_04_keys_typed_right_after_the_keys_leave_reach_the_session() {
    let package = Package::new();
    configure(&package);
    session(&package, "Alpha");
    let mut terminal = monitor(&package, (ROWS, 120));
    select(&mut terminal, "alpha");
    sized(&package, "Alpha", ROWS - 5, 86);
    let click = "\x1b[<0;60;6M\x1b[<0;60;6m";
    terminal.send(format!("\x12{click}one")).unwrap();
    got(&package, "Alpha", b"one");
    sized(&package, "Alpha", ROWS - 11, 86);
    terminal.send(format!("\x12{ESCAPE}two")).unwrap();
    for key in ["m", "o", "r", "e"] {
        terminal.send(key).unwrap();
    }
    got(&package, "Alpha", b"onetwomore");
    terminal.send(format!("\x12{NEXT}then")).unwrap();
    got(&package, "Alpha", b"onetwomorethen");
    terminal.send(format!("\x12{ESCAPE}")).unwrap();
    sized(&package, "Alpha", ROWS - 5, 86);
    // The session can record its size before the host is painted.
    until(&terminal, "the editor closed", |screen| {
        !screen.contains("Colour")
    });
    exited(terminal);
    finished(&package);
}

/// KEY-04 (Monitor, #1495), in both key modes: while the editor holds the
/// keys the palette's, the sessions list's, the drawer's, the links
/// dialog's, the key bindings screen's and Hide all drawers' keys do nothing
/// and reach no session; while it is open without them each acts as without
/// it, and the editor is there still.
#[test]
fn key_04_the_editor_is_modal_only_while_it_holds_the_keys() {
    let package = Package::new();
    configure(&package);
    session(&package, "Alpha");
    let mut terminal = monitor(&package, (ROWS, 120));
    select(&mut terminal, "alpha");
    for (keys, mode, prefix) in [("\x1d1", "Direct", ""), ("\x1d2", "Prefixed", "\x1d")] {
        terminal.send(keys).unwrap();
        until(&terminal, mode, |screen| {
            look::header(screen).contains(mode)
        });
        terminal.send(format!("{prefix}\x12")).unwrap();
        until(&terminal, "the editor", |_| cursor_in_editor(&terminal));
        for key in ["\x10", "\x07", "\x13", "\x0c", "\x02", "\x0f"] {
            terminal.send(format!("{prefix}{key}")).unwrap();
        }
        terminal.send("+").unwrap();
        until(&terminal, "only the plus typed", |screen| {
            edits(screen, "alpha • Alpha", "alpha+") && cursor_in_editor(&terminal)
        });
        // Back to the name as stored.
        terminal.send("\x7f").unwrap();
        click_session(&mut terminal);
        until(&terminal, "the keys back", |screen| {
            edits(screen, "alpha • Alpha", "alpha") && cursor_in_session(&terminal)
        });
        for (key, shown) in [
            ("\x10", "Type a command"),
            ("\x07", "Search sessions"),
            ("\x0c", " links "),
            ("\x02", "Search commands"),
            ("\x13", "Keys go to the sessions drawer"),
        ] {
            terminal.send(format!("{prefix}{key}")).unwrap();
            until(&terminal, shown, |screen| screen.contains(shown));
            terminal.send(ESCAPE).unwrap();
            until(&terminal, "closed, the editor open", |screen| {
                !screen.contains(shown) && edits(screen, "alpha • Alpha", "alpha")
            });
        }
        terminal.send(format!("{prefix}\x0f")).unwrap();
        until(&terminal, "every drawer hidden", |screen| {
            !look::names(screen, "alpha • Alpha") && screen.contains("  Annotations  alpha")
        });
        terminal.send(format!("{prefix}\x0f")).unwrap();
        until(&terminal, "the drawers back", |screen| {
            edits(screen, "alpha • Alpha", "alpha")
        });
        terminal.send(format!("{prefix}\x12{ESCAPE}")).unwrap();
        until(&terminal, "the editor closed", |screen| {
            !screen.contains("Colour")
        });
    }
    got(&package, "Alpha", b"");
    exited(terminal);
    finished(&package);
}

/// ANN-04 (Monitor, #1495, #2068): a letter outside ASCII begun in the
/// editor and ended once the session has the keys goes to the session
/// whole; the editor keeps none of it.
#[test]
fn ann_04_a_letter_the_keys_move_in_goes_whole_to_the_session() {
    let package = Package::new();
    configure(&package);
    session(&package, "Alpha");
    let mut terminal = monitor(&package, (ROWS, 120));
    select(&mut terminal, "alpha");
    terminal.send("\x12").unwrap();
    until(&terminal, "the editor", |_| cursor_in_editor(&terminal));
    let (first, rest) = "é".as_bytes().split_at(1);
    terminal.send(first).unwrap();
    click_session(&mut terminal);
    until(&terminal, "the keys back", |_| cursor_in_session(&terminal));
    terminal.send(rest).unwrap();
    terminal.send("z").unwrap();
    got(&package, "Alpha", "éz".as_bytes());
    assert!(edits(&terminal.screen(), "alpha • Alpha", "alpha"));
    exited(terminal);
    finished(&package);
}

const NEXT: &str = "\x1d\t";
const PREVIOUS: &str = "\x1d\x1b[Z";
const TAB: &str = "\t";
const BACK_TAB: &str = "\x1b[Z";
/// What a program that asks for focus reports reads.
const FOCUS_IN: &str = "\x1b[I";
const FOCUS_OUT: &str = "\x1b[O";

/// What has the keys, as the screen of a host of [`ROWS`] and 120 columns
/// shows it: the editor's field whose caption is bold, the drawer, whose cue
/// shows, or the session.
fn holds(terminal: &Terminal) -> &'static str {
    let captions = [("Name", 25, 2), ("Note", 25, 28), ("Colour", 27, 2)];
    let bold = |(_, row, column): &(&str, usize, usize)| {
        terminal.cells(*row)[DRAWER + column].rendition.bold
    };
    if let Some((caption, ..)) = captions.iter().find(|caption| bold(caption)) {
        return caption;
    }
    let cue = terminal.screen().contains("Keys go to the sessions drawer");
    if cue { "drawer" } else { "session" }
}

/// Presses each of `keys` and waits until what is beside it has the keys.
fn moves(terminal: &mut Terminal, keys: &[(&str, &str)]) {
    for (key, holder) in keys {
        terminal.send(key).unwrap();
        until(terminal, &format!("{key:?}: the {holder}"), |screen| {
            screen.contains("Colour") && holds(terminal) == *holder
        });
    }
}

/// KEY-14 and ANN-04 (Monitor, #1500), in both key modes, with chrome on
/// and off: with the editor open the focus commands go session, drawer,
/// editor and back to the session, and the other way from the editor to the
/// drawer; plain `Tab` from the note and `Shift+Tab` from the name go on to
/// the drawer, and from it into the name and the note. Leaving a field saves
/// it, and the editor stays open. The session's program reads one focus-out
/// as the keys leave the session, one focus-in as they come back, whatever
/// they went through, and what is typed in the session, but no `Tab`.
/// Attention it asks for meanwhile is acknowledged as they come back.
#[test]
fn key_14_the_keys_go_round_the_areas_and_tab_walks_the_stops() {
    let package = Package::new();
    configure(&package);
    prepared(&package, "Alpha", "\\033[?1004h");
    let mut terminal = monitor(&package, (ROWS, 120));
    let named = |screen: &str, name: &str| {
        look::names(screen, &format!("{name} • Alpha")) && screen.contains(&format!("[ {name} "))
    };
    select(&mut terminal, "alpha");
    // Each is waited for before the next key: the library sends no focus
    // while the last is unanswered, so a quick one there and back is none.
    let mut wanted = String::new();
    let mut reads = |more: &str| {
        wanted += more;
        got(&package, "Alpha", wanted.as_bytes());
    };
    reads(FOCUS_IN);
    let mut note = String::new();
    for (chrome, height) in [("on", ROWS - 5), ("off", ROWS - 1)] {
        for (mode, shown, prefix) in [("\x1d1", "Direct", ""), ("\x1d2", "Prefixed", "\x1d")] {
            terminal.send(mode).unwrap();
            until(&terminal, shown, |screen| {
                look::header(screen).contains(shown)
            });
            // Editor to drawer and back in, then round to the session.
            let opens = format!("{prefix}\x12");
            moves(&mut terminal, &[(&opens, "Name")]);
            reads(FOCUS_OUT);
            terminal.send("2").unwrap();
            moves(&mut terminal, &[(PREVIOUS, "drawer")]);
            until(&terminal, "the name saved", |screen| {
                named(screen, "alpha2")
            });
            assert!(!terminal.cursor().visible);
            moves(&mut terminal, &[(NEXT, "Name")]);
            terminal.send("\x7f").unwrap();
            moves(&mut terminal, &[(NEXT, "session")]);
            until(&terminal, "the name saved again", |screen| {
                named(screen, "alpha") && cursor_in_session(&terminal)
            });
            reads(FOCUS_IN);
            terminal.send("k").unwrap();
            reads("k");

            // Round the stops both ways.
            let round = [
                (NEXT, "drawer"),
                (TAB, "Name"),
                (TAB, "Colour"),
                (TAB, "Note"),
            ];
            moves(&mut terminal, &round);
            reads(FOCUS_OUT);
            say(&package, "Alpha", "blocked");
            has_status(&terminal, "alpha", "Needs attention");
            terminal.send("n").unwrap();
            note.push('n');
            moves(&mut terminal, &[(TAB, "drawer")]);
            give_up::wait_for("the note saved", || {
                (package.list()[0]["note"] == note.as_str()).then_some(())
            });
            let back = [
                (BACK_TAB, "Note"),
                (BACK_TAB, "Colour"),
                (BACK_TAB, "Name"),
                (BACK_TAB, "drawer"),
                (PREVIOUS, "session"),
            ];
            has_status(&terminal, "alpha", "Needs attention");
            moves(&mut terminal, &back);
            reads(FOCUS_IN);
            has_status(&terminal, "alpha", "Acknowledged");
            // From the drawer back, and by Escape.
            moves(&mut terminal, &[(PREVIOUS, "drawer")]);
            reads(FOCUS_OUT);
            moves(&mut terminal, &[(ESCAPE, "session")]);
            reads(FOCUS_IN);
            terminal.send("z").unwrap();
            reads("z");
            has_status(&terminal, "alpha", "Running");
            moves(&mut terminal, &[(&opens, "Name")]);
            reads(FOCUS_OUT);
            terminal.send(ESCAPE).unwrap();
            until(&terminal, "the editor closed", |screen| {
                !screen.contains("Colour")
            });
            reads(FOCUS_IN);
            sized(&package, "Alpha", height, sizes_width(chrome));
        }
        if chrome == "on" {
            terminal.send("\x1d\x10toggle chrome").unwrap();
            until(&terminal, "the command", |screen| {
                screen.contains("Toggle chrome")
            });
            reads(FOCUS_OUT);
            terminal.send("\r").unwrap();
            sized(&package, "Alpha", ROWS - 1, sizes_width("off"));
            reads(FOCUS_IN);
        }
    }
    exited(terminal);
    finished(&package);
}

/// The session's columns beside the small drawer with chrome on or off.
fn sizes_width(chrome: &str) -> u16 {
    [90, 86][usize::from(chrome == "on")]
}

/// KEY-14 and ANN-04 (Monitor, #1500): with the drawer closed `Tab` and
/// `Shift+Tab` wrap among the editor's fields and Focus previous area goes
/// on to the session, from which it opens the drawer beside the open editor.
/// A collapsed drawer takes the keys from the editor as it is, and is
/// widened only from the session.
#[test]
fn key_14_the_editor_passes_a_closed_drawer_and_leaves_a_collapsed_one() {
    let package = Package::new();
    configure(&package);
    session(&package, "Alpha");
    let preferences = package
        .isolation
        .climon2_home()
        .join("monitor-preferences.toml");
    let saved = fs::read_to_string(&preferences).unwrap();
    fs::write(&preferences, saved.replace("small", "hidden")).unwrap();
    let mut terminal = monitor(&package, (ROWS, 120));
    until(&terminal, "alpha selected", |screen| {
        look::names(screen, "alpha") && screen.contains("Controlling")
    });
    sized(&package, "Alpha", ROWS - 5, 116);
    terminal.send("\x12").unwrap();
    let bold =
        |terminal: &Terminal, row: usize, column: usize| terminal.cells(row)[column].rendition.bold;
    let field = |terminal: &mut Terminal, key: &str, (row, column): (usize, usize)| {
        terminal.send(key).unwrap();
        until(terminal, &format!("{key:?} in the editor"), |screen| {
            screen.contains("Colour") && bold(terminal, row, column)
        });
    };
    let (name, note) = ((25, 2), (25, 28));
    field(&mut terminal, "", name);
    field(&mut terminal, BACK_TAB, note);
    field(&mut terminal, TAB, name);
    terminal.send(PREVIOUS).unwrap();
    until(&terminal, "the session", |_| cursor_in_session(&terminal));
    moves(&mut terminal, &[(PREVIOUS, "drawer")]);
    sized(&package, "Alpha", ROWS - 11, 86);

    // Collapsed by a click on its heading's mark, the keys staying in it.
    // The mark slides with the drawer until that is whole.
    until(&terminal, "the drawer slid in", |screen| {
        look::small_drawer(screen) == Some(DRAWER)
    });
    let mark = terminal.screen().chars().position(|each| each == '≪');
    click(&mut terminal, 0, mark.unwrap());
    sized(&package, "Alpha", ROWS - 11, 116 - COLLAPSED as u16);
    let caption = (name.0, COLLAPSED + name.1);
    field(&mut terminal, TAB, caption);
    terminal.send(BACK_TAB).unwrap();
    let cue = "Keys go to the sessions drawer";
    until(&terminal, "the collapsed drawer", |screen| {
        screen.contains(cue) && look::small_drawer(screen).is_none()
    });
    terminal.send(PREVIOUS).unwrap();
    until(&terminal, "the session again", |_| {
        cursor_in_session(&terminal)
    });
    let before = sizes(&package, "Alpha").len();
    moves(&mut terminal, &[(NEXT, "drawer")]);
    sized(&package, "Alpha", ROWS - 11, 86);
    assert_eq!(sizes(&package, "Alpha").len(), before + 1);
    got(&package, "Alpha", b"");
    exited(terminal);
    finished(&package);
}
