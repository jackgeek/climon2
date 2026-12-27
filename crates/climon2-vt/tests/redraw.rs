//! A restoration serialized from a monitor model (#1316): bytes that redraw
//! its screen, cursor, modes and history in a fresh terminal of its
//! geometry, under a byte budget. The screen comes first, then history from
//! the newest row back, cut at a whole row.
//!
//! Each fixture is fed to a model, its restoration to a second, fresh model
//! of the same size, and the two are compared cell by cell through the
//! public views: characters, colours, rendition, cursor and modes. The
//! budget cases are checked against restorations written by hand.

use climon2_vt::{
    Geometry, Limits, Model, Parser, Redraw, Rejected, ScreenTooLarge,
    view::{Cell, Rows, Screen, View},
};

thread_local! {
    /// The one parser every model in a test thread shares, as a monitor's
    /// models share one (#166).
    static PARSER: std::cell::RefCell<Parser> = std::cell::RefCell::new(Parser::new());
}

fn feed(model: &mut Model, bytes: &[u8]) -> Result<(), Rejected> {
    PARSER.with(|parser| model.feed(&mut parser.borrow_mut(), bytes))
}

/// Room for everything these tests print.
const ROOMY: usize = 1 << 30;

/// History rows the models here keep at most.
const HISTORY: usize = 3000;

fn model(cols: u16, rows: u16, history_rows: usize) -> Model {
    let geometry = Geometry::for_host(cols, rows).unwrap();
    let limits = Limits {
        bytes: ROOMY,
        history_rows,
        history_bytes: usize::MAX,
    };
    Model::new(geometry, limits).unwrap()
}

fn fed(cols: u16, rows: u16, bytes: &str) -> Model {
    let mut model = model(cols, rows, HISTORY);
    feed(&mut model, bytes.as_bytes()).unwrap();
    model
}

/// A fresh model of `original`'s size that was fed `redraw`.
fn redrawn(original: &Model, redraw: &Redraw) -> Model {
    let geometry = original.geometry();
    let mut copy = model(geometry.cols(), geometry.rows(), HISTORY);
    feed(&mut copy, &redraw.bytes).unwrap();
    copy
}

fn whole(model: &mut Model) -> Redraw {
    model.restoration(usize::MAX).unwrap()
}

fn cells(rows: Rows<'_>) -> Vec<Vec<Cell<'_>>> {
    rows.iter().map(|row| row.cells().collect()).collect()
}

/// Everything a monitor paints from: which screen, its cells, the history
/// beneath a normal screen, the cursor and the modes.
fn painted<'a>(view: &View<'a>) -> String {
    let screen = match view.screen() {
        Screen::Normal { rows, history } => {
            format!(
                "normal {:?}\nhistory {:?}",
                cells(rows),
                cells(history.rows)
            )
        }
        Screen::Alternate { rows } => format!("alternate {:?}", cells(rows)),
    };
    format!("{screen}\n{:?}\n{:?}", view.cursor(), view.modes())
}

/// Feed `original`'s whole restoration to a fresh model and compare what
/// both paint, then again after feeding each the same `after`, which shows
/// the pen, saved cursor, pending wrap and modes carried on.
fn assert_round_trip(original: &mut Model, after: &str, name: &str) {
    let redraw = whole(original);
    assert!(!redraw.older_omitted, "{name}: nothing was left out");
    let mut copy = redrawn(original, &redraw);
    assert_eq!(painted(&copy.view()), painted(&original.view()), "{name}");
    feed(original, after.as_bytes()).unwrap();
    feed(&mut copy, after.as_bytes()).unwrap();
    assert_eq!(
        painted(&copy.view()),
        painted(&original.view()),
        "{name}, then {after:?}"
    );
}

/// The monitor's terminal fixtures (TRM-01, TRM-03, TRM-05): colours and
/// rendition, wide and combining characters, the alternate screen, scroll
/// regions, cursor shapes and visibility, input modes, soft-wrapped history
/// and a pending wrap, at the sizes a resize gives a model.
const FIXTURES: &[(&str, u16, u16, &str, &str)] = &[
    (
        "colours and rendition",
        20,
        4,
        "\x1b[31mred\x1b[0m \x1b[92;44mbright\x1b[0m\r\n\
         \x1b[38;5;200;48;5;17mindexed\x1b[0m\r\n\
         \x1b[38;2;1;2;3;48;2;250;251;252mdirect\x1b[0m\r\n\
         \x1b[1;2;3;7;8;9mrend\x1b[4mu\x1b[4:3;58;5;9mcurl\x1b[58;2;9;8;7;4:2md\x1b[0m\r\n\
         \x1b[41m\x1b[Ktinted blanks\x1b[0m\r\n\
         \x1b[33;45mpen left set",
        "x\x1b[0my",
    ),
    (
        "wide and combining characters",
        6,
        3,
        "e\u{301}\u{4e00}\u{302}x\r\nabcde\u{4e8c}\r\n\u{4e09}\u{4e09}\u{4e09}\r\nq\u{308}r",
        "\u{4e8c}s",
    ),
    (
        "the alternate screen over a normal screen with history",
        8,
        3,
        "one\r\ntwo\r\nthree\r\nfour\x1b[2;3H\x1b[32m\x1b7\x1b[4;1H\x1b[?1049h\
         \x1b[35malt\r\nscreen\x1b[1;5H\x1b7\x1b[3;2H",
        "\x1b8A\x1b[?1049lB\x1b8C",
    ),
    (
        "scroll regions",
        10,
        5,
        "top\r\n1\r\n2\r\n3\r\n4\r\n5\r\n\x1b[2;4r\x1b[2;1Hin\r\nside\r\nthe\r\nregion\r\nnow",
        "\x1b[r\x1b[5;1H\r\nafter",
    ),
    (
        "a blinking underline cursor, hidden",
        5,
        3,
        "\x1b[3 q\x1b[?25lab",
        "\x1b[?25hc",
    ),
    ("a steady block cursor", 5, 3, "\x1b[2 qab", "c"),
    ("a steady bar cursor", 5, 3, "\x1b[6 qab", "c"),
    ("the default cursor, blinking", 5, 3, "\x1b[?12hab", "c"),
    (
        "input modes",
        10,
        3,
        "\x1b[?1h\x1b=\x1b[?2004h\x1b[?1002h\x1b[?1006h\x1b[?1004h\x1b[?1007hmodes",
        "\x1b[?1002l\x1b[?1000h",
    ),
    (
        "other input modes",
        10,
        3,
        "\x1b[?1003h\x1b[?1005hmodes",
        "\x1b[?1005l",
    ),
    (
        "insert, new-line and no-wrap modes",
        6,
        3,
        "abc\x1b[4h\x1b[20h\x1b[?7l\x1b[1Gx",
        "yz\nlong text",
    ),
    (
        "soft-wrapped history",
        5,
        2,
        "abcdefghijklmnopqrstuvwxy\r\nshort\r\nz",
        "!",
    ),
    ("a pending wrap", 5, 3, "ab\r\nwrapX", "Y"),
    (
        "a wide character pending wrap",
        6,
        2,
        "1\r\n2\r\nwrap\u{4e00}",
        "Y",
    ),
    ("the smallest size", 2, 1, "ab\r\ncd\r\nef", "g"),
    (
        "one soft-wrapped history row above a one-row screen",
        3,
        1,
        "abcde",
        "f",
    ),
    (
        "a pending wrap beneath the alternate screen",
        5,
        3,
        "ab\r\nwrapX\x1b[?1049halt",
        "\x1b[?1049lY",
    ),
    ("an empty screen", 80, 24, "", "typed"),
    (
        "a cursor moved off its text",
        80,
        24,
        "prompt$ \x1b[10;40H",
        "x",
    ),
];

/// TRM-01, TRM-03 and TRM-05 (crate cases, #1316): a model's whole
/// restoration rebuilds its cells, colours, history, cursor and modes in a
/// fresh model of its size, and both go on alike.
#[test]
fn a_restoration_rebuilds_the_model_in_a_fresh_model() {
    for (name, cols, rows, bytes, after) in FIXTURES {
        assert_round_trip(&mut fed(*cols, *rows, bytes), after, name);
    }
}

/// TRM-03 (crate case, #1316): the largest model, with more history than
/// fits a single engine chunk, round-trips whole.
#[test]
fn the_largest_model_with_long_history_rebuilds_whole() {
    let text: String = (0..1200)
        .map(|n| format!("\x1b[3{}mline {n} {}\r\n", n % 8, "x".repeat(n % 600)))
        .collect();
    assert_round_trip(&mut fed(500, 200, &text), "end", "500x200");
}

/// Bytes whose every sequence and character a cut can fall inside: a
/// session daemon and its client library cut the terminal bytes they carry
/// at a record's limit, wherever that is.
const CUT: &str = "one\r\n\x1b[31;1mtwo\x1b[0m e\u{301}\u{4e00}\r\nthree\r\n\x1b[2;3H\
    \x1b\x07[32\r;44mpen\x1b]2;title\x1b\\in\x1b7\x1b[?1049h\x1b[1;4Halt\u{1f600}\x1b[?25l\
    \x1b[?1049l\x1b8\x1b[?25hend\r\n\x1b=four\r\nfive";

/// #1317: a restoration made after any byte, inside an escape sequence, a
/// title or a character too, loses and repeats nothing at the join: the
/// copy that takes the bytes after it paints what the model paints. The
/// unfinished sequence paints nothing until its end comes.
#[test]
fn a_restoration_joins_the_bytes_after_it_wherever_they_were_cut() {
    for at in 0..=CUT.len() {
        let (before, after) = CUT.as_bytes().split_at(at);
        let mut original = model(12, 3, HISTORY);
        feed(&mut original, before).unwrap();
        let mut copy = {
            let redraw = whole(&mut original);
            redrawn(&original, &redraw)
        };
        assert_eq!(painted(&copy.view()), painted(&original.view()), "at {at}");
        feed(&mut original, after).unwrap();
        feed(&mut copy, after).unwrap();
        assert_eq!(
            painted(&copy.view()),
            painted(&original.view()),
            "cut at {at}: {:?}",
            String::from_utf8_lossy(before)
        );
    }
}

/// #1317: what an unfinished sequence holds counts in the budget with the
/// screen, since the bytes after the restoration need it.
#[test]
fn an_unfinished_sequence_counts_with_the_screen() {
    let screen = five_lines_with(&[]);
    let mut cut = five_lines();
    feed(&mut cut, b"\x1b[3").unwrap();
    let needed = screen.len() + 3;
    assert_eq!(
        cut.restoration(needed),
        kept([screen, b"\x1b[3".to_vec()].concat(), true)
    );
    assert_eq!(
        cut.restoration(needed - 1),
        Err(ScreenTooLarge {
            needed,
            budget: needed - 1,
        })
    );
}

const PROLOGUE: &str =
    "\x1b[?2026l\x1b[r\x1b[?6l\x1b[4l\x1b[20l\x1b[?7h\x1b[0m\x0f\x1b(B\x1b)B\x1b[?5W";
const MODES: &str = "\x1b[?1l\x1b>\x1b[?2004l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?1005l\x1b[?1004l\x1b[?1007l\x1b[?25h\x1b[0 q";
const DIRECT_MODES: &str = "\x1b[?6l\x1b[4l\x1b[20l\x1b[?7h";

fn row(text: &str) -> String {
    format!("\x1b[0m{text}\x1b[0m\r\n")
}

/// A 10x3 model with two history rows, `a` and `b`, below which `c`, `d`
/// and `e` are on the screen.
fn five_lines() -> Model {
    fed(10, 3, "a\r\nb\r\nc\r\nd\r\ne")
}

/// What `five_lines` restores with its `rows` newest history rows, written
/// by hand: the prologue, the rows from the top of the fresh terminal,
/// scrolled off as many as were printed, then the screen, both cursors and
/// every mode.
fn five_lines_with(rows: &[&str]) -> Vec<u8> {
    let printed: String = rows.iter().map(|text| row(text)).collect();
    let scrolled = if rows.is_empty() {
        String::new()
    } else {
        format!("\x1b[3;1H{}", "\n".repeat(rows.len()))
    };
    [
        PROLOGUE,
        &printed,
        &scrolled,
        "\x1b[1;1H\x1b[0mc\x1b[0m\x1b[2;1H\x1b[0md\x1b[0m\x1b[3;1H\x1b[0me\x1b[0m",
        "\x1b[1;1H\x1b[0m\x1b7\x1b[3;2H\x1b[0m",
        MODES,
        "\x1b[3;1H\x1b[0me",
        DIRECT_MODES,
        "\x1b[3;2H\x1b[0m",
    ]
    .concat()
    .into_bytes()
}

fn kept(bytes: Vec<u8>, older_omitted: bool) -> Result<Redraw, ScreenTooLarge> {
    Ok(Redraw {
        bytes,
        older_omitted,
    })
}

/// WLIM-06 (crate case, #1316): the whole restoration is the prologue, the
/// history, the screen, the cursors and the modes, and a budget exactly its
/// size leaves nothing out.
#[test]
fn a_budget_at_the_whole_restoration_leaves_nothing_out() {
    let whole = five_lines_with(&["a", "b"]);
    let budget = whole.len();
    assert_eq!(five_lines().restoration(budget), kept(whole, false));
    assert_eq!(
        five_lines().restoration(usize::MAX),
        kept(five_lines_with(&["a", "b"]), false)
    );
}

/// WLIM-06 (crate case, #1316): history is cut at a whole row from the
/// oldest end: a byte under a row's restoration, or a budget part way into
/// the next row, keeps only the newer rows and says older history was left
/// out.
#[test]
fn a_budget_under_a_row_cuts_history_at_a_whole_row() {
    let both = five_lines_with(&["a", "b"]).len();
    let newest = five_lines_with(&["b"]);
    let screen = five_lines_with(&[]);
    assert_eq!(
        five_lines().restoration(both - 1),
        kept(newest.clone(), true)
    );
    assert_eq!(
        five_lines().restoration(newest.len() + 5),
        kept(newest.clone(), true)
    );
    assert_eq!(
        five_lines().restoration(newest.len()),
        kept(newest.clone(), true)
    );
    assert_eq!(
        five_lines().restoration(newest.len() - 1),
        kept(screen.clone(), true)
    );
    assert_eq!(
        five_lines().restoration(screen.len()),
        kept(screen.clone(), true)
    );
}

/// WLIM-06 (crate case, #1316): a screen that alone is over the budget is
/// not restored; the refusal names what it needs.
#[test]
fn a_screen_over_the_budget_is_refused() {
    let screen = five_lines_with(&[]).len();
    assert_eq!(
        five_lines().restoration(screen - 1),
        Err(ScreenTooLarge {
            needed: screen,
            budget: screen - 1,
        })
    );
    assert_eq!(
        model(10, 3, HISTORY).restoration(0),
        Err(ScreenTooLarge {
            needed: [
                PROLOGUE,
                "\x1b[1;1H\x1b[0m\x1b7\x1b[1;1H\x1b[0m",
                MODES,
                DIRECT_MODES,
                "\x1b[1;1H\x1b[0m"
            ]
            .concat()
            .len(),
            budget: 0,
        })
    );
}

/// WLIM-06 (crate case, #1316): a model that already discarded older history
/// says it was left out even when every row it keeps fits.
#[test]
fn history_the_model_discarded_is_left_out() {
    let mut truncated = model(10, 3, 1);
    feed(&mut truncated, b"a\r\nb\r\nc\r\nd\r\ne").unwrap();
    assert_eq!(truncated.history(), ["b"]);
    let redraw = truncated.restoration(usize::MAX).unwrap();
    assert!(redraw.older_omitted);
    assert_eq!(redraw.bytes, five_lines_with(&["b"]));
}

/// WLIM-06 (crate case, #1316): history cut by the budget leaves the fresh
/// model with the newest rows only, and its screen, cursor and modes whole.
#[test]
fn a_cut_restoration_rebuilds_the_newest_rows_and_the_whole_screen() {
    let mut original = fed(12, 3, "\x1b[?1h\x1b[3 q");
    let lines: String = (1..=40).map(|n| format!("row {n}\r\n")).collect();
    feed(&mut original, lines.as_bytes()).unwrap();
    feed(&mut original, b"\x1b[34mprompt").unwrap();
    let all = whole(&mut original).bytes.len();
    // History is rows 1 to 38. Taking 160 bytes off the whole restoration
    // drops rows from the oldest end until 160 are freed: rows 1 to 9 cost
    // 15 bytes each and rows 10 and 11 16 each, so 151 bytes is not
    // enough and 167 is; the rows' scroll-off stays two line feeds.
    let row_bytes = row("row 10").len();
    let redraw = original.restoration(all - 10 * row_bytes).unwrap();
    assert!(redraw.older_omitted);
    let copy = redrawn(&original, &redraw);
    let expected: Vec<String> = (12..=38).map(|n| format!("row {n}")).collect();
    assert_eq!(copy.history(), expected);
    assert_eq!(copy.screen(), original.screen());
    assert_eq!(copy.view().cursor(), original.view().cursor());
    assert_eq!(copy.view().modes(), original.view().modes());
}

/// #1316: a restoration reads the model without changing what it paints,
/// the alternate screen's and a staged restoration's included.
#[test]
fn a_restoration_changes_nothing_the_model_paints() {
    let mut original = fed(8, 3, "one\r\ntwo\r\nthree\r\nfour\x1b[?1049hal\x1b[2;2H");
    let before = painted(&original.view());
    whole(&mut original);
    assert_eq!(painted(&original.view()), before);
    original.stage(original.geometry()).unwrap();
    whole(&mut original);
    assert_eq!(painted(&original.view()), before);
}
