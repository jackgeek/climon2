//! Text selection and its copy (#1505, #1507;
//! docs/for-humans/behaviour/monitor/text-selection.md) through the
//! packaged product: a drag selects a session's text and a right-click or
//! the Copy selection command copies it to the host, which is the test
//! terminal and records each clipboard store it was asked for; a program
//! that takes mouse reports keeps every press. Nothing here needs a test hook, so every test also
//! runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Color, Mouse, MouseButton, MouseModifiers, Options, Terminal, give_up,
};
use std::{fs, process::Stdio};
use support::{Package, scripted_to};

const ROWS: u16 = 30;
const COLS: u16 = 120;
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
            let top = screen.lines().next().unwrap_or_default();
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
    for (last, copied, by_key) in [(16, true, false), (17, false, false), (17, false, true)] {
        // An earlier refusal's notice has gone before the next is awaited.
        until(&terminal, "no notice", |screen| !screen.contains(TOO_LARGE));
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

/// Waits until the session's rows are drawn selected down to column `last`
/// of the line's last row, and no further.
fn selects_through(terminal: &Terminal, last: usize) {
    let rows: Vec<_> = (1..28).map(|row| (row, 0, 119)).collect();
    selects(terminal, false, &[&rows[..], &[(28, 0, last)]].concat());
}
