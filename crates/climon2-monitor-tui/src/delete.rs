//! The Delete confirmation (selector document, "Delete: terminate and
//! remove"; #117): Delete in the sessions drawer opens it on the
//! highlighted row,
//! whose session ID it keeps however rows reorder. Its box, titled
//! `Delete session`, shows the row's label and status as they are now and
//! two buttons, Cancel first with the focus, then Terminate and remove, or
//! Remove once the session is final or gone. Tab, Left and Right move the
//! focus, Enter activates it and Escape cancels (owner decision on #117);
//! nothing else it receives, pastes and mouse reports included, does
//! anything, so no input reaches a session.
use crate::{
    dialog,
    router::{Key, Routed},
    theme::Theme,
};
use climon2_monitor::SessionAt;
use climon2_monitor::{Offer, View, truncate};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

/// What closing the confirmation decided.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Decision {
    /// Nothing is sent and nothing changes.
    Cancel,
    /// The offer, as it stands now, is confirmed for this session.
    Confirm(SessionAt),
}

/// The open confirmation: its session and which button has the focus.
pub(crate) struct Confirmation {
    target: SessionAt,
    /// The confirming button has the focus; Cancel has it at first.
    confirming: bool,
}

/// What a key does in the confirmation.
#[derive(Clone, Copy)]
enum Press {
    Cancel,
    Activate,
    /// Moves the focus: from whether the confirming button had it, to
    /// whether it has it.
    Focus(fn(bool) -> bool),
}

/// Right and Left, by their final byte.
const CURSOR_KEYS: [(u8, Press); 2] = [
    (b'C', Press::Focus(|_| true)),
    (b'D', Press::Focus(|_| false)),
];

/// Tab and Enter.
const KEYS: [(&[u8], Press); 2] = [
    (b"\t", Press::Focus(|confirming| !confirming)),
    (b"\r", Press::Activate),
];

/// Forward Delete, as the Delete confirmation's key: where keyboards send
/// it only with Fn held, the keys most of them send it with (owner decision
/// on #117).
pub(crate) const DELETE_KEY: &str =
    delete_key(climon2_platform::presentation::forward_delete_needs_fn());

/// How the Delete key is named, given whether Forward Delete needs Fn.
const fn delete_key(needs_fn: bool) -> &'static str {
    if needs_fn { "Del (fn+⌫)" } else { "Del" }
}

impl Confirmation {
    pub(crate) fn new(target: SessionAt) -> Self {
        Self {
            target,
            confirming: false,
        }
    }

    pub(crate) fn target(&self) -> &SessionAt {
        &self.target
    }

    /// Acts on input while open: a decision closes it.
    pub(crate) fn input(&mut self, input: &Routed) -> Option<Decision> {
        let Routed::Key(key) = input else {
            return None;
        };
        match press(key)? {
            Press::Cancel => Some(Decision::Cancel),
            Press::Activate => Some(self.activate()),
            Press::Focus(moved) => {
                self.confirming = moved(self.confirming);
                None
            }
        }
    }

    fn activate(&self) -> Decision {
        let confirm = Decision::Confirm(self.target.clone());
        [Decision::Cancel, confirm][usize::from(self.confirming)].clone()
    }

    /// Draws the confirmation for `row` with `offer` as every dialog is
    /// drawn, centred on the host, whose rows below the band are `under`,
    /// over whatever `buffer` holds, its status label in its state's style
    /// as `theme` draws it (#848). Returns where it drew it, which a toast
    /// keeps clear of (#859).
    pub(crate) fn render(
        &self,
        (row, offer): (&View, Offer),
        under: Rect,
        (theme, look): (Theme, dialog::Look),
        buffer: &mut Buffer,
    ) -> Rect {
        let room = look.room(under);
        let status = theme.label(row.state, &row.status);
        let status = Span::styled(truncate(&status.content, room).into_owned(), status.style);
        let lines = vec![
            named(theme, row, room),
            Line::from(status),
            Line::default(),
            self.buttons(offer),
        ];
        look.confirm(("Delete session", lines), under, buffer)
    }

    /// Cancel, then the offer, the focused one reversed.
    fn buttons(&self, offer: Offer) -> Line<'static> {
        let confirm = match offer {
            Offer::TerminateAndRemove => "[ Terminate and remove ]",
            Offer::Remove => "[ Remove ]",
        };
        let styles = [Style::new(), Style::new().reversed()];
        let focused = |focused: bool| styles[usize::from(focused)];
        Line::from(vec![
            Span::styled("[ Cancel ]", focused(!self.confirming)),
            Span::raw("  "),
            Span::styled(confirm, focused(self.confirming)),
        ])
    }
}

/// `row`'s label in `room` cells, cut with `…`: after its machine's chip
/// and a space while it is remote (#1474). The label is plain text, so
/// nothing in it looks like a chip.
fn named(theme: Theme, row: &View, room: usize) -> Line<'static> {
    let remote = row.machine.as_deref();
    let remote = remote.filter(|machine| *machine != climon2_monitor::LOCAL);
    let chip = remote.and_then(|machine| crate::theme::chip(machine, room));
    let taken = chip.as_ref().map_or(0, |chip| chip.width() + 1).min(room);
    let label = Span::raw(truncate(&row.label, room - taken).into_owned());
    match chip {
        Some(chip) => Line::from(vec![
            Span::styled(chip, theme.machine(false)),
            Span::raw(" "),
            label,
        ]),
        None => Line::from(label),
    }
}

/// What `key` does in the confirmation, if anything.
fn press(key: &Key) -> Option<Press> {
    match key {
        Key::Escape => Some(Press::Cancel),
        Key::Cursor(last) => found(&CURSOR_KEYS, last),
        Key::Bytes(bytes) => found(&KEYS, &bytes.as_slice()),
        Key::Keypad(_) => None,
    }
}

fn found<T: PartialEq>(keys: &[(T, Press)], key: &T) -> Option<Press> {
    keys.iter()
        .find(|(bytes, _)| bytes == key)
        .map(|(_, press)| *press)
}

/// The open confirmation as a frame shows it: its row and offer now.
pub(crate) struct Asking<'a> {
    pub(crate) confirmation: &'a Confirmation,
    pub(crate) row: &'a View,
    pub(crate) offer: Offer,
}

impl Asking<'_> {
    pub(crate) fn render(
        &self,
        under: Rect,
        drawing: (Theme, dialog::Look),
        buffer: &mut Buffer,
    ) -> Rect {
        let asked = (self.row, self.offer);
        self.confirmation.render(asked, under, drawing, buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{dialog::tests::LINED, mouse::Mouse, router::Pasted};
    use climon2_monitor::SessionState;
    use ratatui::style::Modifier;
    use std::time::SystemTime;
    use unicode_width::UnicodeWidthStr;

    fn id() -> SessionAt {
        SessionAt::local("00000000-0000-4000-8000-0000000000d1".parse().unwrap())
    }

    fn key(bytes: &[u8]) -> Routed {
        Routed::Key(Key::Bytes(bytes.to_vec()))
    }

    fn row((status, state): (&str, SessionState), label: &str) -> View {
        View {
            id: id(),
            status: status.to_owned(),
            state,
            machine: None,
            label: label.to_owned(),
            since: SystemTime::UNIX_EPOCH,
            annotations: Default::default(),
        }
    }

    /// Each row of `buffer`, wide characters once, and the text of its
    /// reversed cells.
    fn drawn(buffer: &Buffer) -> (Vec<String>, String) {
        let area = buffer.area;
        let mut reversed = String::new();
        let lines = (area.y..area.bottom())
            .map(|y| {
                let mut line = String::new();
                let mut skip = 0;
                for x in area.x..area.right() {
                    let cell = &buffer[(x, y)];
                    if cell.modifier.contains(Modifier::REVERSED) {
                        reversed.push_str(cell.symbol());
                    }
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    skip = cell.symbol().width().saturating_sub(1);
                    line.push_str(cell.symbol());
                }
                line
            })
            .collect();
        (lines, reversed)
    }

    fn rendered(
        confirmation: &Confirmation,
        row: &View,
        offer: Offer,
        area: Rect,
    ) -> (Vec<String>, String) {
        let mut buffer = Buffer::empty(area);
        confirmation.render((row, offer), area, (Theme::new(None), LINED), &mut buffer);
        drawn(&buffer)
    }

    /// Owner decision on #117: where Forward Delete needs Fn, as on macOS,
    /// the key is named with the keys that send it; elsewhere "Del" alone.
    /// Which platform needs Fn is `climon2-platform`'s fact.
    #[test]
    fn the_delete_key_is_named_with_fn_only_where_forward_delete_needs_it() {
        assert_eq!(delete_key(true), "Del (fn+⌫)");
        assert_eq!(delete_key(false), "Del");
    }

    /// DEL-01 (pure supplement, owner decision on #117): Cancel has the
    /// focus first, so Enter cancels; Tab moves it either way, Right to the
    /// offer and Left back, each staying put at its end; Enter then
    /// confirms this session and Escape cancels wherever the focus is.
    /// Other keys, pastes, mouse reports and the global actions the monitor
    /// hands no dialog decide nothing and move nothing.
    #[test]
    fn cancel_has_the_focus_until_tab_or_the_arrows_move_it() {
        let enter = key(b"\r");
        let tab = key(b"\t");
        let right = Routed::Key(Key::Cursor(b'C'));
        let left = Routed::Key(Key::Cursor(b'D'));
        let mut confirmation = Confirmation::new(id());
        assert_eq!(confirmation.target(), &id());
        assert_eq!(confirmation.input(&enter), Some(Decision::Cancel));
        let inert = [
            key(b"y"),
            key(b" "),
            key(b"\x1b[3~"),
            Routed::Key(Key::Cursor(b'A')),
            Routed::Key(Key::Keypad(b'M')),
            Routed::Paste(Pasted {
                begin: crate::router::Begin::Started,
                bytes: b"\r".to_vec(),
                ends: true,
            }),
            Routed::Mouse(Mouse {
                code: 0,
                column: 1,
                row: 1,
                released: false,
            }),
            Routed::Unknown(0x1d, Key::Bytes(b"\r".to_vec()), None),
            Routed::Rest(Key::Bytes(b"\r".to_vec())),
            Routed::Focus(true),
        ];
        let focus = |confirmation: &mut Confirmation, moves: &[&Routed]| {
            for routed in moves {
                assert_eq!(confirmation.input(routed), None);
            }
            confirmation.confirming
        };
        assert!(!focus(&mut confirmation, &inert.iter().collect::<Vec<_>>()));
        assert!(focus(&mut confirmation, &[&tab]));
        assert!(!focus(&mut confirmation, &[&tab]));
        assert!(focus(&mut confirmation, &[&right, &right]));
        assert!(focus(&mut confirmation, &inert.iter().collect::<Vec<_>>()));
        assert_eq!(confirmation.input(&enter), Some(Decision::Confirm(id())));
        assert!(!focus(&mut confirmation, &[&left, &left]));
        assert!(focus(&mut confirmation, &[&right]));
        assert_eq!(
            confirmation.input(&Routed::Key(Key::Escape)),
            Some(Decision::Cancel)
        );
    }

    /// DEL-01 (pure supplement, #117): the box is titled `Delete session`
    /// and centred, showing the row's label and status, then Cancel,
    /// focused first, and the offer: Terminate and remove, or Remove; the
    /// focus is reversed. A label too long for the host ends in `…`.
    /// STA-09 (pure supplement, #848, #1473): the status is drawn in its
    /// state's style with a space on each side.
    #[test]
    fn the_confirmation_shows_the_label_status_and_offer_with_cancel_focused() {
        let mut confirmation = Confirmation::new(id());
        let area = Rect::new(0, 0, 40, 8);
        let (lines, reversed) = rendered(
            &confirmation,
            &row(("Running", SessionState::Running), "Build"),
            Offer::TerminateAndRemove,
            area,
        );
        assert_eq!(
            lines,
            [
                "",
                "╭─ Delete session ─────────────────────╮",
                "│ Build                                │",
                "│  Running                             │",
                "│                                      │",
                "│ [ Cancel ]  [ Terminate and remove ] │",
                "╰──────────────────────────────────────╯",
                "",
            ]
            .map(|line| format!("{line:<40}"))
        );
        assert_eq!(reversed, "[ Cancel ]");
        let mut buffer = Buffer::empty(area);
        let running = row(("Running", SessionState::Running), "Build");
        let asked = (&running, Offer::TerminateAndRemove);
        confirmation.render(asked, area, (Theme::new(None), LINED), &mut buffer);
        let green = |x| buffer[(x, 3)].fg == ratatui::style::Color::Green;
        assert_eq!(
            (1..12).filter(|x| green(*x)).collect::<Vec<_>>(),
            (2..11).collect::<Vec<_>>()
        );
        confirmation.input(&key(b"\t"));
        let row = row(
            ("Succeeded", SessionState::Succeeded),
            "日本語のとても長いラベルです",
        );
        let (lines, reversed) =
            rendered(&confirmation, &row, Offer::Remove, Rect::new(0, 0, 30, 8));
        assert_eq!(reversed, "[ Remove ]");
        assert_eq!(lines[2].trim_end(), "│ 日本語のとても長いラベル… │");
        assert_eq!(lines[5].trim_end(), "│ [ Cancel ]  [ Remove ]    │");
    }

    /// STA-10 and DRW-08 (pure supplement, #1474): the confirmation names
    /// a remote session's machine as a chip, reversed and padded, before
    /// its label, with colour and in monochrome; a local session has none,
    /// and no label is reversed, whatever it holds. A chip too wide for
    /// the box is cut, then the label.
    #[test]
    fn sta_10_the_confirmation_names_a_remote_machine_as_a_chip() {
        let confirmation = Confirmation::new(id());
        let area = Rect::new(0, 0, 40, 8);
        let on = |machine: Option<&str>, label: &str, no_color: Option<&str>, area: Rect| {
            let mut row = row(("Running", SessionState::Running), label);
            row.machine = machine.map(str::to_owned);
            let theme = Theme::new(no_color.map(std::ffi::OsStr::new));
            let mut buffer = Buffer::empty(area);
            let asked = (&row, Offer::Remove);
            confirmation.render(asked, area, (theme, LINED), &mut buffer);
            let (lines, reversed) = drawn(&buffer);
            (lines[2].trim().to_owned(), reversed)
        };
        for no_color in [None, Some("1")] {
            assert_eq!(
                on(Some("laptop"), "web", no_color, area),
                (
                    "│  laptop  web           │".to_owned(),
                    " laptop [ Cancel ]".to_owned()
                )
            );
            for hostile in [
                "laptop: web",
                " laptop  web",
                " 東京  e\u{301}",
                "[ Cancel ]",
            ] {
                for machine in [None, Some(climon2_monitor::LOCAL)] {
                    let (line, reversed) = on(machine, hostile, no_color, area);
                    assert_eq!(reversed, "[ Cancel ]", "{hostile:?}");
                    assert!(line.starts_with(&format!("│ {hostile}")), "{line}");
                }
                let (_, reversed) = on(Some("yak"), hostile, no_color, area);
                assert_eq!(reversed, " yak [ Cancel ]", "{hostile:?}");
            }
        }
        let narrow = Rect::new(0, 0, 28, 8);
        let (line, reversed) = on(
            Some("a-machine-with-a-long-name"),
            "web • top",
            None,
            narrow,
        );
        assert_eq!(line, "│  a-machine-wit…  web • … │");
        assert_eq!(reversed, " a-machine-wit… [ Cancel ]");
        // A local session's label has the whole line.
        let whole = "a label of 24 cells here";
        let (line, _) = on(None, whole, None, narrow);
        assert_eq!(line, format!("│ {whole} │"));
    }
}
