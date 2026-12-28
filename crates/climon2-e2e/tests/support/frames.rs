//! Every frame a packaged monitor handed its host, read from the bytes the
//! host received, for a suite that asks what a frame shows and not only
//! what the host's screen shows when the test looks. The monitor paints
//! each frame whole, every cell of it, so a frame's bytes alone say what it
//! shows. A toast that came and went while a loaded machine kept the test
//! waiting is still found, and one shown where it should not be for a
//! single frame is not missed.
use climon2_test_term::Terminal;

/// What begins a frame: the cursor hidden while its cells are written,
/// which nothing else the monitor writes does.
const BEGINS: &str = "\x1b[?25l";
/// What ends a frame's cells: every rendition inside it is `0;...`.
const ENDS: &str = "\x1b[0m";

/// The screens of the frames `terminal` received whole since it had
/// received `mark` bytes ([`Terminal::received_total`]), oldest first: the
/// rows of each joined by line feeds, one character per column, as
/// [`Terminal::screen`] gives a screen. A frame part of which came before
/// `mark` is left out.
pub fn since(terminal: &Terminal, mark: u64) -> Vec<String> {
    let received = loop {
        let total = terminal.received_total();
        let received = terminal.received_tail(usize::try_from(total - mark).unwrap());
        // Bytes that came between the reads push out as many of the first.
        if terminal.received_total() == total {
            break received;
        }
    };
    let received = String::from_utf8_lossy(&received);
    let frames = received.split(BEGINS).skip(1);
    frames
        .filter_map(|frame| Some(drawn(frame.split_once(ENDS)?.0)))
        .collect()
}

/// The screen the `cells` of one frame paint: text, and CSI sequences, of
/// which only CUP moves the text.
fn drawn(cells: &str) -> String {
    let mut rows: Vec<Vec<char>> = Vec::new();
    let mut at = (0, 0);
    let mut pieces = cells.split("\x1b[");
    let first = pieces.next().unwrap_or_default();
    assert_eq!(first, "", "a frame begins with where its cells go");
    for piece in pieces {
        let end = piece.find(|end: char| end.is_ascii_alphabetic()).unwrap();
        let (parameters, rest) = piece.split_at(end);
        if let Some(text) = rest.strip_prefix('H') {
            let (row, column) = parameters.split_once(';').unwrap();
            let from_one = |number: &str| number.parse::<usize>().unwrap() - 1;
            at = (from_one(row), from_one(column));
            write(&mut rows, &mut at, text);
        } else {
            write(&mut rows, &mut at, &rest[1..]);
        }
    }
    let rows: Vec<String> = rows.into_iter().map(String::from_iter).collect();
    rows.join("\n")
}

/// Writes `text` into `rows` from `at`, and moves `at` past it.
fn write(rows: &mut Vec<Vec<char>>, (row, column): &mut (usize, usize), text: &str) {
    for character in text.chars() {
        if rows.len() <= *row {
            rows.resize(*row + 1, Vec::new());
        }
        let line = &mut rows[*row];
        if line.len() <= *column {
            line.resize(*column + 1, ' ');
        }
        line[*column] = character;
        *column += 1;
    }
}
