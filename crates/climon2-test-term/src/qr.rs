//! The pairing QR code as a terminal shows it (`c2 web pair`, spec #1300):
//! which of its cells a test takes for the QR code, and what the QR code
//! standard says three of its corners hold. Every expectation here is
//! written from the standard and from resolution #1142, never taken from
//! the code that draws.
use crate::{AnsiColor, Cell, Color, Terminal};

/// A finder pattern in half-block characters: seven modules a side, a
/// dark ring around a dark square of three. Every QR code has one in
/// three of its corners, inside a quiet zone of four modules.
pub const FINDER: [&str; 4] = ["█▀▀▀▀▀█", "█ ███ █", "█ ▀▀▀ █", "▀▀▀▀▀▀▀"];

/// The modules of the quiet zone on each side, which are columns, and its
/// rows of characters, two modules each.
const QUIET: usize = 4;

/// Whether `cell` is drawn in the QR code's own colours, black on white.
fn own_colours(cell: &Cell) -> bool {
    cell.foreground == Color::Ansi(AnsiColor::Black)
        && cell.background == Color::Ansi(AnsiColor::White)
}

/// The QR code in `rows` of cells: the cells in its own colours of each
/// row that has any, in order.
#[must_use]
pub fn drawn(rows: &[Vec<Cell>]) -> Vec<String> {
    let coloured = rows.iter().map(|row| {
        let own = row.iter().filter(|cell| own_colours(cell));
        own.map(|cell| cell.text.as_str()).collect::<String>()
    });
    coloured.filter(|row| !row.is_empty()).collect()
}

/// The QR code that `terminal` shows now: empty when it shows none.
#[must_use]
pub fn shown(terminal: &Terminal) -> Vec<String> {
    let (rows, _) = terminal.size();
    let cells: Vec<_> = (0..usize::from(rows))
        .map(|row| terminal.cells(row))
        .collect();
    drawn(&cells)
}

/// The four characters rows of `rows` from row `top` on, from column
/// `left` on, seven columns each.
fn corner(rows: &[String], top: usize, left: usize) -> Vec<String> {
    let rows = rows.iter().skip(top).take(FINDER.len());
    rows.map(|row| row.chars().skip(left).take(7).collect())
        .collect()
}

/// Why `rows` are no QR code as `c2 web pair` draws one, if they are
/// none: a square of modules, two to a row of characters, in a quiet
/// zone of four, with a finder pattern in its top left, top right and
/// bottom left corners.
#[must_use]
pub fn fault(rows: &[String]) -> Option<String> {
    let wide = rows.first().map_or(0, |row| row.chars().count());
    if rows.iter().any(|row| row.chars().count() != wide) {
        return Some("its rows differ in width".to_owned());
    }
    // A side of 4v + 17 modules is odd, and so is the side with its quiet
    // zone: the last row of characters holds one row of modules.
    let modules = wide
        .checked_sub(2 * QUIET)
        .filter(|side| *side >= 21 && side % 4 == 1);
    let Some(modules) = modules else {
        return Some(format!("{wide} columns are no QR code's width"));
    };
    if rows.len() != wide.div_ceil(2) {
        return Some(format!("{} rows for {wide} columns", rows.len()));
    }
    let far = QUIET + modules - 7;
    let corners = [
        ("top left", QUIET / 2, QUIET),
        ("top right", QUIET / 2, far),
        ("bottom left", far / 2, QUIET),
    ];
    corners.into_iter().find_map(|(name, top, left)| {
        let found = corner(rows, top, left);
        (found != FINDER).then(|| format!("no finder pattern at the {name}: {found:?}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A QR code of 21 modules a side that holds nothing but its three
    /// finder patterns, in its quiet zone.
    fn smallest() -> Vec<String> {
        let blank = " ".repeat(29);
        let top: Vec<String> = FINDER
            .iter()
            .map(|finder| format!("    {finder}       {finder}    "))
            .collect();
        let bottom = FINDER.iter().map(|finder| format!("    {finder:<25}"));
        let mut rows = vec![blank.clone(); 2];
        rows.extend(top);
        rows.extend(vec![blank.clone(); 3]);
        rows.extend(bottom);
        rows.extend(vec![blank; 2]);
        rows
    }

    #[test]
    fn a_square_with_its_three_finder_patterns_is_a_qr_code() {
        let rows = smallest();
        assert_eq!((rows.len(), rows[0].chars().count()), (15, 29));
        assert_eq!(fault(&rows), None);
    }

    #[test]
    fn anything_else_is_none_and_says_why() {
        let faulty = |change: fn(&mut Vec<String>)| {
            let mut rows = smallest();
            change(&mut rows);
            fault(&rows).expect("a fault")
        };
        assert_eq!(fault(&[]).unwrap(), "0 columns are no QR code's width");
        assert_eq!(faulty(|rows| rows[3].push(' ')), "its rows differ in width");
        assert_eq!(
            faulty(|rows| rows.iter_mut().for_each(|row| row.push(' '))),
            "30 columns are no QR code's width"
        );
        assert_eq!(faulty(|rows| drop(rows.pop())), "14 rows for 29 columns");
        let moved = faulty(|rows| rows.swap(1, 2));
        assert!(
            moved.starts_with("no finder pattern at the top left: "),
            "{moved}"
        );
        let wiped = faulty(|rows| rows[3] = rows[3].replacen("█ ███ █", "█     █", 1));
        assert!(
            wiped.starts_with("no finder pattern at the top left: "),
            "{wiped}"
        );
        let right = faulty(|rows| rows[4] = format!("    {}{}", FINDER[2], " ".repeat(18)));
        assert!(
            right.starts_with("no finder pattern at the top right: "),
            "{right}"
        );
        let low = faulty(|rows| rows[10] = " ".repeat(29));
        assert!(
            low.starts_with("no finder pattern at the bottom left: "),
            "{low}"
        );
    }

    /// Only cells drawn black on white are the QR code's, and a row with
    /// none is no row of it.
    #[test]
    fn the_qr_code_is_the_cells_in_its_own_colours() {
        let cell = |text: &str, own: bool| {
            let colour = |colour| {
                if own {
                    Color::Ansi(colour)
                } else {
                    Color::Default
                }
            };
            Cell {
                text: text.to_owned(),
                foreground: colour(AnsiColor::Black),
                background: colour(AnsiColor::White),
                ..Cell::default()
            }
        };
        let white_on_black = Cell {
            foreground: Color::Ansi(AnsiColor::White),
            background: Color::Ansi(AnsiColor::Black),
            ..cell("█", true)
        };
        let rows = vec![
            vec![cell("O", false), cell("r", false)],
            vec![
                cell("█", true),
                cell(" ", true),
                cell(" ", false),
                cell("x", false),
            ],
            vec![white_on_black, cell("▀", true), cell("▄", true)],
        ];
        assert_eq!(drawn(&rows), ["█ ", "▀▄"]);
        assert_eq!(drawn(&[]), Vec::<String>::new());
    }
}
