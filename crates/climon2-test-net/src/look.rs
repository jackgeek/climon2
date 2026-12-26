//! What the monitor's terminal interface draws, as a reader of its host's
//! screen text finds it: the header on the band, the small sessions
//! drawer, and a toast. Whoever waits for one of them reads it here: the
//! packaged suites and `climon2-measure`, through `climon2-test-term`,
//! whose `drawer` and `dialog` read the large sessions drawer and the
//! dialogs. The interface's own unit tests read the frames they draw with
//! these too, so a change of the look fails there at once, and not as a
//! measurement that waits for something no longer drawn (#1920).
//!
//! Screen text is its rows joined by line feeds, one character per host
//! column.

/// The header on the band, or the whole status bar with chrome off: the
/// top row after any small drawer's heading, ` c2 … ⌕ ≪ `, or the collapsed
/// one's, `  ≫  ` or on a narrow host ` c2  `, without the blank cells
/// before it.
pub fn header(screen: &str) -> &str {
    let band = screen.lines().next().unwrap_or_default();
    let heading = band.strip_prefix(" c2").map(str::trim_start);
    let small = heading.and_then(|marks| marks.strip_prefix("⌕ ≪"));
    let header = small
        .or_else(|| band.strip_prefix(RESTORE))
        .or_else(|| narrowed(screen));
    header.unwrap_or(band).trim_start()
}

/// The collapsed sessions drawer's heading, up to its mark.
const RESTORE: &str = "  ≫";
/// Its heading where only a narrow host collapsed it (#1480).
const NARROWED: &str = " c2  ";

/// The band after the heading of a drawer that only a narrow host
/// collapsed. A session may be labelled `c2` too, so the drawer's rule
/// under it tells them apart.
fn narrowed(screen: &str) -> Option<&str> {
    let mut rows = screen.lines();
    let after = rows.next()?.strip_prefix(NARROWED)?;
    ruled(rows.next()?).then_some(after)
}

/// Whether `row` starts with the collapsed drawer's rule, five cells and
/// no more, with a cue for sessions out of sight on it or not.
fn ruled(row: &str) -> bool {
    let rules = ["─────", "─ ▲ ─", "─ ▼ ─"];
    let after = rules.iter().find_map(|rule| row.strip_prefix(rule));
    after.is_some_and(|after| !after.starts_with('─'))
}

/// Whether the header names the session labelled `label`, a remote one too:
/// the band shows no machine (#1474).
pub fn names(screen: &str, label: &str) -> bool {
    let rest = header(screen).strip_prefix(label);
    rest.is_some_and(|rest| rest.starts_with(' '))
}

/// How many columns the small sessions drawer shows with chrome on: the
/// band's heading, ` c2 … ⌕ ≪ `, over the rule under it, or over the top of
/// the selected row's frame, up to the session frame's `▄`. None for a
/// drawer too narrow for the heading's marks.
pub fn small_drawer(screen: &str) -> Option<usize> {
    let mut rows = screen.lines();
    let columns = rows.next().and_then(heading)?;
    let below: Vec<char> = rows.next()?.chars().collect();
    let (over, beside) = below.split_at_checked(columns)?;
    (one_line(over) && beside.first() == Some(&'▄')).then_some(columns)
}

/// How many columns the drawer's heading, ` c2 … ⌕ ≪ `, takes on `band`.
fn heading(band: &str) -> Option<usize> {
    let (before, _) = band.split_once("⌕ ≪")?;
    let columns = before.chars().count() + "⌕ ≪ ".chars().count();
    before.starts_with(" c2").then_some(columns)
}

/// Whether `cells` are all of the rule, or all of the top of a frame, but
/// for a cue on it.
fn one_line(cells: &[char]) -> bool {
    let arrow = cells.iter().position(|cell| ['▲', '▼'].contains(cell));
    let (before, cue) = cells.split_at(arrow.unwrap_or(cells.len()));
    let before = before.strip_suffix(&[' ']).unwrap_or(before);
    ['─', '▄'].iter().any(|line| {
        let mut after = cue.iter().skip_while(|cell| *cell != line);
        let ends = cells.last().is_none_or(|cell| cell == line);
        ends && before.iter().all(|cell| cell == line) && after.all(|cell| cell == line)
    })
}

/// The cues for sessions out of sight that the drawer beside the session
/// shows in the first `columns` host columns, small or collapsed: `▲` on
/// the rule under the band, and `▼` on the host's last row; each as it
/// reads, `▼ 5 more` or the arrow alone, or empty without one.
pub fn cues(screen: &str, columns: usize) -> [String; 2] {
    let read = |line: Option<&str>, arrow: char| {
        let cells: String = line.unwrap_or_default().chars().take(columns).collect();
        let text = cells.trim_matches(['─', '▄', '▀', '█', '│', ' ']);
        let cue = text.starts_with(arrow).then(|| text.to_owned());
        cue.unwrap_or_default()
    };
    [
        read(screen.lines().nth(1), '▲'),
        read(screen.lines().last(), '▼'),
    ]
}

/// A row of the small sessions drawer, as [`small_rows`] reads it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SmallRow {
    /// Whether it is the selected session's, framed in half blocks.
    pub selected: bool,
    /// The first line's text: a session's name, or its title if unnamed.
    pub label: String,
    /// The status at the right of the first line.
    pub status: String,
    /// The third line: a named session's title and a remote one's machine.
    /// Empty for a row of one line.
    pub third: String,
    /// The host row of its first line.
    pub at: usize,
}

/// The rows the small sessions drawer shows whole in the first `columns`
/// host columns, from under its top rule on the second host row, with
/// chrome on or off.
pub fn small_rows(screen: &str, columns: usize) -> Vec<SmallRow> {
    rows(screen, columns, 3)
}

/// The rows the small sessions drawer shows on a host under 14 rows, one
/// line and a rule each, as [`small_rows`] reads them on a taller one.
pub fn one_line_rows(screen: &str, columns: usize) -> Vec<SmallRow> {
    rows(screen, columns, 1)
}

/// The rows of `tall` lines and a rule in the first `columns` columns. One
/// whose last line a cue for sessions out of sight takes is not whole.
fn rows(screen: &str, columns: usize, tall: usize) -> Vec<SmallRow> {
    let left = |line: &str| -> String { line.chars().take(columns).collect() };
    let lines: Vec<String> = screen.lines().skip(2).map(left).collect();
    let slots = lines.chunks(tall + 1).enumerate();
    let read = slots.map_while(|(slot, lines)| {
        let text = |line: usize| Some(lines.get(line)?.trim_matches(['│', '█', ' ']).to_owned());
        lines.get(tall - 1).filter(|last| !last.starts_with('─'))?;
        let first = text(0)?;
        let (label, status) = first.rsplit_once("  ")?;
        let third = text(2).unwrap_or_default();
        Some(SmallRow {
            selected: lines[0].starts_with('█'),
            label: label.trim_end().to_owned(),
            status: status.to_owned(),
            third,
            at: 2 + (tall + 1) * slot,
        })
    });
    read.collect()
}

/// A session's block in the collapsed sessions drawer, as [`blocks`] reads
/// it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Block {
    /// Whether it is the selected session's, between `▶` and `◀`.
    pub selected: bool,
    /// The session's status letter.
    pub letter: char,
    /// Its host row.
    pub at: usize,
}

/// The blocks the collapsed sessions drawer shows in the first five host
/// columns, from the third host row down, every other row, with chrome on
/// or off. None unless its heading and its rule show.
pub fn blocks(screen: &str) -> Option<Vec<Block>> {
    let lines: Vec<&str> = screen.lines().collect();
    let folded = lines.first()?.starts_with(RESTORE) && ruled(lines.get(1)?);
    let shows = folded || narrowed(screen).is_some();
    let rows = lines.iter().enumerate().skip(2).step_by(2);
    let read = rows.map_while(|(at, line)| {
        let [mark, ' ', letter, ' '] = line.chars().take(4).collect::<Vec<_>>()[..] else {
            return None;
        };
        let selected = mark == '▶';
        letter.is_ascii_uppercase().then_some(Block {
            selected,
            letter,
            at,
        })
    });
    shows.then(|| read.collect())
}

/// Whether a toast has begun to show: its border is drawn clockwise from
/// its top-left corner. A dialog has the same corner (#1492), but a titled
/// one goes on with its title, `╭─ sessions `, as no toast does. Without a
/// title, the command palette and a confirmation look the same as a toast
/// here, so ask this only while neither is open.
pub fn toast_begun(screen: &str) -> bool {
    let titled = |after: &str| {
        let title = after.strip_prefix("─ ");
        title.is_some_and(|title| !title.starts_with([' ', '\n']) && !title.is_empty())
    };
    screen.split('╭').skip(1).any(|after| !titled(after))
}

/// Whether a toast says `text`: its line starts so after its border and a
/// blank cell. The large sessions drawer's search line can look the same.
pub fn toast_says(screen: &str, text: &str) -> bool {
    screen.contains(&format!("│ {text} "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The header is the top row's text, after the small drawer's heading
    /// while it shows, with chrome on or off.
    #[test]
    fn the_header_follows_any_drawer_heading() {
        assert_eq!(header(" api    Running \n▄▄▄▄\n"), "api    Running ");
        assert_eq!(header(" c2     ⌕ ≪  api    Running \n"), "api    Running ");
        assert_eq!(header(" c2 ⌕ ≪ api    Running"), "api    Running");
        assert_eq!(header("  ≫   api    Running "), "api    Running ");
        assert_eq!(header(" c2 notes    Running"), "c2 notes    Running");
        assert_eq!(header(""), "");
    }

    /// The whole label is named, and not a title that starts with a
    /// machine's name as one of that machine's; no other row names one.
    #[test]
    fn the_header_names_the_whole_label() {
        assert!(names(" s001    Running ", "s001"));
        assert!(names(" c2     ⌕ ≪  s001    Running ", "s001"));
        assert!(!names(" s0012    Running ", "s001"));
        assert!(!names(" s001", "s001"), "cut short");
        assert!(!names(" laptop: r006    Running ", "r006"));
        assert!(names(" laptop: r006    Running ", "laptop: r006"));
        assert!(!names(" n001    Idle \n s001    Running ", "s001"));
    }

    /// The small drawer is as wide as its rule under its heading, up to
    /// the session frame.
    #[test]
    fn the_small_drawer_is_as_wide_as_its_rule() {
        let shown = " c2     ⌕ ≪  api\n────────────▄▄▄▄\n";
        assert_eq!(small_drawer(shown), Some(12));
        let selected = " c2     ⌕ ≪  api\n▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄\n█ api  Running  █\n";
        assert_eq!(small_drawer(selected), Some(12), "its first row selected");
        for over in ["─ ▲ 9 more ─", "▄▄▄▄ ▲ ▄▄▄▄▄", "─── ▼ ──────"]
        {
            let cued = format!(" c2     ⌕ ≪  api\n{over}▄▄▄▄\n");
            assert_eq!(small_drawer(&cued), Some(12), "{over}");
        }
        for over in [
            "─ ▲ 9 more ▄",
            "▄▄▄▄ ▲ ─────",
            "─── ▲ ──x───",
            " ── ▲ ──────",
        ] {
            let other = format!(" c2     ⌕ ≪  api\n{over}▄▄▄▄\n");
            assert_eq!(small_drawer(&other), None, "{over}");
        }
        assert_eq!(small_drawer(" c2\n───▄▄▄\n"), None, "no marks");
        let covered = " c2     ⌕ ≪  api\n──╭─────╮───▄▄▄▄\n";
        assert_eq!(small_drawer(covered), None);
        assert_eq!(small_drawer(" c2     ⌕ ≪ api\n────────────top\n"), None);
        assert_eq!(small_drawer(" c2     ⌕ ≪ api\n            ▄▄▄\n"), None);
        assert_eq!(small_drawer(" c2     ⌕ ≪ api\n────\n"), None);
        assert_eq!(small_drawer(" api    Running\n▄▄▄▄\n"), None);
        assert_eq!(small_drawer(" c2 notes    Running\n▄▄▄▄\n"), None);
        assert_eq!(small_drawer("x\n────▄▄\n"), None, "no heading");
        assert_eq!(small_drawer(" c2 ⌕ ≪ api\n────top\n"), None, "chrome off");
        assert_eq!(small_drawer(" c2"), None);
    }

    /// A small row is its label, status and third line, without the selected
    /// row's frame or the drawer's edge; what is cut off, blank or beside
    /// the drawer is no row.
    #[test]
    fn a_small_row_is_read_without_its_frame() {
        let screen = " c2          ⌕ ≪  api\n\
                      ▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄▄─\n\
                      █ api   Link lost  █│ $\n\
                      █▶                ◀█│\n\
                      █ vim a      yak   █│\n\
                      ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀│\n \
                      make b  Running    │ $  ls\n\
                      \u{20}                   │\n\
                      \u{20}                   │\n\
                      ────────────────────│\n \
                      web     Idle\n";
        let row = |selected, [label, status, third]: [&str; 3], at| SmallRow {
            selected,
            label: label.to_owned(),
            status: status.to_owned(),
            third: third.to_owned(),
            at,
        };
        assert_eq!(
            small_rows(screen, 21),
            [
                row(true, ["api", "Link lost", "vim a      yak"], 2),
                row(false, ["make b", "Running", ""], 6),
            ]
        );
        assert_eq!(small_rows(" c2\n───\n   \n   \n   \n", 3), []);
        let cued = " c2      ⌕ ≪\n────────────\n api   Idle \n\n─ ▼ 5 more ─\n";
        assert_eq!(small_rows(cued, 12), [], "its third line is the cue's");
    }

    /// A short host's rows are a line and a rule each, down to the cue.
    #[test]
    fn a_one_line_row_is_read_with_no_third_line() {
        let screen = " c2      ⌕ ≪ x\n▄▄▄▄▄▄▄▄▄▄▄▄▄\n█ api  Idle █\n▀▀▀▀▀▀▀▀▀▀▀▀▀\n \
                      web   Idle █\n─ ▼ 5 more ─█";
        let row = |selected, label: &str, at| SmallRow {
            selected,
            label: label.to_owned(),
            status: "Idle".to_owned(),
            third: String::new(),
            at,
        };
        let read = [row(true, "api", 2), row(false, "web", 4)];
        assert_eq!(one_line_rows(screen, 12), read);
        let odd = " c2\n────────────\n─ ▼ 5 more ─";
        assert_eq!(one_line_rows(odd, 12), [], "the cue is no row");
    }

    /// The cues are read from the rule under the band and the last row,
    /// over a rule or a frame; a session's text there is none.
    #[test]
    fn a_cue_is_read_from_its_line() {
        let shown = " c2\n▄ ▲ 2 more ▄▄ ▲\n api   Idle  █\n▀ ▼ 5 more ▀█▼\n";
        assert_eq!(cues(shown, 12), ["▲ 2 more", "▼ 5 more"]);
        assert_eq!(cues("  ≫\n─ ▲ ─▄\n  R  █\n─ ▼ ─█", 5), ["▲", "▼"]);
        assert_eq!(cues("  ≫\n─────▄\n  R  █", 5), ["", ""]);
        assert_eq!(cues(" c2\n─ ▼ ─\n ▲ 1 ", 5), ["", ""], "the other's");
        assert_eq!(cues("", 5), ["", ""]);
    }

    /// Each block is its letter, its row and whether it is marked, from
    /// under the collapsed drawer's rule to its last session; without its
    /// heading or its rule there is no such drawer.
    #[test]
    fn a_block_is_read_with_its_letter_and_mark() {
        let block = |selected, letter, at| Block {
            selected,
            letter,
            at,
        };
        let shown = "  ≫   api\n─────▄▄▄\n  N  █ X\n     █\n▶ R ◀█\n     █\n     █ Y\n";
        let read = [block(false, 'N', 2), block(true, 'R', 4)];
        assert_eq!(blocks(shown).as_deref(), Some(&read[..]));
        let edged = "  ≫  api\n─────$ ls\n  F │a\n    │b";
        assert_eq!(blocks(edged), Some(vec![block(false, 'F', 2)]));
        assert_eq!(blocks("  ≫   api\n─────▄▄▄\n"), Some(vec![]));
        let cued = "  ≫   api\n─ ▲ ─▄▄▄\n  N  █ X\n─ ▼ ─█\n";
        assert_eq!(blocks(cued), Some(vec![block(false, 'N', 2)]));
        assert_eq!(blocks("  ≫   api\n─ ▼ ─▄▄▄\n"), Some(vec![]));
        assert_eq!(blocks("  ≫   api\n▄▄▄▄▄▄▄▄\n  N  \n"), None);
        assert_eq!(blocks(" c2 ⌕ ≪ api\n─────▄▄▄\n  N  \n"), None);
        assert_eq!(blocks(""), None);
    }

    /// A drawer that only a narrow host collapsed is read under its `c2`,
    /// and so is the header beside it; a session labelled `c2` with no
    /// drawer, or beside a wider rule, is not one.
    #[test]
    fn a_narrow_hosts_drawer_is_read_under_its_name() {
        let shown = " c2   api  Idle\n─────▄▄▄\n▶ I ◀█\n";
        let block = Block {
            selected: true,
            letter: 'I',
            at: 2,
        };
        assert_eq!(blocks(shown), Some(vec![block]));
        assert!(names(shown, "api") && header(shown) == "api  Idle");
        assert_eq!(header(" c2  api  Idle\n─────$ ls\n"), "api  Idle");
        for label in [
            " c2   Idle\n▄▄▄▄▄▄▄▄\n",
            " c2   Idle\n──────▄▄\n",
            " c2   Idle",
        ] {
            assert!(names(label, "c2"), "{label}");
            assert_eq!(blocks(label), None, "{label}");
        }
    }

    /// A toast has begun with its first corner, before it says anything;
    /// it says its whole text.
    #[test]
    fn a_toast_begins_with_its_corner_and_then_says_its_text() {
        for begun in ["xx╭\nxx \n", "xx╭─  \nxx    \n", "xx╭─ \n", "xx╭───\n"] {
            assert!(toast_begun(begun) && !toast_says(begun, "s001"), "{begun}");
        }
        let whole = "╭──────╮\n│ s001 │\n╰──────╯\n";
        assert!(toast_begun(whole) && toast_says(whole, "s001"));
        assert!(!toast_says(whole, "s00"));
        let list = "╭─ sessions ─╮\n│ s001 │\n";
        assert!(!toast_begun(list), "a titled dialog");
        assert!(toast_begun(&format!("{list}{whole}")), "over a dialog");
    }
}
