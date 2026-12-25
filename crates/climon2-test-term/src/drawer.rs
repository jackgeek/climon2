//! The large sessions drawer as a host shows it (#858, #1490;
//! docs/for-humans/behaviour/monitor/sessions-drawer.md, "The sessions
//! list"): a dialog titled `sessions` centred on the host, the search on its
//! first line inside, a rule under it joined to the dialog's line while
//! chrome is on, one line per matching row in the columns name, title,
//! machine and status, another rule over the highlighted row's annotations
//! where there is room (#1491), and one over a hub monitor's status strip on
//! its last line. Screen text has one character per host column.
use crate::Terminal;

/// The open large drawer, as one whole frame shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Large {
    /// The search text, empty while its placeholder shows.
    pub search: String,
    pub rows: Vec<Row>,
    /// What the list says while it has no row.
    pub empty: Option<String>,
    /// The annotations pane's lines as drawn, while there is one.
    pub pane: Option<Vec<String>>,
    /// The last line, while it holds a strip or a refusal.
    pub strip: Option<String>,
    /// The host columns: the first after the marker's, and the one after
    /// the last of the list.
    pub columns: (usize, usize),
}

/// A listed row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    /// Its host row.
    pub at: usize,
    /// Whether the selected session's `▶` marks it.
    pub marked: bool,
    /// Its name, title and machine as drawn, without the blanks around them.
    pub label: String,
    /// Its status label, without its padding.
    pub status: String,
}

impl Row {
    /// The row on host row `at` whose cells after its mark say `text`, none
    /// where they are blank. Its status is what follows the last two blanks: the gap between columns
    /// and the label's padding part it from the rest, and no label has two.
    fn read(at: usize, marked: bool, text: &str) -> Option<Self> {
        let text = text.trim();
        let (label, status) = text.rsplit_once("  ").unwrap_or(("", text));
        (!text.is_empty()).then(|| Self {
            at,
            marked,
            label: label.trim_end().to_owned(),
            status: status.to_owned(),
        })
    }

    /// The row as drawn: its label, then its status.
    fn text(&self) -> String {
        format!("{}  {}", self.label, self.status)
    }
}

/// What the empty search shows, after the cursor's cell.
const PLACEHOLDER: &str = " Search sessions";
/// What the list says with no session, and with none the search matches.
const EMPTY: [&str; 2] = ["No sessions to show.", "No session matches"];

/// The text typed in the search that `line` shows between its brackets;
/// none where it shows no whole field.
fn typed(line: &str) -> Option<String> {
    let inside = line.trim().strip_prefix("[ ")?.strip_suffix(" ]")?;
    let typed = [inside.trim_end(), ""][usize::from(inside.trim_end() == PLACEHOLDER)];
    Some(typed.to_owned())
}

impl Large {
    /// The rows' texts, each as drawn: its label, then its status.
    pub fn texts(&self) -> Vec<String> {
        self.rows.iter().map(Row::text).collect()
    }
}

/// The large drawer on `screen`, once it is drawn whole at rest, centred:
/// none while it is closed, half drawn or moving.
pub fn large(screen: &str) -> Option<Large> {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    let drawn = Drawn::centred(&lines)?;
    let (marker, edge) = drawn.inside;
    let said = |row: usize| text(&lines[row], marker + 1, edge);
    // A row ends before the list's scroll bar, in the last column inside.
    let listed_row = |row: usize| text(&lines[row], marker + 1, edge - 1);
    let end = drawn.last(&lines)?;
    let mut inside = drawn.separator..end;
    let ruled = |row: &usize| drawn.ruled(&lines[*row]);
    let whole = inside.all(|row| ruled(&row) || drawn.whole(&lines[row]));
    let marked = |row: usize| lines[row].get(marker) == Some(&'▶');
    let rule_after = |row: usize| (row..end).find(ruled).unwrap_or(end);
    let rows = drawn.separator + 1..rule_after(drawn.separator + 1);
    let under = (rows.end + 1).min(end);
    let pane = under..rule_after(under);
    // The strip is one line, and the pane never so short.
    let pane = [under..under, pane.clone()][usize::from(pane.len() > 1)].clone();
    let search = typed(&said(drawn.separator - 1))?;
    let first = said(rows.start);
    let empty = EMPTY
        .contains(&first.trim())
        .then(|| first.trim().to_owned());
    let listed = empty.is_none();
    whole.then(|| Large {
        search,
        rows: rows
            .filter(|_| listed)
            .filter_map(|row| Row::read(row, marked(row), &listed_row(row)))
            .collect(),
        empty,
        strip: (pane.end..end)
            .filter(|row| !ruled(row))
            .map(said)
            .find(|said| !said.is_empty()),
        pane: (!pane.is_empty()).then(|| pane.map(said).collect()),
        columns: (marker + 1, edge),
    })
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

    /// Whether `line` is a rule across the drawer, as the one under its
    /// search is.
    fn ruled(&self, line: &[char]) -> bool {
        let end = self.inside.1 - usize::from(!self.lined);
        let sides = [[' ', ' '], ['├', '┤']][usize::from(self.lined)];
        line.get(self.left) == Some(&sides[0])
            && self.left + run(&line[self.left..]) == end
            && line.get(end) == Some(&sides[1])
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
/// one of its rules from the host's first column to its `┤` edge, down to the
/// edge alone.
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
    let ruled = matches!(line.first(), Some('─' | '├'));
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

/// Where `line`'s run of `─` after its first cell ends.
fn run(line: &[char]) -> usize {
    let rest = line.iter().skip(1).position(|cell| *cell != '─');
    rest.map_or(line.len(), |at| at + 1)
}

/// The large drawer on `terminal`'s screen, as [`large`] finds it.
pub fn open(terminal: &Terminal) -> Option<Large> {
    large(&terminal.screen())
}

/// `large`'s rows that are highlighted on `terminal`: reversed in the list's
/// first column after the marker's, which no label in a style of its own
/// reaches. The last column inside is the list's scroll bar's.
fn lit<'a>(terminal: &Terminal, large: &'a Large) -> impl Iterator<Item = &'a Row> {
    let column = large.columns.0;
    large.rows.iter().filter(move |row| {
        let cells = terminal.cells(row.at);
        cells.get(column).is_some_and(|cell| cell.rendition.inverse)
    })
}

/// The host rows of `large`'s highlighted rows on `terminal`.
pub fn highlighted(terminal: &Terminal, large: &Large) -> Vec<usize> {
    lit(terminal, large).map(|row| row.at).collect()
}

/// The text of `large`'s highlighted rows on `terminal`.
pub fn highlighted_texts(terminal: &Terminal, large: &Large) -> Vec<String> {
    lit(terminal, large).map(Row::text).collect()
}

#[cfg(test)]
mod tests {
    use super::{Row, any, large};

    /// The large drawer sliding out: its rule from the host's first column
    /// to its edge, down to the edge alone; a run that ends otherwise is no
    /// drawer's.
    #[test]
    fn a_sliver_of_its_rule_is_a_drawer() {
        assert!(any("top\n    │\n────┤\n│   │\n"));
        assert!(any("top\n│\n┤\n│\n"));
        assert!(!any("top\n────│\n────\n"));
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

    fn row(at: usize, marked: bool, label: &str, status: &str) -> Row {
        let (label, status) = (label.to_owned(), status.to_owned());
        Row {
            at,
            marked,
            label,
            status,
        }
    }

    /// The large drawer is read inside its line, centred over the session
    /// and the small drawer (#1484): not while it is still moving to its
    /// place, nor half drawn. Each row's status is parted from its label
    /// (#1490), the list's scroll bar in the last column inside is no part
    /// of a row (#1497), and one line after another rule is the strip.
    #[test]
    fn the_large_drawer_is_read_once_it_is_centred() {
        let whole = "\
 c2                            \n\
▄▄▄╭─ sessions ────────────╮▄▄▄\n\
█  │ [ api               ] │  █\n\
█  ├───────────────────────┤  █\n\
█  │▶api  a b  pi   Failed │  █\n\
█  │              On hold █│  █\n\
█  │                       │  █\n\
█  ├───────────────────────┤  █\n\
█  │ ● pi                  │  █\n\
█  ╰───────────────────────╯  █\n";
        let found = large(whole).expect("drawn whole");
        assert_eq!((found.search.as_str(), found.columns), ("api", (5, 27)));
        let rows = [
            row(4, true, "api  a b  pi", "Failed"),
            row(5, false, "", "On hold"),
        ];
        assert_eq!(found.rows, rows);
        assert_eq!(found.texts()[0], "api  a b  pi  Failed");
        assert_eq!(found.strip.as_deref(), Some("● pi"));
        assert_eq!(found.pane, None);
        assert!(any(whole));
        let moving: String = whole.lines().map(|line| format!("{line}    \n")).collect();
        assert_eq!(large(&moving), None, "left of its place");
        assert!(any(&moving));
        assert_eq!(large(&whole.replace('╰', " ")), None);
        assert_eq!(large(&whole.replace(" ] ", "   ")), None, "half a field");
        assert_eq!(found.empty, None);
        assert_eq!(large(&whole.replace("Failed │", "Failed  ")), None);
    }

    /// The search is empty while its placeholder shows, which starts after
    /// the cursor's cell, and what an empty list says is no row (#1489).
    #[test]
    fn a_placeholder_is_no_search_and_an_empty_list_has_no_row() {
        let screen = |search: &str, said: &str| {
            let (rule, edge) = ("─".repeat(25), "─".repeat(13));
            format!(
                "╭─ sessions {edge}─╮\n│ [ {search:19} ] │\n├{rule}┤\n\
                 │ {said:24}│\n╰{rule}╯\n"
            )
        };
        for (shown, search) in [
            (" Search sessions", ""),
            ("Search sessions", "Search sessions"),
            ("", ""),
        ] {
            for said in super::EMPTY {
                let found = large(&screen(shown, said)).expect("drawn whole");
                assert_eq!(found.search, search);
                assert_eq!((found.rows, found.empty.as_deref()), (vec![], Some(said)));
            }
        }
        let found = large(&screen("a", "api  Idle")).expect("drawn whole");
        assert_eq!(
            (found.rows, found.empty),
            (vec![row(3, false, "api", "Idle")], None)
        );
    }

    /// The lines after the list's rule are the annotations pane's, blank
    /// ones too, and a strip's after one more (#1491).
    #[test]
    fn the_annotations_pane_is_read_between_the_list_and_the_strip() {
        let strip = "├───────────────┤\n│ ● pi          │\n";
        let whole = format!(
            "\
╭─ sessions ────╮\n\
│ [ api       ] │\n\
├───────────────┤\n\
│▶api      Idle │\n\
├───────────────┤\n\
│ Name    api   │\n\
│ Note    a  b  │\n\
│               │\n\
{strip}╰───────────────╯\n"
        );
        let pane = ["Name    api", "Note    a  b", ""].map(str::to_owned);
        for (screen, strip) in [(whole.replace(strip, ""), None), (whole, Some("● pi"))] {
            let found = large(&screen).expect("drawn whole");
            assert_eq!(found.rows, [row(3, true, "api", "Idle")]);
            assert_eq!(found.pane.as_deref(), Some(&pane[..]));
            assert_eq!(found.strip.as_deref(), strip);
        }
    }

    /// With chrome off it has a heading and no line; on a host of 10 rows
    /// or more the last row is the session's.
    #[test]
    fn the_large_drawer_without_a_line_is_read_under_its_heading() {
        let mut screen = "\
 c2           \n\
x sessions   x\n\
x [ api    ] x\n\
x ────────── x\n\
x▶api   Idle x\n"
            .to_owned();
        screen.push_str(&"x            x\n".repeat(3));
        screen.push_str("x ────────── x\nx ● laptop   x\n$ sessions    \n");
        let found = large(&screen).expect("drawn whole");
        assert_eq!((found.search.as_str(), found.columns), ("api", (2, 13)));
        assert_eq!(found.rows, [row(4, true, "api", "Idle")]);
        assert_eq!(found.strip.as_deref(), Some("● laptop"));
        assert!(any(&screen));
        assert!(!any("x sessions\n\nx no rule\n"));
        assert!(!any("x sessions\n\nx           x\n"), "no rule");
        assert!(!any("x sessions\n\nx ─────────x\n"), "a longer rule");
    }
}
