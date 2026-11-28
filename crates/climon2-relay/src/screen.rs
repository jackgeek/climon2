//! The relay's screen: a status bar naming its state, a detail row under it,
//! the link invitation under that, and a key bar on the last row. The
//! dashboard's panes come later (#510); this is the least that says what is
//! bound, how to pair and how to stop.
use crate::{current, desk::Shown, keys, links::Incompatible, upgrade};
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

const LISTENING: &str = " Listening";
const INCOMPATIBLE: &str = " Incompatible";
const RESTARTING: &str = " Restarting";

/// What the screen shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct View {
    /// The address the listener is bound to.
    pub(crate) address: SocketAddr,
    /// The link invitation.
    pub(crate) invitation: Shown,
    /// The relay's current link (#504).
    pub(crate) link: current::Shown,
    /// The latest hub monitor that could not link, sharing no link
    /// revision with this relay, until a link or a pairing succeeds.
    pub(crate) incompatible: Option<Incompatible>,
    /// The upgrade restart that is coming, if one is (#509).
    pub(crate) upgrade: Option<upgrade::Shown>,
}

/// The row under the address that names the version the relay restarts
/// into (RT9), and whether it waits for the live invitation to end.
fn restarting(upgrade: &upgrade::Shown) -> String {
    let wait = ["", " once the invitation ends"][usize::from(upgrade.waiting)];
    format!(" Restarting into climon2 {}{wait}", upgrade.into)
}

/// The row under the invitation that names the relay's link, if it has
/// one to name (U19).
fn link(view: &View) -> Option<String> {
    match &view.link {
        current::Shown::Nothing => None,
        current::Shown::Linked(name) => Some(format!(" Linked with {name}")),
        current::Shown::Lost(name) => Some(format!(" Link lost, waiting for {name}")),
    }
}

/// The rows under the address that say why a hub monitor could not link
/// (RT9): where it dialled from, which only it claims, both ends' link
/// revisions and the machine to upgrade.
fn incompatible(ours: &Revisions, refused: &Incompatible) -> [String; 3] {
    [
        format!(" Could not link: {}, unauthenticated", refused.from),
        format!(
            " Link revisions: relay {ours}; hub monitor {}",
            refused.theirs
        ),
        format!(" Upgrade climon2 on {}", refused.upgrade(ours)),
    ]
}

/// The status bar's text and colour: Restarting while an upgrade restart
/// is coming, else Incompatible while a hub monitor could not link,
/// otherwise Listening.
fn status(view: &View) -> (&'static str, Color) {
    if view.upgrade.is_some() {
        return (RESTARTING, Color::Cyan);
    }
    [(LISTENING, Color::Green), (INCOMPATIBLE, Color::Yellow)]
        [usize::from(view.incompatible.is_some())]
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

/// Draws `view` over the whole of `area`: the status bar, the address and
/// the invitation from the top, and the key bar on the last row, which the
/// rows above never cover. A terminal of one row shows the status bar.
pub(crate) fn render(view: &View, area: Rect, buffer: &mut Buffer) {
    let (state, colour) = status(view);
    let bar = Style::new().fg(Color::Black).bg(colour);
    let keyed = area.height > 1;
    let above = area.height - u16::from(keyed);
    let row = |offset: u16| Rect::new(area.x, area.y + offset, area.width, 1);
    buffer.set_style(row(0).intersection(area), bar);
    let mut lines = vec![
        Line::styled(state, bar),
        Line::raw(format!(" {}", view.address)),
    ];
    lines.extend(view.upgrade.iter().map(restarting).map(Line::raw));
    let ours = Revisions::published();
    let refused = view
        .incompatible
        .iter()
        .flat_map(|refused| incompatible(&ours, refused));
    lines.extend(refused.map(Line::raw));
    lines.push(Line::raw(""));
    lines.extend(invitation(view).into_iter().map(Line::raw));
    if let Some(link) = link(view) {
        lines.extend([Line::raw(""), Line::raw(link)]);
    }
    for (offset, line) in (0..above).zip(lines) {
        line.render(row(offset), buffer);
    }
    if keyed {
        Line::raw(keys::BAR).render(row(area.height - 1), buffer);
    }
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
            link: current::Shown::Nothing,
            incompatible: None,
            upgrade: None,
        }
    }

    fn refused(theirs: &[u16]) -> Option<Incompatible> {
        Some(Incompatible {
            from: SocketAddr::from((Ipv4Addr::new(192, 168, 1, 9), 50_123)),
            theirs: Revisions::new(theirs).unwrap(),
        })
    }

    /// REV-02 and RT9: a hub monitor that shares no link revision turns the
    /// status bar to Incompatible. The rows under it name where the dial
    /// came from, marked unauthenticated, both ends' link revisions and
    /// the machine to upgrade; a live invitation still shows below them.
    #[test]
    fn an_incompatible_hub_monitor_is_named_with_both_lists_and_the_machine_to_upgrade() {
        let view = View {
            incompatible: refused(&[2, 3]),
            invitation: Shown::Live {
                pin: "1234-5678".into(),
            },
            ..loopback()
        };
        assert_eq!(
            rows(&view, 60, 10)
                .iter()
                .map(|row| row.trim_end())
                .collect::<Vec<_>>(),
            [
                " Incompatible",
                " 127.0.0.1:7222",
                " Could not link: 192.168.1.9:50123, unauthenticated",
                " Link revisions: relay 1; hub monitor 2, 3",
                " Upgrade climon2 on this machine",
                "",
                " PIN 1234-5678",
                " Pair with: c2 monitor pair 127.0.0.1:7222",
                "",
                " p Pair  s Stop",
            ]
        );
    }

    /// The machine to upgrade is the hub monitor's when its newest
    /// revision is the older.
    #[test]
    fn a_hub_monitor_behind_the_relay_is_the_machine_to_upgrade() {
        let lines = incompatible(&Revisions::new(&[2]).unwrap(), &refused(&[1]).unwrap());
        assert_eq!(lines[1], " Link revisions: relay 2; hub monitor 1");
        assert_eq!(lines[2], " Upgrade climon2 on the hub monitor's machine");
    }

    fn upgrading(into: &str, waiting: bool) -> Option<upgrade::Shown> {
        Some(upgrade::Shown {
            into: into.to_owned(),
            waiting,
        })
    }

    /// REV-08 and RT9: while an upgrade restart is coming the status bar
    /// reads Restarting, in cyan, over whatever else it would say, and the
    /// row under the address names the version the relay restarts into,
    /// saying when it waits for the live invitation to end.
    #[test]
    fn rev_08_a_coming_restart_names_the_version_it_is_into() {
        let view = View {
            upgrade: upgrading("0.0.97", true),
            incompatible: refused(&[2]),
            invitation: Shown::Live {
                pin: "1234-5678".into(),
            },
            ..loopback()
        };
        let rows = rows(&view, 60, 12);
        let rows: Vec<_> = rows.iter().map(|row| row.trim_end()).collect();
        assert_eq!(
            rows[..4],
            [
                " Restarting",
                " 127.0.0.1:7222",
                " Restarting into climon2 0.0.97 once the invitation ends",
                " Could not link: 192.168.1.9:50123, unauthenticated",
            ]
        );
        assert_eq!(rows[7], " PIN 1234-5678");
        let now = View {
            upgrade: upgrading("0.0.97", false),
            ..loopback()
        };
        assert_eq!(
            trimmed(&now)[..3],
            [
                " Restarting",
                " 127.0.0.1:7222",
                " Restarting into climon2 0.0.97"
            ]
        );
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        render(&now, area, &mut buffer);
        assert_eq!(buffer[(0, 0)].bg, Color::Cyan);
        assert_eq!(buffer[(11, 0)].fg, Color::Black);
    }

    #[test]
    fn the_incompatible_status_bar_is_yellow() {
        let view = View {
            incompatible: refused(&[2]),
            ..loopback()
        };
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        render(&view, area, &mut buffer);
        assert_eq!(buffer[(0, 0)].bg, Color::Yellow);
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
            rows(&loopback(), 20, 5),
            [
                " Listening          ",
                " 127.0.0.1:7222     ",
                "                    ",
                "                    ",
                " p Pair  s Stop     ",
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
                " p Pair  s Stop",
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

    /// LOSS-09 (U19): under the invitation the screen names the linked
    /// hub monitor, or says it waits for the one whose link was lost.
    #[test]
    fn loss_09_the_screen_names_the_link_and_waits_for_a_lost_one() {
        let linked = View {
            link: current::Shown::Linked("laptop".into()),
            ..showing(Shown::Live {
                pin: "1234-5678".into(),
            })
        };
        assert_eq!(
            trimmed(&linked),
            [
                " Listening",
                " 127.0.0.1:7222",
                "",
                " PIN 1234-5678",
                " Pair with: c2 monitor pair 127.0.0.1:7222",
                "",
                " Linked with laptop",
                " p Pair  s Stop",
            ]
        );
        let lost = View {
            link: current::Shown::Lost("laptop".into()),
            ..loopback()
        };
        assert_eq!(trimmed(&lost)[3..5], ["", " Link lost, waiting for laptop"]);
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

    /// The rows above never cover the key bar: on a terminal too short for
    /// the invitation, the last row shows the keys and nothing else.
    #[test]
    fn the_key_bar_keeps_the_last_row_whatever_would_fall_on_it() {
        let view = showing(Shown::Live {
            pin: "1234-5678".into(),
        });
        let rows = rows(&view, 60, 5);
        assert_eq!(rows[3].trim_end(), " PIN 1234-5678");
        assert_eq!(rows[4].trim_end(), " p Pair  s Stop");
    }

    #[test]
    fn a_terminal_too_short_for_every_row_keeps_the_status_bar() {
        assert_eq!(rows(&loopback(), 12, 1), [" Listening  "]);
    }

    #[test]
    fn a_screen_covers_its_whole_terminal() {
        let size = TerminalSize { cols: 80, rows: 24 };
        assert_eq!(area(size), Rect::new(0, 0, 80, 24));
    }
}
