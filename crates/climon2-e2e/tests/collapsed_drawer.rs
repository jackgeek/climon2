//! The collapsed sessions drawer (#1478;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md, "The collapsed
//! drawer") through the packaged product: `≪` on the band collapses the
//! small drawer to one block a session with its status letter and `≫`
//! restores it, the session resized once for each, as does the command they
//! run, Toggle collapsed sessions drawer, from every state (#1479); keys,
//! clicks and the wheel act as in the small drawer; and the collapse is kept
//! while the drawer is hidden and across a restart, until prefix `Tab` clears
//! it (#1499). What a narrow or a short host shows is in
//! `collapsed_drawer_hosts.rs`. Nothing here needs a test hook, so every
//! test also runs against a release archive.
#![cfg(any(target_os = "macos", target_os = "linux"))]

#[allow(dead_code)]
mod support;

use climon2_test_term::{
    AnsiColor, Color, Mouse, Terminal, give_up,
    look::{self, Block},
};
use std::fs;
use support::{Package, collapsed::*, sizes};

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
    sized(&package, &terminal, "Alpha", FULL - SMALL);
    until(&terminal, "the keys in the small drawer", || {
        focused(&terminal) && look::blocks(&terminal.screen()).is_none()
    });
    assert!(collapse_saved(&package, false));
    terminal.send("\x13").unwrap();
    sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
    until(&terminal, "the drawer collapsed, without the keys", || {
        !focused(&terminal) && letters(&terminal) == "R"
    });
    let open = "sessions_drawer = \"small\"".to_owned();
    assert!(preferences(&package).contains(&open) && collapse_saved(&package, true));
    assert_eq!(widths().len(), 5, "once per change");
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

    // From the list over a hidden drawer, then all else from a new start.
    list(&mut terminal, "\x07");
    terminal.send(TOGGLE).unwrap();
    collapsed(&terminal, true);
    exited(terminal);
    fs::remove_file(home.join("monitor-preferences.toml")).unwrap();
    configure(&package, "");
    let mut terminal = monitor(&package, ROWS, &[], &[]);
    sized(&package, &terminal, "Alpha", FULL);
    let start = sizes(&package, "Alpha").len();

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
    small(&terminal, true);
    terminal.send("\x13").unwrap();
    collapsed(&terminal, false);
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
    let [blocks, rows] = [COLLAPSED, SMALL].map(|cells| (FULL - cells).to_string());
    let host = COLS.to_string();
    let expected = [
        &blocks, &rows,   // From hidden, then collapsed, the keys in the session.
        &blocks, // From small with the keys, and none from the list over it.
        &rows, &blocks, // From collapsed, then from the list over small.
        &rows, &blocks, // Ctrl+S twice, and none from the list over it.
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
    let keys_in = |terminal: &mut Terminal, title: &str| {
        terminal.send("\x13").unwrap();
        sized(&package, terminal, title, FULL - SMALL);
        // The mark leaves the keys where they are.
        click(terminal, COLLAPSE);
        sized(&package, terminal, title, FULL - COLLAPSED);
    };
    keys_in(&mut terminal, upper);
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
    keys_in(&mut terminal, lower);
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
    // One of them marked: until the monitor has selected a session itself,
    // a step up selects the last one, and two steps the one before it
    // (#2019).
    until(&terminal, "two blocks, one marked", || {
        let marks = marks(&terminal);
        marks.len() == 2 && marks.contains(&true)
    });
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
    until(
        &terminal,
        "the running session, selected",
        || matches!(&blocks(&terminal)[..], [block] if block.selected && block.letter == 'R'),
    );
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
        // From collapsed as Ctrl+S leaves it, having widened it.
        click(&mut terminal, COLLAPSE);
        sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
        terminal.send(format!("{prefix}\x13")).unwrap();
        small(&terminal);
        terminal.send(format!("{prefix}\x13")).unwrap();
        sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
        back(&terminal);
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
        // Ctrl+S collapses the drawer and widens it again.
        terminal.send(format!("{prefix}\x13")).unwrap();
        sized(&package, &terminal, "Alpha", FULL - COLLAPSED);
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
