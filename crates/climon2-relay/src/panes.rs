//! The dashboard's three panes, always visible (RT2): the sessions the
//! relay serves, marking those the hub monitor has open and those it
//! controls, with a legend, and never their content; the remembered hub
//! monitors, each with its name, key fingerprint and state, and how many
//! of its monitors are linked while several are (`counted.rs`); and the newest
//! timestamped event lines. Sessions and remembered hub monitors share the
//! upper half, side by side, and the events take the lower.
use crate::{
    authority::{Sessions, State},
    counted,
    fit::fitted,
    moments,
    screen::View,
};
use climon2_core::pairing::HubMonitor;
use climon2_link::PublicKey;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    text::Line,
    widgets::{Block, Widget},
};

/// Draws the three panes over `area`.
pub(crate) fn render(view: &View, area: Rect, buffer: &mut Buffer) {
    let upper = area.height - area.height / 2;
    let left = area.width / 2;
    let sessions_area = Rect::new(area.x, area.y, left, upper);
    let remembered_area = Rect::new(area.x + left, area.y, area.width - left, upper);
    let events_area = Rect::new(area.x, area.y + upper, area.width, area.height - upper);
    let inner = pane(" Sessions ", sessions_area, buffer);
    write(&sessions(&view.links.state), inner, buffer);
    let inner = pane(" Remembered hub monitors ", remembered_area, buffer);
    write(&remembered(view), inner, buffer);
    let inner = pane(" Events ", events_area, buffer);
    let events = &view.links.events;
    let newest = &events[events.len().saturating_sub(usize::from(inner.height))..];
    write(newest, inner, buffer);
}

/// Draws a bordered pane titled `title` over `area`, and gives the area
/// inside its border.
fn pane(title: &str, area: Rect, buffer: &mut Buffer) -> Rect {
    let block = Block::bordered().title(fitted(title, area.width.saturating_sub(2)));
    let inner = block.inner(area);
    block.render(area, buffer);
    inner
}

/// Writes `lines` from the top of `area`, one to a row, as many as fit.
fn write(lines: &[String], area: Rect, buffer: &mut Buffer) {
    for (offset, line) in (0..area.height).zip(lines) {
        let row = Rect::new(area.x, area.y + offset, area.width, 1);
        Line::raw(fitted(line, area.width)).render(row, buffer);
    }
}

/// The sessions pane's lines in `state`: unlinked, that the relay is not
/// looking at sessions; linked, a count with the legend, then each session
/// served by its ID and its program, marked when open or controlled, and
/// with how many monitors have it open when several are linked (V3).
fn sessions(state: &State) -> Vec<String> {
    let State::Linked(hub, sessions) = state else {
        return vec![
            "Not looking at sessions".to_owned(),
            "while no hub monitor is linked".to_owned(),
        ];
    };
    let Sessions {
        served,
        open,
        unserved,
    } = sessions;
    let (watched, controlled) = counted::watched(open);
    let mut lines = vec![format!(
        "{} served · ◇ {watched} open · ◆ {controlled} controlled",
        served.len(),
    )];
    lines.extend(not_served(*unserved));
    let row = |served: &crate::authority::Served| {
        let mark = counted::mark(open, &served.id, hub.monitors());
        format!("{mark} {} {}", served.id, served.command)
    };
    lines.extend(served.iter().map(row));
    lines
}

/// The line that says how many live sessions are not served for want of
/// room, while any are (ADV-06, RT2).
fn not_served(unserved: usize) -> Option<String> {
    match unserved {
        0 => None,
        1 => Some("1 session is not served".to_owned()),
        count => Some(format!("{count} sessions are not served")),
    }
}

/// The remembered hub monitors pane's lines: each one's name and state,
/// with its key fingerprint under it.
fn remembered(view: &View) -> Vec<String> {
    if view.remembered.is_empty() {
        return vec!["None yet: p pairs a hub monitor".to_owned()];
    }
    let rows = view.remembered.iter().flat_map(|hub| {
        let fingerprint = fingerprint(hub);
        let state = standing(hub, &fingerprint, &view.links.state);
        [
            format!("{} · {state}", hub.name),
            format!("  {fingerprint}"),
        ]
    });
    rows.collect()
}

/// The key fingerprint of the remembered hub monitor `hub`.
pub(crate) fn fingerprint(hub: &HubMonitor) -> String {
    PublicKey::from_bytes(*hub.public_key.as_bytes()).fingerprint()
}

/// How the remembered hub monitor `hub`, whose key has `fingerprint`,
/// stands in `state`: linked, and by how many monitors when by several
/// (V4), waiting for its lost link, or when it last linked.
fn standing(hub: &HubMonitor, fingerprint: &str, state: &State) -> String {
    match state {
        State::Linked(linked, _) if linked.fingerprint == fingerprint => {
            format!("linked{}", linked.count())
        }
        State::Lost(lost) if lost.fingerprint == fingerprint => "waiting".to_owned(),
        _ => last_linked(hub),
    }
}

/// When `hub` last linked, as a day in UTC, or that it never has.
pub(crate) fn last_linked(hub: &HubMonitor) -> String {
    hub.last_linked_at.map_or_else(
        || "never linked".to_owned(),
        |at| format!("last linked {}", moments::date(at)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{Linked, Lost, Open, Served, Shown};
    use crate::counted::Hub;
    use crate::dashboard::Over;
    use climon2_core::pairing::PublicKey as StoredKey;
    use std::net::Ipv4Addr;

    /// 2026-11-28 12:00:00 UTC.
    const NOON: u64 = 20_785 * 86_400 + 12 * 3600;

    fn hub(byte: u8, name: &str, last_linked_at: Option<u64>) -> HubMonitor {
        HubMonitor {
            public_key: StoredKey::new([byte; 32]),
            name: name.to_owned(),
            paired_at: NOON,
            last_linked_at,
        }
    }

    fn print(byte: u8) -> String {
        PublicKey::from_bytes([byte; 32]).fingerprint()
    }

    fn view(state: State, remembered: Vec<HubMonitor>, events: &[&str]) -> View {
        View {
            addresses: vec![(Ipv4Addr::LOCALHOST, 7222).into()],
            invitation: None,
            links: Shown {
                state,
                events: events.iter().map(|event| (*event).to_owned()).collect(),
                failed: None,
            },
            remembered,
            transport: None,
            prompt: None,
            over: Over::Nothing,
            wall: NOON,
            upgrade: None,
            firewall: false,
        }
    }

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

    fn id(last: u8) -> climon2_core::SessionId {
        format!("0d5c0000-0000-4000-8000-0000000000{last:02x}")
            .parse()
            .unwrap()
    }

    fn linked(byte: u8) -> Linked {
        Linked {
            name: "laptop".into(),
            fingerprint: print(byte),
            address: (Ipv4Addr::new(10, 0, 0, 7), 50_123).into(),
            since: NOON,
            release: "0.0.97".into(),
        }
    }

    /// RLY-04 (RT2): unlinked, the three panes are drawn with their
    /// titles, the sessions pane says the relay is not looking at
    /// sessions, the remembered pane says how to pair, and the events pane
    /// shows the newest lines that fit, oldest first.
    #[test]
    fn rly_04_unlinked_the_three_panes_say_what_they_hold() {
        let events = ["12:00:01 one", "12:00:02 two", "12:00:03 three"];
        let view = view(State::Listening, Vec::new(), &events);
        assert_eq!(
            rows(&view, 80, 8),
            [
                "┌ Sessions ────────────────────────────┐┌ Remembered hub monitors ─────────────┐",
                "│Not looking at sessions               ││None yet: p pairs a hub monitor       │",
                "│while no hub monitor is linked        ││                                      │",
                "└──────────────────────────────────────┘└──────────────────────────────────────┘",
                "┌ Events ──────────────────────────────────────────────────────────────────────┐",
                "│12:00:02 two                                                                  │",
                "│12:00:03 three                                                                │",
                "└──────────────────────────────────────────────────────────────────────────────┘",
            ]
        );
        let tall = rows(&view, 40, 12);
        assert_eq!(tall[7], "│12:00:01 one                          │");
        assert_eq!(tall[9], "│12:00:03 three                        │");
    }

    /// RLY-04, AUTH-06 (RT2, U13): linked, every session served is listed
    /// by its ID and its program, marking those open and controlled under a
    /// legend that counts them.
    #[test]
    fn rly_04_linked_the_sessions_served_are_marked_open_or_controlled() {
        let served = |last, command: &str| Served {
            id: id(last),
            command: command.into(),
        };
        let sessions = Sessions {
            served: vec![served(1, "/bin/bash"), served(2, "vim"), served(3, "make")],
            open: vec![
                Open {
                    id: id(1),
                    controls: true,
                },
                Open {
                    id: id(3),
                    controls: false,
                },
            ],
            unserved: 0,
        };
        let lines = super::sessions(&State::Linked(linked(1).into(), sessions));
        assert_eq!(
            lines,
            [
                "3 served · ◇ 1 open · ◆ 1 controlled",
                "◆ 0d5c0000-0000-4000-8000-000000000001 /bin/bash",
                "  0d5c0000-0000-4000-8000-000000000002 vim",
                "◇ 0d5c0000-0000-4000-8000-000000000003 make",
            ]
        );
    }

    /// ADV-06 (LM3, RT2): while the home holds more live sessions than the
    /// relay may advertise, the sessions pane says under its count how many
    /// are not served; with every session served it says nothing of it.
    #[test]
    fn adv_06_the_sessions_pane_says_how_many_sessions_are_not_served() {
        let lines = |unserved| {
            let sessions = Sessions {
                unserved,
                ..Sessions::default()
            };
            super::sessions(&State::Linked(linked(1).into(), sessions))
        };
        let count = "0 served · ◇ 0 open · ◆ 0 controlled";
        assert_eq!(lines(2), [count, "2 sessions are not served"]);
        assert_eq!(lines(1), [count, "1 session is not served"]);
        assert_eq!(lines(0), [count]);
    }

    /// RLY-04, STO-07 (RT2): each remembered hub monitor is shown by the
    /// name it suggested and its fingerprint, as linked, waiting for its
    /// lost link, or by the day it last linked.
    #[test]
    fn rly_04_each_remembered_hub_monitor_shows_its_name_print_and_state() {
        let remembered = vec![
            hub(1, "laptop", Some(NOON)),
            hub(2, "desk", Some(NOON - 86_400)),
            hub(3, "tablet", None),
        ];
        let linked_view = view(
            State::Linked(linked(1).into(), Sessions::default()),
            remembered,
            &[],
        );
        assert_eq!(
            remembered_lines(&linked_view),
            [
                "laptop · linked".to_owned(),
                format!("  {}", print(1)),
                "desk · last linked 2026-11-27".to_owned(),
                format!("  {}", print(2)),
                "tablet · never linked".to_owned(),
                format!("  {}", print(3)),
            ]
        );
        let lost = Lost {
            name: "desk".into(),
            fingerprint: print(2),
            since: NOON,
        };
        let lost_view = View {
            links: Shown {
                state: State::Lost(lost),
                ..linked_view.links.clone()
            },
            ..linked_view
        };
        let lines = remembered_lines(&lost_view);
        assert_eq!(lines[0], "laptop · last linked 2026-11-28");
        assert_eq!(lines[2], "desk · waiting");
    }

    fn remembered_lines(view: &View) -> Vec<String> {
        super::remembered(view)
    }

    /// A lost link of a hub monitor no longer remembered marks nobody
    /// waiting, and another's link marks nobody linked.
    #[test]
    fn only_the_hub_monitor_whose_key_matches_is_linked_or_waiting() {
        let remembered = vec![hub(1, "laptop", None)];
        let other = view(
            State::Linked(linked(2).into(), Sessions::default()),
            remembered,
            &[],
        );
        assert_eq!(remembered_lines(&other)[0], "laptop · never linked");
    }

    /// RT15 (#1049): a title or line wider than its pane ends in `…`,
    /// within the pane's borders.
    #[test]
    fn a_pane_too_small_for_its_lines_shows_what_fits() {
        let view = view(
            State::Listening,
            vec![hub(1, "laptop", None)],
            &["12:00:01 one"],
        );
        assert_eq!(
            rows(&view, 20, 5),
            [
                "┌ Sessio…┐┌ Rememb…┐",
                "│Not loo…││laptop …│",
                "└────────┘└────────┘",
                "┌ Events ──────────┐",
                "└──────────────────┘",
            ]
        );
    }

    /// HOME-07 (V3, V4): with several monitors linked the count line still
    /// counts sessions, a session's mark is followed by how many monitors
    /// have it open when more than one does, and the remembered pane says
    /// how many monitors are linked after the hub's one entry.
    #[test]
    fn home_07_several_linked_monitors_are_counted_in_the_panes() {
        let served = |last, command: &str| Served {
            id: id(last),
            command: command.into(),
        };
        let open = |last, controls| Open {
            id: id(last),
            controls,
        };
        let sessions = Sessions {
            served: vec![
                served(1, "/bin/bash"),
                served(2, "vim"),
                served(3, "make"),
                served(4, "htop"),
            ],
            open: vec![
                open(1, false),
                open(1, true),
                open(3, false),
                open(3, false),
                open(4, false),
            ],
            unserved: 0,
        };
        let two = Hub::of(&[linked(1), linked(1)]);
        let state = State::Linked(two, sessions);
        assert_eq!(
            super::sessions(&state),
            [
                "4 served · ◇ 2 open · ◆ 1 controlled",
                "◆2 0d5c0000-0000-4000-8000-000000000001 /bin/bash",
                "   0d5c0000-0000-4000-8000-000000000002 vim",
                "◇2 0d5c0000-0000-4000-8000-000000000003 make",
                "◇  0d5c0000-0000-4000-8000-000000000004 htop",
            ]
        );
        let remembered = vec![hub(1, "laptop", Some(NOON)), hub(2, "desk", None)];
        let lines = remembered_lines(&view(state, remembered.clone(), &[]));
        assert_eq!(lines[0], "laptop · linked · 2 monitors");
        assert_eq!(lines[2], "desk · never linked");
        let eight = Hub::of(&vec![linked(1); 8]);
        let state = State::Linked(eight, Sessions::default());
        let lines = remembered_lines(&view(state, remembered, &[]));
        assert_eq!(lines[0], "laptop · linked · 8 monitors");
    }
}
