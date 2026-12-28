//! The sessions drawer as the harness drives it (#946; spec #845's
//! sessions-drawer.md): the large drawer, which replaced the selector,
//! opened with Ctrl+G and closed with Escape, and a session selected by
//! a click on its row. The drawer is found on the host screen the way the
//! packaged suites find it (`climon2_test_term::drawer`), and the selected
//! session by the header's label, with the reader the monitor's own tests
//! hold to the frames it draws (`climon2_test_term::look`; #1920).

use super::{PROBE, Probes, SETUP, host};
use crate::harness::within::Within;
use crate::{evaluate::Probe, gaps};
use climon2_test_term::{
    Mouse, MouseButton, Terminal,
    drawer::{Large, any, large},
    look,
};
use std::{
    cell::Cell,
    fmt, io,
    time::{Duration, Instant},
};

/// Page Down: the large drawer moves its highlight a page, showing it.
const PAGE_DOWN: &str = "\x1b[6~";
/// How long a page's rows are watched for the label.
const PAGE: Duration = Duration::from_millis(200);
/// How long a switch waits for its search to show, for the session to show
/// after the click, and for the drawer to leave after it or after a try
/// that stopped. A switch to a silent session at 500x200 takes about
/// 450 KB of host output, two whole frames, which a starved host can take
/// longer than [`PROBE`] to read: that is a measured stall, not a try that
/// never completed (#1228).
const SWITCHED: Duration = SETUP;

/// Ctrl+G until the large drawer shows, then Escape (a global action)
/// until it starts to leave, and the wait until it has gone.
pub(super) fn sessions_list(terminal: &mut Terminal, probes: &mut Probes) {
    probes.record(Probe::SessionsList, open(terminal));
    // Escape is timed from the drawer drawn whole, so that its leaving
    // shows: during its slide in no frame shows it whole.
    let _ = terminal.wait_for_screen_within(PROBE, |screen| large(screen).is_some());
    let start = Instant::now();
    let closing = host::escape(terminal).is_ok()
        && terminal
            .wait_for_screen_within(PROBE, |screen| large(screen).is_none())
            .is_ok();
    probes.record(Probe::GlobalAction, closing.then(|| start.elapsed()));
    let _ = terminal.wait_for_screen_within(PROBE, |screen| !any(screen));
}

/// Ctrl+G until the host shows any of the large drawer: the first frame
/// of its slide in, as the selector's first frame was its whole box. The
/// slide's designed 150 ms are not the monitor's latency.
fn open(terminal: &mut Terminal) -> Option<Duration> {
    let start = Instant::now();
    terminal.send("\x07").ok()?;
    terminal.wait_for_screen_within(PROBE, any).ok()?;
    Some(start.elapsed())
}

/// Whether the screen shows session `title` selected: the header names it
/// and, for a silent session, its start line is restored (output scrolls a writing session's away).
pub(super) fn shows(screen: &str, title: &str, silent: bool) -> bool {
    look::names(screen, title) && (!silent || screen.contains(&format!("started {title}")))
}

/// The host cell (row, column) of the large drawer's row titled `title`, to
/// click: the last word of its title, which any machine follows after the
/// gap between their columns and the chip's padding.
fn listed(large: &Large, title: &str) -> Option<(usize, usize)> {
    large.rows.iter().find_map(|row| {
        let titled = row.label.split("  ").next()?;
        let label = titled.rsplit(' ').next()?;
        (label == title).then_some((row.at, large.columns.0))
    })
}

/// Waits up to `bound` for a whole frame showing the search `title`: the
/// host cell of the row labelled `title` in that frame, if it shows one.
/// While the frame is still arriving, the rows under the search are those of
/// the frame before, and a click where one was finds nothing (#1228).
fn searched(
    terminal: &mut Terminal,
    title: &str,
    bound: Duration,
) -> io::Result<Option<(usize, usize)>> {
    let found = Cell::new(None);
    terminal.wait_for_frame_within(bound, |screen| {
        let large = large(screen).filter(|large| large.search.trim_start() == title);
        found.set(large.as_ref().and_then(|large| listed(large, title)));
        large.is_some()
    })?;
    Ok(found.get())
}

/// The host cell of the row labelled `title`, paging down while it is not
/// shown, until [`PROBE`] has passed: rows a search matches can outnumber
/// those shown, as the command line labelling a remote session that awaits
/// its relay's resources matches many searches.
fn find(terminal: &mut Terminal, title: &str) -> Option<(usize, usize)> {
    let deadline = Instant::now() + PROBE;
    let found = Cell::new(None);
    while Instant::now() < deadline {
        let shown = terminal.wait_for_frame_within(PAGE, |screen| {
            found.set(large(screen).and_then(|large| listed(&large, title)));
            found.get().is_some()
        });
        if shown.is_ok() {
            return found.get();
        }
        terminal.send(PAGE_DOWN).ok()?;
    }
    None
}

/// The step a switch stopped at, having waited [`PROBE`] for its effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stopped {
    Opening,
    Searching,
    Finding,
    Clicking,
    Naming,
    Restoring,
    Closing,
}

impl fmt::Display for Stopped {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(match self {
            Self::Opening => "the large sessions drawer did not open",
            Self::Searching => "the drawer's search did not show the title",
            Self::Finding => "no row of the drawer was labelled with the title",
            Self::Clicking => "the host would not send the click on its row",
            Self::Naming => "the header did not name the session after the click on its row",
            Self::Restoring => "the header named the session, but its start line was not restored",
            Self::Closing => "the drawer did not close",
        })
    }
}

/// The step a switch stopped at whose session did not show on `screen`:
/// the header naming it, or, for a silent session, its start line
/// restored after that.
fn unshown(screen: &str, title: &str) -> Stopped {
    if shows(screen, title, false) {
        Stopped::Restoring
    } else {
        Stopped::Naming
    }
}

/// Switches to `title` and records how long that took, or the step it
/// stopped at. A try that stopped leaves no drawer open: its search would
/// stay, and the next title typed after it would match nothing (#1220).
pub(super) fn switch(terminal: &mut Terminal, title: &str, silent: bool, probes: &mut Probes) {
    let switched = attempt(terminal, title, silent, probes);
    probes.record(Probe::Switch, switched.ok());
    if let Err(step) = switched {
        probes.gaps.stopped.push(gaps::Stopped {
            session: title.to_owned(),
            step: step.to_string(),
        });
        leave(terminal);
    }
}

/// Escape, and the wait until no drawer shows.
fn leave(terminal: &mut Terminal) {
    let _ = host::escape(terminal);
    let _ = terminal.wait_for_screen_within(SWITCHED, |screen| !any(screen));
}

/// Selects `title` through the large drawer's search and a click on its
/// row, which switches as Enter does. Searching alone cannot single the row
/// out: the search is fuzzy and keeps the highlight on a row that still
/// matches, such as a stalled session whose label is its command line
/// (`... --title n001` matches `s001`). Timed from the click until the
/// session shows, for as long as [`SWITCHED`]; the drawer's slide out is
/// then waited for, untimed.
fn attempt(
    terminal: &mut Terminal,
    title: &str,
    silent: bool,
    probes: &mut Probes,
) -> Result<Duration, Stopped> {
    let opened = open(terminal);
    probes.record(Probe::SessionsList, opened);
    opened.ok_or(Stopped::Opening)?;
    terminal.send(title).map_err(|_| Stopped::Searching)?;
    let shown = searched(terminal, title, SWITCHED).map_err(|_| Stopped::Searching)?;
    let (row, column) = shown
        .or_else(|| find(terminal, title))
        .ok_or(Stopped::Finding)?;
    let start = Instant::now();
    for action in [
        Mouse::Press(MouseButton::Left),
        Mouse::Release(MouseButton::Left),
    ] {
        terminal
            .mouse(action, row, column)
            .map_err(|_| Stopped::Clicking)?;
    }
    terminal
        .wait_for_screen_within(SWITCHED, |screen| shows(screen, title, silent))
        .map_err(|_| unshown(&terminal.screen(), title))?;
    let switched = start.elapsed();
    terminal
        .wait_for_screen_within(SWITCHED, |screen| !any(screen))
        .map_err(|_| Stopped::Closing)?;
    Ok(switched)
}

/// Selects `title`, trying again until [`SETUP`] has passed.
pub(super) fn select(terminal: &mut Terminal, title: &str, silent: bool) -> io::Result<()> {
    let deadline = Instant::now() + SETUP;
    let mut ignored = Probes::default();
    while let Err(stopped) = attempt(terminal, title, silent, &mut ignored) {
        if Instant::now() >= deadline {
            return Err(io::Error::other(format!(
                "{title} was never selected: at the last try, {stopped}:\n{}",
                terminal.screen()
            )));
        }
        leave(terminal);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::remote::pairing;

    /// A large drawer at 56x9, chrome on, under the band and the top of the
    /// session frame: the search `s001`, then the rows it matches. The
    /// stalled session n001's label is its command line, which fuzzily
    /// matches `s001` too, so the search keeps n001 highlighted; only
    /// s001's own row (host row 7) is where to click.
    fn drawer() -> String {
        let inside = |text: &str| format!("│{text:<54}│");
        [
            format!("{:<56}", " n001    Unavailable"),
            "▄".repeat(56),
            format!("█{:54}█", ""),
            format!("╭─ sessions {}╮", "─".repeat(43)),
            inside(&format!(" [ {:48} ]", "s001")),
            format!("├{}┤", "─".repeat(54)),
            inside("▶…asure workload --title n001            Unavailable "),
            inside(" s001                                    Running     "),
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

    /// A hosted macOS runner's host name, which a relay suggests as its
    /// own name, cut to the 64 bytes a name may have.
    const HOST: &str = "sat12-bq146-09b00aaa-5690-44f9-8cd0-dc9e6111a8ff-227162DB0022.lo";

    /// The machine the drawer names for a relay the hub monitor paired with
    /// by `arguments`: the name they choose, or the one the relay suggests.
    fn machine<'a>(arguments: &[&'a str]) -> &'a str {
        let name = arguments.iter().position(|argument| *argument == "--name");
        name.map_or(HOST, |at| arguments[at + 1])
    }

    /// A hub monitor's large drawer whose list is `list` cells wide, as the
    /// interface's own `lim_13_the_widest_status_and_chip_leave_a_short_title_whole_at_80_columns`
    /// draws it: the title, the machine column as wide as the widest chip,
    /// at most 16 cells, blank for a local session, and the status column
    /// as wide as the widest status, padded a space each side.
    fn hub_drawer(list: usize, relay: &str) -> String {
        let name: String = match relay.chars().count() {
            0..=14 => relay.to_owned(),
            _ => relay.chars().take(13).chain(['…']).collect(),
        };
        let chip = format!(" {name} ");
        let rows = [
            ("Awaiting resources", chip.as_str(), "r010"),
            ("Running", &chip, "r006"),
            ("Running", "", "s001"),
        ];
        let column = chip.chars().count();
        let gap = 1 + usize::from(list >= 80);
        let titled = list - 2 - (column + 20 + 2 * gap);
        let rule = "─".repeat(list);
        let mut lines = vec![
            format!("╭─ sessions {}╮", "─".repeat(list - 11)),
            format!("│ [ {:<1$} ] │", "r006", list - 6),
            format!("├{rule}┤"),
        ];
        lines.extend(rows.map(|(status, machine, title)| {
            let gap = " ".repeat(gap);
            format!("│ {title:<titled$}{gap}{machine:<column$}{gap} {status:<18}  │")
        }));
        lines.push(format!("╰{rule}╯"));
        lines.join("\n")
    }

    /// LIM-13 (#1214): however long the relay's host name is, its sessions'
    /// rows show their whole titles, at 80 columns (a list of 62 cells) and
    /// at 200 (one of 108), even with the widest status beside them.
    #[test]
    fn a_relayed_session_is_found_whatever_the_relays_host_name() {
        for list in [62, 108] {
            let screen = hub_drawer(list, machine(&pairing("127.0.0.1:7222")));
            let large = large(&screen).expect("drawn whole");
            assert_eq!(listed(&large, "r006"), Some((4, 2)), "{screen}");
            assert_eq!(listed(&large, "s001"), Some((5, 2)), "{screen}");
        }
    }

    /// A host showing `drawer` until Escape, then a cleared screen; it
    /// enables no mouse reporting, so a real terminal sends no click.
    #[cfg(unix)]
    fn drawn(drawer: &str) -> Terminal {
        let screen = drawer.replace('\n', "\r\n");
        let mut command = portable_pty::CommandBuilder::new("bash");
        // Escape is sent with a focus report, `ESC [ I`.
        let script = "stty raw -echo; printf %s \"$0\"; read -r -d I; \
                      printf '\\033[2J\\033[Hclosed'; cat";
        command.args(["-c", script, &screen]);
        let options = crate::harness::options(&[]);
        // As wide as the drawer, which a host shows centred.
        let terminal = Terminal::spawn_with(command, 9, 56, options).unwrap();
        climon2_test_term::give_up::wait_for("the open drawer", || {
            large(&terminal.screen()).map(drop)
        });
        terminal
    }

    /// Switches `drawn` to `title`; the steps it stopped at, once the
    /// drawer has closed.
    #[cfg(unix)]
    fn stopped(mut terminal: Terminal, title: &str) -> Vec<gaps::Stopped> {
        let mut probes = Probes::default();
        switch(&mut terminal, title, true, &mut probes);
        climon2_test_term::give_up::wait_for("the drawer to close", || {
            (!any(&terminal.screen())).then_some(())
        });
        probes.gaps.stopped
    }

    /// A try that stops leaves no drawer open, whose search would stay and
    /// spoil the next try (#1220). The host shows an open drawer searching
    /// for the title, with no row for it, until Escape.
    #[cfg(unix)]
    #[test]
    fn a_switch_that_stops_closes_the_drawer() {
        let searched = drawer().replacen("│ [ s001 ", "│ [ s009 ", 1);
        let stopped = stopped(drawn(&searched), "s009");
        assert_eq!(stopped.len(), 1, "{stopped:?}");
        assert_eq!(stopped[0].session, "s009");
        assert_eq!(stopped[0].step, Stopped::Finding.to_string());
    }

    /// A click the host would not send is its own step, not the session
    /// failing to show (#1228): the drawer lists s001, but the host has
    /// no mouse reporting on.
    #[cfg(unix)]
    #[test]
    fn a_click_the_host_would_not_send_is_its_own_step() {
        let stopped = stopped(drawn(&drawer()), "s001");
        assert_eq!(stopped.len(), 1, "{stopped:?}");
        assert_eq!(stopped[0].step, Stopped::Clicking.to_string());
    }

    /// A frame that reached the host only as far as the search still has the
    /// rows of the frame before under it, where s001 is not where the
    /// monitor lists it any more: a click there finds no row and switches
    /// nothing (#1228). The row to click is the whole frame's.
    #[cfg(unix)]
    #[test]
    fn the_row_to_click_is_read_from_a_whole_frame() {
        const S001: &str = " s001                                    Running     ";
        const S002: &str = " s002                                    Running     ";
        let frame = |search: &str, rows: [&str; 2]| {
            let drawer = drawer();
            let mut lines: Vec<&str> = drawer.lines().collect();
            let [search, first, second] = [&format!(" [ {search:48} ]"), rows[0], rows[1]]
                .map(|text| format!("│{text:<54}│"));
            (lines[4], lines[6], lines[7]) = (&search, &first, &second);
            lines.join("\r\n")
        };
        let before = frame("", [S002, S001]);
        let after = frame("s001", [S001, ""]);
        let (upper, lower) = after.split_at(after.find("│ s001").unwrap());
        // As the monitor paints: the cursor hidden first and shown last.
        let script = "stty raw -echo; printf '%s\\033[?25l\\033[H%s' \"$0\" \"$1\"; \
                      read -r -d I; printf '%s\\033[?25h' \"$2\"; cat";
        let mut command = portable_pty::CommandBuilder::new("bash");
        command.args(["-c", script, &before, upper, lower]);
        let options = crate::harness::options(&[]);
        // As wide as the drawer, which a host shows centred.
        let mut terminal = Terminal::spawn_with(command, 9, 56, options).unwrap();
        let listing = |terminal: &Terminal, row: usize| {
            let large = large(&terminal.screen()).filter(|large| large.search == "s001");
            (listed(&large?, "s001")? == (row, 2)).then_some(())
        };
        climon2_test_term::give_up::wait_for("the frame's upper part", || listing(&terminal, 7));
        // No time to wait: the screen is looked at once, as it is now.
        let torn = searched(&mut terminal, "s001", Duration::ZERO);
        assert!(torn.is_err(), "clicked {torn:?} in half a frame");
        terminal.send("I").unwrap();
        climon2_test_term::give_up::wait_for("the whole frame", || {
            let shown = terminal.modes().cursor_visible;
            listing(&terminal, 6).filter(|()| shown)
        });
        let whole = searched(&mut terminal, "s001", Duration::ZERO).unwrap();
        assert_eq!(whole, Some((6, 2)));
    }

    /// A session that did not show after the click stopped at the header
    /// naming it, or, named but silent, at its start line being restored: which
    /// one tells a lost switch from a slow restoration (#1228).
    #[test]
    fn a_session_that_did_not_show_names_the_step_it_stopped_at() {
        assert_eq!(unshown(" s100    Running ", "s001"), Stopped::Naming);
        assert_eq!(unshown(" s001    Running ", "s001"), Stopped::Restoring);
        let steps = [Stopped::Clicking, Stopped::Naming, Stopped::Restoring];
        let [clicking, naming, restoring] = steps.map(|step| step.to_string());
        assert!(clicking.contains("would not send the click"), "{clicking}");
        assert!(naming.contains("did not name the session"), "{naming}");
        assert!(
            restoring.contains("start line was not restored"),
            "{restoring}"
        );
    }

    /// The header names the selected session, beside the small drawer's
    /// heading too; a silent one shows only once its start line is restored.
    #[test]
    fn a_session_shows_once_the_header_names_it() {
        let named = " s001    Running            Controlling \n▄▄▄▄\n";
        let screen = format!("{named}█ started s001 █\n");
        assert!(shows(&screen, "s001", true));
        assert!(shows(named, "s001", false));
        assert!(!shows(named, "s001", true));
        assert!(!shows(&screen, "s002", false));
        let beside = " c2     ⌕ ≪  s001    Running \n────────────▄▄▄▄\n";
        assert!(shows(beside, "s001", false));
        assert!(!shows("╭─ s001 ───╮\n│ Running │", "s001", false));
    }
}
