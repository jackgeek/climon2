//! The links slot of the status drawer and the status bar (chrome.md, "The
//! links slot"): which machine the selected session comes from. Pure.
use super::*;
use climon2_monitor::{LOCAL, Machine, RelayView};

/// What the slot ends with while the store notice holds.
const NOT_FOLLOWED: &str = " changes not followed";

/// The links slot, while the home remembers a relay.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::screen) struct LinksSlot {
    /// This machine's mark, then each relay's, in the links dialog's order.
    marks: Vec<Mark>,
    /// What follows the marks, each part after a space: the name of the
    /// machine the selected session comes from, and the store notice.
    after: String,
}

/// One machine's mark.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    /// The selected session comes from it.
    source: bool,
    /// Its link is down.
    down: bool,
}

impl LinksSlot {
    /// The slot of a monitor that remembers `relays` and shows the session
    /// `selected`, its store notice holding if `notice`; none without a
    /// relay.
    pub(in crate::screen) fn new(
        relays: &[RelayView],
        selected: Option<&SessionAt>,
        notice: bool,
    ) -> Option<Self> {
        if relays.is_empty() {
            return None;
        }
        let selected = selected.map(|session| session.machine);
        let this = (Machine::Local, LOCAL, false);
        let listed = relays.iter().map(|relay| {
            (
                Machine::Relay(relay.relay),
                relay.name.as_str(),
                down(relay),
            )
        });
        let (mut marks, mut after) = (Vec::new(), String::new());
        for (machine, name, down) in std::iter::once(this).chain(listed) {
            let source = selected == Some(machine);
            marks.push(Mark { source, down });
            if source {
                after = format!(" {name}");
            }
        }
        if notice {
            after.push_str(NOT_FOLLOWED);
        }
        Some(Self { marks, after })
    }

    /// The marks, then what follows them.
    pub(super) fn text(&self) -> String {
        let marks = self
            .marks
            .iter()
            .map(|mark| ['○', '●'][usize::from(mark.source)]);
        marks.chain(self.after.chars()).collect()
    }

    /// The style of each mark, one cell each: the Link lost status's
    /// colour alone for a relay whose link is down, and none of its own for
    /// any other mark, nor without a colour to draw it in.
    pub(super) fn styles(&self, theme: Theme) -> Vec<Style> {
        let colour = theme.status(SessionState::LinkLost).fg;
        let lost = colour
            .filter(|colour| *colour != Color::Reset)
            .map_or(Style::new(), |colour| Style::new().fg(colour));
        let marks = self.marks.iter();
        marks
            .map(|mark| [Style::new(), lost][usize::from(mark.down)])
            .collect()
    }
}

/// Whether `relay`'s link is down. One its user disconnected is not, though
/// the library says why it is not linked (chrome.md, "The links slot").
fn down(relay: &RelayView) -> bool {
    relay.down.is_some() && relay.value != Some(SessionState::LinkDisconnected)
}

#[cfg(test)]
pub(in crate::screen) mod tests {
    use super::*;
    use crate::screen::tests::id;
    use climon2_core::config::tui::{StatusItem, StatusItemKind, Width};
    use climon2_monitor::{Offers, PublicKey};

    /// The relay with key `byte`, named `name`, as the library lists it
    /// while its link is in `value`, or linked without one: a relay that is
    /// not linked or being dialled says why, one its user disconnected too.
    pub(in crate::screen) fn relay(byte: u8, name: &str, value: Option<SessionState>) -> RelayView {
        let quiet = [None, Some(SessionState::Dialling)].contains(&value);
        RelayView {
            relay: PublicKey::from_bytes([byte; 32]),
            name: name.to_owned(),
            state: "",
            value,
            release: None,
            address: String::new(),
            last_linked: String::new(),
            fingerprint: String::new(),
            paired: String::new(),
            down: (!quiet).then(|| "why; what next".to_owned()),
            offers: Offers::default(),
        }
    }

    /// A session of the relay with key `byte`.
    pub(in crate::screen) fn on(byte: u8) -> SessionAt {
        SessionAt::remote(PublicKey::from_bytes([byte; 32]), id().id)
    }

    /// Three linked relays: yak, laptop and pi.
    fn linked() -> [RelayView; 3] {
        [(1, "yak"), (2, "laptop"), (3, "pi")].map(|(byte, name)| relay(byte, name, None))
    }

    fn text(relays: &[RelayView], selected: Option<&SessionAt>, notice: bool) -> Option<String> {
        LinksSlot::new(relays, selected, notice).map(|slot| slot.text())
    }

    /// LNK-07 (pure supplement; chrome.md, "The links slot"): no slot
    /// without a relay, the store notice holding or not; otherwise this
    /// machine's mark, then each relay's in order, the only filled one that
    /// of the machine the selected session comes from, then its name,
    /// `local` for this machine.
    #[test]
    fn lnk_07_the_slot_fills_the_mark_of_the_selected_sessions_machine_and_names_it() {
        assert_eq!(text(&[], Some(&id()), false), None);
        assert_eq!(text(&[], None, true), None);
        let relays = linked();
        for (selected, wanted) in [
            (id(), "●○○○ local"),
            (on(1), "○●○○ yak"),
            (on(2), "○○●○ laptop"),
            (on(3), "○○○● pi"),
        ] {
            assert_eq!(
                text(&relays, Some(&selected), false).as_deref(),
                Some(wanted)
            );
        }
    }

    /// LNK-07 (pure supplement): with no session selected every mark is
    /// `○` and no name follows.
    #[test]
    fn lnk_07_with_no_session_selected_no_mark_is_filled_and_no_name_follows() {
        assert_eq!(text(&linked(), None, false).as_deref(), Some("○○○○"));
    }

    /// LNK-07 (pure supplement): while the store notice holds, `changes
    /// not followed` follows the name, or the marks with no session
    /// selected.
    #[test]
    fn lnk_07_the_store_notice_follows_the_name() {
        let relays = linked();
        assert_eq!(
            text(&relays, Some(&on(2)), true).as_deref(),
            Some("○○●○ laptop changes not followed")
        );
        assert_eq!(
            text(&relays, None, true).as_deref(),
            Some("○○○○ changes not followed")
        );
    }

    /// LNK-07 (pure supplement): down relays change neither the marks nor
    /// the name: no down relay is named or counted.
    #[test]
    fn lnk_07_a_down_relay_is_not_named() {
        let lost = Some(SessionState::LinkLost);
        let relays = [relay(1, "yak", lost), relay(2, "laptop", lost)];
        assert_eq!(
            text(&relays, Some(&id()), false).as_deref(),
            Some("●○○ local")
        );
        assert_eq!(
            text(&relays, Some(&on(2)), false).as_deref(),
            Some("○○● laptop")
        );
    }

    /// What shows `slot` on a running session, with key hints off.
    fn status(slot: Option<LinksSlot>) -> Status<'static> {
        Status {
            label: "vim".to_owned(),
            status: Some(("Running", SessionState::Running)),
            control: "Controlling",
            mode: "Direct",
            links: slot,
            ..Status::default()
        }
    }

    /// The status drawer's inside row, `width` wide between its borders,
    /// and the status bar as wide, without its label.
    fn rows(status: &Status<'_>, width: u16) -> [String; 2] {
        let theme = Theme::new(None);
        let read = |buffer: &Buffer, y: u16, from: u16| -> String {
            (from..from + width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        };
        let area = Rect::new(0, 0, width + 4, 3);
        let mut drawer = Buffer::empty(area);
        status.drawer(&mut drawer, area, theme);
        // The bar's label and its gap take the cells before the status.
        let area = Rect::new(0, 0, width + 6, 1);
        let mut bar = Buffer::empty(area);
        status.bar(&mut bar, area, (theme, None));
        [read(&drawer, 1, 2), read(&bar, 0, 6)]
    }

    /// LNK-07 and CHR-13 (pure supplement; chrome.md, "Too narrow"), with
    /// the store notice and without it, in the status drawer and in the
    /// status bar: the slot shows whole against the right edge while it
    /// fits; one cell short, what follows the marks goes, name and notice
    /// together; and where the marks alone do not fit, they go too.
    #[test]
    fn lnk_07_too_narrow_a_row_drops_the_name_then_the_marks() {
        let before = format!(
            "{:<18}   {:<15}   {:<8}",
            " Running ", "Controlling", "Direct"
        );
        let cells = |text: &str| u16::try_from(text.chars().count()).unwrap();
        for (notice, whole) in [
            (false, "○○●○ laptop"),
            (true, "○○●○ laptop changes not followed"),
        ] {
            let status = status(LinksSlot::new(&linked(), Some(&on(2)), notice));
            let fits = cells(&before) + 3 + cells(whole);
            let both = |row: String| [row.clone(), row];
            assert_eq!(rows(&status, fits), both(format!("{before}   {whole}")));
            let short = usize::from(fits - 1 - cells(&before));
            let marks = format!("{before}{:>short$}", "○○●○");
            assert_eq!(rows(&status, fits - 1), both(marks));
            let least = cells(&before) + 3 + 4;
            assert_eq!(rows(&status, least), both(format!("{before}   ○○●○")));
            assert_eq!(rows(&status, least - 1), both(format!("{before}      ")));
        }
    }

    /// LNK-07 (pure supplement; chrome.md, "Too narrow"): the bar's hint,
    /// the last in its list, goes before the name does, and never comes
    /// back in the cells the name leaves.
    #[test]
    fn lnk_07_the_hint_goes_before_the_name() {
        let status = Status {
            hint: Some("^P"),
            ..status(LinksSlot::new(&linked(), Some(&on(2)), true))
        };
        let shown = |width: u16| {
            let area = Rect::new(0, 0, width, 1);
            let mut buffer = Buffer::empty(area);
            status.bar(&mut buffer, area, (Theme::new(None), None));
            let row: String = (0..width).map(|x| buffer[(x, 0)].symbol()).collect();
            row[row.find("Direct").unwrap() + 6..].trim().to_owned()
        };
        let whole = "○○●○ laptop changes not followed";
        let fits = 6 + 18 + 3 + 15 + 3 + 8 + 3 + 32;
        assert_eq!(shown(fits + 5), format!("{whole}   ^P"));
        assert_eq!(shown(fits + 4), whole);
        assert_eq!(shown(fits), whole);
        assert_eq!(shown(fits - 1), "○○●○");
    }

    /// The links item first in `tui.status_bar.items`, `width` wide if
    /// set, then the key mode, on a bar `row` cells wide.
    fn set(width: Option<Width>, row: u16) -> (String, Vec<Color>) {
        let items = [
            (StatusItemKind::Links, width),
            (StatusItemKind::KeyMode, None),
        ]
        .map(|(item, width)| StatusItem { item, width });
        let relays = [1, 2, 3].map(|byte| relay(byte, "laptop", Some(SessionState::LinkLost)));
        let status = Status {
            items: Some(&items),
            ..status(LinksSlot::new(&relays, Some(&on(2)), false))
        };
        let area = Rect::new(0, 0, row, 1);
        let mut buffer = Buffer::empty(area);
        status.bar(&mut buffer, area, (Theme::new(None), Some(Color::Blue)));
        let cells = || (0..row).map(|x| &buffer[(x, 0)]);
        (
            cells().map(|cell| cell.symbol()).collect(),
            cells().map(|cell| cell.fg).collect(),
        )
    }

    /// LNK-07, CHR-14 and CHR-15 (pure supplement; chrome.md, "Widths" and
    /// "Too narrow"): with the setting, items after the slot go first, then
    /// its name, and the marks alone are cut with `…`; a slot with a set
    /// width keeps that width, cut with `…`. A cut is in no mark's colour.
    #[test]
    fn lnk_07_a_listed_slot_gives_up_its_name_unless_its_width_is_set() {
        let text = |width, row| set(width, row).0;
        assert_eq!(text(None, 20), "○○●○ laptop   Direct");
        assert_eq!(text(None, 19), "○○●○ laptop        ");
        assert_eq!(text(None, 10), "○○●○      ");
        assert_eq!(text(None, 3), "○○…");
        let cut = Some(Width::Cells(7));
        assert_eq!(text(cut, 16), "○○●○ l…   Direct");
        assert_eq!(text(cut, 15), "○○●○ l…        ");
        let red = [Color::Reset, Color::Red, Color::Red, Color::Red];
        assert_eq!(set(None, 20).1[..5], [&red[..], &[Color::Reset]].concat());
        assert_eq!(set(None, 3).1, [Color::Reset, Color::Red, Color::Reset]);
    }

    /// The foreground and modifiers of the marks of the slot of `relays`,
    /// the session `selected`, and of any cell after them, in the status
    /// drawer, the tinted bar and the reversed bar.
    fn looks(
        relays: &[RelayView],
        selected: Option<&SessionAt>,
        theme: Theme,
    ) -> [Vec<(Color, Modifier)>; 3] {
        let status = status(LinksSlot::new(relays, selected, false));
        let count = u16::try_from(relays.len() + 2).unwrap();
        let area = Rect::new(0, 0, 100, 3);
        let row = Rect { height: 1, ..area };
        let [mut drawer, mut tinted, mut reversed] = [(); 3].map(|()| Buffer::empty(area));
        let drawn = [
            status.drawer(&mut drawer, area, theme),
            status.bar(&mut tinted, row, (theme, Some(Color::Blue))),
            status.bar(&mut reversed, row, (theme, None)),
        ];
        let look = |buffer: &Buffer, spots: &[(Spot, Rect)]| {
            let (_, at) = spots.iter().find(|(spot, _)| *spot == Spot::Links).unwrap();
            (at.x..at.right().min(at.x + count))
                .map(|x| (buffer[(x, at.y)].fg, buffer[(x, at.y)].modifier))
                .collect()
        };
        [
            look(&drawer, &drawn[0]),
            look(&tinted, &drawn[1]),
            look(&reversed, &drawn[2]),
        ]
    }

    /// LNK-07 (pure supplement): a relay whose link is down has its mark
    /// in the colour of the Link lost status, filled or not, whatever put
    /// it down; a linked relay's, one being dialled and one its user
    /// disconnected do not, nor this machine's, nor the name. On the
    /// reversed bar the mark's cell takes that colour alone, as a status
    /// label's cells take theirs.
    #[test]
    fn lnk_07_a_down_relays_mark_is_in_the_link_lost_colour() {
        use SessionState::{
            Dialling, LinkDisconnected, LinkLost, OnHold, PairAgain, RelayFull, Upgrade,
        };
        let states = [
            None,
            Some(LinkLost),
            Some(OnHold),
            Some(RelayFull),
            Some(Upgrade),
            Some(PairAgain),
            Some(Dialling),
            Some(LinkDisconnected),
        ];
        let relays: Vec<_> = (1..)
            .zip(states)
            .map(|(byte, value)| relay(byte, "yak", value))
            .collect();
        let down = [
            false, false, true, true, true, true, true, false, false, false,
        ];
        let plain = Modifier::empty();
        for selected in [None, Some(on(2)), Some(on(8))] {
            let [drawer, tinted, reversed] = looks(&relays, selected.as_ref(), Theme::new(None));
            let wanted = |rest: Modifier| -> Vec<_> {
                down.map(|down| [(Color::Reset, rest), (Color::Red, plain)][usize::from(down)])
                    .to_vec()
            };
            // The cell after the marks, with a name to follow them.
            let cells = 9 + usize::from(selected.is_some());
            assert_eq!(drawer, wanted(plain)[..cells]);
            assert_eq!(tinted, wanted(plain)[..cells]);
            assert_eq!(reversed, wanted(Modifier::REVERSED)[..cells]);
        }
    }

    /// LNK-07 (pure supplement; chrome.md, "Monochrome"): without colour a
    /// down relay's mark looks like every other, in the drawer and on the
    /// reversed bar.
    #[test]
    fn lnk_07_without_colour_a_down_relays_mark_looks_like_any_other() {
        let relays = [
            relay(1, "yak", Some(SessionState::LinkLost)),
            relay(2, "laptop", None),
        ];
        let theme = Theme::new(Some(std::ffi::OsStr::new("1")));
        let [drawer, _, reversed] = looks(&relays, Some(&on(1)), theme);
        assert_eq!(drawer, [(Color::Reset, Modifier::empty()); 4]);
        assert_eq!(reversed, [(Color::Reset, Modifier::REVERSED); 4]);
    }
}
