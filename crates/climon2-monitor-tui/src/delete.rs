//! The Delete confirmation (selector document, "Delete: terminate and
//! remove"; #117): Delete in the sessions drawer opens it on the
//! highlighted row,
//! whose session ID it keeps however rows reorder. Its box, titled
//! `Delete session`, shows the row's label and status as they are now and
//! two [buttons](crate::buttons), Cancel first with the focus, then in red
//! Terminate and remove, or Remove once the session is final or gone.
//! Tab, Shift+Tab, Left and Right move the focus, Space or Enter presses
//! the focused button, a click presses one too, and Escape cancels;
//! nothing else it receives, pastes included, does anything, so no input
//! reaches a session.
use crate::{
    buttons::{Button, Foot},
    dialog,
    press::{Press, press},
    router::Routed,
    theme::Theme,
};
use climon2_monitor::SessionAt;
use climon2_monitor::{Offer, View, truncate};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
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

/// The open confirmation: its session, and its buttons, Cancel focused at
/// first.
pub(crate) struct Confirmation {
    target: SessionAt,
    foot: Foot,
}

/// The buttons of the confirmation of `offer`.
fn buttons(offer: Offer) -> [Button; 2] {
    let confirm = match offer {
        Offer::TerminateAndRemove => "Terminate and remove",
        Offer::Remove => "Remove",
    };
    [Button::new("Cancel"), Button::danger(confirm)]
}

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
            foot: Foot::new(0, 2),
        }
    }

    pub(crate) fn target(&self) -> &SessionAt {
        &self.target
    }

    /// Acts on input while open: a decision closes it.
    pub(crate) fn input(&mut self, input: &Routed) -> Option<Decision> {
        let pressed = match input {
            Routed::Mouse(mouse) => self.foot.click(*mouse),
            input => match press(input)? {
                Press::Cancel => return Some(Decision::Cancel),
                press => self.foot.press(press),
            },
        };
        pressed.map(|button| self.decided(button))
    }

    /// What pressing `button` decides.
    fn decided(&self, button: usize) -> Decision {
        let confirm = Decision::Confirm(self.target.clone());
        [Decision::Cancel, confirm][usize::from(self.foot.confirms(button))].clone()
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
        let lines = vec![named(theme, row, room), Line::from(status)];
        let asked = (&self.foot, &buttons(offer)[..], theme);
        look.confirm(("Delete session", lines), asked, under, buffer)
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
    use crate::{
        dialog::tests::LINED,
        mouse::Mouse,
        router::{Key, Pasted},
    };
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

    /// DEL-01 and DRW-08 (pure supplement, owner decision on #117; #1486):
    /// Cancel has the focus first, so Enter and Space cancel; Tab and
    /// Shift+Tab move it either way, Right to the offer and Left back, each
    /// staying put at its end; Enter or Space then confirms this session
    /// and Escape cancels wherever the focus is. Other keys, pastes, mouse reports and the global actions the monitor
    /// hands no dialog decide nothing and move nothing.
    #[test]
    fn cancel_has_the_focus_until_tab_or_the_arrows_move_it() {
        let enter = key(b"\r");
        let space = key(b" ");
        let tab = key(b"\t");
        let back = key(b"\x1b[Z");
        let right = Routed::Key(Key::Cursor(b'C'));
        let left = Routed::Key(Key::Cursor(b'D'));
        let mut confirmation = Confirmation::new(id());
        assert_eq!(confirmation.target(), &id());
        for press in [&enter, &space] {
            assert_eq!(confirmation.input(press), Some(Decision::Cancel));
        }
        let inert = [
            key(b"y"),
            key(b"\x1b[3~"),
            Routed::Key(Key::Cursor(b'A')),
            Routed::Key(Key::Keypad(b'M')),
            Routed::Paste(Pasted {
                begin: crate::router::Begin::Started,
                bytes: b" ".to_vec(),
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
            confirmation.foot.button() == Some(1)
        };
        assert!(!focus(&mut confirmation, &inert.iter().collect::<Vec<_>>()));
        assert!(focus(&mut confirmation, &[&tab]));
        assert!(!focus(&mut confirmation, &[&tab]));
        assert!(focus(&mut confirmation, &[&back]));
        assert!(!focus(&mut confirmation, &[&back]));
        assert!(focus(&mut confirmation, &[&right, &right]));
        assert!(focus(&mut confirmation, &inert.iter().collect::<Vec<_>>()));
        for press in [&enter, &space] {
            assert_eq!(confirmation.input(press), Some(Decision::Confirm(id())));
        }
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
                "╭─ Delete session ────────────────────╮ ",
                "│ Build                               │ ",
                "│  Running                            │ ",
                "│                                     │ ",
                "│ [ Cancel ] [ Terminate and remove ] │ ",
                "╰─────────────────────────────────────╯ ",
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
        assert_eq!(lines[5].trim_end(), "│ [ Cancel ] [ Remove ]     │");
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
                    "│  laptop  web          │".to_owned(),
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

    /// DRW-08 (pure supplement, #1486): the button that deletes is red and
    /// Cancel is not; where the host allows, the focused one is bold on the
    /// highlight's fill and nothing is reversed. A click presses a button,
    /// wherever the focus is; one between them, a release and the wheel do
    /// nothing.
    #[test]
    fn drw_08_the_deleting_button_is_red_and_a_click_presses_either() {
        use crate::theme::tests::{BRIGHT, bright};
        use ratatui::style::Color;
        let area = Rect::new(0, 0, 40, 8);
        let mut confirmation = Confirmation::new(id());
        let row = row(("Running", SessionState::Running), "Build");
        let mouse = |code: u16, column: u16, released: bool| {
            Routed::Mouse(Mouse {
                code,
                column: column + 1,
                row: 6,
                released,
            })
        };
        // Cancel is in columns 2 to 11, and the offer in 13 to 36.
        for (offer, last) in [(Offer::TerminateAndRemove, 36), (Offer::Remove, 0)] {
            let mut buffer = Buffer::empty(area);
            let asked = (&row, offer);
            confirmation.render(asked, area, (bright(), LINED), &mut buffer);
            let look = |x: u16| {
                let cell = &buffer[(x, 5)];
                (cell.fg, cell.bg, cell.modifier)
            };
            let (plain, bold) = (Modifier::empty(), Modifier::BOLD);
            if last > 0 {
                assert_eq!(look(2), (Color::Reset, BRIGHT, bold));
                assert_eq!(look(11), (Color::Reset, BRIGHT, bold));
                assert_eq!(look(12), (Color::Reset, Color::Reset, plain));
                assert_eq!(look(13), (Color::Red, Color::Reset, plain));
                assert_eq!(look(last), (Color::Red, Color::Reset, plain));
            } else {
                let red = (0..40).filter(|x| look(*x).0 == Color::Red).count();
                assert_eq!(red, "[ Remove ]".len());
            }
        }
        let mut buffer = Buffer::empty(area);
        let asked = (&row, Offer::TerminateAndRemove);
        confirmation.render(asked, area, (bright(), LINED), &mut buffer);
        for nothing in [
            mouse(0, 12, false),
            mouse(0, 1, false),
            mouse(0, 37, false),
            mouse(0, 20, true),
            mouse(65, 20, false),
        ] {
            assert_eq!(confirmation.input(&nothing), None, "{nothing:?}");
        }
        for (column, decision) in [
            (2, Decision::Cancel),
            (11, Decision::Cancel),
            (13, Decision::Confirm(id())),
            (36, Decision::Confirm(id())),
        ] {
            assert_eq!(confirmation.input(&mouse(0, column, false)), Some(decision));
        }
        confirmation.input(&key(b"\t"));
        assert_eq!(
            confirmation.input(&mouse(0, 2, false)),
            Some(Decision::Cancel)
        );
    }
}
