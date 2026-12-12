//! The sessions drawer as the harness drives it (#946; spec #845's
//! sessions-drawer.md): the large drawer, which replaced the selector,
//! opened with prefix+g and closed with Escape, and a session selected by
//! a click on its row. The drawer is found on the host screen the way the
//! packaged suites find it (`climon2_test_term::drawer`).

use super::{PREFIX, PROBE, Probes, SETUP, host};
use crate::evaluate::Probe;
use climon2_test_term::{
    Mouse, MouseButton, Terminal,
    drawer::{Large, any, large},
};
use std::{
    io,
    time::{Duration, Instant},
};

/// Page Down: the large drawer moves its highlight a page, showing it.
const PAGE_DOWN: &str = "\x1b[6~";
/// How long a page's rows are watched for the label.
const PAGE: Duration = Duration::from_millis(200);

/// Prefix+g until the large drawer shows, then Escape (a global action)
/// until it starts to leave, and the wait until it has gone.
pub(super) fn sessions_list(terminal: &mut Terminal, probes: &mut Probes) {
    probes.record(Probe::SessionsList, open(terminal));
    // Escape is timed from the drawer drawn whole, so that its leaving
    // shows: during its slide in no frame shows it whole.
    let _ = terminal.wait_for_screen(PROBE, |screen| large(screen).is_some());
    let start = Instant::now();
    let closing = host::escape(terminal).is_ok()
        && terminal
            .wait_for_screen(PROBE, |screen| large(screen).is_none())
            .is_ok();
    probes.record(Probe::GlobalAction, closing.then(|| start.elapsed()));
    let _ = terminal.wait_for_screen(PROBE, |screen| !any(screen));
}

/// Prefix+g until the host shows any of the large drawer: the first frame
/// of its slide in, as the selector's first frame was its whole box. The
/// slide's designed 150 ms are not the monitor's latency.
fn open(terminal: &mut Terminal) -> Option<Duration> {
    let start = Instant::now();
    terminal.send(format!("{PREFIX}g")).ok()?;
    terminal.wait_for_screen(PROBE, any).ok()?;
    Some(start.elapsed())
}

/// Whether the screen shows session `title` selected: the status drawer's
/// top border names it (a remote one after its machine) and, for a silent
/// session, its start line is restored (output scrolls a writing
/// session's away).
pub(super) fn shows(screen: &str, title: &str, silent: bool) -> bool {
    let Some(label) = screen.strip_prefix("╭─ ") else {
        return false;
    };
    let named = |label: &str| label.starts_with(&format!("{title} "));
    let remote = label
        .split_once(": ")
        .is_some_and(|(machine, rest)| !machine.contains(' ') && named(rest));
    (named(label) || remote) && (!silent || screen.contains(&format!("started {title}")))
}

/// The host cell (row, column) of the large drawer's row labelled
/// `title`, to click: its label is the row's last word, after its status
/// and any machine.
fn listed(large: &Large, title: &str) -> Option<(usize, usize)> {
    large.rows.iter().find_map(|(row, text)| {
        let label = text.rsplit(' ').next()?;
        (label == title).then_some((*row, large.columns.0))
    })
}

/// The host cell of the row labelled `title`, paging down while it is not
/// shown, until [`PROBE`] has passed: rows a search matches can outnumber
/// those shown, as the command line labelling a remote session that awaits
/// its relay's resources matches many searches.
fn find(terminal: &mut Terminal, title: &str) -> Option<(usize, usize)> {
    let deadline = Instant::now() + PROBE;
    let shown = |screen: &str| large(screen).and_then(|large| listed(&large, title));
    while Instant::now() < deadline {
        if terminal
            .wait_for_screen(PAGE, |screen| shown(screen).is_some())
            .is_ok()
        {
            return shown(&terminal.screen());
        }
        terminal.send(PAGE_DOWN).ok()?;
    }
    None
}

/// Selects `title` through the large drawer's search and a click on its
/// row, which switches as Enter does. Searching alone cannot single the row
/// out: the search is fuzzy and keeps the highlight on a row that still
/// matches, such as a stalled session whose label is its command line
/// (`... --title n001` matches `s001`). Timed from the click until the
/// session shows; the drawer's slide out is then waited for, untimed.
pub(super) fn switch(
    terminal: &mut Terminal,
    title: &str,
    silent: bool,
    probes: &mut Probes,
) -> Option<Duration> {
    probes.record(Probe::SessionsList, open(terminal));
    terminal.send(title).ok()?;
    terminal
        .wait_for_screen(PROBE, |screen| {
            large(screen).is_some_and(|large| large.search.ends_with(title))
        })
        .ok()?;
    let (row, column) = find(terminal, title)?;
    let start = Instant::now();
    for action in [
        Mouse::Press(MouseButton::Left),
        Mouse::Release(MouseButton::Left),
    ] {
        terminal.mouse(action, row, column).ok()?;
    }
    terminal
        .wait_for_screen(PROBE, |screen| shows(screen, title, silent))
        .ok()?;
    let switched = start.elapsed();
    terminal
        .wait_for_screen(PROBE, |screen| !any(screen))
        .ok()?;
    Some(switched)
}

/// Selects `title`, trying again until [`SETUP`] has passed.
pub(super) fn select(terminal: &mut Terminal, title: &str, silent: bool) -> io::Result<()> {
    let deadline = Instant::now() + SETUP;
    let mut ignored = Probes::default();
    while switch(terminal, title, silent, &mut ignored).is_none() {
        if Instant::now() >= deadline {
            return Err(io::Error::other(format!(
                "{title} was never selected:\n{}",
                terminal.screen()
            )));
        }
        let _ = host::escape(terminal);
        let _ = terminal.wait_for_screen(PROBE, |screen| !any(screen));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A large drawer at 56x9, chrome on: the search `s001`, then the rows
    /// it matches. The stalled session n001's label is its command line,
    /// which fuzzily matches `s001` too, so the search keeps n001
    /// highlighted; only s001's own row (host row 7) is where to click.
    fn drawer() -> String {
        let inside = |text: &str| format!("│{text:<54}│");
        [
            format!("╭─ n001 {}╮", "─".repeat(47)),
            inside(" Unavailable"),
            format!("╰{}╯", "─".repeat(54)),
            format!("╭{}╮", "─".repeat(54)),
            inside(" s001"),
            format!("├{}┤", "─".repeat(54)),
            inside("▌Unavailable  …asure workload --title n001"),
            inside(" Running      s001"),
            format!("╰{}╯", "─".repeat(54)),
        ]
        .join("\n")
    }

    #[test]
    fn the_row_to_click_is_the_one_labelled_with_the_title() {
        let large = large(&drawer()).expect("drawn whole");
        assert_eq!(listed(&large, "s001"), Some((7, 2)));
        assert_eq!(listed(&large, "n001"), Some((6, 2)));
        assert_eq!(listed(&large, "s00"), None);
        assert_eq!(listed(&large, "s002"), None);
    }

    /// The status drawer's top border names the selected session, a remote
    /// one after its machine; a silent one shows only once its start line
    /// is restored.
    #[test]
    fn a_session_shows_once_the_status_drawer_names_it() {
        let screen = "╭─ s001 ───╮\n│ Running │\nstarted s001";
        assert!(shows(screen, "s001", true));
        assert!(shows("╭─ s001 ───╮", "s001", false));
        assert!(!shows("╭─ s001 ───╮", "s001", true));
        assert!(!shows("╭─ s0012 ───╮", "s001", false));
        assert!(shows("╭─ laptop: r006 ─╮", "r006", false));
        assert!(!shows("╭─ a b: r006 ─╮", "r006", false));
        assert!(!shows("s001 ", "s001", false));
    }
}
