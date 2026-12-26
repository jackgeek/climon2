//! The collapsed sessions drawer on a narrow or a short host (#1480, #1481;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md, "The collapsed
//! drawer") through the packaged product: a host too narrow for the small
//! drawer shows it collapsed, saving nothing, and a wider one restores it;
//! `+` and a drag stop where the session keeps 60 columns; a short host
//! gives each of the drawer's rows one line; in every form a cue stands for
//! the sessions out of sight; and prefix `Tab` gives such a drawer the keys
//! (#1499). The drawer the user collapses is in `collapsed_drawer.rs`.
//! Nothing here needs a test hook, so every test also runs against a release
//! archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{AnsiColor, Color, Mouse, MouseButton, Terminal, look};
use support::{Package, collapsed::*, sizes};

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
    // One of them marked: until the monitor has selected a session itself,
    // a step up selects the last one (#2019).
    until(&terminal, "four blocks, one marked", || {
        let blocks = blocks(&terminal);
        blocks.len() == 4 && blocks.iter().any(|block| block.selected)
    });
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
    // One of them selected: the monitor selects a session itself only once
    // it has loaded them all, and a step before that would end that with
    // the rows not yet in their places (#2019).
    until(
        &terminal,
        "three of five rows of three lines, one selected",
        || {
            let rows = tall(&terminal);
            rows.len() == 3
                && rows.iter().all(|row| titles.contains(&row.third.as_str()))
                && rows.iter().any(|row| row.selected)
        },
    );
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
    // One of them marked: the monitor selects a session itself only once it
    // has loaded them all, and a step before that would end that with the
    // blocks not yet in their places (#2019).
    until(
        &terminal,
        "blocks under the user's collapse, one marked",
        || {
            let blocks = blocks(&terminal);
            let marked = blocks.iter().any(|block| block.selected);
            blocks.len() == 3 && marked && terminal.screen().contains('≫')
        },
    );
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
    // Sized to this host first. A session starts 80 columns wide, as wide
    // as the narrow host will make it, and until the monitor has sized it
    // that first size would pass for the narrow host's (#2012).
    sized(&package, &terminal, title, FULL - COLLAPSED);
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
