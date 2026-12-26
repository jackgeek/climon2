//! Dialogs a host shows with chrome on, found by the title in the top edge
//! of their rounded line: the links dialog and the confirmations, as the
//! packaged suites and `climon2-measure` (#946) read them. Screen text has
//! one character per host column.

/// The links dialog's title, set into its top edge.
pub const LINKS: &str = " links ";

/// How the links dialog's row of buttons starts, with key hints on, for a
/// linked relay (links-dialog.md, "Buttons").
pub const LINKED_BUTTONS: &str = "[ P Pair ] [ E Edit ] [ D Disconnect ] [ Del";

/// How it starts for a relay waiting to be dialled again, which has every
/// button.
pub const WAITING_BUTTONS: &str =
    "[ P Pair ] [ E Edit ] [ D Disconnect ] [ R Reconnect ] [ Del Forget ]";

/// The cells a line of the links dialog has between the spaces beside its
/// border on a hub monitor's host, 300 columns wide, where the dialog is as
/// wide as it gets: 92 cells (#1484).
pub const LINKS_ROOM: usize = 88;

/// `line`, one cell a character, as the links dialog shows it in
/// [`LINKS_ROOM`]: whole where it fits, otherwise cut to end with `…`
/// (links-dialog.md, "The look").
pub fn fitted(line: &str) -> String {
    if line.chars().count() <= LINKS_ROOM {
        return line.to_owned();
    }
    line.chars().take(LINKS_ROOM - 1).chain(['…']).collect()
}

/// The lines inside the box on `screen` whose top edge starts with
/// `title`, without its line or the spaces that pad them, an inner rule
/// as its `─` alone; none while it is not drawn whole.
pub fn boxed(screen: &str, title: &str) -> Option<Vec<String>> {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    let top = format!("╭─{title}");
    let (row, left) = screen.lines().enumerate().find_map(|(row, line)| {
        let at = line.find(&top)?;
        Some((row, line[..at].chars().count()))
    })?;
    let right = (left..lines[row].len()).find(|column| lines[row][*column] == '╮')?;
    let below = &lines[row + 1..];
    let bottom = below.iter().position(|line| line.get(left) == Some(&'╰'))?;
    let inside = below[..bottom].iter();
    inside.map(|line| beside(line, left, right)).collect()
}

/// The text of `line` between a dialog's line in the columns `left` and
/// `right`, trimmed; none where its line is not drawn.
fn beside(line: &[char], left: usize, right: usize) -> Option<String> {
    let sides = [line.get(left)?, line.get(right)?];
    matches!(sides, ['│', '│'] | ['├', '┤']).then(|| {
        let text: String = line[left + 1..right].iter().collect();
        text.trim().to_owned()
    })
}

/// The open command palette (keys.md, "Command palette"; #1484): it has no
/// title, so it is found by the rule under its `[ … ]` field; the sessions
/// list's search is such a field too, below its title.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Palette {
    /// The text in the field, empty while the placeholder shows.
    pub query: String,
    /// Each entry's host row and its text, trimmed.
    pub entries: Vec<(usize, String)>,
}

/// The command palette `screen` shows, if it is open.
pub fn palette(screen: &str) -> Option<Palette> {
    let lines: Vec<Vec<char>> = screen.lines().map(|line| line.chars().collect()).collect();
    (1..lines.len()).find_map(|row| listed(&lines, row))
}

/// The palette whose rule is on line `row`.
fn listed(lines: &[Vec<char>], row: usize) -> Option<Palette> {
    let (left, last) = field(&lines[row - 1], &lines[row])?;
    let above = row.checked_sub(2).map_or(&[][..], |above| &lines[above]);
    if !untitled(above, &lines[row], left) {
        return None;
    }
    let text = |line: &[char]| {
        let cells = line.get(left..=last).unwrap_or_default();
        cells.iter().collect::<String>()
    };
    let query: String = lines[row - 1][left + 2..last].iter().collect();
    let empty = query.trim_end() == " Type a command";
    let entries = lines.iter().enumerate().skip(row + 1);
    let entries = entries
        .map(|(row, line)| (row, text(line).trim().to_owned()))
        .take_while(|(_, text)| !text.is_empty() && !text.starts_with('─'));
    Some(Palette {
        query: [query.trim_end(), ""][usize::from(empty)].to_owned(),
        entries: entries.collect(),
    })
}

/// Whether `above`, the line above a field whose bracket is in the column
/// `left`, has no title: the dialog's top line, whole, where its `rule`
/// joins a line; else anything but the sessions list's heading. With
/// chrome on that heading starts a cell after the bracket's column, and
/// it is all there is to tell the list by while it slides in or out with
/// its line off the host (#2019).
fn untitled(above: &[char], rule: &[char], left: usize) -> bool {
    let above = above.get(left..).unwrap_or_default();
    match left.checked_sub(2).map(|side| rule[side]) {
        Some('├') => above.first() == Some(&'─'),
        _ => {
            let above: String = above.iter().collect();
            let heading = above.strip_prefix(' ').unwrap_or(&above);
            !heading.starts_with("sessions")
        }
    }
}

/// The columns of the brackets of the field in `line`, where `rule`, the
/// line below, rules it off: buttons in brackets have a dialog's own
/// bottom line below them.
fn field(line: &[char], rule: &[char]) -> Option<(usize, usize)> {
    let left = line.windows(2).position(|cells| cells == ['[', ' '])?;
    let ruled = |at: &usize| rule.get(*at) == Some(&'─');
    let right = (left..line.len()).take_while(ruled).last()?;
    let last = bracket(line, left, right)?;
    (!closes(&rule[..left])).then_some((left, last))
}

/// The column of the `]` that ends the text of `line` from `left` to
/// `right`, at most one blank from its end.
fn bracket(line: &[char], left: usize, right: usize) -> Option<usize> {
    let last = (left..=right).rev().find(|at| line[*at] != ' ')?;
    (line[last] == ']' && right - last < 2).then_some(last)
}

/// Whether the `─` that `rule` ends with, if any, are a dialog's bottom
/// line from its corner.
fn closes(rule: &[char]) -> bool {
    rule.iter().rev().find(|cell| **cell != '─') == Some(&'╰')
}

#[cfg(test)]
mod tests {
    use super::{LINKS, LINKS_ROOM, boxed, fitted, palette};

    /// A line as long as the links dialog's room is whole; one longer by a
    /// character gives up two of its own for the `…` (#2310).
    #[test]
    fn a_line_is_cut_only_beyond_the_links_dialogs_room() {
        let whole = "é".repeat(LINKS_ROOM);
        assert_eq!(fitted(&whole), whole);
        let cut = format!("{}…", "é".repeat(LINKS_ROOM - 1));
        assert_eq!(fitted(&format!("{whole}x")), cut);
    }

    /// The sessions list's search is no palette, with chrome on or off, nor
    /// is one whose title a repaint has cleared before it (#1489).
    #[test]
    fn the_sessions_lists_search_is_no_palette() {
        let lined = "╭─ sessions ─╮\n│ [ a      ] │\n├────────────┤\n";
        assert_eq!(palette(lined), None);
        assert_eq!(
            palette(&lined.replace("─ sessions ─", "            ")),
            None
        );
        assert!(palette(&lined.replace(" sessions ", "──────────")).is_some());
        let bare = " sessions   \n [ a      ] \n ────────── \n";
        assert_eq!(palette(bare), None);
        let over = palette(&bare.replace("sessions", "a shell "));
        assert_eq!(over.expect("over a session's text").query, "a");
    }

    /// The sessions list is no palette while it slides in or out either,
    /// its left side off the host: its search is then in the host's first
    /// columns, a cell before its heading with chrome on (#2019).
    #[test]
    fn the_sessions_list_half_off_the_host_is_no_palette() {
        let lined = "╭─ sessions ─╮\n│ [ a      ] │\n├────────────┤\n";
        let bare = " sessions   \n [ a      ] \n ────────── \n";
        for (list, off) in [(lined, 1), (lined, 2), (bare, 1)] {
            let slid = |line: &str| line.chars().skip(off).chain(['\n']).collect::<String>();
            let screen: String = list.lines().map(slid).collect();
            assert!(screen.contains("[ a"), "the search shows: {screen}");
            assert_eq!(palette(&screen), None, "{off} off the host:\n{screen}");
        }
    }

    /// A dialog's lines are read inside its line, its rule among them;
    /// half drawn, it is not read (#1484).
    #[test]
    fn a_dialogs_lines_are_read_inside_its_line() {
        let screen = "x╭─ links ─╮x\nx│ NAME    │x\nx├─────────┤x\nx╰─────────╯x\n";
        let lines = boxed(screen, LINKS).expect("drawn whole");
        assert_eq!(lines, ["NAME", "─────────"]);
        assert_eq!(boxed(&screen.replace('╰', " "), LINKS), None);
        assert_eq!(boxed(screen, " Forget the relay "), None);
    }

    /// The palette is found by its field and the rule under it, with
    /// chrome on or off; buttons in brackets have no rule.
    #[test]
    fn the_palette_is_read_by_its_field() {
        let lined = "\
x╭──────────────────────╮\n\
x│ [  Type a command  ] │\n\
x├──────────────────────┤\n\
x│ Exit          prefix │\n\
x│ Toggle bell          │\n\
x╰──────────────────────╯\n";
        let shown = palette(lined).expect("open");
        assert_eq!(shown.query, "");
        let entries = [(3, "Exit          prefix"), (4, "Toggle bell")];
        assert_eq!(
            shown.entries,
            entries.map(|(row, text)| (row, text.to_owned()))
        );
        let bare = "\n [ exit   ] \n ────────── \n Exit       \n            \nsession text\n";
        let shown = palette(bare).expect("open");
        assert_eq!((shown.query.as_str(), shown.entries.len()), ("exit", 1));
        assert_eq!(palette("│ [ Cancel ] │\n╰────────────╯\n[ x\n"), None);
        assert_eq!(palette("[ x y\n─────\n"), None, "no bracket");
        assert_eq!(palette("[ x ]  \n───────\n"), None, "a longer rule");
        assert!(palette("[ x ]\n─────\n").is_some(), "on the first line");
    }
}
