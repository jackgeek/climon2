//! A restoration on demand and the live presentation after it (#1317).
use super::*;
use climon2_vt::view::{Rows, Screen};

/// Everything a monitor paints from: which screen, its cells, the history
/// beneath a normal screen, the cursor and the modes.
fn painted(view: &View<'_>) -> String {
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

/// Each row's cells, top row first.
fn cells(rows: Rows<'_>) -> Vec<Vec<climon2_vt::view::Cell<'_>>> {
    rows.iter().map(|row| row.cells().collect()).collect()
}

/// A consumer's copy of a model: a fresh model of the restoration's size,
/// fed it.
fn copied(restoration: &Restoration) -> Model {
    let size = geometry(restoration.cols, restoration.rows);
    let mut copy = Model::new(size, LIMITS).unwrap();
    copy.feed(&mut Parser::new(), &restoration.bytes).unwrap();
    copy
}

/// What `terminal`'s model paints.
fn shown(terminal: &Terminal) -> String {
    painted(&terminal.retained().expect("a model"))
}

/// Presents `bytes` to `terminal`, and gives what its copy is to hear.
fn displayed(terminal: &mut Terminal, bytes: &[u8]) -> Option<Live> {
    let display = Presentation::Display(bytes.to_vec());
    terminal.present(&mut Parser::new(), display);
    terminal.take_live()
}

/// The restoration is the model's, at its size, and the bytes the model
/// takes after it are offered once each, exactly as given: a copy fed
/// both paints what the model paints after every one.
#[test]
fn a_copy_fed_the_restoration_and_then_the_live_bytes_stays_equal_to_the_model() {
    let mut terminal = restored(b"\x1b[31mred\x1b[0m\r\nline");
    assert_eq!(displayed(&mut terminal, b" before"), None, "no copy yet");
    let restoration = terminal.restoration(usize::MAX).unwrap();
    assert_eq!((restoration.cols, restoration.rows), (10, 3));
    assert!(!restoration.older_omitted);
    let mut copy = copied(&restoration);
    assert_eq!(painted(&copy.view()), shown(&terminal));
    assert_eq!(terminal.take_live(), None, "a restoration is no news");
    let chunks: [&[u8]; 4] = [
        b"\r\n\x1b[1;32mgreen",
        b"\x1b[?25l",
        b"\r\n\r\n\r\nup",
        b"\x1b[2;3H!",
    ];
    for chunk in chunks {
        let live = displayed(&mut terminal, chunk);
        assert_eq!(live, Some(Live::Bytes(chunk.to_vec())));
        assert_eq!(terminal.take_live(), None, "offered once");
        copy.feed(&mut Parser::new(), chunk).unwrap();
        assert_eq!(painted(&copy.view()), shown(&terminal), "after {chunk:?}");
    }
}

/// A restoration says when the budget left history out.
#[test]
fn a_restoration_says_when_older_history_was_left_out() {
    let mut terminal = restored(b"1\r\n2\r\n3\r\n4\r\n5");
    let whole = terminal.restoration(usize::MAX).unwrap();
    assert!(!whole.older_omitted);
    let mut screen_only = whole.bytes.len();
    while terminal
        .restoration(screen_only)
        .is_ok_and(|cut| !cut.older_omitted)
    {
        screen_only -= 1;
    }
    let cut = terminal.restoration(screen_only).unwrap();
    assert!(cut.older_omitted);
    assert!(cut.bytes.len() < whole.bytes.len());
}

/// A screen over the budget makes no restoration, says what it needs, and
/// starts no copy: the bytes after it are not offered.
#[test]
fn a_screen_over_the_budget_is_not_restored_and_starts_no_copy() {
    let mut terminal = restored(b"text");
    let needed = terminal.restoration(usize::MAX).unwrap().bytes.len();
    let mut terminal = restored(b"text");
    assert_eq!(
        terminal.restoration(needed - 1),
        Err(Unrestored::TooLarge {
            needed,
            budget: needed - 1
        })
    );
    assert_eq!(displayed(&mut terminal, b"more"), None);
    let mut terminal = restored(b"text");
    assert!(terminal.restoration(needed).is_ok(), "exactly the budget");
}

/// A terminal with no model has nothing to restore.
#[test]
fn a_terminal_without_a_model_has_nothing_to_restore() {
    let mut terminal = Terminal::new(LIMITS);
    assert_eq!(terminal.restoration(usize::MAX), Err(Unrestored::Nothing));
}

/// A restoration from the daemon replaces the model whole: the bytes it is
/// built from are never offered, its completion supersedes the copy once,
/// and nothing is offered after it until a new restoration is asked for.
#[test]
fn a_restoration_from_the_daemon_supersedes_the_copy_once() {
    let mut parser = Parser::new();
    let mut terminal = restored(b"old");
    terminal.restoration(usize::MAX).unwrap();
    let next = authority(2, 4);
    terminal.present(&mut parser, Presentation::Begin(next, geometry(10, 3)));
    assert_eq!(
        displayed(&mut terminal, b"new"),
        None,
        "staged, not current"
    );
    terminal.present(&mut parser, Presentation::Complete);
    assert_eq!(terminal.take_live(), Some(Live::Superseded));
    assert_eq!(displayed(&mut terminal, b" after"), None);
    let again = terminal.restoration(usize::MAX).unwrap();
    assert_eq!(
        displayed(&mut terminal, b"!"),
        Some(Live::Bytes(b"!".to_vec()))
    );
    let mut copy = copied(&again);
    copy.feed(&mut parser, b"!").unwrap();
    assert_eq!(painted(&copy.view()), shown(&terminal));
}

/// Output the model refuses part-way may have changed it: it supersedes
/// the copy.
#[test]
fn refused_output_supersedes_the_copy() {
    let mandatory = Model::mandatory(geometry(10, 3), 1000);
    let limits = Limits {
        bytes: 2 * mandatory.current_model + 40_000,
        history_rows: 1000,
    };
    let mut parser = Parser::new();
    let held = authority(2, 3);
    let mut terminal = Terminal::new(limits);
    terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Complete);
    terminal.restoration(usize::MAX).unwrap();
    let marks = format!("e{}", "\u{301}".repeat(10_000));
    assert_eq!(
        displayed(&mut terminal, marks.as_bytes()),
        Some(Live::Superseded)
    );
    assert_eq!(displayed(&mut terminal, b"x"), None, "superseded once");
}

/// Output the model does not take, at a geometry it lacks or after the
/// command's end, leaves it as the copy has it: nothing is offered, and
/// the copy is not superseded.
#[test]
fn output_the_model_does_not_take_is_neither_offered_nor_superseding() {
    let mut parser = Parser::new();
    let mut terminal = restored(b"kept");
    terminal.restoration(usize::MAX).unwrap();
    terminal.present(&mut parser, Presentation::Geometry(geometry(12, 3)));
    assert_eq!(displayed(&mut terminal, b"lost"), None);
    let mut terminal = restored(b"kept");
    terminal.restoration(usize::MAX).unwrap();
    terminal.present(&mut parser, Presentation::Final);
    assert_eq!(displayed(&mut terminal, b"late"), None);
    assert!(terminal.restoration(usize::MAX).is_ok(), "the frozen view");
}
