//! The relay's screen: a status bar naming its state, a detail row under it,
//! the link invitation under that, the sessions a linked hub monitor has
//! open, the newest event lines, and a key bar on the last row. The
//! dashboard's panes come later (#510); this is the least that says what is
//! bound, who is linked and what they have open (U13), how to pair, cut
//! and stop. It never shows session content. A hub monitor that could not
//! link, sharing no link revision, is named with both ends' revisions and
//! the machine to upgrade (#508, RT9).
use crate::{
    authority::{self, Incompatible, Linked, Open, State},
    desk::Shown,
    forget, keys, upgrade,
};
use climon2_core::protocol::TerminalSize;
use climon2_link::Revisions;
use ratatui::{
    Terminal, TerminalOptions, Viewport,
    backend::CrosstermBackend,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    text::Line,
    widgets::Widget,
};
use std::{fs::File, io, net::SocketAddr};

/// What the screen shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct View {
    /// The address the listener is bound to.
    pub(crate) address: SocketAddr,
    /// The link invitation.
    pub(crate) invitation: Shown,
    /// The relay's links.
    pub(crate) links: authority::Shown,
    /// The upgrade restart that is coming, if one is (#509).
    pub(crate) upgrade: Option<upgrade::Shown>,
    /// The forget box, while it is open (#507).
    pub(crate) forgetting: Option<forget::Shown>,
}

/// The status bar's text and colour, and the detail row, for `view`: once
/// an upgrade restart is under way, Restarting and the version it is into
/// (RT9); before that, the links' state.
fn status(view: &View) -> (String, Color, String) {
    match &view.upgrade {
        Some(upgrade) if !upgrade.waiting => (
            " Restarting".into(),
            Color::Magenta,
            format!(" Restarting into climon2 {}", upgrade.into),
        ),
        _ => state(view),
    }
}

/// The row under the detail that names the version an upgrade restart
/// waits for the live invitation to end to restart into, if one waits.
fn waiting(upgrade: Option<&upgrade::Shown>) -> Option<String> {
    let upgrade = upgrade.filter(|upgrade| upgrade.waiting)?;
    Some(format!(
        " Restarting into climon2 {} once the invitation ends",
        upgrade.into
    ))
}

/// The status bar's text and colour, and the detail row, for the links'
/// state.
fn state(view: &View) -> (String, Color, String) {
    match &view.links.state {
        State::Listening => (
            " Listening".into(),
            Color::Green,
            format!(" {}", view.address),
        ),
        State::Linked(linked, _) => (
            format!(" Linked with {}", linked.name),
            Color::Cyan,
            detail(linked),
        ),
        State::Lost(name) => (
            format!(" Link lost, waiting for {name}"),
            Color::Red,
            format!(" {}", view.address),
        ),
        refusing => refused(refusing),
    }
}

/// The status bar's text and colour, and the detail row, while the relay
/// refuses hub monitors: on hold, or after one that shares no link
/// revision with it.
fn refused(state: &State) -> (String, Color, String) {
    let State::Incompatible(refused) = state else {
        return (
            " On hold".into(),
            Color::Yellow,
            " Refusing every hub monitor; every pairing is kept".into(),
        );
    };
    (
        " Incompatible".into(),
        Color::Yellow,
        format!(" Could not link: {}, unauthenticated", refused.from),
    )
}

/// The rows under the detail that say why a hub monitor could not link
/// (RT9): both ends' link revisions, this relay's being `ours`, and the
/// machine to upgrade.
fn incompatible(state: &State, ours: &Revisions) -> Vec<String> {
    let State::Incompatible(refused) = state else {
        return Vec::new();
    };
    let Incompatible { theirs, .. } = refused;
    vec![
        format!(" Link revisions: relay {ours}; hub monitor {theirs}"),
        format!(" Upgrade climon2 on {}", refused.upgrade(ours)),
    ]
}

/// The linked hub monitor's key fingerprint, where its connection comes
/// from, which nothing authenticates, and since when it has been linked.
fn detail(linked: &Linked) -> String {
    format!(
        " {} from {} (unauthenticated), since {} UTC",
        linked.fingerprint,
        linked.address,
        authority::clock(linked.since)
    )
}

/// The rows that list the sessions a linked hub monitor has open, marking
/// those it controls: by session ID, never their content.
fn sessions(state: &State) -> Vec<String> {
    let State::Linked(_, open) = state else {
        return Vec::new();
    };
    let row = |open: &Open| {
        let controls = [" open", " open, controlled"][usize::from(open.controls)];
        format!(" {}{controls}", open.id)
    };
    let mut rows = vec![format!(" Sessions open: {}", open.len())];
    rows.extend(open.iter().map(row));
    rows
}

/// The rows that show the invitation. A live one gives its PIN and the
/// listen address as a hint (P4); the hub monitor's user types the address
/// that reaches this relay from their side.
fn invitation(view: &View) -> Vec<String> {
    match &view.invitation {
        Shown::Nothing => Vec::new(),
        Shown::Live { pin } => vec![
            format!(" PIN {pin}"),
            format!(" Pair with: c2 monitor pair {}", view.address),
        ],
        Shown::Paired { name, fingerprint } => vec![
            format!(" Paired with {name}"),
            format!(" Key fingerprint {fingerprint}"),
        ],
        Shown::Ended(why) => vec![format!(" {why}")],
    }
}

/// Draws `view` over the whole of `area`: the status bar, the detail, the
/// invitation and the sessions from the top, then as many of the newest
/// event lines as fit, and the key bar on the last row, which the rows
/// above never cover. A terminal of one row shows the status bar.
pub(crate) fn render(view: &View, area: Rect, buffer: &mut Buffer) {
    let (state, colour, detail) = status(view);
    let bar = Style::new().fg(Color::Black).bg(colour);
    let keyed = area.height > 1;
    let above = usize::from(area.height - u16::from(keyed));
    let row = |offset: u16| Rect::new(area.x, area.y + offset, area.width, 1);
    buffer.set_style(row(0).intersection(area), bar);
    let mut lines = vec![Line::styled(state, bar), Line::raw(detail)];
    lines.extend(waiting(view.upgrade.as_ref()).map(Line::raw));
    let refused = incompatible(&view.links.state, &Revisions::published());
    lines.extend(refused.into_iter().map(Line::raw));
    lines.push(Line::raw(""));
    let keys = match &view.forgetting {
        Some(forgetting) => {
            boxed(forgetting, above, &mut lines);
            forgetting.keys
        }
        None => {
            below(view, above, &mut lines);
            keys::bar(&view.links.state)
        }
    };
    for (offset, line) in (0..).zip(lines.into_iter().take(above)) {
        line.render(row(offset), buffer);
    }
    if keyed {
        Line::raw(keys).render(row(area.height - 1), buffer);
    }
}

/// What `lines` gain under the status bar and its detail while no box is
/// open: the invitation and the sessions, then as many of the newest event
/// lines as fit in `above` rows.
fn below(view: &View, above: usize, lines: &mut Vec<Line<'_>>) {
    lines.extend(invitation(view).into_iter().map(Line::raw));
    lines.extend(sessions(&view.links.state).into_iter().map(Line::raw));
    let events = &view.links.events;
    let room = above.saturating_sub(lines.len() + 1);
    if room > 0 && !events.is_empty() {
        lines.push(Line::raw(""));
        let newest = &events[events.len().saturating_sub(room)..];
        lines.extend(newest.iter().map(|event| Line::raw(format!(" {event}"))));
    }
}

/// What `lines` gain from the forget box: its header, then as much of its
/// list as fits in `above` rows, scrolled so that the highlighted entry
/// shows, marked.
fn boxed(forgetting: &forget::Shown, above: usize, lines: &mut Vec<Line<'_>>) {
    lines.extend(forgetting.header.iter().cloned().map(Line::raw));
    let room = above.saturating_sub(lines.len());
    let highlighted = forgetting.highlighted.unwrap_or(0);
    let first = (highlighted + 1).saturating_sub(room);
    let shown = forgetting.entries.iter().enumerate().skip(first);
    lines.extend(shown.map(|(index, entry)| {
        let mark = [" ", ">"][usize::from(forgetting.highlighted == Some(index))];
        Line::raw(format!("{mark}{entry}"))
    }));
}

fn area(size: TerminalSize) -> Rect {
    Rect::new(0, 0, size.cols, size.rows)
}

/// The relay's screen on its terminal's output.
pub(crate) struct Screen(Terminal<CrosstermBackend<File>>);

impl Screen {
    /// A screen of `size` on the process's terminal output, showing `view`.
    pub(crate) fn drawn(size: TerminalSize, view: &View) -> io::Result<Self> {
        let backend = CrosstermBackend::new(climon2_platform::terminal::output()?);
        let options = TerminalOptions {
            viewport: Viewport::Fixed(area(size)),
        };
        let mut screen = Terminal::with_options(backend, options).map(Self)?;
        screen.draw(view)?;
        Ok(screen)
    }

    /// Shows `view`.
    pub(crate) fn draw(&mut self, view: &View) -> io::Result<()> {
        self.0
            .draw(|frame| render(view, frame.area(), frame.buffer_mut()))
            .map(|_| ())
    }

    /// The terminal is `size` now: everything is drawn again.
    pub(crate) fn redraw(&mut self, size: TerminalSize, view: &View) -> io::Result<()> {
        self.0.resize(area(size))?;
        self.0.clear()?;
        self.draw(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn rows(view: &View, cols: u16, rows: u16) -> Vec<String> {
        let area = Rect::new(0, 0, cols, rows);
        let mut buffer = Buffer::empty(area);
        render(view, area, &mut buffer);
        (0..rows)
            .map(|row| {
                (0..cols)
                    .map(|col| buffer[(col, row)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    fn loopback() -> View {
        View {
            address: SocketAddr::from((Ipv4Addr::LOCALHOST, 7222)),
            invitation: Shown::Nothing,
            links: authority::Shown {
                state: State::Listening,
                events: Vec::new(),
            },
            upgrade: None,
            forgetting: None,
        }
    }

    fn upgrading(into: &str, waiting: bool) -> Option<upgrade::Shown> {
        Some(upgrade::Shown {
            into: into.to_owned(),
            waiting,
        })
    }

    /// REV-08 and RT9: while a live invitation holds an upgrade restart
    /// back, the relay's state stays on the status bar and the row under
    /// the detail names the version it waits to restart into; once the
    /// restart is under way the status bar reads Restarting, in magenta,
    /// and the detail names the version.
    #[test]
    fn rev_08_a_coming_restart_names_the_version_it_is_into() {
        let waiting = View {
            upgrade: upgrading("0.0.97", true),
            invitation: Shown::Live {
                pin: "1234-5678".into(),
            },
            ..linked(Vec::new(), &[])
        };
        let rows = trimmed(&waiting);
        assert!(rows[0].starts_with(" Linked with laptop"), "{rows:?}");
        assert_eq!(
            rows[2],
            " Restarting into climon2 0.0.97 once the invitation ends"
        );
        assert_eq!(rows[4], " PIN 1234-5678");

        let now = View {
            upgrade: upgrading("0.0.97", false),
            ..linked(Vec::new(), &[])
        };
        let rows = trimmed(&now);
        assert_eq!(
            rows[..3],
            [" Restarting", " Restarting into climon2 0.0.97", ""]
        );
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        render(&now, area, &mut buffer);
        assert_eq!(buffer[(0, 0)].bg, Color::Magenta);
        assert_eq!(buffer[(11, 0)].fg, Color::Black);
    }

    fn showing(invitation: Shown) -> View {
        View {
            invitation,
            ..loopback()
        }
    }

    fn trimmed(view: &View) -> Vec<String> {
        let rows = rows(view, 60, 8);
        rows.iter().map(|row| row.trim_end().to_owned()).collect()
    }

    #[test]
    fn the_screen_names_the_state_the_bound_address_and_the_keys() {
        assert_eq!(
            rows(&loopback(), 26, 5),
            [
                " Listening                ",
                " 127.0.0.1:7222           ",
                "                          ",
                "                          ",
                " p Pair  f Forget  s Stop ",
            ]
        );
    }

    /// P4-5, X6: a live invitation shows its PIN and the listen address.
    #[test]
    fn a_live_invitation_shows_its_pin_and_the_address_to_pair_with() {
        let view = showing(Shown::Live {
            pin: "1234-5678".into(),
        });
        assert_eq!(
            trimmed(&view),
            [
                " Listening",
                " 127.0.0.1:7222",
                "",
                " PIN 1234-5678",
                " Pair with: c2 monitor pair 127.0.0.1:7222",
                "",
                "",
                " p Pair  f Forget  s Stop",
            ]
        );
    }

    /// P23: a pairing shows the hub monitor's name and key fingerprint.
    #[test]
    fn a_pairing_shows_the_hub_monitors_name_and_fingerprint() {
        let view = showing(Shown::Paired {
            name: "laptop".into(),
            fingerprint: "630d:cd29:66c4:3366:9112:5448:bbb2:5b4f".into(),
        });
        let rows = trimmed(&view);
        assert_eq!(rows[3], " Paired with laptop");
        assert_eq!(
            rows[4],
            " Key fingerprint 630d:cd29:66c4:3366:9112:5448:bbb2:5b4f"
        );
    }

    /// P8: an invitation that ended unused says how.
    #[test]
    fn an_ended_invitation_says_how() {
        let rows = trimmed(&showing(Shown::Ended("The invitation expired")));
        assert_eq!(rows[3], " The invitation expired");
        assert_eq!(rows[4], "");
    }

    #[test]
    fn an_ipv6_address_is_shown_in_brackets_with_its_port() {
        let view = View {
            address: SocketAddr::from((Ipv6Addr::LOCALHOST, 41000)),
            ..loopback()
        };
        assert_eq!(rows(&view, 16, 3)[1], " [::1]:41000    ");
    }

    #[test]
    fn the_status_bar_is_coloured_across_the_whole_top_row_only() {
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        render(&loopback(), area, &mut buffer);
        for col in 0..12 {
            assert_eq!(buffer[(col, 0)].bg, Color::Green, "column {col}");
            assert_eq!(buffer[(col, 0)].fg, Color::Black, "column {col}");
            for row in 1..4 {
                assert_eq!(buffer[(col, row)].bg, Color::Reset, "{col},{row}");
            }
        }
    }

    #[test]
    fn a_terminal_too_short_for_every_row_keeps_the_status_bar() {
        assert_eq!(rows(&loopback(), 12, 1), [" Listening  "]);
    }

    fn linked(open: Vec<Open>, events: &[&str]) -> View {
        let linked = Linked {
            name: "laptop".into(),
            fingerprint: "630d:cd29".into(),
            address: SocketAddr::from((Ipv4Addr::new(10, 0, 0, 7), 50123)),
            since: 3600 + 120 + 3,
        };
        View {
            links: authority::Shown {
                state: State::Linked(linked, open),
                events: events.iter().map(|event| (*event).to_owned()).collect(),
            },
            ..loopback()
        }
    }

    fn session(last: u8, controls: bool) -> Open {
        let id = format!("0d5c0000-0000-4000-8000-0000000000{last:02x}");
        Open {
            id: id.parse().unwrap(),
            controls,
        }
    }

    /// AUTH-06 (U13, RT6): a linked hub monitor is named on the status bar,
    /// with its fingerprint, its source address marked unauthenticated and
    /// since when it is linked under it, then the sessions it has open,
    /// marking those it controls, and the newest event lines. The key bar
    /// offers the cut.
    #[test]
    fn auth_06_a_linked_hub_monitor_is_shown_with_what_it_has_open() {
        let view = linked(
            vec![session(1, true), session(2, false)],
            &["01:02:03 linked to laptop 630d:cd29 from 10.0.0.7:50123"],
        );
        assert_eq!(
            rows(&view, 80, 10)
                .iter()
                .map(|row| row.trim_end())
                .collect::<Vec<_>>(),
            [
                " Linked with laptop",
                " 630d:cd29 from 10.0.0.7:50123 (unauthenticated), since 01:02:03 UTC",
                "",
                " Sessions open: 2",
                " 0d5c0000-0000-4000-8000-000000000001 open, controlled",
                " 0d5c0000-0000-4000-8000-000000000002 open",
                "",
                " 01:02:03 linked to laptop 630d:cd29 from 10.0.0.7:50123",
                "",
                " p Pair  c Cut the link  f Forget  s Stop",
            ]
        );
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        render(&view, area, &mut buffer);
        assert_eq!(buffer[(11, 0)].bg, Color::Cyan);
    }

    /// AUTH-03 (RT8, RT11): on hold the status bar says so, and the key bar
    /// offers accept links.
    #[test]
    fn auth_03_on_hold_the_screen_says_so_and_offers_accept_links() {
        let view = View {
            links: authority::Shown {
                state: State::OnHold,
                events: Vec::new(),
            },
            ..loopback()
        };
        let rows = trimmed(&view);
        assert_eq!(rows[0], " On hold");
        assert_eq!(
            rows[1],
            " Refusing every hub monitor; every pairing is kept"
        );
        assert_eq!(rows[7], " p Pair  a Accept links  f Forget  s Stop");
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        render(&view, area, &mut buffer);
        assert_eq!(buffer[(11, 0)].bg, Color::Yellow);
    }

    /// LOSS-09 (U19, RT7): once the link is lost the status bar says the
    /// relay waits for its hub monitor, over the address it listens on.
    #[test]
    fn loss_09_a_lost_link_says_the_relay_waits_for_its_hub_monitor() {
        let view = View {
            links: authority::Shown {
                state: State::Lost("laptop".into()),
                events: Vec::new(),
            },
            ..loopback()
        };
        let rows = trimmed(&view);
        assert_eq!(rows[0], " Link lost, waiting for laptop");
        assert_eq!(rows[1], " 127.0.0.1:7222");
        assert_eq!(rows[7], " p Pair  f Forget  s Stop");
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        render(&view, area, &mut buffer);
        assert_eq!(buffer[(11, 0)].bg, Color::Red);
    }

    fn refused(theirs: &[u16]) -> Incompatible {
        Incompatible {
            from: SocketAddr::from((Ipv4Addr::new(192, 168, 1, 9), 50_123)),
            theirs: Revisions::new(theirs).unwrap(),
        }
    }

    /// REV-02 and RT9: a hub monitor that shares no link revision turns the
    /// status bar to a yellow Incompatible. The detail row names where the
    /// dial came from, marked unauthenticated, and the rows under it both
    /// ends' link revisions and the machine to upgrade; a live invitation
    /// still shows below them, and the key bar offers no cut.
    #[test]
    fn rev_02_an_incompatible_hub_monitor_is_named_with_both_lists_and_the_machine() {
        let view = View {
            invitation: Shown::Live {
                pin: "1234-5678".into(),
            },
            links: authority::Shown {
                state: State::Incompatible(refused(&[2, 3])),
                events: Vec::new(),
            },
            ..loopback()
        };
        let rows: Vec<_> = rows(&view, 60, 9)
            .iter()
            .map(|row| row.trim_end().to_owned())
            .collect();
        assert_eq!(
            rows,
            [
                " Incompatible",
                " Could not link: 192.168.1.9:50123, unauthenticated",
                " Link revisions: relay 1; hub monitor 2, 3",
                " Upgrade climon2 on this machine",
                "",
                " PIN 1234-5678",
                " Pair with: c2 monitor pair 127.0.0.1:7222",
                "",
                " p Pair  f Forget  s Stop",
            ]
        );
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        render(&view, area, &mut buffer);
        assert_eq!(buffer[(11, 0)].bg, Color::Yellow);
        assert_eq!(buffer[(0, 1)].bg, Color::Reset);
    }

    /// The machine to upgrade is the hub monitor's when its newest
    /// revision is the older, and no other state has these rows.
    #[test]
    fn a_hub_monitor_behind_the_relay_is_the_machine_to_upgrade() {
        let state = State::Incompatible(refused(&[1]));
        let lines = incompatible(&state, &Revisions::new(&[2]).unwrap());
        assert_eq!(
            lines,
            [
                " Link revisions: relay 2; hub monitor 1",
                " Upgrade climon2 on the hub monitor's machine",
            ]
        );
        assert!(incompatible(&State::OnHold, &Revisions::published()).is_empty());
    }

    /// U15: the newest event lines that fit are shown, oldest first, under
    /// a blank row; a screen with no room for one shows none.
    #[test]
    fn the_newest_event_lines_that_fit_are_shown() {
        let view = View {
            links: authority::Shown {
                state: State::Listening,
                events: vec!["one".into(), "two".into(), "three".into()],
            },
            ..loopback()
        };
        assert_eq!(
            rows(&view, 8, 7),
            [
                " Listeni", " 127.0.0", "        ", "        ", " two    ", " three  ", " p Pair ",
            ]
        );
        assert_eq!(rows(&view, 8, 4)[3], " p Pair ");
        assert_eq!(rows(&view, 8, 4)[2], "        ");
        let full = rows(&view, 8, 8);
        assert_eq!(full[4], " one    ");
    }

    #[test]
    fn a_screen_covers_its_whole_terminal() {
        let size = TerminalSize { cols: 80, rows: 24 };
        assert_eq!(area(size), Rect::new(0, 0, 80, 24));
    }

    /// The rows above never cover the key bar: on a terminal too short for
    /// the invitation, the last row shows the keys and nothing else.
    #[test]
    fn the_key_bar_keeps_the_last_row_whatever_would_fall_on_it() {
        let view = showing(Shown::Live {
            pin: "1234-5678".into(),
        });
        let rows = rows(&view, 60, 5);
        assert_eq!(rows[3].trim_end(), " PIN 1234-5678");
        assert_eq!(rows[4].trim_end(), " p Pair  f Forget  s Stop");
    }

    fn forgetting(entries: usize, highlighted: Option<usize>) -> View {
        let entries = (0..entries).map(|entry| format!(" hub {entry}")).collect();
        View {
            forgetting: Some(crate::forget::Shown {
                header: vec![" Forget which hub monitor?".into()],
                entries,
                highlighted,
                keys: " box keys",
            }),
            ..linked_view()
        }
    }

    fn linked_view() -> View {
        let mut view = loopback();
        view.links.events = vec!["01:02:03 an event".into()];
        view
    }

    /// RT12: the forget box takes the rows under the status bar and its
    /// detail, in place of the invitation and the events, and its keys the
    /// key bar. Its highlighted entry is marked.
    #[test]
    fn the_forget_box_replaces_the_rows_below_the_status_bar() {
        assert_eq!(
            trimmed(&forgetting(2, Some(1))),
            [
                " Listening",
                " 127.0.0.1:7222",
                "",
                " Forget which hub monitor?",
                "  hub 0",
                "> hub 1",
                "",
                " box keys",
            ]
        );
    }

    /// RT12: a list longer than the rows left scrolls so that the
    /// highlighted entry shows on the last of them.
    #[test]
    fn a_long_list_scrolls_to_the_highlighted_entry() {
        let shown = trimmed(&forgetting(6, Some(4)));
        assert_eq!(shown[4..7], ["  hub 2", "  hub 3", "> hub 4"]);
        let shown = trimmed(&forgetting(6, Some(0)));
        assert_eq!(shown[4..7], ["> hub 0", "  hub 1", "  hub 2"]);
        let shown = trimmed(&forgetting(6, None));
        assert_eq!(shown[4..7], ["  hub 0", "  hub 1", "  hub 2"]);
    }

    /// On a terminal too short for any entry, the list still shows the
    /// highlighted one where it fits.
    #[test]
    fn a_terminal_with_no_room_left_shows_the_highlighted_entry() {
        let shown = rows(&forgetting(3, Some(2)), 30, 5);
        let shown: Vec<_> = shown.iter().map(|row| row.trim_end()).collect();
        assert_eq!(
            shown,
            [
                " Listening",
                " 127.0.0.1:7222",
                "",
                " Forget which hub monitor?",
                " box keys"
            ]
        );
        let shown = rows(&forgetting(3, Some(2)), 30, 6);
        assert_eq!(shown[4].trim_end(), "> hub 2");
    }
}
