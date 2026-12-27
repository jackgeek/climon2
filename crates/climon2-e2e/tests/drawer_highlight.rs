//! The highlight and the drawer focus cue (#1477;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md, "What a row
//! shows", and chrome.md, "Fill and brighten") through the packaged
//! product: the highlighted row brightened where the host allows and
//! reversed elsewhere, in the small sessions drawer only while it has the
//! keys, where the cue says so; and the highlight never acknowledging.
//! Nothing here needs a test hook, so every test also runs against a
//! release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Cell, Color, Mouse, MouseButton, Options, Terminal,
    drawer::Row,
    give_up,
    look::{self, SmallRow},
};
use std::{fs, process::Stdio};
use support::{NO_TIPS, Package, scripted_to};

const ROWS: u16 = 30;
const COLS: u16 = 120;
/// The drawer's default width: 15% of the host is under the 30 cells it
/// takes at least.
const SMALL: usize = 30;
/// Escape, then a focus report that nothing takes: a lone Escape waits for
/// the byte after it.
const ESCAPE: &str = "\x1b\x1b[I";
/// Forward Delete, as a host sends it.
const DELETE: &str = "\x1b[3~";
const CUE: &str = " Keys go to the sessions drawer · Esc returns to the session ";

/// A host that answers its colours: green, yellow, and gray on black.
const ANSWERS: &[(usize, [u8; 3])] = &[
    (2, [0, 200, 100]),
    (3, [200, 100, 0]),
    (256, [200, 200, 200]),
    (257, [0, 0, 0]),
];
/// On that host, black moved 22% toward the gray, and so `Running`'s fill,
/// `#003c1e`, and yellow; the drawer's tint is 8%.
const BRIGHT: Color = Color::Rgb(44, 44, 44);
const BRIGHT_RUNNING: Color = Color::Rgb(44, 91, 67);
const BRIGHT_YELLOW: Color = Color::Rgb(200, 122, 44);
/// Its yellow behind a dialog, half of the way to black.
const DARK_YELLOW: Color = Color::Rgb(100, 50, 0);
const TINT: Color = Color::Rgb(16, 16, 16);
const YELLOW: Color = Color::Ansi(AnsiColor::Yellow);
const GREEN: Color = Color::Ansi(AnsiColor::Green);

/// Whether chrome is on, and whether the host answers its colours.
#[derive(Clone, Copy, Debug)]
struct Host {
    chrome: bool,
    answers: bool,
}

/// `chrome`, the small drawer open, and `config` besides patient
/// deadlines.
fn configure(package: &Package, chrome: bool, config: &str) {
    let home = package.isolation.climon2_home();
    let preferences = "version = 1\nfirst_run_hint_shown = true\nsessions_drawer = \"small\"\n";
    let preferences = format!("{preferences}chrome = {chrome}\n");
    fs::write(home.join("monitor-preferences.toml"), preferences).unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("{NO_TIPS}[monitor.limits.deadlines]\n{deadlines}\n{config}");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `title`, started with `options`, that reports the
/// state each [`say`] names, `working` first, and ends once `$HOME/finish`
/// exists. A title of one letter shows whole beside `Needs attention`.
fn session(package: &Package, title: &str, options: &[&str]) {
    let script = format!(
        "printf '\\033]7501;state=working\\033\\\\\\033]2;{title}\\007'; \
         until [ -e \"$HOME/finish\" ]; do if [ -e \"$HOME/{title}.say\" ]; then \
         s=$(cat \"$HOME/{title}.say\"); rm \"$HOME/{title}.say\"; \
         printf '\\033]7501;state=%s\\033\\\\' \"$s\"; fi; sleep 0.05; done"
    );
    let command = ["--detached", "/bin/bash", "-c", &script];
    let output = scripted_to(
        package,
        "c2",
        &[&["exec"], options, &command].concat(),
        Stdio::piped(),
    );
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Has the session titled `title` report `state`, and waits until its row,
/// labelled `label`, shows `status`.
fn say(package: &Package, terminal: &Terminal, title: &str, (state, status): (&str, &str)) {
    let home = package.isolation.home();
    let whole = home.join(format!("{title}.whole"));
    fs::write(&whole, state).unwrap();
    fs::rename(whole, home.join(format!("{title}.say"))).unwrap();
    has_status(terminal, title, status);
}

/// The monitor of `package` on `host`, which says it takes 24-bit colour.
fn monitor(package: &Package, host: Host) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    command.env("COLORTERM", "truecolor");
    let colours = [&[][..], ANSWERS][usize::from(host.answers)];
    let options = Options {
        colours,
        ..Options::default()
    };
    Terminal::spawn_with(command, ROWS, COLS, options).unwrap()
}

/// Waits until `shown`; a failure shows the screen.
fn until(terminal: &Terminal, what: &str, shown: impl Fn() -> bool) {
    let mut last = String::new();
    give_up::wait_for(what, || {
        let screen = terminal.screen();
        if screen != last {
            eprintln!("{screen}");
            last = screen;
        }
        shown().then_some(())
    });
}

/// The small drawer's row labelled `label`.
fn row(terminal: &Terminal, label: &str) -> Option<SmallRow> {
    let rows = look::small_rows(&terminal.screen(), SMALL);
    rows.into_iter().find(|row| row.label == label)
}

fn has_status(terminal: &Terminal, label: &str, status: &str) {
    until(terminal, &format!("{label} {status}"), || {
        row(terminal, label).is_some_and(|row| row.status == status)
    });
}

/// Selects the row labelled `label` from the session. A session that is
/// still starting has a row before it has its title.
fn select(terminal: &mut Terminal, label: &str) {
    until(terminal, "both rows, one selected, and the title", || {
        let rows = look::small_rows(&terminal.screen(), SMALL);
        let titled = rows.iter().any(|row| row.label == label);
        rows.len() == 2 && rows.iter().any(|row| row.selected) && titled
    });
    let selected = |terminal: &Terminal| row(terminal, label).is_some_and(|row| row.selected);
    if !selected(terminal) {
        let first = row(terminal, label).unwrap().at == 2;
        let keys = ["\x1b[1;3B", "\x1b[1;3A"][usize::from(first)];
        terminal.send(keys).unwrap();
        until(terminal, &format!("{label} selected"), || {
            selected(terminal)
        });
    }
}

/// How a cell's fill and character are drawn: its background, its
/// foreground and whether it is reversed.
fn drawn(cell: &Cell) -> (Color, Color, bool) {
    (cell.background, cell.foreground, cell.rendition.inverse)
}

/// Whether `label`'s row alone is highlighted in the small drawer, as
/// `host` allows: its three lines inside the margins, its status label in
/// its own style, brightened with them; or, with `label` none, no row.
fn lit(terminal: &Terminal, host: Host, label: Option<&str>) -> bool {
    // With chrome off the last column is the tint's, or the `│` edge.
    let right = SMALL - 1 - usize::from(!host.chrome);
    let resting = [Color::Default, TINT][usize::from(host.answers && !host.chrome)];
    let row = label.and_then(|label| row(terminal, label));
    if row.is_some() != label.is_some() {
        return false;
    }
    let (at, status, framed) = row.map_or((usize::MAX, 0, 0), |row| {
        (row.at, row.status.len() + 2, usize::from(row.selected))
    });
    let solid = label == Some("B");
    // From the first row's first line to the second one's last.
    (2..9).all(|y| {
        terminal
            .cells(y)
            .iter()
            .enumerate()
            .take(SMALL)
            .all(|(x, cell)| {
                let inside = (at..at.saturating_add(3)).contains(&y) && (1..right).contains(&x);
                let end = right - framed;
                let (fill, ink, reversed) = drawn(cell);
                if inside && y == at && (end - status..end).contains(&x) {
                    let label = match (solid, host.answers) {
                        (true, true) => (resting, BRIGHT_YELLOW, true),
                        (true, false) => (resting, YELLOW, true),
                        (false, true) => (BRIGHT_RUNNING, GREEN, false),
                        (false, false) => (resting, GREEN, false),
                    };
                    return (fill, ink, reversed) == label;
                }
                if inside {
                    let wanted = [(resting, true), (BRIGHT, false)][usize::from(host.answers)];
                    return (fill, reversed) == wanted;
                }
                // Another row's solid label is reversed, never brightened,
                // and darkened behind a dialog.
                let solid = [YELLOW, DARK_YELLOW].contains(&ink);
                fill != BRIGHT && fill != BRIGHT_RUNNING && (!reversed || solid)
            })
    })
}

/// Whether the host's last row says the cue, reversed, in `ink`, and none
/// of what is beside it is reversed.
fn cued(terminal: &Terminal, ink: Color) -> bool {
    let row = usize::from(ROWS) - 1;
    let screen = terminal.screen();
    let line = screen.lines().nth(row).unwrap_or_default();
    let Some(before) = line.find(CUE).map(|at| line[..at].chars().count()) else {
        return false;
    };
    let cue = before..before + CUE.chars().count();
    let cells = terminal.cells(row);
    cells.iter().enumerate().all(|(x, cell)| {
        let (_, foreground, reversed) = drawn(cell);
        reversed == cue.contains(&x) && (!reversed || foreground == ink)
    })
}

fn says_cue(terminal: &Terminal) -> bool {
    terminal.screen().contains("Keys go to")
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

/// DRW-02, DRW-05 and CHR-08 (Monitor, #1477), on `host`: with the focus
/// in the small drawer the selected session's row is highlighted, then the
/// one that needs attention, whose attention stays, and the cue says where
/// the keys go; the command palette over the drawer, and Escape, take the
/// highlight and the cue away.
fn highlights_while_the_drawer_has_the_keys(host: Host) {
    let package = Package::new();
    configure(&package, host.chrome, "");
    session(&package, "Alpha", &["--name", "api", "--color", "cyan"]);
    session(&package, "B", &[]);
    let mut terminal = monitor(&package, host);
    select(&mut terminal, "api");
    say(&package, &terminal, "B", ("blocked", "Needs attention"));
    until(&terminal, "no highlight and no cue at first", || {
        lit(&terminal, host, None) && !says_cue(&terminal)
    });
    let ink = [Color::Default, Color::Ansi(AnsiColor::Cyan)][usize::from(host.chrome)];
    terminal.send("\x13").unwrap();
    until(
        &terminal,
        "the selected row highlighted, and the cue",
        || lit(&terminal, host, Some("api")) && cued(&terminal, ink),
    );
    let first = row(&terminal, "B").unwrap().at == 2;
    terminal
        .send(["\x1b[B", "\x1b[A"][usize::from(first)])
        .unwrap();
    until(&terminal, "B highlighted", || {
        lit(&terminal, host, Some("B")) && cued(&terminal, ink)
    });
    terminal.send("\x10").unwrap();
    until(
        &terminal,
        "no highlight and no cue under the palette",
        || {
            terminal.screen().contains("Type a command")
                && lit(&terminal, host, None)
                && !says_cue(&terminal)
        },
    );
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the drawer has the keys again", || {
        lit(&terminal, host, Some("B")) && cued(&terminal, ink)
    });
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the session has the keys", || {
        lit(&terminal, host, None) && !says_cue(&terminal)
    });
    let beta = row(&terminal, "B").unwrap();
    assert_eq!(beta.status, "Needs attention", "highlighting acknowledges");
    exited(terminal);
    finished(&package);
}

#[test]
fn drw_02_the_highlight_brightens_and_the_cue_shows_in_the_frame() {
    highlights_while_the_drawer_has_the_keys(Host {
        chrome: true,
        answers: true,
    });
}

#[test]
fn chr_08_the_highlight_brightens_on_the_tint_and_the_cue_is_on_the_last_line() {
    highlights_while_the_drawer_has_the_keys(Host {
        chrome: false,
        answers: true,
    });
}

#[test]
fn drw_02_the_highlight_is_reversed_on_a_host_without_colour_replies() {
    highlights_while_the_drawer_has_the_keys(Host {
        chrome: true,
        answers: false,
    });
}

#[test]
fn chr_08_the_highlight_is_reversed_without_a_tint_and_the_cue_is_on_the_last_line() {
    highlights_while_the_drawer_has_the_keys(Host {
        chrome: false,
        answers: false,
    });
}

/// DRW-05 (Monitor, #1477): attention the selected session asks for while
/// the small drawer has the keys waits, whatever row is highlighted, until
/// Escape gives the session the keys back, which acknowledges it.
#[test]
fn drw_05_attention_waits_until_the_keys_return_to_the_session() {
    let host = Host {
        chrome: true,
        answers: true,
    };
    let package = Package::new();
    configure(&package, host.chrome, "");
    session(&package, "Alpha", &[]);
    session(&package, "B", &[]);
    let mut terminal = monitor(&package, host);
    select(&mut terminal, "B");
    terminal.send("\x13").unwrap();
    until(&terminal, "the drawer has the keys", || says_cue(&terminal));
    say(&package, &terminal, "B", ("blocked", "Needs attention"));
    let beta = |terminal: &Terminal| lit(terminal, host, Some("B"));
    until(&terminal, "B highlighted", || beta(&terminal));
    // Off its row and back: neither acknowledges.
    let first = row(&terminal, "B").unwrap().at == 2;
    let (off, back) = [("\x1b[A", "\x1b[B"), ("\x1b[B", "\x1b[A")][usize::from(first)];
    terminal.send(off).unwrap();
    until(&terminal, "Alpha highlighted", || {
        lit(&terminal, host, Some("Alpha"))
    });
    terminal.send(back).unwrap();
    until(&terminal, "B highlighted again", || beta(&terminal));
    terminal.send(ESCAPE).unwrap();
    has_status(&terminal, "B", "Acknowledged");
    assert!(!says_cue(&terminal), "{}", terminal.screen());
    exited(terminal);
    finished(&package);
}

/// CHR-04 and DRW-05 (Monitor, #2259): Hide all drawers pressed in the
/// session leaves the attention it asked for while viewed; pressed with the
/// keys in the small drawer it gives them to the session, which
/// acknowledges it, and which keeps them as the drawers come back.
#[test]
fn chr_04_hiding_the_drawers_acknowledges_only_as_it_returns_the_keys() {
    let host = Host {
        chrome: true,
        answers: true,
    };
    let package = Package::new();
    configure(&package, host.chrome, "");
    session(&package, "Alpha", &[]);
    session(&package, "B", &[]);
    let mut terminal = monitor(&package, host);
    let hidden_and_back = |terminal: &mut Terminal| {
        terminal.send("\x0f").unwrap();
        until(terminal, "the drawers hidden", || {
            row(terminal, "B").is_none()
        });
        terminal.send("\x0f").unwrap();
        until(terminal, "the drawers back", || {
            row(terminal, "B").is_some()
        });
    };
    select(&mut terminal, "B");
    say(&package, &terminal, "B", ("blocked", "Needs attention"));
    hidden_and_back(&mut terminal);
    // What Alpha says next arrives after an answer about B would.
    say(&package, &terminal, "Alpha", ("blocked", "Needs attention"));
    let beta = row(&terminal, "B").unwrap();
    assert_eq!(beta.status, "Needs attention", "hiding acknowledges");
    terminal.send("\x13").unwrap();
    until(&terminal, "the drawer has the keys", || says_cue(&terminal));
    hidden_and_back(&mut terminal);
    has_status(&terminal, "B", "Acknowledged");
    assert!(!says_cue(&terminal), "{}", terminal.screen());
    exited(terminal);
    finished(&package);
}

/// Whether the line that says `text` has, in the cell before it, the fill
/// of a highlight: brightened, or reversed.
fn highlighted(terminal: &Terminal, text: &str) -> Option<(bool, bool)> {
    let screen = terminal.screen();
    let mut lines = screen.lines().enumerate();
    let (row, before) = lines.find_map(|(row, line)| {
        let at = line.find(text)?;
        Some((row, line[..at].chars().count()))
    })?;
    let (fill, _, reversed) = drawn(&terminal.cells(row)[before]);
    Some((fill == BRIGHT, reversed))
}

/// SET-01, KEY-07 and DRW-02 (Monitor, #1477): a settings file without
/// `brighten`, even one that sets the highlights' `inverted`, brightens the
/// palette's and the sessions list's highlight where the host allows;
/// `brighten = false` reverses each of them there, by its own setting.
#[test]
fn set_01_brighten_draws_each_highlight_and_inverted_where_it_is_off() {
    let host = Host {
        chrome: true,
        answers: true,
    };
    let package = Package::new();
    configure(&package, host.chrome, "");
    session(&package, "Alpha", &[]);
    let old = "highlight = { inverted = true }";
    let off = "highlight = { brighten = false }";
    let (bright, reversed) = (Some((true, false)), Some((false, true)));
    for (drawer, palette) in [(old, off), (off, old)] {
        let config = format!("[tui.theme.drawer]\n{drawer}\n[tui.theme.palette]\n{palette}\n");
        configure(&package, host.chrome, &config);
        let wanted = |setting: &str| [bright, reversed][usize::from(setting == off)];
        let mut terminal = monitor(&package, host);
        has_status(&terminal, "Alpha", "Running");
        terminal.send("\x10").unwrap();
        until(&terminal, "the palette's highlight", || {
            highlighted(&terminal, "ommand palette") == wanted(palette)
        });
        terminal.send(ESCAPE).unwrap();
        until(&terminal, "the palette closed", || {
            !terminal.screen().contains("ommand palette")
        });
        terminal.send("\x07").unwrap();
        until(&terminal, "the sessions list's highlight", || {
            let screen = terminal.screen();
            let list = climon2_test_term::drawer::large(&screen);
            let row = list.and_then(|list| list.rows.first().map(|row| row.at));
            row.is_some_and(|row| {
                let line = screen.lines().nth(row).unwrap();
                let title = line
                    .match_indices("Alpha")
                    .find(|(at, _)| line[*at..].contains("Running"));
                let at = title.map(|(at, _)| line[..at].chars().count());
                let cell = at.map(|at| drawn(&terminal.cells(row)[at]));
                cell.map(|(fill, _, reversed)| (fill == BRIGHT, reversed)) == wanted(drawer)
            })
        });
        terminal.send(ESCAPE).unwrap();
        until(&terminal, "the sessions list closed", || {
            climon2_test_term::drawer::large(&terminal.screen()).is_none()
        });
        exited(terminal);
    }
    finished(&package);
}

/// The backgrounds of the sessions list's rows, whole and in order, each
/// read in the list's first cell after the marker's, which no label with
/// a fill of its own reaches.
fn list_fills(terminal: &Terminal) -> Option<Vec<Color>> {
    let list = climon2_test_term::drawer::large(&terminal.screen())?;
    let fill = |row: &Row| terminal.cells(row.at)[list.columns.0].background;
    Some(list.rows.iter().map(fill).collect())
}

/// DRW-04, CHR-11 and DRW-08 (Monitor, #1477, #1485, #1488): over the
/// darkened session a wheel notch moves the sessions list's brightened
/// highlight, whose fill the list's own backdrop leaves alone; the Delete
/// confirmation over the list then darkens the highlight with the rest,
/// and Cancel brings it back on the same row.
#[test]
fn drw_04_the_wheel_moves_a_brightened_highlight_that_a_confirmation_darkens() {
    let host = Host {
        chrome: true,
        answers: true,
    };
    let package = Package::new();
    configure(&package, host.chrome, "");
    session(&package, "Alpha", &[]);
    session(&package, "B", &[]);
    let mut terminal = monitor(&package, host);
    select(&mut terminal, "Alpha");
    let first = row(&terminal, "Alpha").unwrap().at == 2;
    terminal.send("\x07").unwrap();
    let filled = |terminal: &Terminal, wanted: [Color; 2]| {
        list_fills(terminal).is_some_and(|fills| fills == wanted)
    };
    let mut plain = [TINT; 2];
    plain[usize::from(!first)] = BRIGHT;
    until(&terminal, "Alpha highlighted", || filled(&terminal, plain));
    let mut moved = plain;
    moved.reverse();
    let list = climon2_test_term::drawer::large(&terminal.screen()).unwrap();
    let (at, column) = (list.rows[0].at, list.columns.0 + 4);
    let notch = [Mouse::WheelUp, Mouse::WheelDown][usize::from(first)];
    terminal.mouse(notch, at, column).unwrap();
    until(&terminal, "B highlighted by the wheel", || {
        filled(&terminal, moved)
    });
    let of = |terminal: &Terminal| {
        let row = at + usize::from(first);
        terminal.cells(row)[list.columns.0].background
    };
    assert_eq!(of(&terminal), BRIGHT);
    terminal.send("\x1b[3~").unwrap();
    // 40% of the way from 44 to 0.
    let dark = Color::Rgb(26, 26, 26);
    until(&terminal, "the highlight darkened", || {
        terminal.screen().contains("Delete session") && of(&terminal) == dark
    });
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the highlight back on B", || {
        filled(&terminal, moved)
    });
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the list closed", || {
        climon2_test_term::drawer::large(&terminal.screen()).is_none()
    });
    exited(terminal);
    finished(&package);
}

/// Waits until the Delete confirmation's buttons are drawn as `host`
/// allows, `[ Terminate and remove ]` red and Cancel not, the one focused,
/// `deleting` or not, alone bold on the highlight's fill; gives the row and
/// each button's first column.
fn buttons(terminal: &Terminal, host: Host, deleting: bool) -> (usize, [usize; 2]) {
    const ROW: &str = "│ [ Cancel ] [ Terminate and remove ] │";
    let red = Color::Ansi(AnsiColor::Red);
    let found = std::cell::Cell::new(None);
    until(terminal, "the buttons drawn", || {
        let screen = terminal.screen();
        let at = screen.lines().enumerate().find_map(|(row, line)| {
            let at = line.find(ROW)?;
            Some((row, line[..at].chars().count() + 2))
        });
        let Some((row, left)) = at else {
            return false;
        };
        // Cancel's ten cells, a space, then the other's 24.
        let columns = [left, left + 11];
        found.set(Some((row, columns)));
        let cells = terminal.cells(row);
        let look = |cell: &Cell| (drawn(cell), cell.rendition.bold);
        let wanted = |focused: bool, ink: Color| {
            let resting = [Color::Default, TINT][usize::from(host.answers)];
            match (focused, host.answers) {
                (true, true) => ((BRIGHT, ink, false), true),
                (true, false) => ((resting, ink, true), true),
                (false, _) => ((resting, ink, false), false),
            }
        };
        let (cancel, gap) = (&cells[left..left + 10], &cells[left + 10]);
        let delete = &cells[left + 11..left + 35];
        cancel
            .iter()
            .all(|cell| look(cell) == wanted(!deleting, Color::Default))
            && look(gap) == wanted(false, Color::Default)
            && delete
                .iter()
                .all(|cell| look(cell) == wanted(deleting, red))
    });
    found.get().expect("the buttons drawn")
}

/// DRW-08 (Monitor, #1486), on `host`: Delete over the sessions list opens
/// on Cancel; Tab, Shift+Tab, Left and Right move the focus, and only
/// moving it there lets a key terminate. A click on Cancel, and Space on
/// it, go back to the list with both sessions; a click on Terminate and
/// remove, wherever the focus is, removes the highlighted session alone.
fn delete_ends_in_buttons(host: Host) {
    let package = Package::new();
    configure(&package, host.chrome, "");
    session(&package, "Alpha", &[]);
    session(&package, "B", &[]);
    let mut terminal = monitor(&package, host);
    select(&mut terminal, "Alpha");
    let listed = |terminal: &Terminal, count: usize| {
        until(terminal, &format!("the list of {count} alone"), || {
            let screen = terminal.screen();
            let list = climon2_test_term::drawer::large(&screen);
            !screen.contains("Delete session") && list.is_some_and(|list| list.rows.len() == count)
        });
    };
    let click = |terminal: &mut Terminal, row: usize, column: usize| {
        let left = MouseButton::Left;
        terminal.mouse(Mouse::Press(left), row, column).unwrap();
        terminal.mouse(Mouse::Release(left), row, column).unwrap();
    };
    terminal.send("\x07").unwrap();
    listed(&terminal, 2);
    terminal.send(DELETE).unwrap();
    buttons(&terminal, host, false);
    for (key, deleting) in [
        ("\t", true),
        ("\x1b[Z", false),
        ("\x1b[C", true),
        ("\x1b[D", false),
    ] {
        terminal.send(key).unwrap();
        buttons(&terminal, host, deleting);
    }
    terminal.send(" ").unwrap();
    listed(&terminal, 2);
    terminal.send(DELETE).unwrap();
    let (row, [cancel, _]) = buttons(&terminal, host, false);
    click(&mut terminal, row, cancel);
    listed(&terminal, 2);
    terminal.send(DELETE).unwrap();
    let (row, [_, delete]) = buttons(&terminal, host, false);
    click(&mut terminal, row, delete);
    listed(&terminal, 1);
    let list = climon2_test_term::drawer::large(&terminal.screen()).unwrap();
    assert!(!list.rows[0].label.contains("Alpha"), "{list:?}");
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the list closed", || {
        climon2_test_term::drawer::large(&terminal.screen()).is_none()
    });
    exited(terminal);
    finished(&package);
}

#[test]
fn drw_08_deletes_buttons_take_the_focus_on_a_host_with_colours() {
    delete_ends_in_buttons(Host {
        chrome: true,
        answers: true,
    });
}

#[test]
fn drw_08_deletes_buttons_take_the_focus_on_a_host_without() {
    delete_ends_in_buttons(Host {
        chrome: true,
        answers: false,
    });
}

/// Whether every letter of `text`, where `terminal` first shows it, is in
/// `ink`, bold if `bold` and not reversed.
fn inked(terminal: &Terminal, text: &str, ink: AnsiColor, bold: bool) -> bool {
    let screen = terminal.screen();
    let mut lines = screen.lines().enumerate();
    let found = lines.find_map(|(row, line)| line.find(text).map(|at| (row, &line[..at])));
    let Some((row, before)) = found else {
        return false;
    };
    let cells = terminal.cells(row);
    let cells = cells.iter().skip(before.chars().count());
    let mut cells = cells.take(text.chars().count());
    cells.all(|cell| {
        (drawn(cell), cell.rendition.bold) == ((Color::Default, Color::Ansi(ink), false), bold)
    })
}

/// SET-01, CHR-02, DRW-02, KEY-07 and CHR-11 (Monitor, #2054): with each
/// set in `config.toml`, `bar.control` styles the band's control slot,
/// `drawer.separator` the small drawer's rules, `palette.match`, `.keys`
/// and `.unavailable` what they name in the command palette, and
/// `drawer.title` the sessions list's title.
#[test]
fn set_01_the_theme_settings_style_the_elements_they_name() {
    let package = Package::new();
    let config = "[tui.theme.bar]\ncontrol = { color = \"magenta\", bold = true }\n\
         [tui.theme.drawer]\nseparator = { color = \"blue\" }\n\
         title = { color = \"cyan\", bold = false }\n\
         [tui.theme.palette]\nmatch = { color = \"red\", bold = false }\n\
         keys = { color = \"green\", bold = true }\n\
         unavailable = { color = \"blue\" }\n\
         highlight = { inverted = false, brighten = false }\n";
    configure(&package, true, config);
    // One row's rule stays clear of the other's frame.
    session(&package, "Alpha", &[]);
    session(&package, "B", &[]);
    let host = Host {
        chrome: true,
        answers: false,
    };
    let mut terminal = monitor(&package, host);
    select(&mut terminal, "Alpha");
    let rule = "─".repeat(SMALL);
    until(&terminal, "the control slot and the rule", || {
        inked(&terminal, "Controlling", AnsiColor::Magenta, true)
            && inked(&terminal, &rule, AnsiColor::Blue, false)
    });
    terminal.send("\x10").unwrap();
    until(&terminal, "the palette", || {
        terminal.screen().contains("Type a command")
    });
    terminal.send("exit").unwrap();
    until(&terminal, "the matched letters and the keys", || {
        inked(&terminal, "Exit", AnsiColor::Red, false)
            && inked(&terminal, "Ctrl+5 then X", AnsiColor::Green, true)
    });
    terminal.send("\x7f\x7f\x7f\x7ftake").unwrap();
    until(&terminal, "a command that cannot run", || {
        inked(&terminal, "Take", AnsiColor::Red, false)
            && inked(&terminal, "control  ", AnsiColor::Blue, false)
            && inked(
                &terminal,
                "Only on the take control screen",
                AnsiColor::Blue,
                false,
            )
    });
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the palette closed", || {
        !terminal.screen().contains("Take control")
    });
    terminal.send("\x07").unwrap();
    until(&terminal, "the sessions list's title", || {
        inked(&terminal, " sessions ", AnsiColor::Cyan, false)
    });
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the sessions list closed", || {
        climon2_test_term::drawer::large(&terminal.screen()).is_none()
    });
    exited(terminal);
    finished(&package);
}
