//! Text selection and its copy (#1505;
//! docs/for-humans/behaviour/monitor/text-selection.md) through the
//! packaged product: a drag selects a session's text and a right-click
//! copies it to the host, which is the test terminal and records each
//! clipboard store it was asked for; a program that takes mouse reports
//! keeps every press. Nothing here needs a test hook, so every test also
//! runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Color, Mouse, MouseButton, MouseModifiers, Options, Terminal, give_up, look,
};
use std::{fs, process::Stdio};
use support::{Package, scripted_to};

const ROWS: u16 = 30;
const COLS: u16 = 120;
/// The small sessions drawer's default width on this host.
const SMALL: usize = 30;
const SENT: &str = "Sent to your terminal's clipboard";
const TOO_LARGE: &str = "Selection too large to copy (over 64 KiB)";

/// A host that answers its default colours: gray on black.
const ANSWERS: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [0, 0, 0])];
/// On that host, black moved 22% toward the gray: the highlight's fill.
const FILL: Color = Color::Rgb(44, 44, 44);

/// Chrome off, so the session's rows are the host's below the status bar,
/// and patient deadlines.
fn configure(package: &Package) {
    let home = package.isolation.climon2_home();
    let preferences = "version = 1\nfirst_run_hint_shown = true\nchrome = false\n";
    fs::write(home.join("monitor-preferences.toml"), preferences).unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `Text` that prints whatever `$HOME/print` holds,
/// then removes it, until `$HOME/finish` exists. It reads nothing, so its
/// terminal echoes whatever is sent to it, an Escape as `^[`.
fn session(package: &Package) {
    let script = "printf '\\033]7501;state=working\\033\\\\\\033]2;Text\\007'; \
         until [ -e \"$HOME/finish\" ]; do \
         if [ -e \"$HOME/print\" ]; then cat \"$HOME/print\"; rm \"$HOME/print\"; fi; \
         sleep 0.05; done";
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Has the session print `bytes`, once it has printed what it was given
/// before, and waits until the host shows `marker`.
fn print(package: &Package, terminal: &mut Terminal, bytes: &[u8], marker: &str) {
    let home = package.isolation.home();
    let pending = home.join("print");
    give_up::wait_for("the session to print", || (!pending.exists()).then_some(()));
    let staged = home.join("print.new");
    fs::write(&staged, bytes).unwrap();
    fs::rename(staged, pending).unwrap();
    shows(terminal, marker);
}

/// Waits until the host's screen is as `wanted` says; each screen it shows
/// meanwhile is printed, for a failure to be read from.
fn until(terminal: &Terminal, what: &str, wanted: impl Fn(&str) -> bool) {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("waiting for {what}:\n{screen}");
            last = screen;
        }
        wanted(&last).then_some(())
    });
}

/// Waits until the host shows `text`.
fn shows(terminal: &mut Terminal, text: &str) {
    until(terminal, text, |screen| screen.contains(text));
}

/// `c2 monitor` on a host that answers its colours or not, once it shows
/// the session, selected and controlled.
fn monitor(package: &Package, answers: bool) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    command.env("COLORTERM", "truecolor");
    let options = Options {
        colours: [&[][..], ANSWERS][usize::from(answers)],
        ..Options::default()
    };
    let mut terminal = Terminal::spawn_with(command, ROWS, COLS, options).unwrap();
    session(package);
    terminal
        .wait_for_screen(|screen| {
            let top = look::header(screen);
            top.starts_with("Text") && top.contains("Controlling")
        })
        .unwrap_or_else(|_| panic!("never controlled:\n{}", terminal.screen()));
    terminal
}

/// The clipboard stores the host was asked for, in order.
fn stores(terminal: &Terminal) -> Vec<String> {
    let requests = terminal.host_requests();
    let stores = requests
        .into_iter()
        .filter(|request| request.starts_with("ClipboardStore"));
    stores.collect()
}

/// Waits until the host has been asked for exactly `expected` stores.
fn stores_are(terminal: &Terminal, expected: &[&str]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|text| format!("ClipboardStore(Clipboard, {text})"))
        .collect();
    give_up::wait_for("the expected clipboard stores", || {
        (stores(terminal) == expected).then_some(())
    });
}

/// Presses the left button at host cell `from`, row first, with
/// `modifiers` held, drags to `to` and releases.
fn drag(
    terminal: &mut Terminal,
    modifiers: MouseModifiers,
    (from, to): ((usize, usize), (usize, usize)),
) {
    let left = MouseButton::Left;
    for (action, (row, column)) in [
        (Mouse::Press(left), from),
        (Mouse::Drag(left), to),
        (Mouse::Release(left), to),
    ] {
        terminal.mouse_with(action, modifiers, row, column).unwrap();
    }
}

/// Clicks the right button at host cell (`row`, `column`).
fn right_click(terminal: &mut Terminal, row: usize, column: usize) {
    let right = MouseButton::Right;
    terminal.mouse(Mouse::Press(right), row, column).unwrap();
    terminal.mouse(Mouse::Release(right), row, column).unwrap();
}

/// The host cells of the session's rows drawn as selected text, row
/// first: on the fill where the host `answers` its colours, otherwise
/// reversed.
fn selected(terminal: &Terminal, answers: bool) -> Vec<(usize, usize)> {
    let mut selected = Vec::new();
    for row in 1..usize::from(ROWS) {
        for (column, cell) in terminal.cells(row).iter().enumerate() {
            let marked = [cell.rendition.inverse, cell.background == FILL][usize::from(answers)];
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

/// Ends the session and waits until its metadata is gone.
fn finish(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    let left = || {
        fs::read_dir(&sessions).map_or(0, |entries| {
            entries
                .filter(|entry| {
                    let path = entry.as_ref().unwrap().path();
                    path.extension().is_some_and(|extension| extension == "pty")
                })
                .count()
        })
    };
    give_up::wait_for("the session to end", || (left() == 0).then_some(()));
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

/// CLP-04 (Monitor, against a real daemon; #1505): a text selection made
/// across history, by scrolling while the button is held, copies whole at
/// 65,536 bytes; one byte more writes nothing, and the notice says the
/// text selection is too large.
#[test]
fn clp_04_a_copy_over_64_kib_writes_nothing() {
    let package = Package::new();
    configure(&package);
    let mut terminal = monitor(&package, false);
    // One line of 65,538 characters: 546 full rows and one of 18.
    let most = "x".repeat(65_536);
    let line = format!("\x1b[2J\x1b[HA{most}B\r\nBOTTOM");
    print(&package, &mut terminal, line.as_bytes(), "BOTTOM");
    assert!(
        terminal
            .row(28)
            .starts_with(&format!("{}B ", "x".repeat(17)))
    );
    let mut written = Vec::new();
    for (last, copied) in [(16, true), (17, false)] {
        let back = "\x1b[<64;1;2M".repeat(600);
        terminal.send(back).unwrap();
        // Whatever the history holds above it, the line's first row shows.
        let first = |screen: &str| screen.lines().position(|row| row.starts_with("Ax"));
        until(&terminal, "the line's first row", |screen| {
            first(screen).is_some()
        });
        let top = first(&terminal.screen()).unwrap();
        let left = MouseButton::Left;
        terminal.mouse(Mouse::Press(left), top, 1).unwrap();
        terminal.send("\x1b[<65;1;2M".repeat(600)).unwrap();
        shows(&mut terminal, "BOTTOM");
        terminal.mouse(Mouse::Drag(left), 28, last).unwrap();
        terminal.mouse(Mouse::Release(left), 28, last).unwrap();
        selects_through(&terminal, last);
        right_click(&mut terminal, 5, 5);
        if copied {
            written.push(most.as_str());
            shows(&mut terminal, SENT);
        } else {
            shows(&mut terminal, TOO_LARGE);
        }
        stores_are(&terminal, &written);
    }
    assert!(!terminal.screen().contains("[<"), "{}", terminal.screen());
    finish(&package);
}

/// Waits until the session's rows are drawn selected down to column `last`
/// of the line's last row, and no further.
fn selects_through(terminal: &Terminal, last: usize) {
    let rows: Vec<_> = (1..28).map(|row| (row, 0, 119)).collect();
    selects(terminal, false, &[&rows[..], &[(28, 0, last)]].concat());
}
