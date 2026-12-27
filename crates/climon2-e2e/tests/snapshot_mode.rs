//! Snapshot mode (#1508;
//! docs/for-humans/behaviour/monitor/text-selection.md, "Snapshot mode")
//! through the packaged product: the toggle freezes the whole screen,
//! which then shows nothing the session prints; every press selects, over
//! a program that takes mouse reports and on the drawers; a right-click or
//! Copy selection copies to the host, which is the test terminal and
//! records each clipboard store it was asked for; attention raised
//! meanwhile rings the bell at once and its toast waits for the mode to
//! end; and a key meant for the session ends the mode and reaches it.
//! Nothing here needs a test hook, so every test also runs against a
//! release archive: each step is waited for by what the host shows or was
//! asked for.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{HostSignal, Mouse, MouseModifiers, Terminal, give_up};
use std::fs;
use support::Package;
use support::selecting::{
    COLS, ROWS, SENT, configure_with, drag, finish, hide_drawers, monitor, print, right_click,
    shows, stores_are, until,
};

/// `Ctrl+T`, the key [`bind`] gives Toggle snapshot mode.
const TOGGLE_KEY: &str = "\x14";
/// `Ctrl+N`, the key [`bind`] gives Copy selection.
const COPY_KEY: &str = "\x0e";
/// `Ctrl+P`, the palette's key.
const PALETTE_KEY: &str = "\x10";
const CUE: &str = "Snapshot: select and right-click to copy, type to return";
/// What the session writes to say it needs attention.
const BLOCKED: &str = "\x1b]7501;state=blocked:kind=question:app=climon2-snapshot\x1b\\";

/// Gives Toggle snapshot mode and Copy selection, which have no default
/// key, a key each.
fn bind(package: &Package) {
    let saved = package.isolation.climon2_home().join("keybindings.toml");
    let bindings = "version = 1\n[bindings]\n\"session.snapshot\" = [\"Ctrl+T\"]\n\
                    \"selection.copy\" = [\"Ctrl+N\"]\n";
    fs::write(saved, bindings).unwrap();
}

/// Has the session print `bytes` and waits until it has taken them, not
/// for the host to show anything of them.
fn print_unseen(package: &Package, bytes: &[u8]) {
    let home = package.isolation.home();
    let pending = home.join("print");
    let staged = home.join("print.new");
    fs::write(&staged, bytes).unwrap();
    fs::rename(staged, &pending).unwrap();
    give_up::wait_for("the session to print", || (!pending.exists()).then_some(()));
}

/// The host's screen, each row without the blanks that end it: what a copy
/// of the whole screen holds.
fn rows(terminal: &Terminal) -> Vec<String> {
    let screen = terminal.screen();
    let mut rows: Vec<_> = screen
        .lines()
        .map(|row| row.trim_end().to_owned())
        .collect();
    rows.resize(usize::from(ROWS), String::new());
    rows
}

/// The host cells drawn reversed on `row`, by column.
fn reversed(terminal: &Terminal, row: usize) -> Vec<usize> {
    let cells = terminal.cells(row);
    let reversed = cells
        .iter()
        .enumerate()
        .filter(|(_, cell)| cell.rendition.inverse);
    reversed.map(|(column, _)| column).collect()
}

/// Waits until exactly the cells `from` to `to` of `row` are drawn
/// reversed.
fn selects(terminal: &Terminal, row: usize, (from, to): (usize, usize)) {
    let expected: Vec<_> = (from..=to).collect();
    give_up::wait_for("the text selection to be drawn", || {
        (reversed(terminal, row) == expected).then_some(())
    });
}

/// The bells the host heard.
fn bells(terminal: &Terminal) -> usize {
    let signals = terminal.host_signals();
    let bells = signals.iter().filter(|signal| **signal == HostSignal::Bell);
    bells.count()
}

/// Waits until the host has heard a bell.
fn rang(terminal: &mut Terminal) {
    terminal
        .wait_for_host_signals(|signals| signals.contains(&HostSignal::Bell))
        .unwrap_or_else(|_| panic!("no bell rang:\n{}", terminal.screen()));
}

/// CLP-05, TST-06 and TST-07 (Monitor, against a real daemon; #1508), with
/// chrome off: the toggle says how to use the mode in a notice and freezes
/// the screen over a program that takes mouse reports. What the session
/// prints from then on is not drawn. When it asks for attention the bell
/// rings at once, though the session is the selected one, and no toast
/// shows. A drag selects on the picture and a right-click copies it; with
/// no text selection a right-click copies the whole screen as it was when
/// the mode began, without the notice; the wheel does nothing; and each
/// copy keeps the mode on. A typed key ends the mode and reaches the
/// session, the screen shows what was printed meanwhile, no mouse report
/// ever reached the program, and the toast shows then, with no second
/// bell.
#[test]
fn clp_05_snapshot_mode_freezes_the_screen_and_copies_from_it() {
    let package = Package::new();
    configure_with(&package, "chrome = false\n", "");
    bind(&package);
    let mut terminal = monitor(&package, false);
    let taking = b"\x1b[2J\x1b[Hone two\r\nthree four\r\n\x1b[?1002h\x1b[?1006hREADY\r\n";
    print(&package, &mut terminal, taking, "READY");
    let before = rows(&terminal);
    assert!(before[1].starts_with("one two"), "{before:?}");

    terminal.send(TOGGLE_KEY).unwrap();
    shows(&mut terminal, "Snapshot: select and right-click to copy");
    print_unseen(&package, format!("LATER{BLOCKED}\r\n").as_bytes());
    rang(&mut terminal);
    let frozen = |terminal: &Terminal| {
        let screen = terminal.screen();
        assert!(!screen.contains("LATER"), "{screen}");
        assert!(!screen.contains('╭'), "no toast shows:\n{screen}");
        assert_eq!(rows(terminal)[1..], before[1..], "below the status bar");
    };
    frozen(&terminal);

    // Over the program that takes the mouse, and from the status bar down.
    drag(&mut terminal, MouseModifiers::NONE, ((1, 4), (1, 6)));
    selects(&terminal, 1, (4, 6));
    right_click(&mut terminal, 20, 50);
    stores_are(&terminal, &["two"]);
    shows(&mut terminal, SENT);
    drag(&mut terminal, MouseModifiers::ALT, ((1, 0), (2, 2)));
    selects(&terminal, 2, (0, 2));
    terminal.send(COPY_KEY).unwrap();
    stores_are(&terminal, &["two", "one\nthr"]);
    frozen(&terminal);

    terminal.mouse(Mouse::WheelUp, 5, 5).unwrap();
    terminal.mouse(Mouse::WheelDown, 5, 5).unwrap();
    right_click(&mut terminal, 5, 5);
    let whole = before.join("\n");
    assert!(!whole.contains("Snapshot"), "{whole}");
    stores_are(&terminal, &["two", "one\nthr", &whole]);
    terminal.send(COPY_KEY).unwrap();
    stores_are(&terminal, &["two", "one\nthr", &whole, &whole]);
    frozen(&terminal);
    assert_eq!(bells(&terminal), 1);

    terminal.send("k").unwrap();
    until(&terminal, "the live session again", |screen| {
        screen.contains("LATER") && screen.contains('k')
    });
    let screen = terminal.screen();
    assert!(!screen.contains("^[[<"), "no report reached it:\n{screen}");
    until(&terminal, "the held toast", |screen| screen.contains('╭'));
    until(&terminal, "the toast to go", |screen| !screen.contains('╭'));
    assert_eq!(
        bells(&terminal),
        1,
        "it rang when it was held, and not again"
    );
    finish(&package);
}

/// CLP-05 (Monitor, against a real daemon; #2048), as VS Code on Windows
/// sends a right-click, with the clipboard as one bracketed paste between
/// the right button's press and its release: in Snapshot mode, where every
/// right-click copies, that paste neither ends the mode nor reaches the
/// session, for a text selection's copy and for the whole screen's. A
/// paste after the release ends the mode and reaches the session whole.
#[test]
fn clp_05_the_paste_a_host_makes_of_a_right_click_leaves_snapshot_mode_on() {
    let package = Package::new();
    configure_with(&package, "chrome = false\n", "");
    bind(&package);
    let mut terminal = monitor(&package, false);
    let printed = b"\x1b[2J\x1b[Hone two\r\nREADY";
    print(&package, &mut terminal, printed, "READY");
    let whole = rows(&terminal).join("\n");
    let marked = |screen: &str| {
        let top = screen.lines().next().unwrap_or_default();
        top.ends_with(" Snapshot ")
    };
    terminal.send(TOGGLE_KEY).unwrap();
    until(&terminal, "the marker", marked);

    let click = "\x1b[<2;5;5M\x1b[200~HOST\x1b[201~";
    let release = "\x1b[<2;5;5m";
    drag(&mut terminal, MouseModifiers::NONE, ((1, 4), (1, 6)));
    terminal.send(click).unwrap();
    stores_are(&terminal, &["two"]);
    terminal.send(release).unwrap();
    // Only Snapshot mode copies the whole screen: it is still on, and is
    // again after this click's own paste.
    terminal.send(format!("{click}{release}")).unwrap();
    stores_are(&terminal, &["two", &whole]);
    right_click(&mut terminal, 5, 5);
    stores_are(&terminal, &["two", &whole, &whole]);
    assert!(marked(&terminal.screen()), "{}", terminal.screen());

    terminal.send("\x1b[200~after\x1b[201~").unwrap();
    until(&terminal, "the mode to end", |screen| {
        !marked(screen) && screen.contains("READYafter")
    });
    assert!(!terminal.screen().contains("HOST"));
    finish(&package);
}

/// CLP-05 and CHR-01 (Monitor, against a real daemon; #1508), with chrome
/// on: in Snapshot mode the control slot reads `Snapshot`, and a drag on
/// the band selects and copies its text as one on the session does. The
/// palette opens over the picture and closing it leaves
/// the mode on; the toggle ends the mode and the control slot says
/// `Controlling` again; a resize ends it; and when the session ends, the
/// mode ends with it.
#[test]
fn chr_01_the_control_slot_says_snapshot_and_the_mode_ends_with_its_session() {
    let package = Package::new();
    configure_with(&package, "", "");
    bind(&package);
    let mut terminal = monitor(&package, false);
    print(
        &package,
        &mut terminal,
        b"\x1b[2J\x1b[Hone two\r\nREADY",
        "READY",
    );
    let top = |screen: &str| screen.lines().next().unwrap_or_default().to_owned();
    let snapshot = |screen: &str| top(screen).contains(" Snapshot ");
    let controlling = |screen: &str| top(screen).contains(" Controlling ");

    terminal.send(TOGGLE_KEY).unwrap();
    until(&terminal, "the control slot to say Snapshot", snapshot);
    assert!(!controlling(&terminal.screen()));
    assert!(!terminal.screen().contains(CUE), "the slot says it");
    // The band's label is the monitor's own text, and copies as any other.
    drag(&mut terminal, MouseModifiers::NONE, ((0, 1), (0, 4)));
    terminal.send(COPY_KEY).unwrap();
    stores_are(&terminal, &["Text"]);
    drag(&mut terminal, MouseModifiers::NONE, ((3, 2), (3, 4)));
    selects(&terminal, 3, (2, 4));
    right_click(&mut terminal, 9, 9);
    stores_are(&terminal, &["Text", "one"]);
    until(&terminal, "the mode to stay on", snapshot);

    terminal.send(PALETTE_KEY).unwrap();
    shows(&mut terminal, "Type a command");
    assert!(snapshot(&terminal.screen()));
    // An Escape alone is held until what follows it is read: a focus
    // report, which is the host's own and ends nothing.
    terminal.send("\x1b\x1b[I").unwrap();
    until(&terminal, "the palette to close", |screen| {
        !screen.contains("Type a command") && snapshot(screen)
    });

    terminal.send(TOGGLE_KEY).unwrap();
    until(
        &terminal,
        "the control slot to say Controlling",
        controlling,
    );
    terminal.send(TOGGLE_KEY).unwrap();
    until(&terminal, "the control slot to say Snapshot", snapshot);
    terminal.resize(ROWS, COLS - 10).unwrap();
    until(&terminal, "a resize to end the mode", controlling);
    terminal.send(TOGGLE_KEY).unwrap();
    until(&terminal, "the control slot to say Snapshot", snapshot);
    finish(&package);
    until(&terminal, "the mode to end with its session", |screen| {
        !snapshot(screen)
    });
}

/// CLP-05 (Monitor, against a real daemon; #2030), with the drawers
/// hidden, where no band shows: turning the mode on shows the marker
/// ` Snapshot `, reversed, at the right end of the host's first row, over
/// the session's own text there. What the session prints at that place
/// meanwhile does not show. A copy of the whole screen holds what the
/// marker covers and not the marker's text. Turning the mode off removes
/// the marker, and the session's text shows there again.
#[test]
fn clp_05_with_the_drawers_hidden_a_marker_says_snapshot() {
    let package = Package::new();
    configure_with(&package, "", "");
    bind(&package);
    let mut terminal = monitor(&package, false);
    hide_drawers(&package, &mut terminal, "BOTTOM");
    let cols = usize::from(COLS);
    let filled = format!(
        "\x1b[2J\x1b[H{}0123456789\r\none two\r\nREADY",
        ".".repeat(cols - 10)
    );
    print(&package, &mut terminal, filled.as_bytes(), "READY");
    // The last row is painted after READY's: until it is cleared the frame
    // is only part read.
    let before = give_up::wait_for("BOTTOM cleared", || {
        Some(rows(&terminal)).filter(|rows| rows[usize::from(ROWS) - 1].is_empty())
    });
    assert!(before[0].ends_with("..0123456789"), "{before:?}");
    assert_eq!(reversed(&terminal, 0), Vec::<usize>::new());
    let marker: Vec<usize> = (cols - 10..cols).collect();
    let marked = |terminal: &Terminal, end: &str| {
        terminal.row(0).ends_with(end) && reversed(terminal, 0) == marker
    };

    terminal.send(TOGGLE_KEY).unwrap();
    give_up::wait_for("the marker", || {
        marked(&terminal, ".. Snapshot ").then_some(())
    });
    assert_eq!(rows(&terminal)[1..], before[1..], "nothing else changed");
    // The session writes over the marker's place, reversed as it is.
    let over = format!("\x1b[1;{}H\x1b[7mabcdefghij\x1b[0m", cols - 9);
    print_unseen(&package, over.as_bytes());
    right_click(&mut terminal, 5, 5);
    let whole = before.join("\n");
    assert!(!whole.contains("Snapshot"), "{whole}");
    stores_are(&terminal, &[&whole]);
    assert!(marked(&terminal, ".. Snapshot "), "{}", terminal.screen());

    terminal.send(TOGGLE_KEY).unwrap();
    give_up::wait_for("the marker to go", || {
        marked(&terminal, "..abcdefghij").then_some(())
    });
    finish(&package);
}

/// CLP-05 (Monitor, against a real daemon; #2030), with chrome off: the
/// status bar's control slot keeps saying who controls, so turning the
/// mode on shows the marker ` Snapshot ` at the right end of the bar's row,
/// and turning it off removes it. The session's rows do not change.
#[test]
fn clp_05_with_chrome_off_a_marker_says_snapshot_on_the_status_bar() {
    let package = Package::new();
    configure_with(&package, "chrome = false\n", "");
    bind(&package);
    let mut terminal = monitor(&package, false);
    let printed = b"\x1b[2J\x1b[Hone two\r\nREADY";
    print(&package, &mut terminal, printed, "READY");
    let before = rows(&terminal);
    let marked = |terminal: &Terminal| terminal.row(0).ends_with(" Snapshot ");
    assert!(!marked(&terminal), "{before:?}");

    terminal.send(TOGGLE_KEY).unwrap();
    give_up::wait_for("the marker", || marked(&terminal).then_some(()));
    let top = terminal.row(0);
    assert!(top.contains(" Controlling "), "{top}");
    assert_eq!(rows(&terminal)[1..], before[1..], "nothing else changed");

    terminal.send(TOGGLE_KEY).unwrap();
    give_up::wait_for("the marker to go", || (!marked(&terminal)).then_some(()));
    finish(&package);
}
