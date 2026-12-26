//! Text selection and its copy (#1505, #1506, #1507;
//! docs/for-humans/behaviour/monitor/text-selection.md) through the
//! packaged product: a drag selects a session's text and a right-click or
//! the Copy selection command copies it to the host, which is the test
//! terminal and records each clipboard store it was asked for; a program
//! that takes mouse reports keeps every press. A double click selects a
//! word and a triple click a line, a drag held past an edge scrolls
//! history, and a text selection ends once it means nothing (#1506).
//! Nothing here needs a test hook, so every test also runs against a
//! release archive: a double click is sent in one write, which the monitor
//! reads at one time, and a drag held past an edge is waited for until
//! history has scrolled as far as it goes.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Click, Color, Mouse, MouseButton, MouseModifiers, Terminal, give_up, look,
};
use std::{fs, process::Stdio};
use support::selecting::{
    COLS, FILL, ROWS, SENT, TOO_LARGE, configure_with, drag, finish, hide_drawers, monitor, print,
    right_click, shows, stores, stores_are, until,
};
use support::{Package, scripted_to, sized};

/// The small sessions drawer's default width on this host.
const SMALL: usize = 30;

/// Chrome off, so the session's rows are the host's below the status bar,
/// and patient deadlines.
fn configure(package: &Package) {
    configure_with(package, "chrome = false\n", "");
}

/// Gives Copy selection, which has no default key, the key `Ctrl+T`.
fn bind_copy_selection(package: &Package) {
    let saved = package.isolation.climon2_home().join("keybindings.toml");
    let bindings = "version = 1\n[bindings]\n\"selection.copy\" = [\"Ctrl+T\"]\n";
    fs::write(saved, bindings).unwrap();
}

/// `Ctrl+T`, the key [`bind_copy_selection`] gives Copy selection.
const COPY_KEY: &str = "\x14";
/// `Ctrl+P`, the palette's key.
const PALETTE_KEY: &str = "\x10";
const NO_TEXT: &str = "No text selected";

/// Opens the palette and narrows it to Copy selection alone, which it
/// then highlights.
fn palette_on_copy_selection(terminal: &mut Terminal) {
    terminal.send(PALETTE_KEY).unwrap();
    shows(terminal, "Type a command");
    terminal.send("copy selection").unwrap();
    until(terminal, "Copy selection alone", |screen| {
        screen.contains("Copy selection") && !screen.contains("Copy session clipboard")
    });
}

/// The host cells of the session's rows drawn as selected text, row
/// first: on the fill where the host `answers` its colours, otherwise
/// reversed.
fn selected(terminal: &Terminal, answers: bool) -> Vec<(usize, usize)> {
    selected_from(terminal, answers, 0)
}

/// [`selected`], of the cells from host column `left` on: those of a
/// session beside the small sessions drawer. The history scroll bar
/// (#1497) is no part of it: with chrome off it is over the session's last
/// column while the session is scrolled back, on a bright black track
/// where the host does not answer its colours, and the bottom end of its
/// thumb is reversed as selected text is.
fn selected_from(terminal: &Terminal, answers: bool, left: usize) -> Vec<(usize, usize)> {
    let track = Color::Ansi(AnsiColor::BrightBlack);
    let mut selected = Vec::new();
    for row in 1..usize::from(ROWS) {
        let cells = terminal.cells(row);
        let last = cells.len().saturating_sub(1);
        for (column, cell) in cells.iter().enumerate().skip(left) {
            let bar = column == last && cell.background == track;
            let reversed = cell.rendition.inverse && !bar;
            let marked = [reversed, cell.background == FILL][usize::from(answers)];
            if marked {
                selected.push((row, column));
            }
        }
    }
    selected
}

/// Waits until exactly the cells of `runs`, each a host row with its first
/// and last column, are drawn as selected text.
fn selects(terminal: &Terminal, answers: bool, runs: &[(usize, usize, usize)]) {
    let expected: Vec<_> = runs
        .iter()
        .flat_map(|(row, from, to)| (*from..=*to).map(move |column| (*row, column)))
        .collect();
    let mut last = Vec::new();
    give_up::wait_for("the text selection to be drawn", || {
        let now = selected(terminal, answers);
        if now != last {
            eprintln!("selected: {now:?}\n{}", terminal.screen());
            last = now;
        }
        (last == expected).then_some(())
    });
}

/// What the session prints: two short lines, the second with red text and
/// trailing spaces of its own; a line of 130 characters, which wraps onto
/// a second row; and a line with a concealed word and a zero-width space.
fn text() -> Vec<u8> {
    let long = "w".repeat(110) + "0123456789abcdefghij";
    format!(
        "\x1b[2J\x1b[Hone two\r\n\x1b[31mthree\x1b[0m four   \r\n{long}\r\n\
         see\x1b[8mnot\x1b[0mthis z\u{200b}w\r\nREADY"
    )
    .into_bytes()
}

/// CLP-04 and INP-05 (Monitor, against a real daemon; #1505), on a host
/// that answers its colours and one that does not: over a program that
/// takes no mouse reports a drag selects a run, drawn on the highlight's
/// fill with each cell's colour kept, or reversed, and nothing reaches the
/// clipboard until a right-click, which writes the run once, ends the text
/// selection and says it was sent. Soft wraps are joined, hard breaks kept,
/// trailing spaces trimmed at line ends, a concealed cell is a space and a
/// character that draws nothing is left out. An Alt-drag copies a
/// rectangle. A press alone, a right-click with no text selection and a
/// drag begun on the status bar select and copy nothing. Nothing is sent
/// to the session, which stays controlled.
#[test]
fn clp_04_a_drag_selects_text_and_a_right_click_copies_it() {
    for answers in [true, false] {
        let package = Package::new();
        configure(&package);
        let mut terminal = monitor(&package, answers);
        print(&package, &mut terminal, &text(), "READY");
        // The session's first row is the host's second.
        right_click(&mut terminal, 1, 2);
        drag(&mut terminal, MouseModifiers::NONE, ((1, 4), (2, 6)));
        selects(&terminal, answers, &[(1, 4, 119), (2, 0, 6)]);
        let red = &terminal.cells(2)[0];
        assert_eq!(red.text, "t");
        assert_eq!(red.foreground, Color::Ansi(AnsiColor::Red), "{answers}");
        assert!(stores(&terminal).is_empty(), "a drag alone copies nothing");
        assert!(!terminal.screen().contains(SENT));
        right_click(&mut terminal, 20, 50);
        stores_are(&terminal, &["two\nthree f"]);
        shows(&mut terminal, SENT);
        selects(&terminal, answers, &[]);
        // No text selection is left for a second right-click.
        right_click(&mut terminal, 1, 5);

        // From the wrapped line's last ten cells to the end of the next
        // row but one.
        drag(&mut terminal, MouseModifiers::NONE, ((3, 110), (5, 119)));
        selects(
            &terminal,
            answers,
            &[(3, 110, 119), (4, 0, 119), (5, 0, 119)],
        );
        right_click(&mut terminal, 3, 112);
        let wrapped = "0123456789abcdefghij\nsee   this zw";
        stores_are(&terminal, &["two\nthree f", wrapped]);

        // The line's own trailing spaces go; a space before more text stays.
        drag(&mut terminal, MouseModifiers::NONE, ((2, 5), (2, 60)));
        right_click(&mut terminal, 2, 5);
        stores_are(&terminal, &["two\nthree f", wrapped, " four"]);

        drag(&mut terminal, MouseModifiers::ALT, ((1, 1), (5, 3)));
        selects(
            &terminal,
            answers,
            &[(1, 1, 3), (2, 1, 3), (3, 1, 3), (4, 1, 3), (5, 1, 3)],
        );
        right_click(&mut terminal, 9, 9);
        let rectangle = "ne \nhre\nwww\nbcd\nee ";
        stores_are(&terminal, &["two\nthree f", wrapped, " four", rectangle]);

        // A press alone selects nothing, and a gesture begun on the status
        // bar stays the monitor's.
        let left = MouseButton::Left;
        terminal.mouse(Mouse::Press(left), 1, 0).unwrap();
        terminal.mouse(Mouse::Release(left), 1, 0).unwrap();
        right_click(&mut terminal, 1, 0);
        drag(&mut terminal, MouseModifiers::NONE, ((0, 19), (2, 6)));
        right_click(&mut terminal, 2, 3);

        // The key is all the session ever received: its terminal would have
        // echoed anything else.
        terminal.send("Q").unwrap();
        terminal
            .wait_for_screen(|screen| screen.contains("READYQ"))
            .unwrap_or_else(|_| panic!("the key never echoed:\n{}", terminal.screen()));
        assert!(!terminal.screen().contains("[<"), "{}", terminal.screen());
        let top = terminal.row(0);
        assert!(top.starts_with("Text") && top.contains("Controlling"));
        assert_eq!(
            stores(&terminal).len(),
            4,
            "each right-click on a text selection wrote once, and no other"
        );
        selects(&terminal, answers, &[]);
        finish(&package);
    }
}

/// CLP-04 (Monitor, against a real daemon; #2048), as VS Code on Windows
/// sends a right-click: the right button's press, the clipboard as one
/// bracketed paste, then the release. After a press that copied, the paste
/// never reaches the session, whether it comes in the press's read or a
/// later one and wherever the reads split it, its first Escape included.
/// A paste after the release reaches the session whole, and so does one
/// within a right-click that had no text selection to copy.
#[test]
fn clp_04_the_paste_a_host_makes_of_a_right_click_that_copied_is_dropped() {
    let package = Package::new();
    configure(&package);
    let mut terminal = monitor(&package, false);
    print(&package, &mut terminal, &text(), "READY");
    let press = "\x1b[<2;5;2M";
    let release = "\x1b[<2;5;2m";
    // Each split comes once the monitor has acted on what was before it:
    // the copy, which the press asked for, is written.
    let splits = [
        ("\x1b[200~HOST\x1b[201~", ""),
        ("", "\x1b[200~HOST\x1b[201~"),
        ("\x1b", "[200~HOST\x1b[201~"),
        ("\x1b[200~HO", "ST\x1b[201~"),
        ("\x1b[200~HOST\x1b", "[201~"),
    ];
    for (index, (first, second)) in splits.into_iter().enumerate() {
        // From either end in turn, so that no press is a double click.
        let ends = [((1, 4), (1, 6)), ((1, 6), (1, 4))][index % 2];
        drag(&mut terminal, MouseModifiers::NONE, ends);
        terminal.send(format!("{press}{first}")).unwrap();
        stores_are(&terminal, &vec!["two"; index + 1]);
        terminal.send(format!("{second}{release}")).unwrap();
    }
    terminal.send("\x1b[200~after\x1b[201~").unwrap();
    shows(&mut terminal, "READYafter");
    // Nothing is selected, so this right-click copies nothing.
    let plain = format!("{press}\x1b[200~plain\x1b[201~{release}");
    terminal.send(&plain).unwrap();
    shows(&mut terminal, "READYafterplain");
    terminal.send("Q").unwrap();
    shows(&mut terminal, "READYafterplainQ");
    let screen = terminal.screen();
    assert!(!screen.contains("HO") && !screen.contains('^'), "{screen}");
    assert_eq!(stores(&terminal).len(), splits.len());
    finish(&package);
}

/// Chrome on and the small sessions drawer open, for the test of what lies
/// round the session's area.
fn configure_framed(package: &Package) {
    configure(package);
    let home = package.isolation.climon2_home();
    let preferences = "version = 1\nfirst_run_hint_shown = true\nsessions_drawer = \"small\"\n";
    fs::write(home.join("monitor-preferences.toml"), preferences).unwrap();
}

/// CLP-04 with DRW-09 and CHR-06 (Monitor, against a real daemon; #1505
/// with #1478 to #1481), with chrome on: a text selection starts only in
/// the session's own area. A drag begun on a row of the small sessions
/// drawer, on its edge, which widens it, on the session frame or its
/// padding, or on a block of the collapsed drawer selects nothing, and a
/// right-click after each copies nothing. A drag begun in the session
/// beside the small drawer, and beside the collapsed one, still selects.
///
/// The session's second line is 83 characters: it wraps only while the
/// session has under 83 columns, as it has beside the widened drawer and
/// has not beside the collapsed one. The host shows it wrapped, or whole
/// again, only once the restoration that resize brought is applied, so
/// with `Controlling` after it the session takes the mouse again.
#[test]
fn clp_04_a_drag_begun_outside_the_sessions_area_selects_nothing() {
    let package = Package::new();
    configure_framed(&package);
    let mut terminal = monitor(&package, true);
    until(&terminal, "the small drawer", |screen| {
        look::small_drawer(screen) == Some(SMALL)
    });
    let long = "w".repeat(80) + "END";
    let text = format!("\x1b[2J\x1b[H{long}\r\nREADY");
    print(&package, &mut terminal, text.as_bytes(), "READY");
    let controlled = |screen: &str| look::header(screen).contains("Controlling");
    let (row, left) = origin(&terminal, "READY");
    assert_eq!(
        left,
        SMALL + 2,
        "beside the drawer, the frame and its padding"
    );
    let none = MouseModifiers::NONE;
    // On the drawer's only row, on the frame's left side and on its padding.
    for from in [(row, 4), (row, SMALL), (row, SMALL + 1)] {
        drag(&mut terminal, none, (from, (row, left + 4)));
        right_click(&mut terminal, row, left + 4);
    }
    // On the drawer's edge, which widens it by five columns.
    drag(&mut terminal, none, ((row, SMALL - 1), (row, SMALL + 4)));
    until(&terminal, "the drawer five columns wider", |screen| {
        let wrapped = |line: &str| line.trim_end_matches(['█', ' ']).ends_with("█ ND");
        look::small_drawer(screen) == Some(SMALL + 5)
            && screen.lines().any(wrapped)
            && controlled(screen)
    });
    let (row, left) = origin(&terminal, "READY");
    assert_eq!(left, SMALL + 7);
    right_click(&mut terminal, row, left + 4);
    drag(&mut terminal, none, ((row, left), (row, left + 2)));
    selects(&terminal, true, &[(row, left, left + 2)]);
    right_click(&mut terminal, row, left);
    stores_are(&terminal, &["REA"]);

    // The same beside the collapsed drawer, from one of its blocks.
    terminal.send("\x10toggle collapsed").unwrap();
    shows(&mut terminal, "Toggle collapsed sessions drawer");
    terminal.send("\r").unwrap();
    until(&terminal, "the collapsed drawer", |screen| {
        look::blocks(screen).is_some_and(|blocks| blocks.len() == 1)
            && screen.contains(&long)
            && controlled(screen)
    });
    let (row, left) = origin(&terminal, "READY");
    let block = look::blocks(&terminal.screen()).unwrap()[0].at;
    drag(&mut terminal, none, ((block, 2), (row, left + 4)));
    right_click(&mut terminal, row, left + 4);
    drag(&mut terminal, none, ((row, left + 2), (row, left + 4)));
    selects(&terminal, true, &[(row, left + 2, left + 4)]);
    right_click(&mut terminal, row, left);
    stores_are(&terminal, &["REA", "ADY"]);
    assert!(controlled(&terminal.screen()));
    finish(&package);
}

/// The host row and column where the session's `text` starts.
fn origin(terminal: &Terminal, text: &str) -> (usize, usize) {
    let screen = terminal.screen();
    let (row, line) = screen
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(text))
        .unwrap_or_else(|| panic!("no {text:?}:\n{screen}"));
    (row, line[..line.find(text).unwrap()].chars().count())
}

/// CLP-04 and KEY-11 (Monitor, against a real daemon; #1507): Copy
/// selection has no key until the user gives it one. With no text
/// selection its key does nothing and the palette lists it as unavailable
/// with `No text selected`, where Enter runs nothing. With one, the
/// command run from the palette copies what was selected before the
/// palette opened, and run by its key copies too: each writes the text
/// once, ends the text selection and says it was sent, as a right-click
/// does. Nothing is sent to the session, which stays controlled.
#[test]
fn clp_04_copy_selection_copies_from_the_palette_and_a_bound_key() {
    let package = Package::new();
    configure(&package);
    bind_copy_selection(&package);
    let mut terminal = monitor(&package, false);
    print(&package, &mut terminal, &text(), "READY");

    terminal.send(COPY_KEY).unwrap();
    palette_on_copy_selection(&mut terminal);
    shows(&mut terminal, NO_TEXT);
    terminal.send("\r").unwrap();
    // Escape, then a focus report that nothing takes: a lone Escape waits
    // for the byte after it.
    terminal.send("\x1b\x1b[I").unwrap();
    until(&terminal, "the palette to close", |screen| {
        !screen.contains(NO_TEXT) && screen.contains("READY")
    });
    assert!(stores(&terminal).is_empty(), "nothing was selected");
    assert!(!terminal.screen().contains(SENT));

    drag(&mut terminal, MouseModifiers::NONE, ((1, 4), (2, 6)));
    selects(&terminal, false, &[(1, 4, 119), (2, 0, 6)]);
    palette_on_copy_selection(&mut terminal);
    until(&terminal, "the command to be available", |screen| {
        screen.contains("Ctrl+T") && !screen.contains(NO_TEXT)
    });
    assert!(
        stores(&terminal).is_empty(),
        "the palette alone copies nothing"
    );
    terminal.send("\r").unwrap();
    stores_are(&terminal, &["two\nthree f"]);
    shows(&mut terminal, SENT);
    selects(&terminal, false, &[]);

    drag(&mut terminal, MouseModifiers::NONE, ((2, 5), (2, 60)));
    selects(&terminal, false, &[(2, 5, 60)]);
    terminal.send(COPY_KEY).unwrap();
    stores_are(&terminal, &["two\nthree f", " four"]);
    selects(&terminal, false, &[]);
    // No text selection is left for the key to copy again.
    terminal.send(COPY_KEY).unwrap();

    // The key is all the session ever received: its terminal would have
    // echoed anything else, the command's key as `^T`.
    terminal.send("Q").unwrap();
    terminal
        .wait_for_screen(|screen| screen.contains("READYQ"))
        .unwrap_or_else(|_| panic!("the key never echoed:\n{}", terminal.screen()));
    assert!(!terminal.screen().contains('^'), "{}", terminal.screen());
    let top = terminal.row(0);
    assert!(top.starts_with("Text") && top.contains("Controlling"));
    assert_eq!(
        stores(&terminal).len(),
        2,
        "each run with a text selection wrote once"
    );
    finish(&package);
}

/// CLP-04 (Monitor, against a real daemon; #1508): a text selection that
/// ends while the palette is open over it, here because the program
/// rewrote a selected cell, leaves Copy selection unavailable there with
/// `No text selected`: Enter on it runs nothing, and nothing is written to
/// the clipboard.
#[test]
fn clp_04_copy_selection_is_unavailable_once_the_text_selection_ended_under_the_palette() {
    let package = Package::new();
    configure(&package);
    let mut terminal = monitor(&package, false);
    print(&package, &mut terminal, &text(), "READY");
    drag(&mut terminal, MouseModifiers::NONE, ((1, 4), (2, 6)));
    selects(&terminal, false, &[(1, 4, 119), (2, 0, 6)]);
    palette_on_copy_selection(&mut terminal);
    until(&terminal, "the command to be available", |screen| {
        !screen.contains(NO_TEXT)
    });
    print(
        &package,
        &mut terminal,
        b"\x1b7\x1b[2;5HGONEX\x1b8",
        "GONEX",
    );
    shows(&mut terminal, NO_TEXT);
    terminal.send("\r").unwrap();
    terminal.send("\x1b\x1b[I").unwrap();
    until(&terminal, "the palette to close", |screen| {
        !screen.contains(NO_TEXT) && screen.contains("GONEX")
    });
    assert!(stores(&terminal).is_empty(), "nothing is selected any more");
    assert!(!terminal.screen().contains(SENT));
    finish(&package);
}

/// INP-05 and FOC-02 (Monitor, against a real daemon; #1505): while the
/// session's program takes mouse reports, every press reaches it where it
/// was made, with Alt or Shift held as without, its drag, its release and
/// a right-click too; the monitor selects nothing and writes nothing to the
/// clipboard. Once the program takes them no longer, a drag selects again.
#[test]
fn inp_05_a_program_that_takes_the_mouse_keeps_every_press() {
    let package = Package::new();
    configure(&package);
    let mut terminal = monitor(&package, false);
    let taking = b"\x1b[2J\x1b[Hone two\r\n\x1b[?1002h\x1b[?1006hTAKING\r\n";
    print(&package, &mut terminal, taking, "TAKING");
    drag(&mut terminal, MouseModifiers::NONE, ((1, 4), (1, 6)));
    drag(&mut terminal, MouseModifiers::ALT, ((1, 0), (1, 2)));
    drag(&mut terminal, MouseModifiers::SHIFT, ((1, 0), (1, 2)));
    right_click(&mut terminal, 1, 5);
    // The session's terminal echoes each report it was sent, one row up.
    let reports = [
        "^[[<0;5;1M^[[<32;7;1M^[[<0;7;1m",
        "^[[<8;1;1M^[[<40;3;1M^[[<8;3;1m",
        "^[[<4;1;1M^[[<36;3;1M^[[<4;3;1m",
        "^[[<2;6;1M^[[<2;6;1m",
    ]
    .concat();
    terminal
        .wait_for_screen(|screen| screen.contains(&reports))
        .unwrap_or_else(|_| panic!("the reports never arrived:\n{}", terminal.screen()));
    assert_eq!(selected(&terminal, false), []);
    assert!(stores(&terminal).is_empty());
    assert!(!terminal.screen().contains(SENT));

    print(
        &package,
        &mut terminal,
        b"\x1b[?1002l\x1b[2J\x1b[Hone two\r\nPLAIN",
        "PLAIN",
    );
    drag(&mut terminal, MouseModifiers::SHIFT, ((1, 4), (1, 6)));
    selects(&terminal, false, &[(1, 4, 6)]);
    right_click(&mut terminal, 1, 5);
    stores_are(&terminal, &["two"]);
    shows(&mut terminal, SENT);
    finish(&package);
}

/// CLP-04 (Monitor, against a real daemon; #1505, #1507): a text selection
/// made across history, by scrolling while the button is held, copies whole
/// at 65,536 bytes; one byte more writes nothing, and the notice says the
/// text selection is too large, for a right-click and for the Copy
/// selection command alike.
#[test]
fn clp_04_a_copy_over_64_kib_writes_nothing() {
    let package = Package::new();
    configure(&package);
    bind_copy_selection(&package);
    let mut terminal = monitor(&package, false);
    // One line of 65,538 characters: 546 full rows and one of 18, each but
    // the first starting with its number.
    let rows = (1..=546).map(|row| format!("{:x<120}", format!("r{row:03}")));
    let mut most = "x".repeat(119) + &rows.collect::<String>();
    most.truncate(65_536);
    let line = format!("\x1b[2J\x1b[HA{most}B\r\nBOTTOM");
    print(&package, &mut terminal, line.as_bytes(), "BOTTOM");
    assert!(
        terminal
            .row(28)
            .starts_with(&format!("r546{}B ", "x".repeat(13)))
    );
    let mut written = Vec::new();
    for (last, copied, by_key) in [(16, true, false), (17, false, false), (17, false, true)] {
        // An earlier refusal's notice has gone before the next is awaited.
        until(&terminal, "no notice", |screen| !screen.contains(TOO_LARGE));
        let bottom = top_row(&terminal.screen()).unwrap();
        wheel_to(&mut terminal, 0);
        let left = MouseButton::Left;
        terminal.mouse(Mouse::Press(left), 1, 1).unwrap();
        wheel_to(&mut terminal, bottom);
        shows(&mut terminal, "BOTTOM");
        terminal.mouse(Mouse::Drag(left), 28, last).unwrap();
        terminal.mouse(Mouse::Release(left), 28, last).unwrap();
        selects_through(&terminal, last);
        if by_key {
            terminal.send(COPY_KEY).unwrap();
        } else {
            right_click(&mut terminal, 5, 5);
        }
        if copied {
            written.push(most.as_str());
            shows(&mut terminal, SENT);
        } else {
            shows(&mut terminal, TOO_LARGE);
        }
        stores_are(&terminal, &written);
        selects(&terminal, false, &[]);
    }
    let screen = terminal.screen();
    assert!(!screen.contains("[<") && !screen.contains('^'), "{screen}");
    finish(&package);
}

/// The first of [`clp_04_a_copy_over_64_kib_writes_nothing`]'s line's rows
/// that the host shows, right under the status bar: its first row starts
/// with `Ax` and each later one with its number.
fn top_row(screen: &str) -> Option<usize> {
    let row = screen.lines().nth(1)?;
    if row.starts_with("Ax") {
        return Some(0);
    }
    row.strip_prefix('r')?.get(..3)?.parse().ok()
}

/// Turns the wheel until row `to` of the line is on top, a row a notch. At
/// most 50 notches go at once, and the next only once the host shows that
/// the monitor took them all. More than a terminal holds unread, 1 KiB on
/// macOS, would leave the monitor reads that end inside a report. One that
/// ended after a report's Escape would send the session that Escape as a
/// key, which ends the text selection and leaves history (#2311).
fn wheel_to(terminal: &mut Terminal, to: usize) {
    let mut top = top_row(&terminal.screen()).expect("a row of the line");
    while top != to {
        let rows = top.abs_diff(to).min(50);
        let (code, next) = if to < top {
            (64, top - rows)
        } else {
            (65, top + rows)
        };
        let notches = format!("\x1b[<{code};1;2M").repeat(rows);
        terminal.send(notches).unwrap();
        until(terminal, &format!("row {next} on top"), |screen| {
            top_row(screen) == Some(next)
        });
        top = next;
    }
}

/// Waits until the session's rows are drawn selected down to column `last`
/// of the line's last row, and no further.
fn selects_through(terminal: &Terminal, last: usize) {
    let rows: Vec<_> = (1..28).map(|row| (row, 0, 119)).collect();
    selects(terminal, false, &[&rows[..], &[(28, 0, last)]].concat());
}

/// Clicks the left button `click` times at host cell (`row`, `column`), in
/// one write.
fn click(terminal: &mut Terminal, click: Click, row: usize, column: usize) {
    let (left, none) = (MouseButton::Left, MouseModifiers::NONE);
    terminal.click(left, click, none, row, column).unwrap();
}

/// A left press, or with `drag` its drag, at host cell (`row`, `column`),
/// as the host reports it.
fn report(drag: bool, row: usize, column: usize) -> String {
    format!(
        "\x1b[<{};{};{}M",
        [0, 32][usize::from(drag)],
        column + 1,
        row + 1
    )
}

/// The left button's release at host cell (`row`, `column`).
fn release(row: usize, column: usize) -> String {
    format!("\x1b[<0;{};{}m", column + 1, row + 1)
}

/// CLP-04 (Monitor, against a real daemon; #1506): a double click selects
/// a word, a path with its punctuation, across a soft wrap; a triple click
/// selects the logical line across its soft wraps, and its copy ends where
/// the line does. A drag after a double click extends by words and after a
/// triple click by lines. A fourth click is a single click again, and
/// selects nothing. Each click is on another cell than the one before it,
/// so no two writes ever count as one click, however fast they arrive.
#[test]
fn clp_04_a_double_click_selects_a_word_and_a_triple_click_a_line() {
    let package = Package::new();
    configure(&package);
    let mut terminal = monitor(&package, false);
    // A path of 125 characters, which wraps after its 120th, then two
    // short lines.
    let path = format!("~/{}/a-b_c.rs:12", "d".repeat(111));
    let words = format!("\x1b[2J\x1b[H{path} end\r\nalpha beta gamma\r\nlast line\r\nREADY");
    print(&package, &mut terminal, words.as_bytes(), "READY");
    click(&mut terminal, Click::Double, 1, 50);
    selects(&terminal, false, &[(1, 0, 119), (2, 0, 4)]);
    right_click(&mut terminal, 9, 9);
    stores_are(&terminal, &[&path]);
    // From the wrapped row, the same word; then its whole line.
    click(&mut terminal, Click::Double, 2, 2);
    selects(&terminal, false, &[(1, 0, 119), (2, 0, 4)]);
    click(&mut terminal, Click::Triple, 2, 3);
    selects(&terminal, false, &[(1, 0, 119), (2, 0, 119)]);
    right_click(&mut terminal, 9, 9);
    let line = format!("{path} end");
    stores_are(&terminal, &[&path, &line]);
    // A double click on `beta`, its second press held and dragged onto
    // `gamma`, then back onto `alpha`.
    let clicks = |presses: usize, row, column| {
        let click = report(false, row, column) + &release(row, column);
        click.repeat(presses - 1) + &report(false, row, column)
    };
    terminal
        .send(clicks(2, 3, 7) + &report(true, 3, 12))
        .unwrap();
    selects(&terminal, false, &[(3, 6, 15)]);
    terminal.send(report(true, 3, 2) + &release(3, 2)).unwrap();
    selects(&terminal, false, &[(3, 0, 9)]);
    right_click(&mut terminal, 9, 9);
    stores_are(&terminal, &[&path, &line, "alpha beta"]);
    // A triple click on the second line, dragged onto the third.
    terminal
        .send(clicks(3, 3, 3) + &report(true, 4, 1))
        .unwrap();
    selects(&terminal, false, &[(3, 0, 119), (4, 0, 119)]);
    terminal.send(release(4, 1)).unwrap();
    right_click(&mut terminal, 9, 9);
    let lines = "alpha beta gamma\nlast line";
    stores_are(&terminal, &[&path, &line, "alpha beta", lines]);
    // Four clicks in one write: the fourth is a single click, which ends
    // the text selection the third made and selects nothing.
    click(&mut terminal, Click::Double, 3, 7);
    selects(&terminal, false, &[(3, 6, 9)]);
    terminal.send(clicks(4, 3, 8) + &release(3, 8)).unwrap();
    selects(&terminal, false, &[]);
    right_click(&mut terminal, 9, 9);
    click(&mut terminal, Click::Triple, 4, 0);
    selects(&terminal, false, &[(4, 0, 119)]);
    right_click(&mut terminal, 9, 9);
    stores_are(&terminal, &[&path, &line, "alpha beta", lines, "last line"]);
    assert!(!terminal.screen().contains("[<"), "{}", terminal.screen());
    finish(&package);
}

/// Presses and releases the left button once at host cell (`row`,
/// `column`).
fn left_click(terminal: &mut Terminal, row: usize, column: usize) {
    click(terminal, Click::Single, row, column);
}

/// A fresh screen: `one two`, `three four` and `marker`, which no screen
/// before it showed.
fn fresh(package: &Package, terminal: &mut Terminal, marker: &str) {
    let screen = format!("\x1b[2J\x1b[Hone two\r\nthree four\r\n{marker}");
    print(package, terminal, screen.as_bytes(), marker);
}

/// Drags over `four` on host row `row`, and waits until it is drawn
/// selected. A click on another cell comes first, so the drag's press is
/// never the second click of a double click, however soon it follows a
/// press on the same cell.
fn select_four(terminal: &mut Terminal, row: usize) {
    left_click(terminal, row + 9, 40);
    drag(terminal, MouseModifiers::NONE, ((row, 6), (row, 9)));
    selects(terminal, false, &[(row, 6, 9)]);
}

/// Opens the command palette with its key, a command key, and closes it
/// with Escape: neither reaches the session.
fn palette(terminal: &mut Terminal) {
    const PALETTE: &str = "Type a command";
    terminal.send("\x10").unwrap();
    until(terminal, "the command palette", |screen| {
        screen.contains(PALETTE)
    });
    terminal.send("\x1b\x1b[I").unwrap();
    until(terminal, "the command palette to close", |screen| {
        !screen.contains(PALETTE)
    });
}

/// CLP-04, TRM-04 and TRM-05 (Monitor, against a real daemon; #1506): the
/// wheel, a command key and output that only scrolls keep a text selection
/// on its lines, into history. A key that reaches the session, which still
/// gets it, a rewritten selected cell, any left click, a resize, a switch
/// of session and its lines leaving history each end it, and a right-click
/// after any of them copies nothing.
#[test]
fn clp_04_a_text_selection_lasts_until_it_means_nothing() {
    let package = Package::new();
    configure_with(
        &package,
        "chrome = false\n",
        "monitor.limits.history.max_rows = 200\n",
    );
    let mut terminal = monitor(&package, false);
    let filler: String = (1..=40).map(|line| format!("fill {line}\r\n")).collect();
    print(&package, &mut terminal, filler.as_bytes(), "fill 40");
    fresh(&package, &mut terminal, "FIRST");
    select_four(&mut terminal, 2);

    // The wheel scrolls history a row and back: the same cells of the
    // same line stay selected.
    terminal.mouse(Mouse::WheelUp, 5, 5).unwrap();
    selects(&terminal, false, &[(3, 6, 9)]);
    terminal.mouse(Mouse::WheelDown, 5, 5).unwrap();
    selects(&terminal, false, &[(2, 6, 9)]);
    // A command key: the palette opens and Escape closes it.
    palette(&mut terminal);
    assert_eq!(selected(&terminal, false), [(2, 6), (2, 7), (2, 8), (2, 9)]);
    // Output that scrolls one row moves it up with its line.
    print(
        &package,
        &mut terminal,
        b"\x1b[29;1H\r\nSCROLLED",
        "SCROLLED",
    );
    selects(&terminal, false, &[(1, 6, 9)]);
    right_click(&mut terminal, 9, 9);
    stores_are(&terminal, &["four"]);
    selects(&terminal, false, &[]);

    // A key that reaches the session ends it, and the session gets the key.
    select_four(&mut terminal, 1);
    terminal.send("Q").unwrap();
    selects(&terminal, false, &[]);
    shows(&mut terminal, "SCROLLEDQ");
    right_click(&mut terminal, 9, 9);
    // The program rewrites a selected cell.
    select_four(&mut terminal, 1);
    print(
        &package,
        &mut terminal,
        b"\x1b[1;8HO\x1b[29;20HREWRITTEN",
        "REWRITTEN",
    );
    selects(&terminal, false, &[]);
    assert!(terminal.row(1).starts_with("three fOur"));
    right_click(&mut terminal, 9, 9);
    // Any left click.
    fresh(&package, &mut terminal, "SECOND");
    select_four(&mut terminal, 2);
    left_click(&mut terminal, 15, 15);
    selects(&terminal, false, &[]);
    right_click(&mut terminal, 9, 9);
    // A resize.
    select_four(&mut terminal, 2);
    terminal.resize(ROWS + 1, COLS).unwrap();
    selects(&terminal, false, &[]);
    right_click(&mut terminal, 9, 9);
    // The session takes each resize before the next step. A resize ends a
    // text selection twice: when the host tells the monitor, and when the
    // session's view takes its new size, which the daemon may give it any
    // time later. What the session printed meanwhile shows on the host all
    // the same, so that is no sign; its own size is, and what it prints
    // after saying it comes at that size. A drag begun before the view was
    // sized selects nothing that lasts (#2035). The first size is waited
    // for too: the second is the one the session had before.
    sized(&package, "Text", ROWS, COLS);
    terminal.resize(ROWS, COLS).unwrap();
    sized(&package, "Text", ROWS - 1, COLS);

    // Another session selected, and this one again.
    fresh(&package, &mut terminal, "THIRD");
    select_four(&mut terminal, 2);
    let other = "printf '\\033]2;Other\\007'; until [ -e \"$HOME/finish\" ]; do sleep 0.05; done";
    let args = ["exec", "--detached", "/bin/bash", "-c", other];
    let output = scripted_to(&package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    // The next session, or the previous one: whichever the other is.
    let top = |terminal: &Terminal, title: &str| terminal.row(0).starts_with(title);
    let mut keys = ["\x1b[1;3B", "\x1b[1;3A"].into_iter().cycle();
    give_up::wait_for("the other session to be selected", || {
        terminal.send(keys.next().unwrap()).unwrap();
        // The palette opens only once the key before it has been acted on.
        palette(&mut terminal);
        top(&terminal, "Other").then_some(())
    });
    give_up::wait_for("this session to be selected again", || {
        terminal.send(keys.next().unwrap()).unwrap();
        palette(&mut terminal);
        top(&terminal, "Text").then_some(())
    });
    shows(&mut terminal, "THIRD");
    assert_eq!(selected(&terminal, false), []);
    right_click(&mut terminal, 9, 9);

    // Output scrolls its line into history, where it stays selected: the
    // copy is whole.
    fresh(&package, &mut terminal, "FOURTH");
    select_four(&mut terminal, 2);
    let lines = |count: usize, marker: &str| {
        let lines: String = (1..=count).map(|line| format!("\r\nline {line}")).collect();
        format!("\x1b[29;1H{lines}\r\n{marker}").into_bytes()
    };
    print(&package, &mut terminal, &lines(100, "HUNDRED"), "HUNDRED");
    right_click(&mut terminal, 9, 9);
    stores_are(&terminal, &["four", "four"]);
    // The history keeps 200 rows: 300 more push its line out, and the
    // text selection is gone with it.
    fresh(&package, &mut terminal, "FIFTH");
    select_four(&mut terminal, 2);
    print(&package, &mut terminal, &lines(300, "GONE"), "GONE");
    right_click(&mut terminal, 9, 9);
    // One last copy comes after every right-click above: none of them
    // wrote anything.
    fresh(&package, &mut terminal, "LAST");
    drag(&mut terminal, MouseModifiers::NONE, ((1, 0), (1, 2)));
    selects(&terminal, false, &[(1, 0, 2)]);
    right_click(&mut terminal, 9, 9);
    stores_are(&terminal, &["four", "four", "one"]);
    finish(&package);
}

/// The host row that shows `text` at its start, once one does.
fn row_of(terminal: &Terminal, text: &str) -> usize {
    give_up::wait_for(&format!("a row starting {text:?}"), || {
        let screen = terminal.screen();
        screen.lines().position(|row| row.starts_with(text))
    })
}

/// CLP-04 and TRM-05 (Monitor, against a real daemon; #1506): a drag held
/// past the top edge of the session scrolls history back, a row at a time
/// with no further report, until its oldest row shows, and the one text
/// selection then spans more than a screen; held past the bottom edge it
/// scrolls forward to the live screen. On the alternate screen a drag held
/// past the edge stays there: nothing scrolls.
#[test]
fn trm_05_a_drag_held_past_an_edge_scrolls_history() {
    let package = Package::new();
    configure_with(&package, "chrome = true\n", "");
    let mut terminal = monitor(&package, false);
    let numbered: Vec<String> = (1..=60).map(|line| format!("L{line:02}")).collect();
    let printed = numbered.join("\r\n") + "\r\nEND";
    print(&package, &mut terminal, printed.as_bytes(), "END");
    let (end, last) = (row_of(&terminal, "█ END"), row_of(&terminal, "█ L60"));
    assert_eq!(end, last + 1, "{}", terminal.screen());
    let top = (0..last)
        .rev()
        .take_while(|row| terminal.row(*row).starts_with("█ L"))
        .last()
        .unwrap();
    let shown = |row: usize| terminal.row(row);
    let first: usize = shown(top)[5..7].parse().unwrap();
    // Press on `L55`, three cells in, and hold the drag on the row above
    // the session's first: past the top edge.
    let pressed = last - 5;
    assert!(shown(pressed).starts_with("█ L55"), "{}", terminal.screen());
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), pressed, 4).unwrap();
    terminal.mouse(Mouse::Drag(left), top - 1, 3).unwrap();
    until(&terminal, "history's oldest row at the top", |screen| {
        screen
            .lines()
            .nth(top)
            .is_some_and(|row| row.starts_with("█ L01"))
    });
    terminal.mouse(Mouse::Release(left), top - 1, 3).unwrap();
    right_click(&mut terminal, top + 2, 9);
    let whole = format!("{}\nL55", numbered[..54].join("\n"));
    stores_are(&terminal, &[&whole[1..]]);
    assert!(
        first > 29,
        "more than a screen: the top row showed L{first}"
    );
    // Scrolled back still: press on `L03` and hold below the session's
    // last row, until the live screen shows.
    let pressed = top + 2;
    assert!(
        terminal.row(pressed).starts_with("█ L03"),
        "{}",
        terminal.screen()
    );
    terminal.mouse(Mouse::Press(left), pressed, 2).unwrap();
    terminal.mouse(Mouse::Drag(left), end + 1, 4).unwrap();
    until(&terminal, "the live screen", |screen| {
        screen
            .lines()
            .nth(end)
            .is_some_and(|row| row.starts_with("█ END"))
    });
    terminal.mouse(Mouse::Release(left), end + 1, 4).unwrap();
    right_click(&mut terminal, top + 2, 9);
    let down = format!("{}\nEND", numbered[2..].join("\n"));
    stores_are(&terminal, &[&whole[1..], &down]);

    // The alternate screen has no history: held past the top, the drag
    // selects up to the first row and nothing scrolls.
    let alternate = b"\x1b[?1049h\x1b[2J\x1b[HALT one\r\nALT two\r\nALTERNATE";
    print(&package, &mut terminal, alternate, "ALTERNATE");
    let one = row_of(&terminal, "█ ALT one");
    assert_eq!(one, top);
    terminal.mouse(Mouse::Press(left), one + 1, 5).unwrap();
    terminal.mouse(Mouse::Drag(left), one - 1, 2).unwrap();
    selects(&terminal, false, &[(one, 2, 117), (one + 1, 2, 5)]);
    terminal.mouse(Mouse::Release(left), one - 1, 2).unwrap();
    right_click(&mut terminal, one + 4, 9);
    stores_are(&terminal, &[&whole[1..], &down, "ALT one\nALT "]);
    assert!(terminal.row(one).starts_with("█ ALT one"));
    finish(&package);
}

/// CLP-04 and TRM-05 (Monitor, against a real daemon; #2029), with chrome
/// off and then with the drawers hidden, where no session frame shows: a
/// drag that reaches the session's first row scrolls history back, a row
/// at a time with no further report, until its oldest row shows, and the
/// one text selection then spans more than a screen; a drag that reaches
/// the session's last row scrolls forward to the live screen. A press on
/// the first row and a drag along it scroll nothing. With the drawers
/// hidden the session's first and last rows are the host's, and a drag
/// has no other way to scroll.
#[test]
fn trm_05_with_no_session_frame_a_drag_to_the_first_or_last_row_scrolls_history() {
    let package = Package::new();
    configure(&package);
    let mut terminal = monitor(&package, false);
    let numbered: Vec<String> = (1..=60).map(|line| format!("L{line:02}")).collect();
    let printed = numbered.join("\r\n") + "\r\nEND";
    print(&package, &mut terminal, printed.as_bytes(), "END");
    // The session's rows are the host's below the status bar.
    let (top, end) = (1, usize::from(ROWS) - 1);
    assert_eq!(row_of(&terminal, "END"), end, "{}", terminal.screen());
    let line = |terminal: &Terminal, row: usize| -> usize {
        let shown = terminal.row(row);
        assert!(shown.starts_with('L'), "{shown:?}");
        shown[1..3].parse().unwrap()
    };
    let oldest_at = |terminal: &Terminal, row: usize| {
        until(terminal, "history's oldest row at the top", |screen| {
            screen
                .lines()
                .nth(row)
                .is_some_and(|shown| shown.starts_with("L01"))
        });
    };
    let live_with = |terminal: &Terminal, last: &str| {
        until(terminal, "the live screen", |screen| {
            screen
                .lines()
                .nth(end)
                .is_some_and(|shown| shown.starts_with(last))
        });
    };
    let left = MouseButton::Left;
    let first = line(&terminal, top);
    assert!(first > 29, "more than a screen: the top row shows L{first}");

    // A press on the first row and a drag along it scroll nothing: the
    // copy is of that row alone.
    terminal.mouse(Mouse::Press(left), top, 0).unwrap();
    terminal.mouse(Mouse::Drag(left), top, 2).unwrap();
    terminal.mouse(Mouse::Release(left), top, 2).unwrap();
    right_click(&mut terminal, 5, 9);
    let along = numbered[first - 1].clone();
    stores_are(&terminal, &[&along]);
    assert_eq!(line(&terminal, top), first);

    // Press ten rows down, three cells in, and hold the drag on the
    // session's first row.
    let pressed = line(&terminal, top + 9);
    terminal.mouse(Mouse::Press(left), top + 9, 2).unwrap();
    terminal.mouse(Mouse::Drag(left), top, 0).unwrap();
    oldest_at(&terminal, top);
    terminal.mouse(Mouse::Release(left), top, 0).unwrap();
    right_click(&mut terminal, 5, 9);
    let back = numbered[..pressed].join("\n");
    stores_are(&terminal, &[&along, &back]);

    // Scrolled back still: press on `L03` and hold the drag on the
    // session's last row, until the live screen shows.
    assert_eq!(line(&terminal, top + 2), 3);
    terminal.mouse(Mouse::Press(left), top + 2, 0).unwrap();
    terminal.mouse(Mouse::Drag(left), end, 2).unwrap();
    live_with(&terminal, "END");
    terminal.mouse(Mouse::Release(left), end, 2).unwrap();
    right_click(&mut terminal, 5, 9);
    let down = format!("{}\nEND", numbered[2..].join("\n"));
    stores_are(&terminal, &[&along, &back, &down]);

    // With the drawers hidden the session's rows are all the host's.
    hide_drawers(&package, &mut terminal, "BOTTOM");
    let pressed = line(&terminal, 9);
    terminal.mouse(Mouse::Press(left), 9, 2).unwrap();
    terminal.mouse(Mouse::Drag(left), 0, 0).unwrap();
    oldest_at(&terminal, 0);
    terminal.mouse(Mouse::Release(left), 0, 0).unwrap();
    right_click(&mut terminal, 5, 9);
    let hidden = numbered[..pressed].join("\n");
    stores_are(&terminal, &[&along, &back, &down, &hidden]);
    assert_eq!(line(&terminal, 2), 3);
    terminal.mouse(Mouse::Press(left), 2, 0).unwrap();
    terminal.mouse(Mouse::Drag(left), end, 2).unwrap();
    live_with(&terminal, "BOTTOM");
    terminal.mouse(Mouse::Release(left), end, 2).unwrap();
    finish(&package);
}

/// CLP-04 (Monitor, against a real daemon; #1506): read-only history, the
/// retained history of a session that ended, selects as a live view does:
/// a drag selects a run and a double click a word, on the highlight's
/// fill, and a right-click copies it.
#[test]
fn clp_04_read_only_history_selects_as_a_live_view_does() {
    let package = Package::new();
    configure(&package);
    let mut terminal = monitor(&package, true);
    fresh(&package, &mut terminal, "ENDING");
    finish(&package);
    shows(&mut terminal, "read-only history");
    // The tab takes the history's first row; `three four` is below it.
    let row = row_of(&terminal, "three four");
    drag(&mut terminal, MouseModifiers::NONE, ((row, 2), (row, 7)));
    selects(&terminal, true, &[(row, 2, 7)]);
    right_click(&mut terminal, row + 5, 9);
    stores_are(&terminal, &["ree fo"]);
    shows(&mut terminal, SENT);
    selects(&terminal, true, &[]);
    click(&mut terminal, Click::Double, row, 8);
    selects(&terminal, true, &[(row, 6, 9)]);
    right_click(&mut terminal, row + 5, 9);
    stores_are(&terminal, &["ree fo", "four"]);
    assert!(terminal.screen().contains("read-only history"));
}

/// Gives the small sessions drawer the keys, and waits until it has them.
fn to_drawer(terminal: &mut Terminal) {
    terminal.send("\x13").unwrap();
    until(terminal, "the drawer to have the keys", |screen| {
        screen.contains(DRAWER_KEYS)
    });
}

/// What the band says while the small sessions drawer has the keys.
const DRAWER_KEYS: &str = "Keys go to the sessions drawer";

/// CLP-04 and DRW-04 (Monitor, against a real daemon; #1506): while the
/// small sessions drawer has the keys, a click on the session without a
/// drag only moves the keys to the session; a press there with a drag
/// moves the keys and selects, in one gesture. Over a program that takes
/// mouse reports the press moves the keys and nothing of its gesture
/// reaches the program.
#[test]
fn drw_04_a_press_on_the_session_from_the_drawer_moves_the_keys_and_selects() {
    let package = Package::new();
    configure_with(&package, "chrome = true\nsessions_drawer = \"small\"\n", "");
    let mut terminal = monitor(&package, true);
    fresh(&package, &mut terminal, "DRAWER");
    let row = give_up::wait_for("the session's first row", || {
        let screen = terminal.screen();
        screen.lines().position(|row| row.contains("one two"))
    });
    let left = terminal.row(row).find("one two").unwrap();
    let left = terminal.row(row)[..left].chars().count();
    let drawn = |terminal: &Terminal| selected_from(terminal, true, left);
    to_drawer(&mut terminal);
    // A click without a drag: the keys move, and nothing is selected.
    left_click(&mut terminal, row, left + 5);
    until(&terminal, "the session to have the keys", |screen| {
        !screen.contains(DRAWER_KEYS)
    });
    assert_eq!(drawn(&terminal), []);
    right_click(&mut terminal, row + 5, left + 9);
    // A press and a drag: the keys move, and `two` is selected.
    to_drawer(&mut terminal);
    drag(
        &mut terminal,
        MouseModifiers::NONE,
        ((row, left + 4), (row, left + 6)),
    );
    until(&terminal, "the session to have the keys", |screen| {
        !screen.contains(DRAWER_KEYS)
    });
    let two = [4, 5, 6].map(|column| (row, left + column));
    give_up::wait_for("`two` to be drawn selected", || {
        (drawn(&terminal) == two).then_some(())
    });
    right_click(&mut terminal, row + 5, left + 9);
    stores_are(&terminal, &["two"]);
    // The keys are the session's: its terminal echoes the one typed.
    terminal.send("Q").unwrap();
    shows(&mut terminal, "DRAWERQ");

    // A program that takes mouse reports gets nothing of a gesture that
    // moved the keys, and every report of the next one.
    let taking = b"\x1b[2J\x1b[Hone two\r\n\x1b[?1002h\x1b[?1006hTAKING\r\n";
    print(&package, &mut terminal, taking, "TAKING");
    to_drawer(&mut terminal);
    drag(
        &mut terminal,
        MouseModifiers::NONE,
        ((row, left + 4), (row, left + 6)),
    );
    until(&terminal, "the session to have the keys", |screen| {
        !screen.contains(DRAWER_KEYS)
    });
    left_click(&mut terminal, row, left + 1);
    shows(&mut terminal, "^[[<0;2;1M^[[<0;2;1m");
    let echoed = terminal.screen().matches("^[[<").count();
    assert_eq!(echoed, 2, "{}", terminal.screen());
    assert_eq!(drawn(&terminal), []);
    assert_eq!(stores(&terminal).len(), 1);
    finish(&package);
}

/// CLP-04 and DRW-04 with KEY-14 and DRW-13 (Monitor, against a real
/// daemon; #1506 with #1499 and #1480): a press on the session takes the
/// keys from a drawer that prefix `Tab` gave them, and selects in the same
/// gesture: beside the small drawer, and on a host of 89 columns, where
/// the drawer has the keys and shows collapsed.
///
/// The session's first line is 83 characters: it wraps only once the
/// session has the 80 columns the narrow host leaves it. The host shows it
/// wrapped only once the restoration that resize brought is applied, so
/// with `Controlling` after it the session shows its view again.
#[test]
fn drw_04_a_press_on_the_session_takes_the_keys_prefix_tab_gave_the_drawer() {
    let package = Package::new();
    configure_framed(&package);
    let mut terminal = monitor(&package, true);
    let long = "w".repeat(80) + "END";
    let text = format!("\x1b[2J\x1b[H{long}\r\none two\r\nTABBED");
    print(&package, &mut terminal, text.as_bytes(), "TABBED");
    // Prefix Tab, then a drag over `two`, and a right-click for its copy.
    let press = |terminal: &mut Terminal, copies: &[&str]| {
        let (row, left) = origin(terminal, "one two");
        terminal.send("\x1d\t").unwrap();
        until(terminal, "the drawer to have the keys", |screen| {
            screen.contains(DRAWER_KEYS)
        });
        let ends = ((row, left + 4), (row, left + 6));
        drag(terminal, MouseModifiers::NONE, ends);
        until(terminal, "the session to have the keys", |screen| {
            !screen.contains(DRAWER_KEYS)
        });
        let two = [4, 5, 6].map(|column| (row, left + column));
        give_up::wait_for("`two` to be drawn selected", || {
            (selected_from(terminal, true, left) == two).then_some(())
        });
        right_click(terminal, row + 5, left + 9);
        stores_are(terminal, copies);
    };
    press(&mut terminal, &["two"]);
    assert_eq!(look::small_drawer(&terminal.screen()), Some(SMALL));

    terminal.resize(ROWS, 89).unwrap();
    until(&terminal, "the drawer collapsed by the host", |screen| {
        let wrapped = |line: &str| line.trim_end_matches(['█', ' ']).ends_with("█ END");
        look::blocks(screen).is_some_and(|blocks| blocks.len() == 1)
            && screen.lines().any(wrapped)
            && look::header(screen).contains("Controlling")
    });
    press(&mut terminal, &["two", "two"]);
    assert!(
        look::blocks(&terminal.screen()).is_some(),
        "still collapsed"
    );
    // The keys are the session's: its terminal echoes the one typed.
    terminal.send("Q").unwrap();
    shows(&mut terminal, "TABBEDQ");
    finish(&package);
}
