//! State a restoration carries though it paints nothing itself: the scroll
//! region, the tab stops, the character sets and the character `CSI n b`
//! repeats (#1892). A program sets it, a restoration is taken, and output
//! that relies on it then paints in the restored terminal what it paints in
//! the terminal that was there all along.

mod support;

use alacritty_terminal::{
    Term,
    event::VoidListener,
    grid::Dimensions,
    term::{
        cell::{Cell, Flags},
        test::TermSize,
    },
    vte::ansi::{Processor, StdSyncHandler},
};
use climon2_vt::{Geometry, Limits, Mode, Model, Parser, Presentation};
use support::*;

struct Case {
    name: &'static str,
    /// Terminal size: columns, then rows.
    size: (u16, u16),
    /// Output before the restoration, which sets the state.
    before: &'static str,
    /// Output after it, which relies on the state.
    after: &'static str,
}

const fn case(
    name: &'static str,
    size: (u16, u16),
    before: &'static str,
    after: &'static str,
) -> Case {
    Case {
        name,
        size,
        before,
        after,
    }
}

const REGIONS: &[Case] = &[
    case(
        "a last line kept below the region, as apt keeps its progress",
        (12, 5),
        "\x1b[1;4r\x1b[5;1HProgress\x1b[1;1Hone\r\ntwo\r\nthree\r\nfour",
        "\r\nfive\r\nsix",
    ),
    case(
        "a region between two kept lines",
        (12, 5),
        "top\x1b[5;1Hbottom\x1b[2;4r\x1b[2;1Hone\r\ntwo\r\nthree",
        "\r\nfour\x1b[2;1H\x1bMzero",
    ),
    case(
        "the cursor below the region",
        (12, 5),
        "\x1b[1;3ra\r\nb\r\nc\x1b[5;4H",
        "x\r\ny",
    ),
    case(
        "positions counted from the region's top",
        (12, 5),
        "top\x1b[2;4r\x1b[?6h\x1b[2;3Hin",
        "side\x1b[1;1Hfirst\x1b[9;1Hlast\r\nnext",
    ),
    case(
        "a pending wrap counted from the region's top",
        (5, 5),
        "top\x1b[2;4r\x1b[?6h\x1b[3;1Hwrapp",
        "ed",
    ),
    case(
        "a region of the last row alone",
        (6, 3),
        "a\r\nb\x1b[3;9r\x1b[3;1Hc",
        "\r\nd",
    ),
    case(
        "a region past the last row, which scrolls nothing",
        (6, 3),
        "a\r\nb\x1b[7;9r\x1b[3;1Hc",
        "\r\nd",
    ),
    case(
        "the alternate screen's program",
        (12, 5),
        "shell\x1b[?1049h\x1b[2;4r\x1b[1;1Hhead\x1b[5;1Hfoot\x1b[4;1Hlast",
        "\r\nmore\x1b[?1049l\r\n\n\n\n\nend",
    ),
    case(
        "a region the program reset",
        (8, 3),
        "\x1b[1;2r\x1b[ra\r\nb\r\nc",
        "\r\nd",
    ),
    case(
        "a region a full reset removed",
        (8, 3),
        "\x1b[1;2r\x1bca\r\nb\r\nc",
        "\r\nd",
    ),
];

const TABS: &[Case] = &[
    case(
        "stops the program set",
        (30, 3),
        "\x1b[3g\x1b[1;5H\x1bH\x1b[1;12H\x1bH\x1b[2;3H",
        "\tfive\ttwelve\r\t\x1b[Zback",
    ),
    case(
        "a stop in the second column",
        (30, 3),
        "\x1b[3g\x1b[1;2H\x1bH\r",
        "\tx",
    ),
    case("no stops", (30, 3), "\x1b[3gab", "\tend"),
    case(
        "a stop added to the usual ones",
        (30, 3),
        "\x1b[1;4H\x1bH\r",
        "\tfour\teight",
    ),
    case("a usual stop removed", (30, 3), "\x1b[1;9H\x1b[g\r", "\tx"),
    case(
        "no stop in the first column",
        (30, 3),
        "\x1b[g\x1b[1;5H",
        "\x1b[Zx",
    ),
    case("stops the reset put back", (30, 3), "\x1b[3g\x1bc", "\tx"),
];

const CHARACTER_SETS: &[Case] = &[
    case("line drawing", (8, 3), "\x1b(0lqqk", "\r\nmqqj\x1b(Bq"),
    case(
        "line drawing in the second set, in use",
        (8, 3),
        "q\x1b)0\x0elqqk",
        "\r\nmqqj\x0fq",
    ),
    case(
        "line drawing in the second set, not in use",
        (8, 3),
        "\x1b)0lqqk",
        "\r\nq\x0eq",
    ),
    case("the shift alone", (8, 3), "\x0eq", "q\x1b)0q"),
    case(
        "the saved cursor's sets",
        (8, 3),
        "\x1b(0\x1b7\x1b(Bq",
        "q\x1b8q",
    ),
    case(
        "the cursor's sets, not the saved cursor's",
        (8, 3),
        "\x1b7\x1b(0q",
        "q\x1b8q",
    ),
    case(
        "the normal screen's sets beneath the alternate screen",
        (8, 3),
        "\x1b(0q\x1b[?1049h\x1b(Bq",
        "q\x1b[?1049lq",
    ),
    case(
        "the alternate screen's sets",
        (8, 3),
        "q\x1b[?1049h\x1b(0q",
        "q\x1b[?1049lq",
    ),
    case(
        "the alternate screen's saved cursor's sets",
        (8, 3),
        "\x1b[?1049h\x1b(0\x1b7\x1b(Bq",
        "q\x1b8q",
    ),
    case(
        "a pending wrap after a letter, then line drawing",
        (4, 3),
        "aaaq\x1b(0",
        "q",
    ),
    case(
        "a pending wrap after line drawing",
        (4, 3),
        "\x1b(0qqqq",
        "q",
    ),
    case(
        "a set the reset put back",
        (8, 3),
        "\x1b(0\x1b)0\x0e\x1bc",
        "q",
    ),
    case(
        "a shift inside a control sequence",
        (8, 3),
        "\x1b)0\x1b[\x0e1mq",
        "q",
    ),
];

const REPEATS: &[Case] = &[
    case("the character before the cursor", (8, 3), "ab", "\x1b[3b"),
    case(
        "a coloured character elsewhere",
        (8, 3),
        "\x1b[31;44mx\x1b[0m\x1b[3;3H",
        "\x1b[3b",
    ),
    case(
        "a character erased since",
        (8, 3),
        "ab\x1b[2Jcd\x1b[1D\x1b[K\x1b[1;1H",
        "\x1b[3b",
    ),
    case(
        "a character erased since, at the end of a row",
        (4, 2),
        "abcz\x1b[1;4H\x1b[K",
        "\x1b[3b",
    ),
    case(
        "a character erased since, below a full row",
        (4, 2),
        "abcdz\x1b[2;1H\x1b[K\x1b[1;1H",
        "\x1b[3b",
    ),
    case(
        "a character erased since, over a coloured screen",
        (4, 2),
        "\x1b[44m\x1b[2Jz\r\x1b[K",
        "\x1b[3b",
    ),
    case(
        "a wide character erased since",
        (8, 3),
        "\u{4e00}\x1b[2J\x1b[H",
        "\x1b[2b",
    ),
    case(
        "a character shown only in the last column",
        (4, 2),
        "\x1b[7mbbbbbbbz\x1b[1;1H",
        "\x1b[2b",
    ),
    case("a wide character", (8, 3), "a\u{4e00}", "\x1b[2b"),
    case(
        "a space",
        (8, 3),
        "a \x1b[2;1Hb\x08 ",
        "\x1b[4mx\x08\x1b[2b",
    ),
    case("line drawing", (8, 3), "q\x1b(0q", "\x1b[3b"),
    case(
        "a letter printed before line drawing",
        (8, 3),
        "q\x1b(0",
        "\x1b[3b",
    ),
    case("before a pending wrap", (4, 3), "abcd", "\x1b[2b"),
    case(
        "line drawing before a pending wrap",
        (4, 3),
        "\x1b(0qqqq",
        "\x1b[2b",
    ),
    case(
        "a wide character before a pending wrap",
        (4, 3),
        "ab\u{4e00}",
        "\x1b[1b",
    ),
    case("in insert mode", (8, 3), "abc\x1b[4h\x1b[1;2H", "\x1b[2b"),
    case(
        "in a scroll region with its own origin",
        (8, 4),
        "a\x1b[2;3r\x1b[?6hb\x1b[2;1H",
        "\x1b[2b",
    ),
    case(
        "on the alternate screen",
        (8, 3),
        "ab\x1b[?1049hc\x1b[2J",
        "\x1b[2b\x1b[?1049l\x1b[2b",
    ),
];

/// What a terminal shows, a tab as the blank it is, but not which rows a wrap joined, which a
/// restored screen does not record.
fn shown(term: &Term<VoidListener>) -> (Vec<Vec<Cell>>, (i32, usize, bool)) {
    let rows = 0..term.screen_lines() as i32;
    let shown = |line| {
        (0..term.columns())
            .map(|column| {
                let mut cell = cell(term, line, column);
                cell.flags.remove(Flags::WRAPLINE);
                if cell.c == '\t' {
                    cell.c = ' ';
                }
                cell
            })
            .collect()
    };
    (rows.map(shown).collect(), cursor(term))
}

/// A restoration of what `before` shows, by each serializer.
type Restores = fn((u16, u16), &[u8]) -> Vec<u8>;

fn granted((cols, rows): (u16, u16), before: &[u8]) -> Vec<u8> {
    let mut vt = vt(cols, rows, 10);
    feed(&mut vt, before);
    restored(&mut vt)
}

fn canonical((cols, rows): (u16, u16), before: &[u8]) -> Vec<u8> {
    let mut vt = vt(cols, rows, 10);
    feed(&mut vt, before);
    let mut presentation = Presentation::new(cols, rows);
    let (mut bytes, mut restoration) = vt.canonical(&mut presentation);
    let rest = vt.produce(&mut restoration, &mut presentation, 1 << 20);
    assert!(rest.done);
    bytes.extend(rest.bytes);
    bytes
}

fn modelled((cols, rows): (u16, u16), before: &[u8]) -> Vec<u8> {
    let geometry = Geometry::for_host(cols, rows).unwrap();
    let limits = Limits {
        bytes: 1 << 30,
        history_rows: 10,
        history_bytes: usize::MAX,
    };
    let mut model = Model::new(geometry, limits).unwrap();
    model.feed(&mut Parser::new(), before).unwrap();
    model.restoration(usize::MAX).unwrap().bytes
}

const SERIALIZERS: &[(&str, Restores)] = &[
    ("an attach", granted),
    ("a monitor's attach", canonical),
    ("a monitor model", modelled),
];

fn assert_carried(cases: &[Case]) {
    for case in cases {
        for (serializer, restores) in SERIALIZERS {
            let (cols, rows) = (usize::from(case.size.0), usize::from(case.size.1));
            let restoration = restores(case.size, case.before.as_bytes());
            for after in ["", case.after] {
                let copy = host(cols, rows, &[&restoration, after.as_bytes()].concat());
                let original = host(cols, rows, [case.before, after].concat().as_bytes());
                assert_eq!(
                    shown(&copy),
                    shown(&original),
                    "{serializer}: {}, then {after:?}: {:?}",
                    case.name,
                    String::from_utf8_lossy(&restoration)
                );
            }
        }
    }
}

/// #1892: output after a restoration scrolls the rows the program chose.
#[test]
fn a_restoration_carries_the_scroll_region() {
    assert_carried(REGIONS);
}

/// #1892: tabs after a restoration stop where the program set them.
#[test]
fn a_restoration_carries_the_tab_stops() {
    assert_carried(TABS);
}

/// #1892: letters after a restoration draw lines where the program chose
/// the line drawing set, for the cursor and the saved cursor.
#[test]
fn a_restoration_carries_the_character_sets() {
    assert_carried(CHARACTER_SETS);
}

/// #1892: a repeat after a restoration repeats the program's character.
#[test]
fn a_restoration_carries_the_repeated_character() {
    assert_carried(REPEATS);
}

/// #1892: a host that took a derived picture has none of this state, and
/// gets it when live output is forwarded to it again.
#[test]
fn a_host_that_becomes_direct_again_gets_the_state_live_output_relies_on() {
    let before = "\x1b[2;4r\x1b[3g\x1b[3;4H\x1bH\x1b)0\x0e\x1b[4;1Hq";
    let after = "\t\x1b[2b\r\nq";
    let mut vt = vt(8, 5, 10);
    feed(&mut vt, before.as_bytes());
    let mut presentation = Presentation::new(8, 6);
    let mut bytes = restore(&mut vt, &mut presentation);
    assert_eq!(presentation.mode(), Mode::Derived);
    let drawn = host(8, 6, &[&bytes[..], b"\x1b[1;1Hq"].concat());
    assert_eq!(cell(&drawn, 0, 0).c, 'q', "a derived host draws no lines");
    bytes.extend(vt.present(&mut presentation, 8, 5));
    assert_eq!(presentation.mode(), Mode::Direct);
    bytes.extend_from_slice(after.as_bytes());
    // The sixth row went when the host shrank to the session's size, which
    // moved nothing: it was blank.
    let copy = host(8, 6, &bytes);
    let original = host(8, 5, [before, after].concat().as_bytes());
    assert_eq!(screen(&copy)[..5], screen(&original));
    assert_eq!(cursor(&copy), cursor(&original));
}

/// #1892: a replacement restoration, a derived picture and a release first
/// undo the character sets this attachment's stream chose, so neither their
/// text nor the shell's turns into lines.
#[test]
fn what_follows_line_drawing_on_the_same_host_is_text() {
    let lines = "\x1b(0\x1b)0\x0e";
    let mut vt = vt(8, 3, 10);
    let mut presentation = Presentation::new(8, 3);
    let mut bytes = restore(&mut vt, &mut presentation);
    let live = feed(&mut vt, [lines, "q\x1b(B\x1b)B\x0fq"].concat().as_bytes());
    vt.commit_live(&mut presentation, &live);
    bytes.extend_from_slice(lines.as_bytes());
    let restored = [bytes.clone(), restore(&mut vt, &mut presentation)].concat();
    assert_eq!(screen(&host(8, 3, &restored))[0], "\u{2500}q");
    let derived = [bytes.clone(), vt.present(&mut presentation, 9, 3)].concat();
    assert_eq!(screen(&host(9, 3, &derived))[0], "\u{2500}q");
    let released = [bytes, presentation.release(), b"\x1b[1;1Hqq".to_vec()].concat();
    assert_eq!(screen(&host(8, 3, &released))[0], "qq");
}

/// #1892: a character that cannot be printed again without changing the
/// screen is left out, and the screen is restored as it is: one the full
/// screen no longer shows, and a combining mark, which covers no cell.
#[test]
fn a_repeated_character_with_no_place_is_left_out() {
    for before in [
        "z\x1b[Hababcdcd\x1b[1;1H\x1b[34mz\x1b[1;1H\x1b[34ma\x1b[2;4H\u{301}",
        "\x1b[?7lxxxxxxxz\x1b[2;1Haaaa\x1b[1;1Hxxxq\x1b[1;4Hx\x1b[1;1H\u{4e00}\x1b[1;1Hxx",
        "ae\u{301}\x1b[2;1H",
    ] {
        for (serializer, restores) in SERIALIZERS {
            let restoration = restores((4, 2), before.as_bytes());
            assert_eq!(
                shown(&host(4, 2, &restoration)),
                shown(&host(4, 2, before.as_bytes())),
                "{serializer}: {before:?}"
            );
        }
    }
}

/// #1892: a resize gives the program the whole screen to scroll again and
/// keeps its tab stops; so does the restoration after it.
#[test]
fn a_restoration_after_a_resize_carries_what_the_resize_kept() {
    let before = b"\x1b[1;2r\x1b[3g\x1b[1;4H\x1bH\x1b[4;1H";
    let mut vt = vt(10, 4, 10);
    feed(&mut vt, before);
    vt.resize(Geometry::for_host(12, 5).unwrap());
    let restoration = restored(&mut vt);
    let mut original = host(10, 4, before);
    original.resize(TermSize::new(12, 5));
    let after = b"\tx\r\ny\r\nz\r\nend";
    Processor::<StdSyncHandler>::new().advance(&mut original, after);
    let copy = host(12, 5, &[&restoration[..], after].concat());
    assert_eq!(shown(&copy), shown(&original));
}

/// #1892: what a restoration carries counts with the screen in the budget of
/// a monitor model's restoration, at most a few kilobytes: a stop in each
/// column of the widest terminal.
#[test]
fn what_is_carried_counts_with_the_screen_and_is_bounded() {
    let geometry = Geometry::for_host(500, 200).unwrap();
    let limits = Limits {
        bytes: 1 << 30,
        history_rows: 0,
        history_bytes: usize::MAX,
    };
    let needed = |output: &str| {
        let mut model = Model::new(geometry, limits).unwrap();
        model.feed(&mut Parser::new(), output.as_bytes()).unwrap();
        let needed = model.restoration(0).unwrap_err().needed;
        assert_eq!(model.restoration(needed).unwrap().bytes.len(), needed);
        assert!(model.restoration(needed - 1).is_err());
        needed
    };
    let stops: String = (1..=500).map(|n| format!("\x1b[{n}G\x1bH")).collect();
    let state = format!("{stops}\x1b[1;1H\x1b(0\x1b)0\x0e\x1b7\x1b[2;199r");
    let carried = needed(&state) - needed("");
    assert!((3_500..4_096).contains(&carried), "{carried}");
}
