//! The large sessions drawer as a host shows it (#858;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md, "Large layout"):
//! a dialog titled `sessions` centred on the host, the search on its first
//! line inside, a rule under it joined to the dialog's line while chrome is
//! on, one line per matching row, the highlighted row's annotations right
//! of a `│` while the drawer has 60 cells inside, and a hub monitor's
//! status strip on its last line. Screen text has one character per host
//! column.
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

/// The large drawer on `screen`, once it is drawn whole at rest, centred:
/// none while it is closed, half drawn or moving.
pub fn large(screen: &str) -> Option<Large> {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    let drawn = Drawn::centred(&lines)?;
    let (marker, edge) = drawn.inside;
    let divider = drawn.divider(&lines);
    let mut large = Large {
        search: text(&lines[drawn.separator - 1], marker + 1, edge),
        rows: Vec::new(),
        pane: Vec::new(),
        strip: None,
        columns: (marker + 1, divider.unwrap_or(edge)),
        marked: Vec::new(),
    };
    let listed = lines.iter().enumerate().take(drawn.last(&lines)?);
    for (row, line) in listed.skip(drawn.separator + 1) {
        drawn.whole(line).then_some(())?;
        large.read(row, line, &drawn, divider);
    }
    Some(large)
}

impl Large {
    /// Reads `line`, on host row `row` under the search: the strip, or a
    /// row left of any `divider` and the pane right of it.
    fn read(&mut self, row: usize, line: &[char], drawn: &Drawn, divider: Option<usize>) {
        let (marker, edge) = drawn.inside;
        let listed = text(line, self.columns.0, self.columns.1);
        let strip = divider.map_or_else(
            || is_strip(&listed, line, marker),
            |divider| line.get(divider) != Some(&'│'),
        );
        if strip {
            self.strip = Some(text(line, marker, edge)).filter(|strip| !strip.is_empty());
            return;
        }
        let pane = divider.map(|divider| text(line, divider + 1, edge));
        self.pane
            .extend(pane.map(|pane| pane.trim_start().to_owned()));
        if !listed.is_empty() {
            self.marked.push(line.get(marker) == Some(&'▌'));
            self.rows.push((row, listed.trim_start().to_owned()));
        }
    }
}

/// A dialog titled `sessions` with a search and the rule under it.
struct Drawn {
    lined: bool,
    /// Its first column, and the columns inside any line: the marker's,
    /// and the one after the last.
    left: usize,
    inside: (usize, usize),
    /// The rule's host row.
    separator: usize,
}

impl Drawn {
    /// The first on `lines`, if it is centred on the host.
    fn centred(lines: &[Vec<char>]) -> Option<Self> {
        let cols = lines.iter().map(Vec::len).max()?;
        let mut rows = lines.iter().enumerate();
        let drawn = rows.find_map(|(row, _)| lined(lines, row).or_else(|| bare(lines, row)))?;
        (drawn.left == (cols - drawn.width()) / 2).then_some(drawn)
    }

    fn width(&self) -> usize {
        let line = usize::from(self.lined);
        self.inside.1 + line - self.left
    }

    /// The column of the annotations pane's divider, which starts in the
    /// rule.
    fn divider(&self, lines: &[Vec<char>]) -> Option<usize> {
        let (from, to) = self.inside;
        (from..to).find(|column| lines[self.separator][*column] == '┬')
    }

    /// Whether `line` has the drawer's line at both sides, if it has one.
    fn whole(&self, line: &[char]) -> bool {
        let sides = [self.left, self.inside.1];
        !self.lined || sides.iter().all(|at| line.get(*at) == Some(&'│'))
    }

    /// The host row after its rows: its bottom line's, or without a line
    /// the host's last, which a host of 10 rows or more leaves free.
    fn last(&self, lines: &[Vec<char>]) -> Option<usize> {
        if !self.lined {
            return Some(lines.len() - usize::from(lines.len() >= 10));
        }
        let bottom = |line: &Vec<char>| line.get(self.left) == Some(&'╰');
        (self.separator..lines.len()).find(|row| bottom(&lines[*row]))
    }
}

/// The drawer with chrome on whose title is on line `row`.
fn lined(lines: &[Vec<char>], row: usize) -> Option<Drawn> {
    let left = at(&lines[row], TITLED)?;
    let line = lines.get(row + 2)?;
    (line.get(left) == Some(&'├')).then_some(())?;
    let edge = left + run(&line[left..]);
    (line.get(edge) == Some(&'┤')).then_some(Drawn {
        lined: true,
        left,
        inside: (left + 1, edge),
        separator: row + 2,
    })
}

/// The drawer with chrome off whose heading is on line `row`: the rule two
/// lines below starts under the heading's first letter, blank on each side.
fn bare(lines: &[Vec<char>], row: usize) -> Option<Drawn> {
    let left = at(&lines[row], " sessions")?;
    let line = lines.get(row + 2)?;
    let end = left + run(&line[left..]);
    let ruled = line.get(left..left + 2) == Some(&[' ', '─']);
    (ruled && line.get(end) == Some(&' ')).then_some(Drawn {
        lined: false,
        left,
        inside: (left, end + 1),
        separator: row + 2,
    })
}

/// The large drawer's title in the top edge of its box.
const TITLED: &str = "╭─ sessions ";

/// Where `line` first says `wanted`.
fn at(line: &[char], wanted: &str) -> Option<usize> {
    let wanted: Vec<char> = wanted.chars().collect();
    line.windows(wanted.len()).position(|each| each == wanted)
}

/// `line`'s cells `from` up to `to`, without trailing blanks.
fn text(line: &[char], from: usize, to: usize) -> String {
    let cells = line.get(from..to.min(line.len())).unwrap_or_default();
    cells.iter().collect::<String>().trim_end().to_owned()
}

/// Whether `screen` shows any of a large drawer, drawn whole, between
/// small and large, or sliding in or out (#911): its title, or a sliver of
/// its rule from the host's first column to its `┤` edge, down to the edge
/// alone. A sliver can start at the annotations pane's `┬` (#1002).
pub fn any(screen: &str) -> bool {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    lines.iter().enumerate().any(|(row, line)| {
        let titled = at(line, TITLED).is_some() || bare(&lines, row).is_some();
        titled || slides_bare(&lines, row) || slides_lined(line)
    })
}

/// Whether `line` is the rule of a large drawer with chrome on sliding in
/// or out: from the host's first column to its `┤` edge, or that alone.
fn slides_lined(line: &[char]) -> bool {
    let ruled = matches!(line.first(), Some('─' | '├' | '┬'));
    line.first() == Some(&'┤') || ruled && line.get(run(line)) == Some(&'┤')
}

/// Whether line `row` of `lines` is the rule of a large drawer with chrome
/// off sliding in or out, from the host's first column to a blank: never
/// the small drawer's rule under the band, whose heading starts ` c2`
/// (#1475).
fn slides_bare(lines: &[Vec<char>], row: usize) -> bool {
    let line = &lines[row];
    let edge = run(line);
    let above = row.checked_sub(1).and_then(|above| lines.get(above));
    let rule = above.is_some_and(|above| above.starts_with(&[' ', 'c', '2']));
    line.first() == Some(&'─') && edge >= 8 && line.get(edge) == Some(&' ') && !rule
}

/// Where `line`'s run of `─` and `┬` after its first cell ends.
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
    use super::{any, large};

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
    /// drawer's, beside the session frame or with chrome off; the same run
    /// under a search line, sliding with chrome off, is (#1475).
    #[test]
    fn the_small_drawers_rule_under_the_band_is_no_drawer() {
        assert!(!any(
            " c2      ⌕ ≪  Alpha\n──────────▄▄▄▄\n▌ Alpha   █  █\n"
        ));
        assert!(!any(" c2      ⌕ ≪  Alpha\n──────────top\n"));
        assert!(!any(" c2      ⌕ ≪  Alpha\n────────── top\n"));
        assert!(any(" search\n────────── top\n"));
        assert!(any(" search\n──────── top\n"), "eight cells");
        assert!(!any(" search\n─────── top\n"), "seven");
    }

    /// The large drawer is read inside its line, centred over the session
    /// and the small drawer (#1484): not while it is still moving to its
    /// place, nor half drawn.
    #[test]
    fn the_large_drawer_is_read_once_it_is_centred() {
        let whole = "\
 c2                           \n\
▄▄▄╭─ sessions ───────────╮▄▄▄\n\
█  │ api                  │  █\n\
█  ├───────────┬──────────┤  █\n\
█  │▌ Idle api │ Unnamed  │  █\n\
█  │           │ No note  │  █\n\
█  ╰───────────┴──────────╯  █\n";
        let found = large(whole).expect("drawn whole");
        assert_eq!((found.search.as_str(), found.columns), ("api", (5, 15)));
        assert_eq!(found.rows, [(4, "Idle api".to_owned())]);
        assert_eq!(found.marked, [true]);
        assert_eq!(found.pane, ["Unnamed", "No note"]);
        assert!(any(whole));
        let moving: String = whole.lines().map(|line| format!("{line}    \n")).collect();
        assert_eq!(large(&moving), None, "left of its place");
        assert!(any(&moving));
        assert_eq!(large(&whole.replace('╰', " ")), None);
        assert_eq!(large(&whole.replace("Unnamed  │", "Unnamed   ")), None);
    }

    /// With chrome off it has a heading and no line; on a host of 10 rows
    /// or more the last row is the session's.
    #[test]
    fn the_large_drawer_without_a_line_is_read_under_its_heading() {
        let mut screen = "\
 c2           \n\
x sessions   x\n\
x api        x\n\
x ────────── x\n\
x▌ Idle api  x\n\
x● laptop    x\n"
            .to_owned();
        screen.push_str(&"x            x\n".repeat(3));
        screen.push_str("$ sessions    \n");
        let found = large(&screen).expect("drawn whole");
        assert_eq!((found.search.as_str(), found.columns), ("api", (2, 13)));
        assert_eq!(found.texts(), ["Idle api"]);
        assert_eq!(found.strip.as_deref(), Some("● laptop"));
        assert!(any(&screen));
        assert!(!any("x sessions\n\nx no rule\n"));
        assert!(!any("x sessions\n\nx           x\n"), "no rule");
        assert!(!any("x sessions\n\nx ─────────x\n"), "a longer rule");
    }
}
