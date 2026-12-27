//! The relay's screen, the dashboard (#510; resolution #408, RT1-13): a
//! coloured status bar naming the relay's state on the top row, the detail
//! of that state on the row under it, three panes always visible under
//! that (the sessions served, the remembered hub monitors and the events),
//! and a key bar with one letter per action on the last row. Pair, forget
//! and stop open as boxes over the panes. It never shows session content.
//! While several monitors of the hub home are linked it says how many, and
//! never tells one from another (spec #705, `counted.rs`).
use crate::{
    authority::{self, Cut, Incompatible, Lost, State},
    boxes,
    counted::Hub,
    dashboard::Over,
    desk::Live,
    fit::fitted,
    keys, moments, panes, prompt, transport, upgrade,
};
use climon2_core::{pairing::HubMonitor, protocol::TerminalSize};
use climon2_link::Revisions;
use climon2_platform::terminal::ScreenOutput;
use ratatui::{
    Terminal, TerminalOptions, Viewport,
    backend::CrosstermBackend,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
    text::Line,
    widgets::Widget,
};
use std::{io, net::SocketAddr};

/// What the screen shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct View {
    /// The address each listener is bound to, in the order given.
    pub(crate) addresses: Vec<SocketAddr>,
    /// The link invitation, while it is live.
    pub(crate) invitation: Option<Live>,
    /// The relay's links.
    pub(crate) links: authority::Shown,
    /// The hub monitors the relay remembers.
    pub(crate) remembered: Vec<HubMonitor>,
    /// The transport plugin, if one is named (#2408).
    pub(crate) transport: Option<transport::Shown>,
    /// The box of the plugin's prompt, while its user has it open (#2409).
    pub(crate) prompt: Option<prompt::Shown>,
    /// The box open over the panes, besides the pair box.
    pub(crate) over: Over,
    /// The time now, in seconds since the Unix epoch.
    pub(crate) wall: u64,
    /// The upgrade restart that is coming, if one is (#509).
    pub(crate) upgrade: Option<upgrade::Shown>,
    /// Whether a firewall may block the listener: on Windows, while it is
    /// not on loopback (ADR 0013, decision 8).
    pub(crate) firewall: bool,
}

/// The status bar's text and colour, and the detail row, for `view`: once
/// an upgrade restart is under way, Restarting and the version it is into
/// (RT9); before that, the links' state. The transport's state ends the
/// detail row while it has no address to give; the status bar never shows it
/// (#938, item 43).
fn status(view: &View) -> (String, Color, String) {
    let (bar, colour, mut detail) = relayed(view);
    let waiting = view.transport.as_ref().and_then(transport::Shown::waiting);
    if let Some(waiting) = waiting {
        detail += &format!(" · {waiting}");
    }
    (bar, colour, detail)
}

/// The status bar and the detail row, as the relay itself has them.
fn relayed(view: &View) -> (String, Color, String) {
    match &view.upgrade {
        Some(upgrade) if !upgrade.waiting => (
            " Restarting".into(),
            Color::Magenta,
            format!(" Restarting into climon2 {}", upgrade.into),
        ),
        _ => state(view),
    }
}

/// The status bar's text and colour, and the detail row, for the links'
/// state.
fn state(view: &View) -> (String, Color, String) {
    match &view.links.state {
        State::Linked(linked, _) => (
            format!(" Linked with {}{}", linked.name, linked.count()),
            Color::Cyan,
            detail(linked, view.wall),
        ),
        State::OnHold(cut) => (
            " On hold".into(),
            Color::Yellow,
            hold(cut.as_ref(), view.wall),
        ),
        State::Incompatible(refused) => (
            format!(" Incompatible: {} (unauthenticated)", refused.from),
            Color::Yellow,
            incompatible(refused, &Revisions::published()),
        ),
        _ => waiting(view),
    }
}

/// The status bar and detail of a relay that accepts links and has none:
/// the hub monitor it waits for since its link was lost (RT7), otherwise
/// idle.
fn waiting(view: &View) -> (String, Color, String) {
    let State::Lost(lost) = &view.links.state else {
        return idle(view);
    };
    (
        format!(" Link lost, waiting for {}", lost.name),
        Color::Red,
        dropped(lost, view),
    )
}

/// The status bar and detail of a relay nobody is linked to: pairing
/// while an invitation is live (RT5), otherwise listening (RT4), with the
/// listen address, where its transport is reached and how many hub monitors
/// it remembers.
fn idle(view: &View) -> (String, Color, String) {
    let count = view.remembered.len();
    let plural = ["s", ""][usize::from(count == 1)];
    let (state, colour, open) = [
        (" Listening", Color::Green, ""),
        (" Pairing", Color::Blue, "Invitation open · "),
    ][usize::from(view.invitation.is_some())];
    let firewall = ["", " · Windows Defender Firewall may block it"][usize::from(view.firewall)];
    let reached = view.transport.as_ref().and_then(transport::Shown::reached);
    let reached = reached.map(|at| format!(" · {at}")).unwrap_or_default();
    let detail = format!(
        " {open}{}{firewall}{reached} · {count} hub monitor{plural} remembered",
        crate::start::listed(&view.addresses)
    );
    (state.to_owned(), colour, detail)
}

/// On hold (RT8): who was cut and how long ago by `wall`, or that the hold
/// was kept through an upgrade restart (RT14), that every hub monitor is
/// refused, and that every pairing is kept.
fn hold(cut: Option<&Cut>, wall: u64) -> String {
    let since = cut.map_or_else(
        || "Kept through an upgrade restart".to_owned(),
        |cut| {
            let ago = moments::span(wall.saturating_sub(cut.at));
            format!("Cut {} {ago} ago", cut.name)
        },
    );
    format!(" {since} · refusing every hub monitor · every pairing is kept")
}

/// Both ends' link revisions, this relay's being `ours`, and the machine
/// to upgrade (RT9), under the status bar that says where the hub monitor
/// that could not link dialled from.
fn incompatible(refused: &Incompatible, ours: &Revisions) -> String {
    format!(
        " Link revisions: relay {ours}, hub monitor {} · upgrade climon2 on {}",
        refused.theirs,
        refused.upgrade(ours)
    )
}

/// The linked hub home's key fingerprint, where its links come from,
/// which nothing authenticates, how long it has been linked by `wall`, and
/// its release (RT6); with several monitors linked, of the one linked
/// longest (V2).
fn detail(linked: &Hub, wall: u64) -> String {
    format!(
        " {} from {} (unauthenticated) · linked {} · climon2 {}",
        linked.fingerprint,
        linked.whence(),
        moments::span(wall.saturating_sub(linked.since)),
        linked.release
    )
}

/// How long ago the link was lost, by the view's time, and the address the
/// relay listens on for the hub monitor's redial (RT7).
fn dropped(lost: &Lost, view: &View) -> String {
    let ago = moments::span(view.wall.saturating_sub(lost.since));
    format!(
        " Dropped {ago} ago · {}",
        crate::start::listed(&view.addresses)
    )
}

/// Draws `view` over the whole of `area`: the status bar on the top row,
/// the detail under it, the key bar on the last row, which nothing else
/// covers, and the panes and any box between. A terminal of one row shows
/// the status bar. A row wider than the terminal ends in `…` (RT15).
pub(crate) fn render(view: &View, area: Rect, buffer: &mut Buffer) {
    let (state, colour, detail) = status(view);
    let bar = Style::new().fg(Color::Black).bg(colour);
    let row = |offset: u16, height: u16| Rect::new(area.x, area.y + offset, area.width, height);
    let body = row(1, area.height.saturating_sub(2));
    let panes = row(2, body.height.saturating_sub(1));
    let fit = |text| fitted(text, area.width);
    Line::styled(fit(&state), bar).render(row(0, 1).intersection(area), buffer);
    Line::raw(fit(&detail)).render(row(1, 1).intersection(body), buffer);
    panes::render(view, panes, buffer);
    boxes::render(view, panes, buffer);
    if area.height > 1 {
        let asks = view.transport.as_ref().is_some_and(|shown| shown.asks);
        let keys = keys::bar(&view.links.state, asks);
        Line::raw(fit(&keys)).render(row(area.height - 1, 1), buffer);
    }
}

fn area(size: TerminalSize) -> Rect {
    Rect::new(0, 0, size.cols, size.rows)
}

/// The relay's screen on its terminal's output.
pub(crate) struct Screen(Terminal<CrosstermBackend<ScreenOutput>>);

impl Screen {
    /// A screen of `size` on the process's terminal output, showing `view`.
    pub(crate) fn drawn(size: TerminalSize, view: &View) -> io::Result<Self> {
        let backend = CrosstermBackend::new(climon2_platform::terminal::screen_output()?);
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

    /// The terminal is `size` now: everything is drawn again. Resizing
    /// clears the screen and forgets what was drawn; `Terminal::clear` is
    /// not called, as it asks the terminal where its cursor is and fails
    /// when no answer comes within two seconds, as from a terminal that has
    /// stopped reading (#1032).
    pub(crate) fn redraw(&mut self, size: TerminalSize, view: &View) -> io::Result<()> {
        self.0.resize(area(size))?;
        self.draw(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{Linked, Sessions, Shown};
    use crate::counted::Hub;
    use climon2_core::pairing::PublicKey as StoredKey;
    use std::{
        net::{Ipv4Addr, Ipv6Addr},
        time::Duration,
    };

    /// 2026-11-28 12:00:00 UTC.
    const NOON: u64 = 20_785 * 86_400 + 12 * 3600;

    fn rows(view: &View, cols: u16, rows: u16) -> Vec<String> {
        let area = Rect::new(0, 0, cols, rows);
        let mut buffer = Buffer::empty(area);
        render(view, area, &mut buffer);
        (0..rows)
            .map(|row| {
                let row: String = (0..cols).map(|col| buffer[(col, row)].symbol()).collect();
                row.trim_end().to_owned()
            })
            .collect()
    }

    fn bar(view: &View) -> Color {
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);
        render(view, area, &mut buffer);
        for col in 0..12 {
            assert_eq!(buffer[(col, 0)].fg, Color::Black, "column {col}");
            assert_eq!(buffer[(col, 0)].bg, buffer[(0, 0)].bg, "column {col}");
            assert_eq!(buffer[(col, 1)].bg, Color::Reset, "column {col}");
        }
        buffer[(0, 0)].bg
    }

    fn hub(byte: u8) -> HubMonitor {
        HubMonitor {
            public_key: StoredKey::new([byte; 32]),
            name: "laptop".into(),
            paired_at: NOON,
            last_linked_at: None,
        }
    }

    fn view(state: State) -> View {
        View {
            addresses: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 7222))],
            invitation: None,
            links: Shown {
                state,
                events: Vec::new(),
                failed: None,
            },
            remembered: Vec::new(),
            transport: None,
            prompt: None,
            over: Over::Nothing,
            wall: NOON,
            upgrade: None,
            firewall: false,
        }
    }

    fn top(view: &View) -> [String; 2] {
        let rows = rows(view, 100, 12);
        [rows[0].clone(), rows[1].clone()]
    }

    /// RLY-04 (RT1-4, X3): the dashboard of a listening relay: a green
    /// status bar, the listen address and how many hub monitors are
    /// remembered under it, the three panes, and the key bar on the last
    /// row.
    #[test]
    fn rly_04_a_listening_relay_shows_its_dashboard() {
        assert_eq!(
            rows(&view(State::Listening), 60, 10),
            [
                " Listening",
                " 127.0.0.1:7222 · 0 hub monitors remembered",
                "┌ Sessions ──────────────────┐┌ Remembered hub monitors ───┐",
                "│Not looking at sessions     ││None yet: p pairs a hub mon…│",
                "│while no hub monitor is lin…││                            │",
                "└────────────────────────────┘└────────────────────────────┘",
                "┌ Events ──────────────────────────────────────────────────┐",
                "│                                                          │",
                "└──────────────────────────────────────────────────────────┘",
                " p Pair  f Forget  s Stop",
            ]
        );
        assert_eq!(bar(&view(State::Listening)), Color::Green);
        let one = View {
            remembered: vec![hub(1)],
            ..view(State::Listening)
        };
        assert_eq!(top(&one)[1], " 127.0.0.1:7222 · 1 hub monitor remembered");
        let two = View {
            remembered: vec![hub(1), hub(2)],
            ..view(State::Listening)
        };
        assert_eq!(top(&two)[1], " 127.0.0.1:7222 · 2 hub monitors remembered");
    }

    /// WLNK-05 (ADR 0013, decision 8): while the firewall may block the
    /// listener, the detail row under the status bar says so beside the
    /// address, listening and pairing alike.
    #[test]
    fn wlnk_05_a_listener_the_firewall_may_block_is_warned_of() {
        let warned = View {
            firewall: true,
            ..view(State::Listening)
        };
        assert_eq!(
            top(&warned)[1],
            " 127.0.0.1:7222 · Windows Defender Firewall may block it · 0 hub monitors remembered"
        );
        let pairing = View {
            invitation: Some(Live {
                pin: "1234-5678".into(),
                left: Duration::from_secs(300),
                attempts_left: 3,
            }),
            ..warned
        };
        assert!(top(&pairing)[1].starts_with(
            " Invitation open · 127.0.0.1:7222 · Windows Defender Firewall may block it"
        ));
    }

    /// TLK-12 (D43): the transport's address is in the detail row while the
    /// relay listens or pairs, and its state ends any detail row while it has
    /// none. The status bar's word and colour are the relay's own.
    #[test]
    fn tlk_12_the_transport_shows_in_the_detail_row_and_never_in_the_status_bar() {
        let with = |state: State, shown: transport::Shown| View {
            transport: Some(shown),
            ..view(state)
        };
        let up = || transport::Shown::of("foo", "up", &["relay.example:7222"], true);
        let waiting = || transport::Shown::of("foo", "sign-in needed", &[], true);
        let listening = with(State::Listening, up());
        assert_eq!(
            top(&listening),
            [
                " Listening",
                " 127.0.0.1:7222 · foo relay.example:7222 · 0 hub monitors remembered"
            ]
        );
        assert_eq!(bar(&listening), Color::Green);
        let waits = with(State::Listening, waiting());
        assert_eq!(
            top(&waits),
            [
                " Listening",
                " 127.0.0.1:7222 · 0 hub monitors remembered · transport foo: sign-in needed"
            ]
        );
        assert_eq!(bar(&waits), Color::Green);
        let hold = with(State::OnHold(None), waiting());
        let detail = rows(&hold, 140, 12)[1].clone();
        assert!(
            detail.ends_with(" kept · transport foo: sign-in needed"),
            "{detail}"
        );
        assert_eq!(bar(&hold), Color::Yellow);
        let linked = |shown| with(State::Linked(linked().into(), Sessions::default()), shown);
        assert!(top(&linked(up()))[1].ends_with(" · climon2 0.0.97"));
        assert_eq!(bar(&linked(waiting())), Color::Cyan);
        let detail = &top(&linked(waiting()))[1];
        assert!(detail.contains(" · transport foo: "), "{detail}");
    }

    /// RLY-04 (RT5): while an invitation is live and nobody is linked the
    /// status bar reads Pairing, in blue, and the pair box is over the
    /// panes.
    #[test]
    fn rly_04_a_live_invitation_reads_pairing() {
        let view = View {
            invitation: Some(Live {
                pin: "1234-5678".into(),
                left: Duration::from_secs(300),
                attempts_left: 3,
            }),
            ..view(State::Listening)
        };
        assert_eq!(
            top(&view),
            [
                " Pairing".to_owned(),
                " Invitation open · 127.0.0.1:7222 · 0 hub monitors remembered".to_owned()
            ]
        );
        assert_eq!(bar(&view), Color::Blue);
        let rows = rows(&view, 100, 14);
        assert!(
            rows.iter().any(|row| row.contains("│ PIN 1234-5678")),
            "{rows:?}"
        );
    }

    /// RLY-04, REV-08 (RT9, #509): once an upgrade restart is under way
    /// the status bar reads Restarting, in magenta, over whatever state the
    /// links are in, and the detail names the version it is into; while a
    /// live invitation holds it back, the links' state stays.
    #[test]
    fn rly_04_a_restart_under_way_names_the_version_it_is_into() {
        let upgrade = |waiting| {
            Some(upgrade::Shown {
                into: "0.0.97".into(),
                waiting,
            })
        };
        let now = View {
            upgrade: upgrade(false),
            ..view(State::Linked(linked().into(), Sessions::default()))
        };
        assert_eq!(
            top(&now),
            [
                " Restarting".to_owned(),
                " Restarting into climon2 0.0.97".to_owned()
            ]
        );
        assert_eq!(bar(&now), Color::Magenta);
        let held = View {
            upgrade: upgrade(true),
            ..now
        };
        assert_eq!(top(&held)[0], " Linked with laptop");
    }

    fn linked() -> Linked {
        Linked {
            name: "laptop".into(),
            fingerprint: "630d:cd29".into(),
            address: SocketAddr::from((Ipv4Addr::new(10, 0, 0, 7), 50_123)),
            since: NOON - 3 * 3600 - 120,
            release: "0.0.97".into(),
        }
    }

    /// RLY-04, AUTH-06, REV-05 (RT6): linked, the status bar names the hub
    /// monitor, in cyan; under it its fingerprint, its source address
    /// marked unauthenticated, how long it has been linked and its release.
    /// The key bar offers the cut.
    #[test]
    fn rly_04_a_linked_hub_monitor_is_named_with_its_detail() {
        let view = view(State::Linked(linked().into(), Sessions::default()));
        assert_eq!(
            top(&view),
            [
                " Linked with laptop".to_owned(),
                " 630d:cd29 from 10.0.0.7:50123 (unauthenticated) · linked 3h 02m · climon2 0.0.97"
                    .to_owned()
            ]
        );
        assert_eq!(bar(&view), Color::Cyan);
        assert_eq!(
            rows(&view, 60, 10)[9],
            " p Pair  c Cut the link  f Forget  s Stop"
        );
        let invited = View {
            invitation: Some(Live {
                pin: "1234-5678".into(),
                left: Duration::ZERO,
                attempts_left: 1,
            }),
            ..view
        };
        assert_eq!(
            top(&invited)[0],
            " Linked with laptop",
            "linked, not pairing"
        );
    }

    /// RLY-04, LOSS-09 (RT7): a lost link reads "Link lost, waiting for"
    /// its hub monitor, in red, with how long ago it dropped and the
    /// address the relay listens on.
    #[test]
    fn rly_04_a_lost_link_says_whom_it_waits_for_and_since_when() {
        let lost = Lost {
            name: "laptop".into(),
            fingerprint: "630d:cd29".into(),
            since: NOON - 40,
        };
        let view = view(State::Lost(lost));
        assert_eq!(
            top(&view),
            [
                " Link lost, waiting for laptop".to_owned(),
                " Dropped 40s ago · 127.0.0.1:7222".to_owned()
            ]
        );
        assert_eq!(bar(&view), Color::Red);
    }

    /// RLY-04, AUTH-03 (RT8, RT11): on hold, in yellow: who was cut and
    /// when, that every hub monitor is refused and every pairing kept; the
    /// key bar offers accept links.
    #[test]
    fn rly_04_on_hold_says_who_was_cut_and_that_pairings_are_kept() {
        let cut = Cut {
            name: "laptop".into(),
            at: NOON - 180,
        };
        let view = view(State::OnHold(Some(cut)));
        assert_eq!(
            top(&view),
            [
                " On hold".to_owned(),
                " Cut laptop 3m 00s ago · refusing every hub monitor · every pairing is kept"
                    .to_owned()
            ]
        );
        assert_eq!(bar(&view), Color::Yellow);
        assert_eq!(
            rows(&view, 60, 10)[9],
            " p Pair  a Accept links  f Forget  s Stop"
        );
        let kept = super::tests::view(State::OnHold(None));
        assert_eq!(
            top(&kept)[1],
            " Kept through an upgrade restart · refusing every hub monitor · every pairing is kept"
        );
    }

    fn refused(theirs: &[u16]) -> Incompatible {
        Incompatible {
            from: SocketAddr::from((Ipv4Addr::new(192, 168, 1, 9), 50_123)),
            theirs: Revisions::new(theirs).unwrap(),
        }
    }

    /// RLY-04, REV-02 (RT9): a hub monitor that shares no link revision
    /// turns the status bar to a yellow Incompatible, and the detail names
    /// where it dialled from, both ends' link revisions and the machine to
    /// upgrade.
    #[test]
    fn rly_04_an_incompatible_hub_monitor_is_named_with_both_lists_and_the_machine() {
        let view = view(State::Incompatible(refused(&[2, 3])));
        assert_eq!(
            top(&view),
            [
                " Incompatible: 192.168.1.9:50123 (unauthenticated)".to_owned(),
                " Link revisions: relay 1, hub monitor 2, 3 · upgrade climon2 on this machine"
                    .to_owned()
            ]
        );
        assert_eq!(bar(&view), Color::Yellow);
        assert_eq!(
            incompatible(&refused(&[1]), &Revisions::new(&[2]).unwrap()),
            " Link revisions: relay 2, hub monitor 1 · upgrade climon2 on the hub monitor's machine"
        );
    }

    #[test]
    fn an_ipv6_address_is_shown_in_brackets_with_its_port() {
        let view = View {
            addresses: vec![SocketAddr::from((Ipv6Addr::LOCALHOST, 41000))],
            ..view(State::Listening)
        };
        assert!(top(&view)[1].starts_with(" [::1]:41000 · "));
    }

    /// A relay that listens on several addresses shows each, in order.
    #[test]
    fn every_address_listened_on_is_shown() {
        let view = View {
            addresses: vec![
                SocketAddr::from((Ipv4Addr::LOCALHOST, 7222)),
                SocketAddr::from((Ipv6Addr::LOCALHOST, 7222)),
            ],
            ..view(State::Listening)
        };
        assert!(
            top(&view)[1].starts_with(" 127.0.0.1:7222, [::1]:7222 · "),
            "{:?}",
            top(&view)
        );
    }

    /// A terminal of one row keeps the status bar; of two, the status bar
    /// and the key bar, which nothing covers. A row wider than the
    /// terminal ends in `…` (RT15, #1049).
    #[test]
    fn a_terminal_too_short_for_every_row_keeps_the_bars() {
        let listening = view(State::Listening);
        assert_eq!(rows(&listening, 12, 1), [" Listening"]);
        assert_eq!(
            rows(&listening, 30, 2),
            [" Listening", " p Pair  f Forget  s Stop"]
        );
        assert_eq!(
            rows(&listening, 30, 3),
            [
                " Listening",
                " 127.0.0.1:7222 · 0 hub monit…",
                " p Pair  f Forget  s Stop"
            ]
        );
        assert_eq!(rows(&listening, 9, 2), [" Listeni…", " p Pair …"]);
    }

    /// RT15 (#1049): a hub monitor's name of 64 bytes, the longest a name
    /// may be, makes the status bar and the detail row wider than the
    /// terminal: each ends in `…` in its last cell, and the status bar's
    /// colour still fills the row.
    #[test]
    fn rt15_a_status_and_detail_wider_than_the_terminal_end_in_an_ellipsis() {
        let name = "h".repeat(64);
        let cut = Cut {
            name: name.clone(),
            at: NOON - 180,
        };
        let view = view(State::OnHold(Some(cut)));
        let rows = rows(&view, 60, 10);
        assert_eq!(rows[1], format!(" Cut {}…", "h".repeat(54)));
        assert_eq!(rows[1].chars().count(), 60);
        let linked = Linked { name, ..linked() };
        let view = super::tests::view(State::Linked(linked.into(), Sessions::default()));
        let rows = super::tests::rows(&view, 60, 10);
        assert_eq!(rows[0], format!(" Linked with {}…", "h".repeat(46)));
        assert_eq!(bar(&view), Color::Cyan);
    }

    /// RLY-05: a box the user opened is drawn over the panes.
    #[test]
    fn a_box_is_drawn_over_the_panes() {
        let view = View {
            over: Over::Stop { stop: false },
            ..view(State::Linked(linked().into(), Sessions::default()))
        };
        let rows = rows(&view, 80, 14);
        assert!(
            rows.iter().any(|row| row.contains("┌ Stop the relay? ")),
            "{rows:?}"
        );
        assert_eq!(rows[13], " p Pair  c Cut the link  f Forget  s Stop");
    }

    #[test]
    fn a_screen_covers_its_whole_terminal() {
        let size = TerminalSize { cols: 80, rows: 24 };
        assert_eq!(area(size), Rect::new(0, 0, 80, 24));
    }

    /// HOME-07 (V1, V2, V7): with several monitors linked the status bar
    /// says how many after the hub's name. The detail row shows the host
    /// they all connect from, or how many hosts, and the span of the
    /// monitor linked longest. The colour and the key bar are as for one.
    #[test]
    fn home_07_several_linked_monitors_are_counted_in_the_status_bar_and_detail() {
        let monitor = |host: u8, port: u16, ago: u64| Linked {
            address: SocketAddr::from((Ipv4Addr::new(10, 0, 0, host), port)),
            since: NOON - ago,
            ..linked()
        };
        let longest = monitor(7, 50_123, 3 * 3600 + 120);
        let two = Hub::of(&[monitor(7, 50_640, 38 * 60), longest.clone()]);
        let view = |hub: Hub| view(State::Linked(hub, Sessions::default()));
        assert_eq!(
            top(&view(two.clone())),
            [
                " Linked with laptop · 2 monitors".to_owned(),
                " 630d:cd29 from 10.0.0.7 (unauthenticated) · linked 3h 02m · climon2 0.0.97"
                    .to_owned()
            ]
        );
        assert_eq!(bar(&view(two.clone())), Color::Cyan);
        assert_eq!(
            rows(&view(two), 60, 10)[9],
            " p Pair  c Cut the link  f Forget  s Stop"
        );
        let mut eight = vec![longest];
        eight.extend((0..7).map(|each| monitor(7 + each % 3, 51_000 + u16::from(each), 60)));
        assert_eq!(
            top(&view(Hub::of(&eight))),
            [
                " Linked with laptop · 8 monitors".to_owned(),
                " 630d:cd29 from 3 addresses (unauthenticated) · linked 3h 02m · climon2 0.0.97"
                    .to_owned()
            ]
        );
    }
}
