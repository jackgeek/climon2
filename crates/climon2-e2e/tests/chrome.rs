//! The band, the session frame, the status bar and hiding the drawers
//! (#855, #1475; docs/for-humans/behaviour/monitor/chrome.md) through the
//! packaged product: the band tops a session framed in half blocks with
//! chrome on, Toggle chrome and Hide all drawers change the session's area
//! and are kept across a restart, a short host shows the bar, a click on
//! the band or the frame never reaches the session, sliding drawers resize
//! the session once per change, and every dialog shares one frame (#1484).
//! Nothing here needs a test hook, so every test also runs against a
//! release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Cell, Color, Mouse, MouseButton, Options, Terminal, dialog::palette as open_palette,
    give_up,
};
use std::{fs, process::Stdio};
use support::{NO_TIPS, Package, scripted_to};

const ROWS: u16 = 30;
const COLS: u16 = 120;
const HINT: &str = "Ctrl+P: Commands";
/// The session's area inside the session frame and its padding.
const FRAMED_ROWS: u16 = ROWS - 5;
const FRAMED_COLS: u16 = COLS - 4;

/// Saves Don't show again and `more` preferences, and gives a loaded host
/// patient deadlines.
fn configure(package: &Package, more: &str) {
    let home = package.isolation.climon2_home();
    fs::write(
        home.join("monitor-preferences.toml"),
        format!("version = 1\nfirst_run_hint_shown = true\n{more}"),
    )
    .unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{NO_TIPS}[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `Alpha`, held at Running, that shows `size` and
/// its terminal's rows and columns each time they change, and appends
/// them to `$HOME/sizes`; with `mouse`, it reports clicks in SGR form and
/// appends every byte it receives to `$HOME/got`. It ends once
/// `$HOME/finish` exists. Returns once it has recorded its first size.
fn session(package: &Package, mouse: bool) {
    let reporting = if mouse {
        "printf '\\033[?1000h\\033[?1006h'; stty raw -echo; cat </dev/tty >\"$HOME/got\" & "
    } else {
        ""
    };
    let recorder = support::recorder::sizes_loop("size", "echo \"$s\" >> \"$HOME/sizes\"", "");
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\'; printf '\\033]2;Alpha\\007'; {reporting}{recorder}"
    );
    let args = ["exec", "--detached", "/bin/bash", "-c", &script];
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    // Its own size recorded: a test that counts its resizes leaves that
    // first one out, so no monitor may size the session before it.
    let path = package.isolation.home().join("sizes");
    give_up::wait_for("the session's own size", || {
        let sizes = fs::read_to_string(&path).unwrap_or_default();
        sizes.ends_with('\n').then_some(())
    });
}

/// `c2 monitor` on its own host, `rows` by [`COLS`].
fn monitor(package: &Package, rows: u16) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    Terminal::spawn(command, rows, COLS).unwrap()
}

/// Waits until the session has last been sized `rows` by `cols`, and
/// shows it.
fn sized(package: &Package, terminal: &Terminal, (rows, cols): (u16, u16)) {
    let path = package.isolation.home().join("sizes");
    let size = format!("{rows} {cols}");
    give_up::wait_for(&format!("the session to be {size}"), || {
        let sizes = fs::read_to_string(&path).unwrap_or_default();
        let last = sizes.lines().last() == Some(size.as_str());
        (last && terminal.screen().contains(&format!("size {size}"))).then_some(())
    });
}

/// Waits until the host's first `expected.len()` rows are `expected`.
/// Each screen seen on the way is told, for a failure to show.
fn rows_are(terminal: &Terminal, expected: &[String]) {
    let mut last = String::new();
    give_up::wait_for(&format!("the rows {expected:#?}"), || {
        let screen = terminal.screen();
        let rows: Vec<_> = screen.lines().take(expected.len()).collect();
        if screen != last {
            eprintln!("{screen}");
            last.clone_from(&screen);
        }
        (rows == expected).then_some(())
    });
}

/// Waits until the host's top row is `expected`, once any slide ends.
fn top_row_is(terminal: &Terminal, expected: &str) {
    give_up::wait_for(&format!("the top row {expected:?}"), || {
        (terminal.row(0).trim_end() == expected).then_some(())
    });
}

/// The band of Alpha, running and controlled, [`COLS`] wide, with `header`
/// one cell from each end, then the session frame's top edge and padding,
/// in half blocks.
fn framed(header: &str) -> Vec<String> {
    let inner = usize::from(COLS) - 2;
    vec![
        format!(" {header:<inner$} "),
        "▄".repeat(usize::from(COLS)),
        format!("█{:inner$}█", ""),
    ]
}

/// The band of Alpha, running and controlled, and the session frame's
/// top: the header's label, slots and hint (CHR-13).
fn band() -> Vec<String> {
    let slots = format!(
        "{:<5}   {:<18}   {:<15}   {:<8}",
        "Alpha", " Running ", "Controlling", "Direct"
    );
    let width = usize::from(COLS) - 2 - HINT.len();
    framed(&format!("{slots:<width$}{HINT}"))
}

/// The status bar of Alpha, running and controlled, [`COLS`] wide.
fn bar() -> Vec<String> {
    let slots = format!(
        "{:<5}   {:<18}   {:<15}   {:<8}",
        "Alpha", " Running ", "Controlling", "Direct"
    );
    let width = usize::from(COLS) - HINT.len();
    vec![format!("{slots:<width$}{HINT}")]
}

/// Runs the command named `name` from the command palette.
fn palette(terminal: &mut Terminal, name: &str) {
    terminal.send("\x10").unwrap();
    give_up::wait_for("the command palette", || {
        open_palette(&terminal.screen()).map(|_| ())
    });
    terminal.send(format!("{name}\r")).unwrap();
    give_up::wait_for("the command palette to close", || {
        open_palette(&terminal.screen()).is_none().then_some(())
    });
}

/// Exits the monitor with prefix+x.
fn exited(mut terminal: Terminal) {
    terminal.send("\x1dx").unwrap();
    assert_eq!(terminal.wait_exit().unwrap(), 0);
}

/// Ends the session and checks the package is left clean.
fn finished(package: &Package) {
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let sessions = package.isolation.climon2_home().join("sessions");
    give_up::wait_for("the session to end", || {
        let entries = fs::read_dir(&sessions).ok()?;
        let live = entries
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "pty"));
        (!live).then_some(())
    });
    package.assert_clean();
}

fn preferences(package: &Package) -> String {
    let home = package.isolation.climon2_home();
    fs::read_to_string(home.join("monitor-preferences.toml")).unwrap()
}

/// CHR-01, CHR-02, CHR-03, CHR-13 and TRM-03 (Monitor, #855, #1475): with
/// chrome on, the default, the band tops the host: Alpha's label, its
/// status, control and key mode in their slots and the palette hint
/// against the right edge, with no sessions drawer and so no heading.
/// Under it half blocks frame the session, bright black as Alpha has no
/// colour, with one cell of padding: the session's area is the host less
/// the band's row and the frame's four rows and four columns.
#[test]
fn chr_01_the_band_tops_the_framed_session() {
    let package = Package::new();
    configure(&package, "");
    session(&package, false);
    let terminal = monitor(&package, ROWS);
    rows_are(&terminal, &band());
    sized(&package, &terminal, (FRAMED_ROWS, FRAMED_COLS));
    assert_eq!(
        terminal.row(3).trim_end(),
        format!("█ {:<116} █", "size 25 116")
    );
    let bottom = terminal.row(usize::from(ROWS) - 1);
    assert_eq!(bottom.trim_end(), "▀".repeat(usize::from(COLS)));
    exited(terminal);
    finished(&package);
}

/// CHR-01 and REC-02 (Monitor, #1483): once Alpha ends, its history stays,
/// with a tab two cells into the session frame's top edge, bold and
/// reversed in the frame's bright black, that names its outcome, and the
/// control slot reads `Read-only`; none of the history is covered. With
/// chrome off the tab takes the history's top row, and so it does on a
/// host under 8 rows.
#[test]
fn chr_01_a_finished_sessions_history_has_its_tab_and_reads_read_only() {
    let package = Package::new();
    configure(&package, "");
    let script = "printf '\\033]7501;state=working\\033\\\\\\033]2;Alpha\\007first\\nsecond\\n'; \
                  until [ -e \"$HOME/finish\" ]; do sleep 0.05; done; exit 2";
    let args = ["exec", "--detached", "/bin/bash", "-c", script];
    let output = scripted_to(&package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let mut terminal = monitor(&package, ROWS);
    rows_are(&terminal, &band());
    fs::write(package.isolation.home().join("finish"), b"").unwrap();
    let slots = format!(
        "{:<5}   {:<18}   {:<15}   {:<8}",
        "Alpha", " Failed (exit 2) ", "Read-only", "Direct"
    );
    let width = usize::from(COLS) - 2 - HINT.len();
    let mut rows = framed(&format!("{slots:<width$}{HINT}"));
    let tab = " Failed (exit 2) · read-only history ";
    let rest = usize::from(COLS) - 2 - tab.chars().count();
    rows[1] = format!("▄▄{tab}{}", "▄".repeat(rest));
    rows.extend(["first", "second"].map(|line| format!("█ {line:<116} █")));
    rows_are(&terminal, &rows);
    let style = |column| {
        let cell = terminal.cells(1).swap_remove(column);
        (cell.foreground, cell.rendition.bold, cell.rendition.inverse)
    };
    let gray = Color::Ansi(AnsiColor::BrightBlack);
    assert_eq!(style(1), (gray, false, false));
    assert_eq!(style(2), (gray, true, true));
    assert_eq!(style(1 + tab.chars().count()), (gray, true, true));
    assert_eq!(style(2 + tab.chars().count()), (gray, false, false));

    palette(&mut terminal, "Toggle chrome");
    let covered = |terminal: &Terminal| {
        give_up::wait_for("the tab on the history's top row", || {
            let rows = [terminal.row(1), terminal.row(2)];
            (rows[0].trim_end() == tab.trim_end() && rows[1].trim_end() == "second").then_some(())
        });
    };
    covered(&terminal);
    palette(&mut terminal, "Toggle chrome");
    rows_are(&terminal, &rows);
    terminal.resize(7, COLS).unwrap();
    covered(&terminal);
    exited(terminal);
    package.assert_clean();
}

/// CHR-03 (Monitor, #855, #1475): Toggle chrome, from the palette, shows
/// the status bar with the same slots and no frame, and resizes the
/// session to the host less one row; the choice is saved and a restart
/// keeps it. Toggled back on, a host under 8 rows shows the bar at once,
/// with no frame, 8 rows the band and the frame again, and under 4 rows
/// only that the terminal is too small.
#[test]
fn chr_03_toggle_chrome_shows_the_status_bar_and_is_kept() {
    let package = Package::new();
    configure(&package, "");
    session(&package, false);
    let mut terminal = monitor(&package, ROWS);
    rows_are(&terminal, &band());
    palette(&mut terminal, "Toggle chrome");
    rows_are(&terminal, &bar());
    sized(&package, &terminal, (ROWS - 1, COLS));
    exited(terminal);
    assert!(preferences(&package).contains("chrome = false"));

    let mut terminal = monitor(&package, ROWS);
    rows_are(&terminal, &bar());
    sized(&package, &terminal, (ROWS - 1, COLS));
    palette(&mut terminal, "Toggle chrome");
    rows_are(&terminal, &band());
    terminal.resize(7, COLS).unwrap();
    rows_are(&terminal, &bar());
    sized(&package, &terminal, (6, COLS));
    terminal.resize(8, COLS).unwrap();
    rows_are(&terminal, &band());
    sized(&package, &terminal, (3, FRAMED_COLS));
    terminal.resize(3, COLS).unwrap();
    give_up::wait_for("the too-small screen", || {
        terminal
            .row(0)
            .starts_with("Terminal too small")
            .then_some(())
    });
    exited(terminal);
    assert!(preferences(&package).contains("chrome = true"));
    finished(&package);
}

/// CHR-04 (Monitor, #855): Hide all drawers (Ctrl+O) gives the session
/// the whole host and is saved, so a restart starts hidden; Ctrl+O again
/// brings the drawer back. The sessions list opened while hidden brings
/// nothing back: the session's own first row shows over it and once it
/// closes, and the session is never resized (owner decision of 2026-12-25).
#[test]
fn chr_04_hide_all_drawers_gives_the_session_the_whole_host() {
    let package = Package::new();
    configure(&package, "");
    session(&package, false);
    let mut terminal = monitor(&package, ROWS);
    rows_are(&terminal, &band());
    terminal.send("\x0f").unwrap();
    sized(&package, &terminal, (ROWS, COLS));
    // The session is resized first; then the drawer slides away (#860).
    top_row_is(&terminal, "size 30 120");
    exited(terminal);
    assert!(preferences(&package).contains("drawers_hidden = true"));

    let mut terminal = monitor(&package, ROWS);
    sized(&package, &terminal, (ROWS, COLS));
    terminal.send("\x0f").unwrap();
    rows_are(&terminal, &band());
    sized(&package, &terminal, (FRAMED_ROWS, FRAMED_COLS));
    terminal.send("\x0f").unwrap();
    sized(&package, &terminal, (ROWS, COLS));
    top_row_is(&terminal, "size 30 120");
    let path = package.isolation.home().join("sizes");
    let sizes = || fs::read_to_string(&path).unwrap();
    let before = sizes();
    terminal.send("\x07").unwrap();
    give_up::wait_for("the sessions list over the session", || {
        let screen = terminal.screen();
        let large = support::drawer::large(&screen).is_some();
        (large && screen.starts_with("size 30 120")).then_some(())
    });
    terminal.send("\x1b\x1b[I").unwrap();
    give_up::wait_for("the session alone", || {
        let screen = terminal.screen();
        let any = support::drawer::any(&screen);
        (!any && screen.starts_with("size 30 120")).then_some(())
    });
    assert_eq!(sizes(), before, "never resized");
    assert!(preferences(&package).contains("drawers_hidden = true"));
    terminal.send("\x0f").unwrap();
    rows_are(&terminal, &band());
    exited(terminal);
    assert!(preferences(&package).contains("drawers_hidden = false"));
    finished(&package);
}

/// Adds `settings`, dotted keys, to the package's `config.toml`.
fn configured(package: &Package, settings: &str) {
    let path = package.isolation.climon2_home().join("config.toml");
    let config = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{settings}{config}")).unwrap();
}

/// CHR-07 (Monitor, #860): with animations on and off, the status drawer
/// is in place after start-up, gone after Hide all drawers and back after
/// it again, and the session is resized once per change: never at
/// start-up, which sizes it for the drawer from the first. The frames in
/// between are proven by the monitor's pure tests.
#[test]
fn chr_07_start_hide_and_restore_end_in_place_resizing_once_per_change() {
    for settings in ["", "tui.animations = false\n"] {
        let package = Package::new();
        configure(&package, "");
        configured(&package, settings);
        session(&package, false);
        let mut terminal = monitor(&package, ROWS);
        rows_are(&terminal, &band());
        sized(&package, &terminal, (FRAMED_ROWS, FRAMED_COLS));
        terminal.send("\x0f").unwrap();
        sized(&package, &terminal, (ROWS, COLS));
        top_row_is(&terminal, "size 30 120");
        terminal.send("\x0f").unwrap();
        rows_are(&terminal, &band());
        sized(&package, &terminal, (FRAMED_ROWS, FRAMED_COLS));
        let path = package.isolation.home().join("sizes");
        let sizes = fs::read_to_string(&path).unwrap();
        // The detached session had its own size before the monitor sized
        // it.
        let resized: Vec<_> = sizes.lines().skip(1).collect();
        assert_eq!(resized, ["25 116", "30 120", "25 116"], "{settings}");
        exited(terminal);
        finished(&package);
    }
}

/// CHR-06 and INP-05 (Monitor, #855, #1475): a click or wheel notch on the
/// band, the session frame or its padding never reaches the session, while
/// a click on the session's first row does, at the session's own first
/// row and column; a click on the hint opens the command palette.
#[test]
fn chr_06_a_click_on_the_band_or_frame_never_reaches_the_session() {
    let package = Package::new();
    configure(&package, "");
    session(&package, true);
    let mut terminal = monitor(&package, ROWS);
    // Mouse reports are lost until the restoration a resize brings takes
    // input: the band says Controlling again once it does.
    sized(&package, &terminal, (FRAMED_ROWS, FRAMED_COLS));
    rows_are(&terminal, &band());
    let got = package.isolation.home().join("got");
    let left = MouseButton::Left;
    let last = usize::from(ROWS) - 1;
    let right = usize::from(COLS) - 1;
    let chrome = [(0, 40), (1, 40), (2, 40), (5, 0), (5, 1), (5, right - 1)];
    for (row, column) in chrome
        .into_iter()
        .chain([(5, right), (last - 1, 40), (last, 40)])
    {
        terminal.mouse(Mouse::Press(left), row, column).unwrap();
        terminal.mouse(Mouse::Release(left), row, column).unwrap();
        terminal.mouse(Mouse::WheelUp, row, column).unwrap();
    }
    terminal.mouse(Mouse::Press(left), 3, 40).unwrap();
    terminal.mouse(Mouse::Release(left), 3, 40).unwrap();
    let expected = b"\x1b[<0;39;1M\x1b[<0;39;1m";
    give_up::wait_for("the session's click alone", || {
        (fs::read(&got).unwrap_or_default() == expected).then_some(())
    });
    let hint = usize::from(COLS) - 1 - HINT.len();
    terminal.mouse(Mouse::Press(left), 0, hint).unwrap();
    terminal.mouse(Mouse::Release(left), 0, hint).unwrap();
    give_up::wait_for("the command palette", || {
        open_palette(&terminal.screen()).map(|_| ())
    });
    terminal.send("\x1b\x1b[I").unwrap();
    rows_are(&terminal, &band());
    assert_eq!(fs::read(&got).unwrap(), expected);
    exited(terminal);
    finished(&package);
}

/// CHR-14 (Monitor, #856, #1475): `tui.status_bar.items` drives both the
/// band's header and the status bar: the items listed show in the list's
/// order, three spaces apart, at their set widths, a percentage of the
/// header's 118 cells or the bar's 120, and the items left out (control,
/// error) are hidden.
#[test]
fn chr_14_the_status_bar_items_drive_the_drawer_and_the_bar() {
    let package = Package::new();
    configure(&package, "");
    let config = package.isolation.climon2_home().join("config.toml");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str(
        "[[tui.status_bar.items]]\nitem = \"key_mode\"\n\
         [[tui.status_bar.items]]\nitem = \"status\"\nwidth = 12\n\
         [[tui.status_bar.items]]\nitem = \"palette_hint\"\n\
         [[tui.status_bar.items]]\nitem = \"label\"\nwidth = \"5%\"\n",
    );
    fs::write(&config, text).unwrap();
    session(&package, false);
    let mut terminal = monitor(&package, ROWS);
    let slots = format!("{:<6}   {:<12}", "Direct", " Running ");
    rows_are(&terminal, &framed(&format!("{slots}   {HINT}   Alpha")));
    sized(&package, &terminal, (FRAMED_ROWS, FRAMED_COLS));
    palette(&mut terminal, "Toggle chrome");
    let bar = format!("{slots}   {HINT}   {:<6}", "Alpha");
    rows_are(
        &terminal,
        &[format!("{bar:<width$}", width = usize::from(COLS))],
    );
    sized(&package, &terminal, (ROWS - 1, COLS));
    exited(terminal);
    finished(&package);
}

/// The colours a host answers with: a grey foreground on black.
const REPLIES: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [0, 0, 0])];
/// Escape for a dialog, then a focus report that nothing takes: a lone
/// Escape waits for the byte after it.
const ESCAPE: &str = "\x1b\x1b[I";
/// Every dialog: the keys that open it, its title, and its
/// cells across on a host 160 wide.
const DIALOGS: [(&str, &str, Option<usize>); 5] = [
    ("\x10", "", Some(72)),
    (
        "\x02",
        "key bindings · Legacy keys · Prefix Ctrl+5",
        Some(96),
    ),
    ("\x0c", "links", Some(92)),
    ("\x07", "sessions", Some(110)),
    ("\x07\x1b[3~", "Delete session", None),
];

/// `c2 monitor` on its own host, `rows` by `cols`, that answers the colour
/// queries with `colours` and says it takes 24-bit colour while it does.
fn monitor_on(
    package: &Package,
    (rows, cols): (u16, u16),
    colours: &'static [(usize, [u8; 3])],
) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    if !colours.is_empty() {
        command.env("COLORTERM", "truecolor");
    }
    let options = Options {
        colours,
        ..Options::default()
    };
    Terminal::spawn_with(command, rows, cols, options).unwrap()
}

/// Where a whole rounded box shows on `screen`: its row, column, cells
/// across and rows. The one whose top edge says `title`, or has none.
fn framed_at(screen: &str, title: &str) -> Option<[usize; 4]> {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    let top = match title {
        "" => "╭──".to_owned(),
        title => format!("╭─ {title} ─"),
    };
    let top: Vec<char> = top.chars().collect();
    let (row, left) = lines.iter().enumerate().find_map(|(row, line)| {
        let at = line.windows(top.len()).position(|cells| cells == top)?;
        Some((row, at))
    })?;
    let right = lines[row][left..].iter().position(|cell| *cell == '╮')? + left;
    let sides = |line: &&Vec<char>| matches!((line[left], line[right]), ('│', '│') | ('├', '┤'));
    let inside = lines[row + 1..].iter().take_while(sides).count();
    let last = lines.get(row + 1 + inside)?;
    let whole = (last[left], last[right]) == ('╰', '╯');
    whole.then_some([row, left, right + 1 - left, inside + 2])
}

/// Opens the dialog titled `title` with `keys`, and gives where it shows
/// once it is whole at its place in the middle of a `rows` by `cols` host.
fn centred(
    terminal: &mut Terminal,
    (keys, title): (&str, &str),
    (rows, cols): (u16, u16),
) -> [usize; 4] {
    terminal.send(keys).unwrap();
    let (rows, cols) = (usize::from(rows), usize::from(cols));
    give_up::wait_for(&format!("the dialog {title:?} in the middle"), || {
        let placed = framed_at(&terminal.screen(), title)?;
        let [row, left, width, height] = placed;
        let middle = ((rows - height) / 2).max(1);
        ((row, left) == (middle, (cols - width) / 2)).then_some(placed)
    })
}

/// Closes the dialog titled `title`, and any it was opened over.
fn closes(terminal: &mut Terminal, title: &str) {
    if title == "Delete session" {
        terminal.send(ESCAPE).unwrap();
        gone(terminal, title);
    }
    terminal.send(ESCAPE).unwrap();
    give_up::wait_for("no dialog", || {
        (!terminal.screen().contains(['╭', '╮', '╰'])).then_some(())
    });
}

fn gone(terminal: &Terminal, title: &str) {
    give_up::wait_for(&format!("{title:?} gone"), || {
        (!terminal.screen().contains(title)).then_some(())
    });
}

/// CHR-11, KEY-07, LNK-02 and DRW-02 (Monitor, #1484): every dialog is a
/// box in one gray rounded line, its bold title in the top edge, centred on
/// the host with the band above it unchanged, no wider than its cap: the
/// line is the foreground 35% into the background on a host that reports
/// both and takes 24-bit colour, and bright black on one that does not.
#[test]
fn chr_11_every_dialog_is_centred_in_one_gray_rounded_line() {
    let package = Package::new();
    configure(&package, "");
    session(&package, false);
    let host = (ROWS, 160);
    for (colours, gray) in [
        (REPLIES, Color::Rgb(130, 130, 130)),
        (&[], Color::Ansi(AnsiColor::BrightBlack)),
    ] {
        let mut terminal = monitor_on(&package, host, colours);
        sized(&package, &terminal, (FRAMED_ROWS, 156));
        let band = give_up::wait_for("control of the session", || {
            Some(terminal.row(0)).filter(|band| band.contains("Controlling"))
        });
        for (keys, title, width) in DIALOGS {
            let [row, left, across, height] = centred(&mut terminal, (keys, title), host);
            assert!(
                width.is_none_or(|width| width == across),
                "{title}: {across}"
            );
            assert_eq!(terminal.row(0), band, "{title} is over the band");
            let edges = [(0, 0), (0, across - 1), (1, 0), (height - 1, across - 1)];
            for (down, along) in edges {
                let cell = &terminal.cells(row + down)[left + along];
                assert_eq!(cell.foreground, gray, "{title}: {cell:?}");
            }
            let top = terminal.cells(row);
            for cell in &top[left + 3..left + 3 + title.chars().count()] {
                let bold = cell.text == " " || cell.rendition.bold;
                assert!(
                    bold && cell.foreground == Color::Default,
                    "{title}: {cell:?}"
                );
            }
            closes(&mut terminal, title);
        }
        exited(terminal);
    }
    finished(&package);
}

/// CHR-11 (Monitor, #1484): on a host narrower than its cap a dialog
/// leaves one cell on each side; on one too small for that it fills the
/// area under the band; and below 4 rows the too-small screen replaces it.
#[test]
fn chr_11_a_dialog_gives_way_to_a_small_host_but_never_covers_the_band() {
    let package = Package::new();
    configure(&package, "");
    session(&package, false);
    let host = (12, 60);
    let mut terminal = monitor_on(&package, host, &[]);
    terminal.wait_for_text("Controlling").unwrap();
    for (keys, title, _) in &DIALOGS[..2] {
        let placed = centred(&mut terminal, (keys, title), host);
        let height = if title.is_empty() { 10 } else { 9 };
        assert_eq!(placed[1..], [1, 58, height], "{title}");
        closes(&mut terminal, title);
    }
    terminal.send("\x10").unwrap();
    give_up::wait_for("the palette", || open_palette(&terminal.screen()));
    terminal.resize(9, 40).unwrap();
    give_up::wait_for("the palette under the band", || {
        let placed = framed_at(&terminal.screen(), "");
        (placed == Some([1, 0, 40, 8])).then_some(())
    });
    terminal.resize(3, 40).unwrap();
    give_up::wait_for("the too-small screen alone", || {
        let screen = terminal.screen();
        let alone = screen.starts_with("Terminal too small") && !screen.contains('╭');
        alone.then_some(())
    });
    terminal.resize(ROWS, COLS).unwrap();
    give_up::wait_for("the palette again", || open_palette(&terminal.screen()));
    closes(&mut terminal, "");
    exited(terminal);
    finished(&package);
}

/// CHR-08 (Monitor, #1484): with chrome off no dialog has a line: each has
/// a bold heading on the tint, and the palette its field alone.
#[test]
fn chr_08_without_chrome_dialogs_have_a_bold_heading_and_no_line() {
    let package = Package::new();
    configure(&package, "chrome = false\n");
    session(&package, false);
    let mut terminal = monitor_on(&package, (ROWS, COLS), REPLIES);
    sized(&package, &terminal, (ROWS - 1, COLS));
    // 8% of the way from black to the foreground.
    let tint = Color::Rgb(16, 16, 16);
    for (keys, title, _) in DIALOGS {
        terminal.send(keys).unwrap();
        give_up::wait_for(&format!("{title:?} on the tint"), || {
            let screen = terminal.screen();
            assert!(!screen.contains(['╭', '├', '╰']), "a line:\n{screen}");
            if title.is_empty() {
                return open_palette(&screen).map(|_| ());
            }
            let headed = |row: usize| {
                let cells = terminal.cells(row);
                let bold = |cell: &&Cell| cell.rendition.bold && cell.background == tint;
                let heading: String = cells
                    .iter()
                    .filter(|cell| cell.text == " " || bold(cell))
                    .map(|cell| cell.text.as_str())
                    .collect();
                heading.trim() == title
            };
            (1..usize::from(ROWS)).any(headed).then_some(())
        });
        if title == "Delete session" {
            terminal.send(ESCAPE).unwrap();
            gone(&terminal, title);
        }
        terminal.send(ESCAPE).unwrap();
        give_up::wait_for("the session alone", || {
            let mut cells = (1..usize::from(ROWS)).flat_map(|row| terminal.cells(row));
            (!cells.any(|cell| cell.background == tint)).then_some(())
        });
    }
    exited(terminal);
    finished(&package);
}

/// The colours of a host with a light foreground on a gray background,
/// which a darkened cell differs from.
const GRAY: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [100, 100, 100])];

fn gray(level: u8) -> Color {
    Color::Rgb(level, level, level)
}

/// A host cell the test looks at: its row and column.
type At = (usize, usize);

/// Clicks the left button on `(row, column)`.
fn click(terminal: &mut Terminal, (row, column): At) {
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), row, column).unwrap();
    terminal.mouse(Mouse::Release(left), row, column).unwrap();
}

/// Waits until the backgrounds of `at` are `wanted`, whole frames only.
fn backgrounds(terminal: &Terminal, at: &[At], wanted: &[Color]) {
    let mut last = Vec::new();
    give_up::wait_for(&format!("the backgrounds {wanted:?} at {at:?}"), || {
        let shown = at.iter().map(|(row, column)| {
            let cells = terminal.cells(*row);
            cells.get(*column).map(|cell| cell.background)
        });
        let shown: Vec<_> = shown.collect();
        if shown != last {
            eprintln!("{shown:?}");
            last.clone_from(&shown);
        }
        let wanted = wanted.iter().copied().map(Some);
        shown.into_iter().eq(wanted).then_some(())
    });
}

/// The band's hint, and the session at the left of every dialog on a host
/// 160 wide.
const BAND: At = (0, 150);
const BESIDE: At = (10, 5);

/// CHR-11 and INP-05 (Monitor, #1485): on a host that reports its colours
/// and takes 24-bit colour, every cell behind a dialog, the band included,
/// is half way to black, and behind the Delete confirmation, over the
/// sessions list, 40% further; on a host that does neither nothing darkens.
/// On both, the wheel over the backdrop does nothing, and a click on it, on
/// the session or on the band's hint, closes the dialog and does nothing
/// else: the session receives none of it, and the hint opens no palette. A
/// click once no dialog is open reaches the session.
#[test]
fn chr_11_a_click_on_the_dark_backdrop_closes_the_dialog_and_nothing_else() {
    let package = Package::new();
    configure(&package, "");
    session(&package, true);
    let host = (ROWS, 160);
    let got = package.isolation.home().join("got");
    let mut expected: Vec<u8> = Vec::new();
    for (colours, half, both) in [
        (GRAY, gray(50), gray(30)),
        (&[], Color::Default, Color::Default),
    ] {
        let mut terminal = monitor_on(&package, host, colours);
        sized(&package, &terminal, (FRAMED_ROWS, 156));
        give_up::wait_for("control of the session", || {
            terminal.row(0).contains("Controlling").then_some(())
        });
        let light = [Color::Default; 2];
        for (keys, title, _) in DIALOGS {
            for outside in [BESIDE, BAND] {
                let [row, left, ..] = centred(&mut terminal, (keys, title), host);
                let asking = title == "Delete session";
                let dark = [half, both][usize::from(asking)];
                backgrounds(&terminal, &[BESIDE, BAND], &[dark; 2]);
                let own = terminal.cells(row)[left].background;
                assert!(
                    ![half, both].contains(&own) || colours.is_empty(),
                    "{own:?}"
                );
                terminal
                    .mouse(Mouse::WheelDown, BESIDE.0, BESIDE.1)
                    .unwrap();
                click(&mut terminal, outside);
                gone_from(&terminal, title);
                if asking {
                    // Cancelled, back to the list it was over.
                    backgrounds(&terminal, &[BESIDE, BAND], &[half; 2]);
                    give_up::wait_for("the sessions list", || {
                        framed_at(&terminal.screen(), "sessions")
                    });
                    click(&mut terminal, outside);
                    gone_from(&terminal, "sessions");
                }
                backgrounds(&terminal, &[BESIDE, BAND], &light);
                let screen = terminal.screen();
                assert!(open_palette(&screen).is_none(), "{title:?}\n{screen}");
            }
        }
        // The session starts at row 3 and column 2.
        click(&mut terminal, BESIDE);
        expected.extend(b"\x1b[<0;4;8M\x1b[<0;4;8m");
        let mut last = Vec::new();
        give_up::wait_for("the session's own click alone", || {
            last = fs::read(&got).unwrap_or_default();
            (last == expected).then_some(())
        });
        exited(terminal);
    }
    finished(&package);
}

/// Waits until the dialog titled `title` has gone from the host.
fn gone_from(terminal: &Terminal, title: &str) {
    give_up::wait_for(&format!("the dialog {title:?} gone"), || {
        framed_at(&terminal.screen(), title).is_none().then_some(())
    });
}
