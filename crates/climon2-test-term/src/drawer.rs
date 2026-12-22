//! The large sessions drawer as a host shows it (#858;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md, "Large layout"):
//! the search on its first line inside, a bright black line under it
//! joined to the drawer's right edge with `┤`, unless it sits on the tint
//! (and to a border with `├` while chrome is on), one line per matching row, the highlighted row's
//! annotations right of a `│` while the drawer has 60 cells inside, and a
//! hub monitor's status strip on its last line. Screen text has one
//! character per host column.
use crate::Terminal;

/// The open large drawer, as one whole frame shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Large {
    /// The search text.
    pub search: String,
    /// Each listed row: its host row and its text after the marker's
    /// column, trimmed: an inverted status label's padding is not text.
    pub rows: Vec<(usize, String)>,
    /// The annotations pane's lines, trimmed, while there is one.
    pub pane: Vec<String>,
    /// The last line, while it holds a strip or a refusal.
    pub strip: Option<String>,
    /// The host columns: the first after the marker's, and the last of
    /// the list.
    pub columns: (usize, usize),
    /// Whether the selected session's `▌` marks each row.
    pub marked: Vec<bool>,
}

impl Large {
    /// The rows' texts.
    pub fn texts(&self) -> Vec<String> {
        self.rows.iter().map(|(_, text)| text.clone()).collect()
    }
}

/// The large drawer on `screen`, once it is drawn whole: none while it is
/// closed or half drawn.
pub fn large(screen: &str) -> Option<Large> {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    let separator = (0..lines.len()).find(|row| separates(&lines, *row))?;
    let line = &lines[separator];
    let bordered = line[0] == '├';
    // With chrome on the drawer is bordered: a separator without its `├`
    // is a drawer sliding in or out, not yet drawn whole (#911). Chrome on
    // shows under the band the session frame's top edge, or the drawer's
    // own border where it covers that row's first cell.
    let under = lines.get(1).map(Vec::as_slice).unwrap_or_default();
    let chrome = under.first() == Some(&'╭') || under.contains(&'▄');
    if chrome && !bordered {
        return None;
    }
    let edge = run(line);
    let edged = line.get(edge) == Some(&'┤');
    let divider = line.iter().position(|cell| *cell == '┬');
    let left = usize::from(bordered);
    let end = divider.unwrap_or(edge);
    let text = |line: &[char], from: usize, to: usize| -> String {
        line.get(from..to)
            .map(|cells| cells.iter().collect::<String>().trim_end().to_owned())
            .unwrap_or_default()
    };
    let search = text(lines.get(separator.checked_sub(1)?)?, left + 1, edge);
    let mut large = Large {
        search,
        rows: Vec::new(),
        pane: Vec::new(),
        strip: None,
        columns: (left + 1, end),
        marked: Vec::new(),
    };
    for (row, line) in lines.iter().enumerate().skip(separator + 1) {
        if bordered && line.first() == Some(&'╰') {
            return Some(large);
        }
        if edged && line.get(edge) != Some(&'│') {
            return None;
        }
        let split = divider.is_some_and(|divider| line.get(divider) == Some(&'│'));
        let listed = text(line, left + 1, end);
        if divider.is_some() && !split || divider.is_none() && is_strip(&listed, line, left) {
            large.strip = Some(text(line, left, edge)).filter(|strip| !strip.is_empty());
            continue;
        }
        if let Some(divider) = divider {
            large
                .pane
                .push(text(line, divider + 1, edge).trim_start().to_owned());
        }
        if !listed.is_empty() {
            large.marked.push(line.get(left) == Some(&'▌'));
            large.rows.push((row, listed.trim_start().to_owned()));
        }
    }
    (!bordered).then_some(large)
}

/// Whether `line` is the large drawer's line under its search: from the
/// host's first column, `─` (or `├` on a border) then more of them, the
/// divider's `┬` among them, ending in `┤` at the drawer's edge, or, on
/// the tint, a cell of another kind; never the small drawer's `│` edge.
/// Whether `screen` shows any of a large drawer, drawn whole or still
/// sliding in or out (#911): its separator line, or a sliver of it ending
/// at the drawer's `┤` edge, down to the edge alone in the host's first
/// column. A sliver can start at the annotations pane's `┬` (#1002).
pub fn any(screen: &str) -> bool {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    lines.iter().enumerate().any(|(row, line)| {
        let edge = line.first() == Some(&'┤');
        let sliver =
            matches!(line.first(), Some('─' | '├' | '┬')) && line.get(run(line)) == Some(&'┤');
        separates(&lines, row) || sliver || edge
    })
}

/// Whether line `row` of `lines` is a large drawer's separator: never the
/// small drawer's rule under the band, whose heading starts ` c2` (#1475).
fn separates(lines: &[Vec<char>], row: usize) -> bool {
    let line = &lines[row];
    let edge = run(line);
    let above = row.checked_sub(1).and_then(|above| lines.get(above));
    let rule = above.is_some_and(|above| above.starts_with(&[' ', 'c', '2']));
    matches!(line.first(), Some('─' | '├')) && edge >= 8 && line.get(edge) != Some(&'│') && !rule
}

/// Where the separator `line`'s run of `─` and `┬` after its first cell
/// ends: the drawer's edge.
fn run(line: &[char]) -> usize {
    let rest = line
        .iter()
        .skip(1)
        .position(|cell| !matches!(cell, '─' | '┬'));
    rest.map_or(line.len(), |at| at + 1)
}

/// Whether `line` of a drawer with no right half is its last line's strip
/// or refusal: a strip starts with a relay's state mark, which no status
/// does, in the marker's column.
fn is_strip(listed: &str, line: &[char], left: usize) -> bool {
    matches!(line.get(left), Some('●' | '○')) || listed.starts_with("earch is limited")
}

/// The large drawer on `terminal`'s screen, as [`large`] finds it.
pub fn open(terminal: &Terminal) -> Option<Large> {
    large(&terminal.screen())
}

/// The host rows of `large`'s rows that are highlighted on `terminal`:
/// reversed in the list's last column, which no status label reaches.
pub fn highlighted(terminal: &Terminal, large: &Large) -> Vec<usize> {
    let column = large.columns.1 - 1;
    large
        .rows
        .iter()
        .map(|(row, _)| *row)
        .filter(|row| {
            let cells = terminal.cells(*row);
            cells.get(column).is_some_and(|cell| cell.rendition.inverse)
        })
        .collect()
}

/// The text of `large`'s highlighted rows on `terminal`.
pub fn highlighted_texts(terminal: &Terminal, large: &Large) -> Vec<String> {
    let rows = highlighted(terminal, large);
    large
        .rows
        .iter()
        .filter(|(row, _)| rows.contains(row))
        .map(|(_, text)| text.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::any;

    /// The large drawer sliding out with its annotations pane (#1002): the
    /// pane's `┬` in the host's first column, the search line above it
    /// blank up to the pane's `│`.
    #[test]
    fn a_sliver_starting_at_the_pane_divider_is_a_drawer() {
        let screen = "top\n    │\n┬───┤\n│   │\n";
        assert!(any(screen));
    }

    /// The pane's `┬` alone, its run not ending at the drawer's `┤`, is not
    /// a drawer.
    #[test]
    fn a_divider_without_the_drawer_edge_is_no_drawer() {
        assert!(!any("top\n┬───│\n┬───\n"));
    }

    /// The small drawer's rule under the band's ` c2` heading is no large
    /// drawer's separator, beside the session frame or with chrome off;
    /// the same run under a search line is (#1475).
    #[test]
    fn the_small_drawers_rule_under_the_band_is_no_drawer() {
        assert!(!any(
            " c2      ⌕ ≪  Alpha\n──────────▄▄▄▄\n▌ Alpha   █  █\n"
        ));
        assert!(!any(" c2      ⌕ ≪  Alpha\n──────────top\n"));
        assert!(any(" search\n──────────top\n"));
    }
}
