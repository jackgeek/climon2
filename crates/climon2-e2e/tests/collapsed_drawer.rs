//! The collapsed sessions drawer (#1478;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md, "The collapsed
//! drawer") through the packaged product: `≪` on the band collapses the
//! small drawer to one block a session with its status letter and `≫`
//! restores it, the session resized once for each, as does the command they
//! run, Toggle collapsed sessions drawer, from every state (#1479); keys,
//! clicks and the wheel act as in the small drawer; and the collapse is kept
//! while the drawer is hidden and across a restart, until prefix `Tab` clears
//! it (#1499). A host too narrow for the small drawer shows it so too, saving
//! nothing (#1480), and a short one gives each of its rows one line; in every
//! form a cue stands for the sessions out of sight (#1481). Nothing here
//! needs a test hook, so every test also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Color, Mouse, MouseButton, Options, Terminal, give_up,
    look::{self, Block},
};
use std::{fs, process::Stdio};
use support::{Package, scripted_to, sizes};

const ROWS: u16 = 30;
const COLS: u16 = 120;
/// The session's columns inside the session frame and its padding, with no
/// drawer beside it.
const FULL: u16 = COLS - 4;
/// The small drawer's default width, where 15% of the host is under the 30
/// cells it takes at least, and the collapsed one's.
const SMALL: u16 = 30;
const COLLAPSED: u16 = 5;
/// Where `≪` and `≫` are on the band.
const COLLAPSE: (usize, usize) = (0, SMALL as usize - 2);
const RESTORE: (usize, usize) = (0, 2);
/// Escape, then a focus report that nothing takes: a lone Escape waits for
/// the byte after it.
const ESCAPE: &str = "\x1b\x1b[I";

/// A host that answers its colours: a pale red, a cyan, a bright black, and
/// gray on black.
const ANSWERS: &[(usize, [u8; 3])] = &[
    (1, [255, 200, 200]),
    (6, [0, 200, 200]),
    (8, [80, 80, 80]),
    (256, [200, 200, 200]),
    (257, [0, 0, 0]),
];
/// On that host, black moved 22% toward the gray, and so the cyan.
const BRIGHT: Color = Color::Rgb(44, 44, 44);
const BRIGHT_CYAN: Color = Color::Rgb(44, 200, 200);
const BLACK: Color = Color::Rgb(0, 0, 0);
const WHITE: Color = Color::Rgb(255, 255, 255);

/// Preferences that open the small drawer collapsed.
const COLLAPSED_SMALL: &str = "sessions_drawer = \"small\"\nsessions_drawer_collapsed = true\n";

/// Saves Don't show again and `more` preferences, and gives a loaded host
/// patient deadlines.
fn configure(package: &Package, more: &str) {
    let home = package.isolation.climon2_home();
    let saved = format!("version = 1\nfirst_run_hint_shown = true\n{more}");
    fs::write(home.join("monitor-preferences.toml"), saved).unwrap();
    let deadlines = ["load_ms", "start_ms", "operation_ms"]
        .map(|name| format!("{name} = 60000"))
        .join("\n");
    let config = format!("[monitor.limits.deadlines]\n{deadlines}\n");
    fs::write(home.join("config.toml"), config).unwrap();
}

/// A kept session titled `title`, started with `options`, that reports
/// `state`; shows its terminal's rows and columns each time they change and
/// appends them to `$HOME/<title>.sizes`; appends every byte it receives to
/// `$HOME/<title>.got`; and ends with the code `$HOME/<title>.exit` holds,
/// or 0 once `$HOME/finish` exists.
fn session(package: &Package, title: &str, state: &str, options: &[&str]) {
    let script = format!(
        "printf '\\033]7501;state={state}\\033\\\\\\033]2;{title}\\007'; stty raw -echo; \
         cat </dev/tty >\"$HOME/{title}.got\" & p=; \
         until [ -e \"$HOME/finish\" ]; do \
         s=$(stty size </dev/tty); if [ \"$s\" != \"$p\" ]; then \
         printf '\\033[H\\033[2Jsize %s' \"$s\"; echo \"$s\" >> \"$HOME/{title}.sizes\"; \
         p=$s; fi; if [ -s \"$HOME/{title}.exit\" ]; then \
         exit \"$(cat \"$HOME/{title}.exit\")\"; fi; sleep 0.05; done"
    );
    let command = ["--detached", "/bin/bash", "-c", &script];
    let args = [&["exec"], options, &command].concat();
    let output = scripted_to(package, "c2", &args, Stdio::piped());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

/// Has the session titled `title` exit with `code`.
fn end(package: &Package, title: &str, code: &str) {
    let path = package.isolation.home().join(format!("{title}.exit"));
    fs::write(path, code).unwrap();
}

/// `c2 monitor` on a host `rows` tall that takes 24-bit colour and answers
/// for `colours`, with `environment` added.
fn monitor(
    package: &Package,
    rows: u16,
    colours: &'static [(usize, [u8; 3])],
    environment: &[(&str, &str)],
) -> Terminal {
    let mut command = package.command("c2");
    command.arg("monitor");
    command.env("COLORTERM", "truecolor");
    for (name, value) in environment {
        command.env(name, value);
    }
    let options = Options {
        colours,
        ..Options::default()
    };
    Terminal::spawn_with(command, rows, COLS, options).unwrap()
}

/// Waits until `shown`; a failure shows each screen on the way.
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

fn blocks(terminal: &Terminal) -> Vec<Block> {
    look::blocks(&terminal.screen()).unwrap_or_default()
}

fn letters(terminal: &Terminal) -> String {
    blocks(terminal).iter().map(|block| block.letter).collect()
}

/// Whether the band's label is `title`.
fn labelled(terminal: &Terminal, title: &str) -> bool {
    look::names(&terminal.screen(), title)
}

/// Waits until the selected session `title` has `cols` columns, shows them
/// and is controlled, so that it takes input.
fn sized(package: &Package, terminal: &Terminal, title: &str, cols: u16) {
    until(terminal, &format!("{title} at {cols} columns"), || {
        let screen = terminal.screen();
        let last = sizes(package, title).pop().unwrap_or_default();
        let shown = screen.contains(&format!("size {last}"));
        let controlled = look::header(&screen).contains("Controlling");
        last.ends_with(&format!(" {cols}")) && shown && controlled && labelled(terminal, title)
    });
}

/// Whether the cue says the keys go to the drawer.
fn focused(terminal: &Terminal) -> bool {
    terminal.screen().contains("Keys go to the sessions drawer")
}

fn click(terminal: &mut Terminal, (row, column): (usize, usize)) {
    let left = MouseButton::Left;
    terminal.mouse(Mouse::Press(left), row, column).unwrap();
    terminal.mouse(Mouse::Release(left), row, column).unwrap();
}

/// What `title` has received.
fn got(package: &Package, title: &str) -> Vec<u8> {
    let path = package.isolation.home().join(format!("{title}.got"));
    fs::read(path).unwrap_or_default()
}

/// Types `key` until the session `title` has it: a restoration may refuse
/// it first.
fn reaches(package: &Package, terminal: &mut Terminal, title: &str, key: u8) {
    give_up::wait_for(&format!("a key typed to {title}"), || {
        let arrived = got(package, title).contains(&key);
        arrived.then_some(()).or_else(|| {
            terminal.send([key]).unwrap();
            None
        })
    });
}

/// The preferences file's lines.
fn preferences(package: &Package) -> Vec<String> {
    let home = package.isolation.climon2_home();
    let saved = fs::read_to_string(home.join("monitor-preferences.toml")).unwrap();
    saved.lines().map(str::to_owned).collect()
}

fn collapse_saved(package: &Package, collapsed: bool) -> bool {
    let line = format!("sessions_drawer_collapsed = {collapsed}");
    preferences(package).contains(&line)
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

/// CHR-06, DRW-01 and SET-06 (Monitor, #1478): from a preferences file
/// without the collapse, `≪` collapses the open drawer to five columns and
/// `≫` restores its width, each resizing the session once and saved, the
/// keys staying in the session; the large drawer over the collapsed one
/// resizes nothing and closes back to it; `Ctrl+S` hides it and brings it
/// back collapsed; and a restart starts so, the session at its narrowed
/// width with the keys.
#[test]
fn drw_01_the_marks_collapse_and_restore_the_drawer_and_a_restart_keeps_it() {
    let package = Package::new();
    configure(&package, "sessions_drawer = \"small\"\n");
    session(&package, "Alpha", "working", &[]);
    let mut terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    assert!(!preferences(&package).join("\n").contains("collapsed"));
    let start = sizes(&package, "Alpha").len();
    let widths = || -> Vec<String> {
        let sizes = sizes(&package, "Alpha");
        let width = |size: &String| size.rsplit(' ').next().unwrap().to_owned();
        sizes[start..].iter().map(width).collect()
    };

    click(&mut terminal, COLLAPSE);
    sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
    until(&terminal, "one marked block", || {
        let alone = |block: &Block| block.selected && block.letter == 'R';
        matches!(&blocks(&terminal)[..], [block] if alone(block))
    });
    assert!(collapse_saved(&package, true));
    reaches(&package, &mut terminal, "Alpha", b'a');
    click(&mut terminal, RESTORE);
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    assert!(collapse_saved(&package, false));
    click(&mut terminal, COLLAPSE);
    sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
    let [small, collapsed] = [SMALL, COLLAPSED].map(|width| (FULL - width).to_string());
    let expected = [&collapsed, &small, &collapsed].map(String::as_str);
    assert_eq!(widths(), expected, "once per change");

    terminal.send("\x07").unwrap();
    let list = |terminal: &Terminal| climon2_test_term::drawer::large(&terminal.screen()).is_some();
    until(&terminal, "the sessions list", || list(&terminal));
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the collapsed drawer again", || {
        !list(&terminal) && letters(&terminal) == "R"
    });
    assert_eq!(widths().len(), 3, "never resized by the list");

    terminal.send("\x13").unwrap();
    until(&terminal, "the keys in the drawer", || focused(&terminal));
    terminal.send("\x13").unwrap();
    sized(&package, &terminal, "Alpha", FULL);
    until(&terminal, "the drawer hidden", || {
        look::blocks(&terminal.screen()).is_none()
    });
    let hidden = "sessions_drawer = \"hidden\"".to_owned();
    assert!(preferences(&package).contains(&hidden) && collapse_saved(&package, true));
    terminal.send("\x13").unwrap();
    sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
    until(&terminal, "the drawer back, collapsed", || {
        focused(&terminal) && letters(&terminal) == "R"
    });
    let resizes = widths().len();
    exited(terminal);

    let mut terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
    until(&terminal, "the drawer collapsed at start-up", || {
        letters(&terminal) == "R" && !focused(&terminal)
    });
    assert_eq!(widths().len(), resizes, "never resized at start-up");
    reaches(&package, &mut terminal, "Alpha", b'b');
    exited(terminal);
    finished(&package);
}

/// Waits until every drawer is hidden: `title` has the whole host.
fn all_hidden(package: &Package, terminal: &Terminal, title: &str) {
    until(terminal, "every drawer hidden", || {
        let last = sizes(package, title).pop().unwrap_or_default();
        last == format!("{ROWS} {COLS}") && terminal.screen().starts_with(&format!("size {last}"))
    });
}

/// DRW-12, DRW-01 and CHR-04 (Monitor, #1479): Toggle collapsed sessions
/// drawer, from the palette and by a key the user bound, from every state.
/// Hidden opens collapsed, collapsed and small swap, and the sessions list
/// closes to collapsed, whether it was opened from collapsed, small or
/// hidden, each resizing the session at most once, and from collapsed never;
/// the keys stay in the session or the drawer, and go from the list into the
/// drawer. With every drawer hidden only the saved choice flips, no size
/// changes, and the drawer comes back so, after a restart too.
#[test]
fn drw_12_the_command_toggles_the_drawer_from_every_state() {
    const TOGGLE: &str = "\x14";
    let package = Package::new();
    configure(&package, "");
    let bindings = "version = 1\n[bindings]\n\"sessions.collapse\" = [\"Ctrl+T\"]\n";
    let home = package.isolation.climon2_home();
    fs::write(home.join("keybindings.toml"), bindings).unwrap();
    session(&package, "Alpha", "working", &[]);
    let mut terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL);
    let start = sizes(&package, "Alpha").len();
    let collapsed = |terminal: &Terminal, keys: bool| {
        sized(&package, terminal, "Alpha", FULL - COLLAPSED);
        until(terminal, "the drawer collapsed", || {
            letters(terminal) == "R" && focused(terminal) == keys
        });
        assert!(collapse_saved(&package, true));
    };
    let small = |terminal: &Terminal, keys: bool| {
        sized(&package, terminal, "Alpha", FULL - SMALL);
        until(terminal, "the drawer small", || {
            look::small_drawer(&terminal.screen()) == Some(SMALL.into())
                && focused(terminal) == keys
        });
        assert!(collapse_saved(&package, false));
    };
    let list = |terminal: &mut Terminal, key: &str| {
        terminal.send(key).unwrap();
        until(terminal, "the sessions list", || {
            climon2_test_term::drawer::large(&terminal.screen()).is_some()
        });
    };

    terminal.send("\x10toggle collapsed").unwrap();
    until(&terminal, "the command in the palette", || {
        terminal
            .screen()
            .contains("Toggle collapsed sessions drawer")
    });
    terminal.send("\r").unwrap();
    collapsed(&terminal, false);
    reaches(&package, &mut terminal, "Alpha", b'a');
    terminal.send(TOGGLE).unwrap();
    small(&terminal, false);
    terminal.send("\x13").unwrap();
    until(&terminal, "the keys in the drawer", || focused(&terminal));
    terminal.send(TOGGLE).unwrap();
    collapsed(&terminal, true);
    list(&mut terminal, "/");
    terminal.send(TOGGLE).unwrap();
    collapsed(&terminal, true);
    terminal.send(TOGGLE).unwrap();
    small(&terminal, true);
    list(&mut terminal, "/");
    terminal.send(TOGGLE).unwrap();
    collapsed(&terminal, true);
    terminal.send("\x13").unwrap();
    sized(&package, &terminal, "Alpha", FULL);
    list(&mut terminal, "\x07");
    terminal.send(TOGGLE).unwrap();
    collapsed(&terminal, true);

    terminal.send(ESCAPE).unwrap();
    until(&terminal, "the keys in the session", || !focused(&terminal));
    let flipped = |to: bool| {
        give_up::wait_for("the saved choice to flip", || {
            collapse_saved(&package, to).then_some(())
        });
    };
    terminal.send("\x0f").unwrap();
    all_hidden(&package, &terminal, "Alpha");
    terminal.send(TOGGLE).unwrap();
    flipped(false);
    terminal.send("\x0f").unwrap();
    small(&terminal, false);
    terminal.send("\x0f").unwrap();
    all_hidden(&package, &terminal, "Alpha");
    terminal.send(TOGGLE).unwrap();
    flipped(true);
    exited(terminal);

    let mut terminal = monitor(&package, ROWS, &[], &[]);
    all_hidden(&package, &terminal, "Alpha");
    reaches(&package, &mut terminal, "Alpha", b'b');
    terminal.send("\x0f").unwrap();
    collapsed(&terminal, false);
    let [full, blocks, rows] = [0, COLLAPSED, SMALL].map(|cells| (FULL - cells).to_string());
    let host = COLS.to_string();
    let expected = [
        &blocks, &rows,   // From hidden, then collapsed, the keys in the session.
        &blocks, // From small with the keys, and none from the list over it.
        &rows, &blocks, // From collapsed, then from the list over small.
        &full, &blocks, // Closed, then from the list over nothing.
        &host, &rows, &host, &blocks, // Hidden and back, twice.
    ];
    let widths = widths(&package, "Alpha", start);
    assert_eq!(
        widths.iter().collect::<Vec<_>>(),
        expected,
        "once per change"
    );
    exited(terminal);
    finished(&package);
}

/// The columns `title` had after its first `start` sizes, in order.
fn widths(package: &Package, title: &str, start: usize) -> Vec<String> {
    let sizes = sizes(package, title);
    let width = |size: &String| size.rsplit(' ').next().unwrap().to_owned();
    sizes[start..].iter().map(width).collect()
}

/// Whether the drawer shows collapsed only for the host's sake: its blocks
/// under `c2`, with no mark to restore it.
fn narrowed(terminal: &Terminal) -> bool {
    let screen = terminal.screen();
    letters(terminal) == "R" && screen.starts_with(" c2  ") && !screen.contains('≫')
}

/// DRW-01, DRW-09 and TRM-03 (Monitor, #1480): the small drawer's 30
/// default columns leave a 90-column host 60, and at 89 it shows collapsed
/// under `c2`, with `+` and `-` doing nothing; under 15 columns it is not
/// shown, and as the host widens it comes back small. Each change of the
/// host resizes the session once and none changes the saved file. A narrow
/// host starts so too.
#[test]
fn drw_09_a_narrow_host_shows_the_drawer_collapsed_and_a_wider_one_restores_it() {
    let package = Package::new();
    configure(&package, "sessions_drawer = \"small\"\n");
    session(&package, "Alpha", "working", &[]);
    let mut terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    terminal.send("\x13").unwrap();
    until(&terminal, "the keys in the drawer", || focused(&terminal));
    let saved = preferences(&package);
    let start = sizes(&package, "Alpha").len();
    let small = |terminal: &Terminal| look::small_drawer(&terminal.screen()) == Some(SMALL.into());

    terminal.resize(ROWS, 90).unwrap();
    sized(&package, &terminal, "Alpha", 90 - SMALL - 4);
    until(&terminal, "small at 90 columns", || small(&terminal));
    terminal.resize(ROWS, 89).unwrap();
    sized(&package, &terminal, "Alpha", 89 - COLLAPSED - 4);
    until(&terminal, "collapsed at 89 columns", || {
        narrowed(&terminal) && focused(&terminal)
    });
    terminal.send("+-+").unwrap();
    terminal.resize(ROWS, 14).unwrap();
    until(&terminal, "no drawer at 14 columns", || {
        widths(&package, "Alpha", start).len() == 3 && blocks(&terminal).is_empty()
    });
    terminal.resize(ROWS, COLS).unwrap();
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    until(&terminal, "small again", || {
        small(&terminal) && focused(&terminal)
    });
    assert_eq!(
        widths(&package, "Alpha", start),
        ["56", "80", "10", "86"],
        "once per change"
    );
    assert_eq!(preferences(&package), saved);
    exited(terminal);

    let mut command = package.command("c2");
    command.arg("monitor");
    let mut terminal = Terminal::spawn(command, ROWS, 89).unwrap();
    sized(&package, &terminal, "Alpha", 80);
    until(&terminal, "collapsed at start-up", || narrowed(&terminal));
    terminal.resize(ROWS, COLS).unwrap();
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    let resized = widths(&package, "Alpha", start + 4);
    assert_eq!(resized, ["80", "86"], "sized once at start-up");
    assert_eq!(preferences(&package), saved);
    exited(terminal);
    finished(&package);
}

/// DRW-09 (Monitor, #1480): `small.min_width` floors a percentage, and
/// neither a width in cells nor one the user sets.
#[test]
fn drw_09_min_width_floors_only_a_percentage() {
    let package = Package::new();
    configure_small(&package, "", "width = 12");
    session(&package, "Alpha", "working", &[]);
    let terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL - 12);
    exited(terminal);
    configure_small(&package, "", "width = \"10%\", min_width = 20");
    let mut terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL - 20);
    terminal.send("\x13-").unwrap();
    sized(&package, &terminal, "Alpha", FULL - 19);
    assert!(preferences(&package).contains(&"small_width = 19".to_owned()));
    exited(terminal);
    finished(&package);
}

/// Preferences that open the small drawer, and `more`, with its setting
/// `small`.
fn configure_small(package: &Package, more: &str, small: &str) {
    configure(package, &format!("sessions_drawer = \"small\"\n{more}"));
    let path = package.isolation.climon2_home().join("config.toml");
    let config = fs::read_to_string(&path).unwrap();
    let widths = format!("[tui.chrome_dimensions.session_drawer]\nsmall = {{ {small} }}\n");
    fs::write(&path, config + &widths).unwrap();
}

/// DRW-09 (Monitor, #1481; owner decision of 2026-12-23), with chrome on and
/// off: `+` widens the drawer until the session beside it has 60 columns,
/// its frame included, and then neither resizes it nor saves a width; a drag
/// stops there too, on screen and at the release. A host a column narrower
/// shows the drawer collapsed, the saved width as it was, and a saved width
/// too wide for the host is not rewritten.
#[test]
fn drw_09_plus_and_a_drag_stop_where_the_session_keeps_60_columns() {
    const WIDEST: u16 = COLS - 60;
    for (chrome, inside) in [("", FULL), ("chrome = false\n", COLS)] {
        let package = Package::new();
        configure_small(&package, chrome, &format!("width = {}", WIDEST - 1));
        session(&package, "Alpha", "working", &[]);
        let mut terminal = monitor(&package, ROWS, &[], &[]);
        sized(&package, &terminal, "Alpha", inside - WIDEST + 1);
        let start = sizes(&package, "Alpha").len();
        let kept = |cells: u16| preferences(&package).contains(&format!("small_width = {cells}"));
        terminal.send("\x13+").unwrap();
        sized(&package, &terminal, "Alpha", inside - WIDEST);
        assert!(kept(WIDEST));
        // The `-` after two more `+` leaves one cell less than the limit.
        terminal.send("++-").unwrap();
        sized(&package, &terminal, "Alpha", inside - WIDEST + 1);
        assert!(kept(WIDEST - 1));

        let left = MouseButton::Left;
        let border = usize::from(WIDEST) - 2;
        terminal.mouse(Mouse::Press(left), 10, border).unwrap();
        terminal.mouse(Mouse::Drag(left), 10, 90).unwrap();
        until(&terminal, "the drawer stopped at its limit", || {
            let rule: Vec<_> = terminal
                .cells(5)
                .iter()
                .map(|cell| cell.text.clone())
                .collect();
            let ends = rule[..usize::from(WIDEST)]
                .iter()
                .rposition(|cell| cell == "▀");
            // With chrome off the last column is the drawer's edge.
            ends == Some(usize::from(WIDEST) - 1 - usize::from(inside == COLS))
        });
        terminal.mouse(Mouse::Release(left), 10, 90).unwrap();
        sized(&package, &terminal, "Alpha", inside - WIDEST);
        assert!(kept(WIDEST));
        let widths = widths(&package, "Alpha", start);
        let [limit, less] = [inside - WIDEST, inside - WIDEST + 1].map(|cols| cols.to_string());
        assert_eq!(widths, [&*limit, &*less, &*limit], "once per change");

        let saved = preferences(&package);
        terminal.resize(ROWS, COLS - 1).unwrap();
        sized(&package, &terminal, "Alpha", inside - 1 - COLLAPSED);
        until(&terminal, "collapsed a column narrower", || {
            narrowed(&terminal)
        });
        assert_eq!(preferences(&package), saved);
        exited(terminal);
        finished(&package);
    }
}

/// DRW-02, DRW-09 and DRW-13 (Monitor, #1480, #1481): the last of four
/// sessions, highlighted while a narrow host shows them all as blocks, is
/// still in sight once a wider one shows three three-line rows, and `▲`
/// stands for the first.
#[test]
fn drw_09_the_highlight_stays_in_sight_as_the_drawer_changes_form() {
    let package = Package::new();
    configure(&package, "sessions_drawer = \"small\"\n");
    for title in ["Alpha", "Beta", "Gamma", "Delta"] {
        session(&package, title, "working", &[]);
    }
    let mut terminal = monitor(&package, 14, &[], &[]);
    terminal.resize(14, 80).unwrap();
    until(&terminal, "four blocks", || blocks(&terminal).len() == 4);
    let rows = |terminal: &Terminal| look::small_rows(&terminal.screen(), SMALL.into());
    // The topmost session selected, then the last one highlighted.
    terminal.send("\x1b[1;3A\x1b[1;3A").unwrap();
    until(&terminal, "the topmost block marked", || {
        blocks(&terminal)
            .first()
            .is_some_and(|block| block.selected)
    });
    terminal.send("\x13\x1b[F").unwrap();
    until(&terminal, "the keys in the drawer", || focused(&terminal));
    terminal.resize(14, COLS).unwrap();
    until(&terminal, "the last three rows", || {
        let rows = rows(&terminal);
        let cues = look::cues(&terminal.screen(), SMALL.into());
        rows.len() == 3 && rows.iter().all(|row| !row.selected) && cues == ["▲ 1 more", ""]
    });
    exited(terminal);
    finished(&package);
}

/// The host row and column of `arrow` in the drawer, and whether it is red
/// and bold, or else bright black and not.
fn cue(terminal: &Terminal, arrow: &str, row: usize) -> Option<bool> {
    let cells = terminal.cells(row);
    let cell = cells.iter().find(|cell| cell.text == arrow)?;
    let red = cell.foreground == Color::Ansi(AnsiColor::Red);
    let quiet = cell.foreground == Color::Ansi(AnsiColor::BrightBlack);
    assert!(red || quiet, "{cell:?}");
    assert_eq!(cell.rendition.bold, red, "{cell:?}");
    Some(red)
}

/// DRW-09, DRW-13 and TRM-03 (Monitor, #1481): with 14 rows the drawer's
/// rows take three lines, and with 13 one, the selected one still framed
/// but without `▶ ◀`, nothing saved and the session's columns as they were.
/// `▼` and `▲` say how many sessions are out of sight as the highlight moves
/// from the first to the last, and the drawer goes back to the selected one
/// as the keys leave it. A session out of sight that needs attention makes
/// its cue red and bold, in the collapsed drawer too, where it is the arrow
/// alone.
#[test]
fn drw_13_a_short_host_shows_one_line_rows_and_what_is_out_of_sight() {
    let package = Package::new();
    configure(&package, "sessions_drawer = \"small\"\n");
    let titles = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"];
    for title in titles {
        session(
            &package,
            title,
            "working",
            &["--name", &title.to_lowercase()],
        );
    }
    let mut terminal = monitor(&package, 14, &[], &[]);
    let cues = |terminal: &Terminal| look::cues(&terminal.screen(), SMALL.into());
    let tall = |terminal: &Terminal| look::small_rows(&terminal.screen(), SMALL.into());
    let short = |terminal: &Terminal| look::one_line_rows(&terminal.screen(), SMALL.into());
    until(&terminal, "three of five rows of three lines", || {
        let rows = tall(&terminal);
        rows.len() == 3 && rows.iter().all(|row| titles.contains(&row.third.as_str()))
    });
    // The topmost session selected, by enough steps up from any other.
    terminal.send("\x1b[1;3A".repeat(titles.len())).unwrap();
    until(&terminal, "the first row framed", || {
        let marked = terminal
            .screen()
            .lines()
            .nth(3)
            .is_some_and(|row| row.starts_with("█▶"));
        tall(&terminal).first().is_some_and(|row| row.selected)
            && marked
            && cues(&terminal) == ["", "▼ 2 more"]
    });
    let saved = preferences(&package);

    terminal.resize(13, COLS).unwrap();
    until(&terminal, "every session on one line", || {
        let rows = short(&terminal);
        let selected: Vec<_> = rows.iter().map(|row| row.selected).collect();
        let screen = terminal.screen();
        let lines: Vec<_> = screen
            .lines()
            .map(|line| line.chars().take(30).collect::<String>())
            .collect();
        selected == [true, false, false, false, false]
            && rows
                .iter()
                .all(|row| row.status == "Running" && row.label.starts_with(char::is_lowercase))
            && lines[1] == "▄".repeat(30)
            && lines[3] == "▀".repeat(30)
            && lines[5] == "─".repeat(30)
            && !lines.join("").contains('▶')
            && !titles.iter().any(|title| lines.join("").contains(title))
            && look::small_drawer(&screen) == Some(SMALL.into())
            && cues(&terminal) == ["", ""]
    });
    terminal.resize(8, COLS).unwrap();
    until(&terminal, "three of five rows of one line", || {
        short(&terminal).len() == 3 && cues(&terminal) == ["", "▼ 2 more"]
    });
    assert_eq!(cue(&terminal, "▼", 7), Some(false));
    assert_eq!(preferences(&package), saved);

    terminal.send("\x13\x1b[B\x1b[B\x1b[B").unwrap();
    until(&terminal, "the fourth row highlighted, in sight", || {
        focused(&terminal) && cues(&terminal) == ["▲ 1 more", "▼ 1 more"]
    });
    terminal.send(ESCAPE).unwrap();
    until(&terminal, "back at the selected row", || {
        !focused(&terminal) && cues(&terminal) == ["", "▼ 2 more"]
    });
    terminal.send("\x13\x1b[F").unwrap();
    until(&terminal, "the last row highlighted", || {
        focused(&terminal) && cues(&terminal) == ["▲ 2 more", ""]
    });
    assert_eq!(cue(&terminal, "▲", 1), Some(false));

    // One that needs attention is listed above every running one.
    session(&package, "asks", "blocked", &[]);
    until(&terminal, "a red cue for three above", || {
        cues(&terminal) == ["▲ 3 more", ""] && cue(&terminal, "▲", 1) == Some(true)
    });
    click(&mut terminal, COLLAPSE);
    until(&terminal, "a red arrow alone over the blocks", || {
        let cues = look::cues(&terminal.screen(), COLLAPSED.into());
        blocks(&terminal).len() == 3 && cues == ["▲", ""] && cue(&terminal, "▲", 1) == Some(true)
    });
    terminal.send("\x1b[H").unwrap();
    until(&terminal, "a quiet arrow under the blocks", || {
        let cues = look::cues(&terminal.screen(), COLLAPSED.into());
        letters(&terminal).starts_with('N')
            && cues == ["", "▼"]
            && cue(&terminal, "▼", 7) == Some(false)
    });
    exited(terminal);
    finished(&package);
}

/// DRW-02 (Monitor, #1489): with no sessions the small drawer is blank, and
/// so is the collapsed one; the sessions list shows its search's
/// placeholder and says there are none. With a session, a search that
/// matches none says so, and once it is deleted the placeholder and the row
/// are back.
#[test]
fn drw_02_empty_drawers_and_lists_say_what_they_are() {
    let package = Package::new();
    let nothing = "No sessions to show.";
    let empty = |terminal: &Terminal, said: Option<&str>, search: &str| {
        until(terminal, &format!("{said:?} for {search:?}"), || {
            let large = climon2_test_term::drawer::large(&terminal.screen());
            large.is_some_and(|large| {
                let rows = usize::from(said.is_none());
                (large.empty.as_deref(), &*large.search, large.rows.len()) == (said, search, rows)
            })
        });
    };
    for (preferences, width, heading) in [
        ("sessions_drawer = \"small\"\n", SMALL, "≪"),
        (COLLAPSED_SMALL, COLLAPSED, "≫"),
    ] {
        configure(&package, preferences);
        let mut terminal = monitor(&package, ROWS, &[], &[]);
        until(&terminal, "a blank drawer", || {
            let screen = terminal.screen();
            let beside = |line: &str| line.chars().take(width.into()).collect::<String>();
            let mut lines = screen.lines().map(beside);
            let headed = lines.next().is_some_and(|line| line.contains(heading));
            // The rule under the heading, then nothing.
            let ruled = lines.next().is_some_and(|line| !line.trim().is_empty());
            headed && ruled && screen.contains(nothing) && lines.all(|line| line.trim().is_empty())
        });
        terminal.send("\x07").unwrap();
        empty(&terminal, Some(nothing), "");
        assert!(terminal.screen().contains("[  Search sessions "));
        exited(terminal);
    }

    session(&package, "Alpha", "working", &[]);
    let mut terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
    terminal.send("\x07").unwrap();
    empty(&terminal, None, "");
    terminal.send("zzz").unwrap();
    empty(&terminal, Some("No session matches"), "zzz");
    terminal.send("\x7f\x7f\x7f").unwrap();
    empty(&terminal, None, "");
    exited(terminal);
    finished(&package);
}

/// How the five cells of `block`'s line are drawn: their background, and
/// the letter's colour.
fn drawn(terminal: &Terminal, block: &Block) -> ([Color; 5], Color) {
    let cells = terminal.cells(block.at);
    let fills = [0, 1, 2, 3, 4].map(|column| cells[column].background);
    (fills, cells[2].foreground)
}

/// DRW-03 and DRW-04 (Monitor, #1478): with the keys in the collapsed
/// drawer, `+`, `-` and typed characters do nothing and reach no session;
/// Down moves the highlight, which fills the block's line, without
/// switching; the prefix twice, and the prefix then a command's key, still
/// reach the selected session, not the highlighted one (KEY-05); Enter switches and gives the session the keys; a click on
/// either end of a block's line switches too, and one between two does not;
/// a click on the session takes the keys back and does not reach it.
#[test]
fn drw_03_keys_and_clicks_act_in_the_collapsed_drawer_as_in_the_small_one() {
    let package = Package::new();
    configure(&package, COLLAPSED_SMALL);
    session(&package, "Alpha", "working", &["--color", "cyan"]);
    session(&package, "Beta", "working", &["--color", "cyan"]);
    let mut terminal = monitor(&package, ROWS, ANSWERS, &[]);
    until(&terminal, "both blocks, one marked", || {
        let blocks = blocks(&terminal);
        blocks.len() == 2 && blocks.iter().any(|block| block.selected)
    });
    let selected = |terminal: &Terminal, at: usize| {
        let blocks = blocks(terminal);
        blocks.len() == 2 && blocks[at].selected && !blocks[1 - at].selected
    };
    // The upper row selected, whichever session it is.
    terminal.send("\x1b[1;3A").unwrap();
    until(&terminal, "the upper block marked", || {
        selected(&terminal, 0)
    });
    let upper = ["Alpha", "Beta"][usize::from(labelled(&terminal, "Beta"))];
    let lower = ["Beta", "Alpha"][usize::from(upper == "Beta")];
    sized(&package, &terminal, upper, FULL - COLLAPSED);

    let cyan = Color::Ansi(AnsiColor::Cyan);
    let none = Color::Default;
    let plain = [none, cyan, cyan, cyan, none];
    let bright = [BRIGHT, BRIGHT_CYAN, BRIGHT_CYAN, BRIGHT_CYAN, BRIGHT];
    let filled = |terminal: &Terminal, at: usize| {
        let blocks = blocks(terminal);
        let wanted = |index| [plain, bright][usize::from(index == at)];
        let mut each = blocks.iter().enumerate();
        blocks.len() == 2 && each.all(|(i, block)| drawn(terminal, block) == (wanted(i), BLACK))
    };
    until(&terminal, "no highlight at first", || {
        filled(&terminal, usize::MAX)
    });
    terminal.send("\x13").unwrap();
    until(&terminal, "the upper block highlighted", || {
        focused(&terminal) && filled(&terminal, 0)
    });
    let before = sizes(&package, upper).len();
    terminal.send("+-xx\x1b[B").unwrap();
    until(&terminal, "the lower block highlighted", || {
        filled(&terminal, 1) && selected(&terminal, 0)
    });
    assert_eq!(sizes(&package, upper).len(), before);
    terminal.send("\x1d\x1d\x1d\x0c").unwrap();
    give_up::wait_for("the keys sent on", || {
        got(&package, upper).ends_with(b"\x1d\x0c").then_some(())
    });
    assert!(focused(&terminal) && filled(&terminal, 1));
    assert!(!preferences(&package).join("\n").contains("small_width"));
    terminal.send("\r").unwrap();
    until(&terminal, "Enter switched", || {
        selected(&terminal, 1) && !focused(&terminal)
    });
    sized(&package, &terminal, lower, FULL - COLLAPSED);
    reaches(&package, &mut terminal, lower, b'e');
    for title in [upper, lower] {
        let got = got(&package, title);
        assert!(!got.contains(&b'x') && !got.contains(&b'+'), "{got:?}");
        let sent_on = got.iter().filter(|byte| **byte == 0x1d).count();
        assert_eq!(sent_on, usize::from(title == upper), "{got:?}");
    }

    // Between the two blocks, then on either end of a block's line.
    click(&mut terminal, (3, 2));
    click(&mut terminal, (2, 4));
    until(&terminal, "a click on the upper block", || {
        selected(&terminal, 0) && labelled(&terminal, upper)
    });
    click(&mut terminal, (4, 0));
    until(&terminal, "a click on the lower block", || {
        selected(&terminal, 1) && labelled(&terminal, lower)
    });
    sized(&package, &terminal, lower, FULL - COLLAPSED);
    terminal.send("\x13").unwrap();
    until(&terminal, "the keys in the drawer", || focused(&terminal));
    click(&mut terminal, (10, 60));
    until(&terminal, "the keys back in the session", || {
        !focused(&terminal) && filled(&terminal, usize::MAX)
    });
    reaches(&package, &mut terminal, lower, b'f');
    assert!(!got(&package, lower).contains(&b'<'), "no click");
    exited(terminal);
    finished(&package);
}

/// DRW-04 (Monitor, #1478): on a host with room for two of three blocks a
/// wheel notch over the collapsed drawer scrolls it one session, moving
/// neither the keys nor the selection.
#[test]
fn drw_04_the_wheel_scrolls_the_collapsed_drawer_one_session() {
    let package = Package::new();
    configure(&package, COLLAPSED_SMALL);
    for title in ["Alpha", "Beta", "Gamma"] {
        session(&package, title, "working", &[]);
    }
    // Six rows: the status bar, the rule, and two blocks with a line after
    // each.
    let mut terminal = monitor(&package, 6, &[], &[]);
    let marks = |terminal: &Terminal| -> Vec<bool> {
        let blocks = blocks(terminal);
        blocks.iter().map(|block| block.selected).collect()
    };
    until(&terminal, "two blocks", || marks(&terminal).len() == 2);
    // The topmost session selected: a step up from it changes nothing.
    terminal.send("\x1b[1;3A\x1b[1;3A").unwrap();
    until(&terminal, "the topmost block marked", || {
        marks(&terminal) == [true, false]
    });
    terminal.mouse(Mouse::WheelDown, 3, 1).unwrap();
    until(&terminal, "one session scrolled past", || {
        marks(&terminal) == [false, false]
    });
    terminal.mouse(Mouse::WheelUp, 3, 1).unwrap();
    until(&terminal, "the topmost block back", || {
        marks(&terminal) == [true, false] && !focused(&terminal)
    });
    exited(terminal);
    finished(&package);
}

/// STA-09 and DRW-12 (Monitor; the collapsed drawer, #1478): each block is
/// its session's colour, bright black without one, its status letter black
/// or white by contrast with that colour as the host reported it.
#[test]
fn sta_09_each_block_is_its_sessions_colour_with_a_letter_that_contrasts() {
    let bright_black = Color::Ansi(AnsiColor::BrightBlack);
    three_statuses(&[], |terminal, block| {
        let (fill, ink) = match block.letter {
            'N' => (Color::Ansi(AnsiColor::Red), BLACK),
            'R' => (Color::Ansi(AnsiColor::Cyan), BLACK),
            'F' => (bright_black, WHITE),
            _ => return false,
        };
        let none = Color::Default;
        drawn(terminal, block) == ([none, fill, fill, fill, none], ink)
    });
}

/// STA-09 and CHR-10 (Monitor; the collapsed drawer, #1478): with
/// `NO_COLOR` a block has no colour, and only `Needs attention` stands out,
/// its three cells reversed.
#[test]
fn sta_09_without_colour_only_needs_attention_stands_out() {
    three_statuses(&[("NO_COLOR", "1")], |terminal, block| {
        let cells = &terminal.cells(block.at)[..5];
        let solid: Vec<_> = cells.iter().map(|cell| cell.rendition.inverse).collect();
        let attention = block.letter == 'N';
        let plain = drawn(terminal, block) == ([Color::Default; 5], Color::Default);
        plain && solid == [false, attention, attention, attention, false]
    });
}

/// Waits until the collapsed drawer shows three sessions, a red one that
/// needs attention, a cyan one running and one without a colour that
/// failed, and `right` holds for each block, on a host with `environment`.
/// The running one is selected, so nothing acknowledges the first.
fn three_statuses(environment: &[(&str, &str)], right: impl Fn(&Terminal, &Block) -> bool) {
    let package = Package::new();
    configure(&package, COLLAPSED_SMALL);
    session(&package, "works", "working", &["--color", "cyan"]);
    let terminal = monitor(&package, ROWS, ANSWERS, environment);
    until(&terminal, "the running session", || {
        letters(&terminal) == "R"
    });
    session(&package, "asks", "blocked", &["--color", "red"]);
    session(&package, "fails", "working", &[]);
    let lettered = |wanted: [char; 3]| {
        let mut letters: Vec<_> = letters(&terminal).chars().collect();
        letters.sort_unstable();
        letters == wanted
    };
    // Running, so connected to: a session is listed before that, and one
    // that ends then may go from the list (#1975).
    until(&terminal, "three connected sessions", || {
        lettered(['N', 'R', 'R'])
    });
    end(&package, "fails", "2");
    until(&terminal, "each block's letter and colours", || {
        let blocks = blocks(&terminal);
        lettered(['F', 'N', 'R']) && blocks.iter().all(|block| right(&terminal, block))
    });
    exited(terminal);
    finished(&package);
}

/// KEY-14, KEY-01 and KEY-05 (Monitor, #1499), in both key modes: from the
/// session prefix `Tab` and prefix `Shift+Tab` give the small drawer the
/// keys: a collapsed drawer widens, a closed one that was collapsed opens
/// small, and drawers all hidden come back, also after the drawer was last
/// used large; the saved collapse is cleared, so `Ctrl+S` and a restart give
/// the small drawer too. From the drawer both give the session the keys
/// back. The session receives neither key, and `Tab` typed alone.
#[test]
fn key_14_prefix_tab_gives_the_small_drawer_the_keys_whatever_it_was() {
    let package = Package::new();
    configure(&package, COLLAPSED_SMALL);
    session(&package, "Alpha", "working", &[]);
    let mut terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
    let next = "\x1d\t";
    let previous = "\x1d\x1b[Z";
    let small = |terminal: &Terminal| {
        sized(&package, terminal, "Alpha", FULL - SMALL);
        until(terminal, "the keys in the small drawer", || {
            focused(terminal) && look::blocks(&terminal.screen()).is_none()
        });
        assert!(collapse_saved(&package, false));
    };
    let back = |terminal: &Terminal| {
        until(terminal, "the keys in the session", || !focused(terminal));
    };
    for (mode, prefix) in [("\x1d1", ""), ("\x1d2", "\x1d")] {
        // From collapsed.
        terminal.send(mode).unwrap();
        terminal.send(next).unwrap();
        small(&terminal);
        terminal.send(next).unwrap();
        back(&terminal);
        // From hidden and collapsed: Ctrl+S twice hides it.
        click(&mut terminal, COLLAPSE);
        sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
        terminal.send(format!("{prefix}\x13")).unwrap();
        until(&terminal, "the keys in the drawer", || focused(&terminal));
        terminal.send(format!("{prefix}\x13")).unwrap();
        sized(&package, &terminal, "Alpha", FULL);
        assert!(collapse_saved(&package, true));
        terminal.send(previous).unwrap();
        small(&terminal);
        terminal.send(previous).unwrap();
        back(&terminal);
        // From every drawer hidden, the drawer last used large.
        terminal.send(format!("{prefix}\x07")).unwrap();
        until(&terminal, "the sessions list", || {
            climon2_test_term::drawer::large(&terminal.screen()).is_some()
        });
        terminal.send(ESCAPE).unwrap();
        until(&terminal, "no sessions list", || {
            climon2_test_term::drawer::large(&terminal.screen()).is_none()
        });
        terminal.send(format!("{prefix}\x0f")).unwrap();
        until(&terminal, "every drawer hidden", || {
            let last = sizes(&package, "Alpha").pop().unwrap_or_default();
            last == format!("{ROWS} {COLS}")
        });
        terminal.send(next).unwrap();
        small(&terminal);
        assert!(preferences(&package).contains(&"drawers_hidden = false".to_owned()));
        // Ctrl+S closes and opens the small drawer, not a collapsed one.
        terminal.send(format!("{prefix}\x13")).unwrap();
        sized(&package, &terminal, "Alpha", FULL);
        terminal.send(format!("{prefix}\x13")).unwrap();
        small(&terminal);
        terminal.send(next).unwrap();
        back(&terminal);
        click(&mut terminal, COLLAPSE);
        sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
    }
    terminal.send(next).unwrap();
    small(&terminal);
    terminal.send(next).unwrap();
    back(&terminal);
    reaches(&package, &mut terminal, "Alpha", b'\t');
    let received = got(&package, "Alpha");
    assert!(received.iter().all(|byte| *byte == b'\t'), "{received:?}");
    exited(terminal);

    let terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    assert!(look::blocks(&terminal.screen()).is_none() && !focused(&terminal));
    exited(terminal);
    finished(&package);
}

/// KEY-14, DRW-09 and DRW-13 (Monitor, #1499 with #1480 and #1481), on a
/// host of eight rows with five sessions, the last one selected and the
/// drawer collapsed by the user. On 89 columns, too few for the small
/// drawer, prefix `Tab` gives the drawer the keys and clears the saved
/// collapse, and the drawer still shows collapsed, now under `c2`, the
/// session not resized. On 120 columns it shows small with one-line rows,
/// the keys still in it and the last row in sight under `▲`. There `+`
/// stops where the session keeps 60 columns, and prefix `Shift+Tab` gives
/// the session the keys back.
#[test]
fn key_14_prefix_tab_on_a_narrow_and_a_short_host() {
    const WIDEST: u16 = COLS - 60;
    const SHORT: u16 = 8;
    let package = Package::new();
    let collapsed = "sessions_drawer_collapsed = true\n";
    configure_small(&package, collapsed, &format!("width = {}", WIDEST - 1));
    let titles = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"];
    for title in titles {
        session(&package, title, "working", &[]);
    }
    let mut terminal = monitor(&package, SHORT, &[], &[]);
    until(&terminal, "blocks under the user's collapse", || {
        blocks(&terminal).len() == 3 && terminal.screen().contains('≫')
    });
    // The last session selected, by enough steps down from any other.
    terminal.send("\x1b[1;3B".repeat(titles.len())).unwrap();
    let cues = |terminal: &Terminal, width: u16| look::cues(&terminal.screen(), width.into());
    until(&terminal, "the last block marked, in sight", || {
        blocks(&terminal).last().is_some_and(|block| block.selected)
            && cues(&terminal, COLLAPSED) == ["▲", ""]
    });
    let title = *titles
        .iter()
        .find(|title| labelled(&terminal, title))
        .expect("a selected session");
    terminal.resize(SHORT, 89).unwrap();
    sized(&package, &terminal, title, 89 - COLLAPSED - 4);
    assert!(terminal.screen().contains('≫') && collapse_saved(&package, true));
    let start = sizes(&package, title).len();

    terminal.send("\x1d\t").unwrap();
    until(&terminal, "the keys in a drawer the host collapses", || {
        let screen = terminal.screen();
        focused(&terminal)
            && screen.starts_with(" c2  ")
            && !screen.contains('≫')
            && blocks(&terminal).last().is_some_and(|block| block.selected)
            && cues(&terminal, COLLAPSED) == ["▲", ""]
            && collapse_saved(&package, false)
    });

    terminal.resize(SHORT, COLS).unwrap();
    sized(&package, &terminal, title, FULL - WIDEST + 1);
    until(
        &terminal,
        "the small drawer with the keys, its last row in sight",
        || {
            let rows = look::one_line_rows(&terminal.screen(), (WIDEST - 1).into());
            focused(&terminal) && rows.len() == 3 && cues(&terminal, WIDEST - 1) == ["▲ 2 more", ""]
        },
    );
    terminal.send("++").unwrap();
    sized(&package, &terminal, title, FULL - WIDEST);
    let saved = format!("small_width = {WIDEST}");
    assert!(preferences(&package).contains(&saved));
    terminal.send("\x1d\x1b[Z").unwrap();
    until(&terminal, "the keys in the session", || {
        !focused(&terminal) && cues(&terminal, WIDEST) == ["▲ 2 more", ""]
    });
    let [small, widest] = [FULL - WIDEST + 1, FULL - WIDEST].map(|cols| cols.to_string());
    assert_eq!(
        widths(&package, title, start),
        [small, widest],
        "prefix Tab on the narrow host resized nothing"
    );
    exited(terminal);
    finished(&package);
}
