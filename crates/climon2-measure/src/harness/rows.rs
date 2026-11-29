//! The selector's list rows, found by their labels.

use super::PROBE;
use climon2_test_term::Terminal;
use std::time::{Duration, Instant};

/// Page Down.
const PAGE_DOWN: &str = "\x1b[6~";
/// How long a page's rows are watched for the label.
const PAGE: Duration = Duration::from_millis(200);

/// The host cell (row, column) of the selector's list row whose label is
/// `title`, to click: its first cell inside the border.
fn listed(screen: &str, title: &str) -> Option<(usize, usize)> {
    screen.split('\n').enumerate().find_map(|(row, line)| {
        let (margin, rest) = line.split_once('║')?;
        let (inside, _) = rest.rsplit_once('║')?;
        let (_, label) = inside.trim_end().rsplit_once(' ')?;
        (label == title).then(|| (row, margin.chars().count() + 1))
    })
}

/// The host cell of the row labelled `title`, paging down while it is not
/// shown, until [`PROBE`] has passed: rows a search matches can outnumber
/// those shown, as the command line labelling a remote session that awaits
/// its relay's resources matches many searches.
pub(super) fn find(terminal: &mut Terminal, title: &str) -> Option<(usize, usize)> {
    let deadline = Instant::now() + PROBE;
    while Instant::now() < deadline {
        if terminal
            .wait_for_screen(PAGE, |screen| listed(screen, title).is_some())
            .is_ok()
        {
            return listed(&terminal.screen(), title);
        }
        terminal.send(PAGE_DOWN).ok()?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The selector of a stalled-newer-starts run in which the stalled
    /// session n001 is selected: its label is its command line, which
    /// fuzzily matches the search `s001` too, so the search keeps n001
    /// highlighted. Only s001's own row (host row 5) is where to click.
    #[test]
    fn the_row_to_click_is_the_one_labelled_with_the_title() {
        let screen = [
            "/home/u/dev… | Unavailable        | Not controlling | Ctrl+] then s: sessions",
            "",
            " ╔══════════════════════════════════════════╗ ",
            " ║s001                                      ║ ",
            " ╟──────────────────────────────────────────╢ ",
            " ║Running     s001                          ║ ",
            " ║Unavailable /home/u/climon2-measure worklo…║ ",
            " ║Enter: select  Esc: cancel                ║ ",
            " ╚══════════════════════════════════════════╝ ",
        ]
        .join("\n");
        assert_eq!(listed(&screen, "s001"), Some((5, 2)));
        assert_eq!(listed(&screen, "s00"), None);
        assert_eq!(listed(&screen, "s002"), None);
    }
}
