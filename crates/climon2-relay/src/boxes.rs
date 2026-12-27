//! The boxes that open over the dashboard's panes (RT10, RT12-13). The pair
//! box shows the PIN, the listen address as a hint, the addresses of the
//! relay's transport plugin (#2408), the time left, the
//! attempts left, the latest failed attempt and an upgrade restart it holds
//! back (#509). The forget box lists the
//! remembered hub monitors with their fingerprints, pairing days and last
//! links, then asks whether the user is sure, saying what forgetting does.
//! The stop box asks, defaulting to Cancel, and says that sessions keep
//! running and the link closes, or how many monitors are linked and that
//! every link closes (`counted.rs`).
use crate::{
    authority::State,
    counted,
    dashboard::Over,
    desk::Live,
    fit::fitted,
    moments,
    panes::{fingerprint, last_linked},
    screen::View,
    transport,
};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    text::Line,
    widgets::{Block, Clear, Widget},
};
use unicode_width::UnicodeWidthStr;

/// What forgetting does, as the forget boxes say it.
const FORGETTING: &str = "Forgetting closes its link now. It needs a new PIN to pair again.";

/// Draws the box open in `view` over `area`, the panes, if one is.
pub(crate) fn render(view: &View, area: Rect, buffer: &mut Buffer) {
    let Some((title, lines)) = opened(view) else {
        return;
    };
    let width = lines.iter().map(|line| line.width()).max();
    let width = u16::try_from(width.unwrap_or_default() + 4).unwrap_or(u16::MAX);
    let height = u16::try_from(lines.len() + 2).unwrap_or(u16::MAX);
    let (width, height) = (width.min(area.width), height.min(area.height));
    // Over the middle of the upper panes where it fits, so the events
    // pane stays readable; from the top of the panes where it does not.
    let upper = area.height - area.height / 2;
    let x = area.x + (area.width - width) / 2;
    let y = area.y + upper.saturating_sub(height) / 2;
    let rect = Rect::new(x, y, width, height);
    Clear.render(rect, buffer);
    let block = Block::bordered().title(fitted(&title, rect.width.saturating_sub(2)));
    let inner = block.inner(rect);
    block.render(rect, buffer);
    for (offset, line) in (0..inner.height).zip(&lines) {
        let row = Rect::new(inner.x, inner.y + offset, inner.width, 1);
        Line::raw(fitted(&format!(" {line}"), inner.width).into_owned()).render(row, buffer);
    }
}

/// The title and lines of the box open in `view`, if one is: the transport
/// plugin's prompt (`prompt.rs`), the box the user opened, otherwise the pair
/// box while an invitation is live.
fn opened(view: &View) -> Option<(String, Vec<String>)> {
    let prompt = view.prompt.as_ref();
    let prompt = prompt.map(|open| (open.title.clone(), open.lines.clone()));
    prompt.or_else(|| relays_own(view))
}

/// The box open in `view` that asks or shows something of the relay's own.
fn relays_own(view: &View) -> Option<(String, Vec<String>)> {
    match &view.over {
        Over::Nothing => view
            .invitation
            .as_ref()
            .map(|live| (" Link invitation ".into(), pair(live, view))),
        Over::Forget { chosen } => Some((" Forget a hub monitor ".into(), forget(view, *chosen))),
        Over::Sure { name, forget, .. } => Some((format!(" Forget {name}? "), sure(name, *forget))),
        Over::Stop { stop } => Some((" Stop the relay? ".into(), halt(&view.links.state, *stop))),
    }
}

/// The pair box's lines for the invitation `live` (RT10).
fn pair(live: &Live, view: &View) -> Vec<String> {
    let left = live.attempts_left;
    let attempts = ["attempts", "attempt"][usize::from(left == 1)];
    let mut lines = vec![
        format!("PIN {}", live.pin),
        hint(&crate::start::listed(&view.addresses)),
    ];
    lines.extend(view.transport.iter().flat_map(reached));
    lines.push(format!(
        "Expires in {} · {left} {attempts} left",
        moments::left(live.left.as_secs())
    ));
    let failed = view.links.failed.iter();
    lines.extend(failed.map(|from| format!("Attempt failed from {from} (unauthenticated)")));
    let held = view.upgrade.iter().filter(|upgrade| upgrade.waiting);
    lines.extend(held.map(|upgrade| {
        format!(
            "Restarting into climon2 {} once the invitation ends",
            upgrade.into
        )
    }));
    lines.extend(["".into(), "p Mint a new PIN  Esc Cancel".into()]);
    lines
}

/// Where a hub monitor may dial. An address never says who answers there:
/// the PIN does.
fn hint(address: &str) -> String {
    format!("Address {address} (a hint)")
}

/// The addresses the transport gives a hub, and then the name its user picks
/// there when the plugin has a hub end (#938, items 33 and 43). Nothing but
/// the user reads either.
fn reached(transport: &transport::Shown) -> Vec<String> {
    let mut lines: Vec<_> = transport.addresses.iter().map(|at| hint(at)).collect();
    if transport.hub_end && !lines.is_empty() {
        lines.push(format!("Transport {}", transport.name));
    }
    lines
}

/// The forget box's lines, the hub monitor at `chosen` marked (RT12): each
/// one's name, pairing day and last link, with its fingerprint under it.
fn forget(view: &View, chosen: usize) -> Vec<String> {
    let mut lines: Vec<String> = view
        .remembered
        .iter()
        .enumerate()
        .flat_map(|(at, hub)| {
            let mark = [" ", ">"][usize::from(at == chosen)];
            let paired = moments::date(hub.paired_at);
            [
                format!(
                    "{mark} {} · paired {paired} · {}",
                    hub.name,
                    last_linked(hub)
                ),
                format!("    {}", fingerprint(hub)),
            ]
        })
        .collect();
    if lines.is_empty() {
        lines.push("No hub monitor is remembered".into());
    }
    lines.extend([
        String::new(),
        FORGETTING.into(),
        "↑/↓ Choose  Enter Forget  Esc Cancel".into(),
    ]);
    lines
}

/// The lines that ask whether the user is sure they want to forget the hub
/// monitor `name`, the Forget button chosen when `forget`.
fn sure(name: &str, forget: bool) -> Vec<String> {
    vec![
        format!("Are you sure you want to forget {name}?"),
        FORGETTING.into(),
        String::new(),
        buttons("Forget", forget),
    ]
}

/// The lines that ask whether to stop while a hub monitor is linked in
/// `state` (RT13), the Stop button chosen when `stop`.
fn halt(state: &State, stop: bool) -> Vec<String> {
    let [linked, closing] = match state {
        State::Linked(hub, _) => counted::stopping(hub),
        _ => [
            "No hub monitor is linked now.".into(),
            counted::STOPPING.into(),
        ],
    };
    vec![linked, closing, String::new(), buttons("Stop", stop)]
}

/// Cancel and `action` as buttons, the chosen one in brackets: `action`
/// when `chosen`.
fn buttons(action: &str, chosen: bool) -> String {
    let cancel = ["[ Cancel ]", "  Cancel  "][usize::from(chosen)];
    let act = [format!("  {action}  "), format!("[ {action} ]")];
    format!("{cancel}   {}", act[usize::from(chosen)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authority::{Linked, Sessions, Shown};
    use crate::counted::Hub;
    use climon2_core::pairing::{HubMonitor, PublicKey as StoredKey};
    use climon2_link::PublicKey;
    use std::{net::Ipv4Addr, time::Duration};

    /// 2026-11-28 12:00:00 UTC.
    const NOON: u64 = 20_785 * 86_400 + 12 * 3600;

    fn print(byte: u8) -> String {
        PublicKey::from_bytes([byte; 32]).fingerprint()
    }

    fn view() -> View {
        View {
            addresses: vec![(Ipv4Addr::LOCALHOST, 7222).into()],
            invitation: None,
            links: Shown {
                state: State::Listening,
                events: Vec::new(),
                failed: None,
            },
            remembered: vec![
                HubMonitor {
                    public_key: StoredKey::new([1; 32]),
                    name: "laptop".into(),
                    paired_at: NOON - 86_400,
                    last_linked_at: Some(NOON),
                },
                HubMonitor {
                    public_key: StoredKey::new([2; 32]),
                    name: "desk".into(),
                    paired_at: NOON,
                    last_linked_at: None,
                },
            ],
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

    fn live(attempts_left: u8) -> Option<Live> {
        Some(Live {
            pin: "1234-5678".into(),
            left: Duration::from_millis(299_900),
            attempts_left,
        })
    }

    #[test]
    fn nothing_is_drawn_while_no_box_is_open() {
        assert!(rows(&view(), 20, 4).iter().all(String::is_empty));
    }

    /// RLY-05, PAIR-02 (RT10): the pair box shows the PIN, the listen
    /// address as a hint, the time and attempts left, and how to mint again
    /// or cancel, in a box in the middle of the panes.
    #[test]
    fn rly_05_the_pair_box_shows_the_pin_address_time_and_attempts() {
        let view = View {
            invitation: live(3),
            ..view()
        };
        assert_eq!(
            rows(&view, 41, 7),
            [
                "  ┌ Link invitation ──────────────────┐",
                "  │ PIN 1234-5678                     │",
                "  │ Address 127.0.0.1:7222 (a hint)   │",
                "  │ Expires in 4:59 · 3 attempts left │",
                "  │                                   │",
                "  │ p Mint a new PIN  Esc Cancel      │",
                "  └───────────────────────────────────┘",
            ]
        );
    }

    /// TLK-12 (D33, D43): under the listen address the pair box gives each
    /// address the transport reported, as a hint, and its name only when it
    /// has a hub end. While it has no address there is neither.
    #[test]
    fn tlk_12_the_pair_box_gives_the_transports_address_and_its_name_for_a_hub_end() {
        let shown = |addresses: &[&str], hub_end| {
            let view = View {
                invitation: live(3),
                transport: Some(transport::Shown::of("foo", "up", addresses, hub_end)),
                ..view()
            };
            let rows = rows(&view, 45, 12);
            let text = |row: &String| Some(row.split('│').nth(1)?.trim().to_owned());
            rows.iter().filter_map(text).skip(1).collect::<Vec<_>>()
        };
        let listen = "Address 127.0.0.1:7222 (a hint)";
        let rest = [
            "Expires in 4:59 · 3 attempts left",
            "",
            "p Mint a new PIN  Esc Cancel",
        ];
        let lines = |ours: &[&'static str]| [&[listen], ours, &rest].concat();
        let two = ["relay.example:7222", "abc123"];
        let hints = [
            "Address relay.example:7222 (a hint)",
            "Address abc123 (a hint)",
        ];
        assert_eq!(shown(&two, false), lines(&hints));
        assert_eq!(
            shown(&two, true),
            lines(&[hints[0], hints[1], "Transport foo"])
        );
        assert_eq!(shown(&[], true), lines(&[]));
    }

    /// PAIR-03 (RT10): the latest failed attempt is reported in the box
    /// with its source address, marked unauthenticated, and one attempt is
    /// left in the singular.
    #[test]
    fn pair_03_the_pair_box_reports_a_failed_attempt() {
        let mut view = View {
            invitation: live(1),
            ..view()
        };
        view.links.failed = Some((Ipv4Addr::new(203, 0, 113, 9), 41_000).into());
        let lines = pair(view.invitation.as_ref().unwrap(), &view);
        assert_eq!(lines[2], "Expires in 4:59 · 1 attempt left");
        assert_eq!(
            lines[3],
            "Attempt failed from 203.0.113.9:41000 (unauthenticated)"
        );
    }

    /// REV-08 (#509): an upgrade restart the live invitation holds back is
    /// named in the pair box; one under way is not.
    #[test]
    fn rev_08_the_pair_box_names_a_restart_it_holds_back() {
        let upgrade = |waiting| {
            Some(crate::upgrade::Shown {
                into: "0.0.97".into(),
                waiting,
            })
        };
        let held = View {
            invitation: live(3),
            upgrade: upgrade(true),
            ..view()
        };
        let lines = pair(held.invitation.as_ref().unwrap(), &held);
        assert_eq!(
            lines[3],
            "Restarting into climon2 0.0.97 once the invitation ends"
        );
        let under_way = View {
            upgrade: upgrade(false),
            ..held
        };
        let lines = pair(under_way.invitation.as_ref().unwrap(), &under_way);
        assert_eq!(lines.len(), 5, "{lines:?}");
    }

    /// RLY-05, STO-07 (RT12): the forget box lists each remembered hub
    /// monitor's name, pairing day, last link and fingerprint, marks the one
    /// chosen and says what forgetting does; it offers no rename.
    #[test]
    fn rly_05_the_forget_box_lists_the_remembered_and_says_what_forgetting_does() {
        let view = View {
            over: Over::Forget { chosen: 1 },
            ..view()
        };
        assert_eq!(
            forget(&view, 1),
            [
                "  laptop · paired 2026-11-27 · last linked 2026-11-28".to_owned(),
                format!("    {}", print(1)),
                "> desk · paired 2026-11-28 · never linked".to_owned(),
                format!("    {}", print(2)),
                String::new(),
                FORGETTING.to_owned(),
                "↑/↓ Choose  Enter Forget  Esc Cancel".to_owned(),
            ]
        );
        let rows = rows(&view, 80, 9);
        assert!(rows[0].contains("┌ Forget a hub monitor "), "{rows:?}");
        assert!(rows[3].contains("│ > desk · paired 2026-11-28"), "{rows:?}");
    }

    #[test]
    fn a_forget_box_with_nobody_remembered_says_so() {
        let view = View {
            remembered: Vec::new(),
            ..view()
        };
        assert_eq!(forget(&view, 0)[0], "No hub monitor is remembered");
        assert_eq!(forget(&view, 0).len(), 4);
    }

    /// RLY-05 (RT12): asked whether they are sure, with Cancel chosen
    /// until the user moves to Forget.
    #[test]
    fn rly_05_forgetting_asks_are_you_sure() {
        let view = View {
            over: Over::Sure {
                hub: PublicKey::from_bytes([2; 32]),
                name: "desk".into(),
                forget: false,
            },
            ..view()
        };
        let rows = rows(&view, 69, 6);
        assert_eq!(
            rows,
            [
                "┌ Forget desk? ─────────────────────────────────────────────────────┐",
                "│ Are you sure you want to forget desk?                             │",
                "│ Forgetting closes its link now. It needs a new PIN to pair again. │",
                "│                                                                   │",
                "│ [ Cancel ]     Forget                                             │",
                "└───────────────────────────────────────────────────────────────────┘",
            ]
        );
        assert_eq!(sure("desk", true)[3], "  Cancel     [ Forget ]");
    }

    /// RLY-05 (RT13): stop asks while a hub monitor is linked, naming it,
    /// saying sessions keep running and the link closes, with Cancel chosen.
    #[test]
    fn rly_05_stop_asks_naming_the_linked_hub_monitor() {
        let linked = Linked {
            name: "laptop".into(),
            fingerprint: print(1),
            address: (Ipv4Addr::new(10, 0, 0, 7), 50_123).into(),
            since: NOON,
            release: "0.0.97".into(),
        };
        let state = State::Linked(linked.clone().into(), Sessions::default());
        assert_eq!(
            halt(&state, false),
            [
                "laptop is linked.",
                "Sessions keep running, and the link closes.",
                "",
                "[ Cancel ]     Stop  ",
            ]
        );
        // HOME-07 (V6): with several monitors linked it says how many, and
        // that every link closes.
        let several = Hub::of(&[linked.clone(), linked.clone(), linked]);
        let several = State::Linked(several, Sessions::default());
        assert_eq!(
            halt(&several, true),
            [
                "laptop is linked by 3 monitors.",
                "Sessions keep running, and every link closes.",
                "",
                "  Cancel     [ Stop ]",
            ]
        );
        assert_eq!(
            halt(&State::Listening, false)[1],
            "Sessions keep running, and the link closes."
        );
        assert_eq!(
            halt(&State::Listening, true)[0],
            "No hub monitor is linked now."
        );
        assert_eq!(halt(&State::Listening, true)[3], "  Cancel     [ Stop ]");
        let view = View {
            over: Over::Stop { stop: false },
            ..view()
        };
        assert!(
            rows(&view, 60, 8)[0].contains("┌ Stop the relay? "),
            "from the top"
        );
        let tall = rows(&view, 60, 21);
        assert!(tall[2].contains("┌ Stop the relay? "), "{tall:?}");
        assert!(tall[7].contains("└──"), "over the upper panes: {tall:?}");
        let pairing = View {
            invitation: live(3),
            ..view
        };
        assert!(
            rows(&pairing, 60, 8)[0].contains("┌ Stop the relay? "),
            "before the pair box"
        );
    }

    /// A box larger than its area is cut to it, and keeps to its middle;
    /// its title and lines end in `…` within its corners (RT15, #1049).
    #[test]
    fn a_box_is_cut_to_its_area() {
        let view = View {
            invitation: live(3),
            ..view()
        };
        let rows = rows(&view, 16, 3);
        assert_eq!(rows[0], "┌ Link invitat…┐");
        assert_eq!(rows[1], "│ PIN 1234-5678│");
        assert_eq!(rows[2], "└──────────────┘");
        let rows = super::tests::rows(&view, 16, 5);
        assert_eq!(rows[2], "│ Address 127.…│");
        assert_eq!(rows[4], "└──────────────┘");
    }

    /// RT15 (#1049): a box is as wide as its widest line in display cells,
    /// so a name of wide characters fits whole; cut, a wide character is
    /// never split. (Each wide character's second cell reads as a space.)
    #[test]
    fn a_box_counts_wide_characters_by_their_cells() {
        let view = View {
            over: Over::Sure {
                hub: PublicKey::from_bytes([2; 32]),
                name: "漢".repeat(40),
                forget: false,
            },
            ..view()
        };
        let whole = rows(&view, 117, 6);
        assert_eq!(
            whole[1],
            format!("│ Are you sure you want to forget {}? │", "漢 ".repeat(40))
        );
        let narrow = rows(&view, 34, 6);
        assert_eq!(narrow[1], "│ Are you sure you want to forge…│");
        assert_eq!(narrow[3], "│                                │");
        let straddling = rows(&view, 12, 6);
        assert_eq!(straddling[0], "┌ Forget …─┐", "漢 would straddle the edge");
        assert_eq!(rows(&view, 13, 6)[0], "┌ Forget 漢 …┐");
    }
}
