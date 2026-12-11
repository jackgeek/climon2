//! The links dialog (#512; the links dialog resolution of #474): prefix+l
//! opens it over a session or over the selector. A table lists every
//! remembered relay, with a detail strip for the highlighted one and a key
//! bar: `p` pairs, `d` disconnects or `r` reconnects (whichever applies),
//! `e` edits, Del forgets, and Escape closes. Pairing asks for the address
//! and the PIN, or only the PIN for a relay that forgot this hub monitor,
//! then lets the user name a new relay. Editing changes the name and the
//! address in one form. Forgetting asks first, Cancel focused. The monitor
//! library makes each change and says what it came to; a form it refused
//! stays open with why, to try again. Nothing it receives reaches a
//! session.
mod draw;
mod field;
mod forms;

use crate::router::{Key, Routed};
use climon2_core::keys::ControlKey;
use climon2_monitor::{Change, LinkNews, Linking, RelayView};
pub(crate) use draw::help;
use field::Field;
use forms::{Editing, Forgetting, Form, Naming, Pairing};

/// The links dialog: open or closed, the highlighted relay, the open form
/// and what the last change it asked for without a form came to.
pub(crate) struct LinksDialog {
    prefix: ControlKey,
    open: bool,
    /// The highlighted relay, by key, however the rows change.
    highlighted: Option<climon2_monitor::PublicKey>,
    form: Option<Form>,
    /// Why the last change asked for from the table was refused, or what
    /// the last pairing again came to.
    said: Option<String>,
    /// While the monitor cannot read its pairing store, what it says of
    /// it (#789).
    notice: Option<String>,
}

/// What a key means in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press<'a> {
    Cancel,
    Enter,
    Tab,
    Up,
    Down,
    Left,
    Right,
    Back,
    Forget,
    /// Typed or pasted text.
    Text(&'a [u8]),
}

/// The keys with a meaning of their own, as the host sends them: a bare
/// Escape, or with Escape as the prefix the prefix twice, cancels.
const KEYS: [(&[u8], Press<'static>); 6] = [
    (b"\x1b", Press::Cancel),
    (b"\r", Press::Enter),
    (b"\t", Press::Tab),
    (b"\x7f", Press::Back),
    (b"\x08", Press::Back),
    (b"\x1b[3~", Press::Forget),
];

/// The cursor keys, by their final byte.
const CURSOR_KEYS: [(u8, Press<'static>); 4] = [
    (b'A', Press::Up),
    (b'B', Press::Down),
    (b'C', Press::Right),
    (b'D', Press::Left),
];

/// What `input` means in the dialog: keys and pasted text, nothing else.
fn press(input: &Routed) -> Option<Press<'_>> {
    match input {
        Routed::Key(key) => pressed(key),
        Routed::Paste(pasted) => Some(Press::Text(&pasted.bytes)),
        _ => None,
    }
}

/// What `key` means in the dialog: any key without a meaning of its own
/// is text, but a keypad key.
fn pressed(key: &Key) -> Option<Press<'_>> {
    match key {
        Key::Escape => Some(Press::Cancel),
        Key::Cursor(last) => found(&CURSOR_KEYS, last),
        Key::Bytes(bytes) => found(&KEYS, &bytes.as_slice()).or(Some(Press::Text(bytes))),
        Key::Keypad(_) => None,
    }
}

fn found<T: PartialEq>(keys: &[(T, Press<'static>)], key: &T) -> Option<Press<'static>> {
    keys.iter()
        .find(|(each, _)| each == key)
        .map(|(_, press)| *press)
}

/// A key bar letter and what it does to the highlighted relay.
type Letter = fn(&mut LinksDialog, Option<&RelayView>) -> Option<Linking>;

/// The key bar's letters (#474, item 4).
const LETTERS: [(&[u8], Letter); 4] = [
    (b"p", LinksDialog::pair),
    (b"e", LinksDialog::edit),
    (b"d", LinksDialog::disconnect),
    (b"r", LinksDialog::reconnect),
];

impl LinksDialog {
    /// A closed dialog, under the configured `prefix`.
    pub(crate) fn new(prefix: ControlKey) -> Self {
        Self {
            prefix,
            open: false,
            highlighted: None,
            form: None,
            said: None,
            notice: None,
        }
    }

    /// The monitor says `notice` of its pairing store while it cannot read
    /// it, or nothing (#789).
    pub(crate) fn notice(&mut self, notice: Option<String>) {
        self.notice = notice;
    }

    /// Prefix+l opens it on its table; while it is open it changes nothing.
    pub(crate) fn open(&mut self) {
        if !self.open {
            self.open = true;
            self.said = None;
        }
    }

    /// A selection closes it, as it closes every overlay.
    pub(crate) fn close(&mut self) {
        self.open = false;
        self.form = None;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Whether a pairing it asked for runs: only exit acts meanwhile.
    pub(crate) fn pairing(&self) -> bool {
        matches!(&self.form, Some(Form::Pair(pairing)) if pairing.pairing)
    }

    /// Input while the dialog is open, with `relays` listed: the open
    /// form takes it, or the table. Returns what to ask the monitor for.
    pub(crate) fn input(&mut self, input: &Routed, relays: &[RelayView]) -> Option<Linking> {
        let press = press(input)?;
        let Some(form) = self.form.take() else {
            return self.table(press, relays);
        };
        let (form, asked) = form.press(press);
        self.form = form;
        asked
    }

    /// What a link action the dialog asked for came to: a pairing names
    /// its new relay, a change closes its form, and a refusal says why.
    pub(crate) fn heard(&mut self, news: &LinkNews) {
        let form = self.form.take();
        self.form = match (form, news) {
            (Some(Form::Pair(_)), LinkNews::Paired(paired)) => self.paired(paired),
            (Some(form), LinkNews::Changed) => form.changed(),
            (Some(form), LinkNews::Unpaired(why) | LinkNews::Refused(why)) => {
                Some(form.refused(why))
            }
            (form, news) => {
                self.said = said(news);
                form
            }
        };
    }

    /// A pairing succeeded: a new relay is named next and highlighted,
    /// and one paired with again says so.
    fn paired(&mut self, paired: &climon2_monitor::Paired) -> Option<Form> {
        self.highlighted = Some(paired.relay);
        if paired.known {
            self.said = Some(paired.to_string());
            return None;
        }
        Some(Form::Naming(Naming::new(paired)))
    }

    /// A key on the table: the highlight moves, a letter acts on the
    /// highlighted relay, Del asks to forget it, and Escape closes.
    fn table(&mut self, press: Press<'_>, relays: &[RelayView]) -> Option<Linking> {
        let highlighted = self.highlighted(relays);
        match press {
            Press::Cancel => self.open = false,
            Press::Text(text) => return self.letter(text, highlighted),
            Press::Forget => self.forget(highlighted),
            press => self.step(relays, press),
        }
        None
    }

    /// Del: asks to forget the highlighted relay.
    fn forget(&mut self, highlighted: Option<&RelayView>) {
        self.form = highlighted.map(|relay| Form::Forget(Forgetting::new(relay)));
    }

    /// A letter typed on the table.
    fn letter(&mut self, text: &[u8], highlighted: Option<&RelayView>) -> Option<Linking> {
        let (_, letter) = LETTERS.iter().find(|(each, _)| *each == text)?;
        letter(self, highlighted)
    }

    /// `p`: pairs again with a relay that forgot this hub monitor, asking
    /// only for the PIN, or else with a new relay.
    fn pair(&mut self, highlighted: Option<&RelayView>) -> Option<Linking> {
        let again = highlighted.filter(|relay| relay.offers.pair_again);
        self.form = Some(Form::Pair(again.map_or_else(Pairing::new, Pairing::again)));
        None
    }

    /// `e`: edits the highlighted relay's name and address.
    fn edit(&mut self, highlighted: Option<&RelayView>) -> Option<Linking> {
        self.form = highlighted.map(|relay| Form::Edit(Editing::new(relay)));
        None
    }

    /// `d`: disconnects the highlighted relay, at once, if that applies.
    fn disconnect(&mut self, highlighted: Option<&RelayView>) -> Option<Linking> {
        let relay = highlighted.filter(|relay| relay.offers.disconnect)?;
        Some(Linking::Relay(relay.relay, Change::Disconnect))
    }

    /// `r`: reconnects the highlighted relay, at once, if that applies.
    fn reconnect(&mut self, highlighted: Option<&RelayView>) -> Option<Linking> {
        let relay = highlighted.filter(|relay| relay.offers.reconnect)?;
        Some(Linking::Relay(relay.relay, Change::Reconnect))
    }

    /// The highlighted relay among `relays`: the first while none is, or
    /// once it has gone.
    fn highlighted<'a>(&self, relays: &'a [RelayView]) -> Option<&'a RelayView> {
        let kept = relays
            .iter()
            .find(|relay| Some(relay.relay) == self.highlighted);
        kept.or(relays.first())
    }

    /// Up and Down move the highlight one row, stopping at the ends; no
    /// other key does.
    fn step(&mut self, relays: &[RelayView], press: Press<'_>) {
        let forth = match press {
            Press::Up => false,
            Press::Down => true,
            _ => return,
        };
        let at = self.highlighted(relays);
        let index = relays
            .iter()
            .position(|relay| Some(relay) == at)
            .unwrap_or_default();
        let index = if forth {
            index + 1
        } else {
            index.saturating_sub(1)
        };
        let moved = relays.get(index).or(at);
        self.highlighted = moved.map(|relay| relay.relay);
    }
}

/// What the table says of `news` heard with no form open.
fn said(news: &LinkNews) -> Option<String> {
    match news {
        LinkNews::Paired(paired) => Some(paired.to_string()),
        LinkNews::Unpaired(why) | LinkNews::Refused(why) => Some(why.clone()),
        LinkNews::Changed => None,
    }
}

/// The links dialog's keys, forms and drawing (#512; #474), as its user
/// meets them: what each key asks the monitor for, what each answer does
/// to the form, and what the dialog shows.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;
    use climon2_monitor::SessionState;

    /// The key introduction's lines for the dialog end with its close key:
    /// Escape, or the prefix twice when Escape is the prefix.
    #[test]
    fn help_names_the_key_that_closes_the_dialog() {
        let closes = |prefix: ControlKey| help(prefix)[2].rsplit("  ").next().unwrap().to_owned();
        assert_eq!(closes(prefix()), "Esc Close");
        let escape = ControlKey::from_byte(0x1b).unwrap();
        assert_eq!(closes(escape), format!("{escape} then {escape} Close"));
    }
    use crate::router::{Begin, Pasted};
    use climon2_monitor::{Offers, Paired, Pin, PublicKey};
    use ratatui::{buffer::Buffer, layout::Rect, style::Modifier};
    use unicode_width::UnicodeWidthStr;

    fn prefix() -> ControlKey {
        ControlKey::from_byte(0x1d).unwrap()
    }

    fn key(bytes: &[u8]) -> Routed {
        Routed::Key(Key::Bytes(bytes.to_vec()))
    }

    fn typed(text: &str) -> Vec<Routed> {
        text.bytes().map(|byte| key(&[byte])).collect()
    }

    const UP: Routed = Routed::Key(Key::Cursor(b'A'));
    const DOWN: Routed = Routed::Key(Key::Cursor(b'B'));
    const RIGHT: Routed = Routed::Key(Key::Cursor(b'C'));
    const LEFT: Routed = Routed::Key(Key::Cursor(b'D'));
    const ESCAPE: Routed = Routed::Key(Key::Escape);

    fn enter() -> Routed {
        key(b"\r")
    }

    fn relay(byte: u8, name: &str, offers: Offers) -> RelayView {
        let relay = PublicKey::from_bytes([byte; 32]);
        RelayView {
            relay,
            name: name.to_owned(),
            state: "Linked",
            value: None,
            release: Some("0.4.2".to_owned()),
            address: format!("10.0.0.{byte}:7222"),
            last_linked: "2026-11-28".to_owned(),
            fingerprint: relay.fingerprint(),
            paired: "2026-11-27".to_owned(),
            down: None,
            offers,
        }
    }

    const DIALLED: Offers = Offers {
        disconnect: true,
        reconnect: false,
        pair_again: false,
    };

    fn relays() -> Vec<RelayView> {
        let mut lost = relay(2, "yak", DIALLED);
        lost.state = "Link lost";
        lost.value = Some(SessionState::LinkLost);
        lost.down = Some("link lost; redialling, next attempt in 3s".to_owned());
        lost.offers.reconnect = true;
        let mut forgot = relay(3, "pi", Offers::default());
        forgot.state = "Pair again";
        forgot.value = Some(SessionState::PairAgain);
        forgot.offers.pair_again = true;
        vec![relay(1, "buildbox", DIALLED), lost, forgot]
    }

    fn opened() -> LinksDialog {
        let mut dialog = LinksDialog::new(prefix());
        dialog.open();
        dialog
    }

    /// Each input in turn, and what each asked for.
    fn inputs(dialog: &mut LinksDialog, input: &[Routed], relays: &[RelayView]) -> Vec<Linking> {
        input
            .iter()
            .filter_map(|input| dialog.input(input, relays))
            .collect()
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
                line.trim_end().to_owned()
            })
            .collect();
        (lines, reversed)
    }

    fn rendered(
        dialog: &LinksDialog,
        relays: &[RelayView],
        cols: u16,
        rows: u16,
    ) -> (Vec<String>, String) {
        let area = Rect::new(0, 0, cols, rows);
        let mut buffer = Buffer::empty(area);
        dialog.render((relays, Theme::new(None)), area, &mut buffer);
        drawn(&buffer)
    }

    /// Whether the cell just after `text`, drawn on a row of the dialog,
    /// is reversed: the cursor of the field that has the focus.
    fn cursor_after(dialog: &LinksDialog, relays: &[RelayView], text: &str) -> bool {
        let area = Rect::new(0, 0, 100, 30);
        let mut buffer = Buffer::empty(area);
        dialog.render((relays, Theme::new(None)), area, &mut buffer);
        let (lines, _) = drawn(&buffer);
        let (row, at) = lines
            .iter()
            .enumerate()
            .find_map(|(row, line)| Some((row, line.find(text)?)))
            .unwrap_or_else(|| panic!("no {text:?} in {lines:#?}"));
        let column = lines[row][..at].width() + text.width();
        let cell = &buffer[(u16::try_from(column).unwrap(), u16::try_from(row).unwrap())];
        cell.modifier.contains(Modifier::REVERSED)
    }

    /// The lines inside the box titled `title`, without its borders or the
    /// spaces that pad them.
    fn boxed(lines: &[String], title: &str) -> Vec<String> {
        let cells: Vec<Vec<char>> = lines.iter().map(|line| line.chars().collect()).collect();
        let top = format!("┌{title}");
        let (row, left) = lines
            .iter()
            .enumerate()
            .find_map(|(row, line)| {
                let at = line.find(&top)?;
                Some((row, line[..at].chars().count()))
            })
            .unwrap_or_else(|| panic!("no box {title:?} in {lines:#?}"));
        let right = (left + 1..cells[row].len())
            .find(|column| cells[row][*column] == '┐')
            .unwrap();
        cells[row + 1..]
            .iter()
            .take_while(|line| line.get(left) != Some(&'└'))
            .map(|line| {
                let inner: String = line[left + 1..right.min(line.len())].iter().collect();
                inner.trim().to_owned()
            })
            .collect()
    }

    /// The lines inside the links dialog, with no form open.
    fn inside(lines: &[String]) -> Vec<String> {
        boxed(lines, " Links ")
    }

    /// The lines inside the open form, titled `title`.
    fn in_form(lines: &[String], title: &str) -> Vec<String> {
        boxed(lines, title)
    }

    /// DLG-01 (#474, items 1 and 4): prefix+l opens the dialog, and only
    /// Escape, or with Escape as the prefix the prefix twice, closes it; a
    /// selection closes it too. Opening it again changes nothing.
    #[test]
    fn dlg_01_escape_closes_the_dialog_and_opening_it_again_changes_nothing() {
        let mut dialog = LinksDialog::new(prefix());
        assert!(!dialog.is_open());
        dialog.open();
        dialog.said = Some("kept".to_owned());
        dialog.open();
        assert_eq!(dialog.said.as_deref(), Some("kept"));
        assert!(inputs(&mut dialog, &[key(b"x"), RIGHT, enter()], &relays()).is_empty());
        assert!(dialog.is_open());
        dialog.input(&ESCAPE, &relays());
        assert!(!dialog.is_open());
        dialog.open();
        assert_eq!(dialog.said, None);
        dialog.input(&key(b"\x1b"), &relays());
        assert!(!dialog.is_open(), "the prefix twice, when it is Escape");
        dialog.open();
        dialog.input(&key(b"p"), &relays());
        dialog.close();
        assert!(!dialog.is_open());
        assert_eq!(dialog.form, None, "a selection closes the form too");
    }

    /// DLG-01 (#474, item 4): Up and Down move the highlight, which stays on
    /// its relay however the rows change; `d` disconnects and `r` reconnects
    /// the highlighted relay only when that applies, at once.
    /// STA-09 and LNK-02 (pure supplement, #848): the STATE column draws
    /// each state but `Linked` in its state's colour and style, and only
    /// its own cells, on the highlighted row too.
    #[test]
    fn sta_09_the_state_column_takes_each_states_style() {
        use ratatui::style::Color;
        let mut dialog = opened();
        let listed = relays();
        let state = |dialog: &LinksDialog, name: &str, label: &str| {
            let area = Rect::new(0, 0, 100, 20);
            let mut buffer = Buffer::empty(area);
            dialog.render((&listed, Theme::new(None)), area, &mut buffer);
            let (lines, _) = drawn(&buffer);
            let y = lines.iter().position(|line| line.contains(name)).unwrap();
            let x = lines[y].find(label).unwrap();
            let x = u16::try_from(lines[y][..x].width()).unwrap();
            let width = u16::try_from(label.width()).unwrap();
            let y = u16::try_from(y).unwrap();
            let cells: Vec<_> = (x - 1..=x + width)
                .map(|x| (buffer[(x, y)].fg, buffer[(x, y)].modifier))
                .collect();
            cells
        };
        let reversed = Modifier::REVERSED;
        let plain = Modifier::empty();
        let gray = (Color::DarkGray, plain);
        let red = (Color::Red, plain);
        let mut wanted = vec![(Color::Reset, plain)];
        wanted.extend([gray; 10]);
        wanted.push((Color::Reset, plain));
        assert_eq!(state(&dialog, "pi", "Pair again"), wanted);
        let mut wanted = vec![(Color::Reset, reversed)];
        wanted.extend([(Color::Reset, reversed); 6]);
        wanted.push((Color::Reset, reversed));
        assert_eq!(state(&dialog, "buildbox", "Linked"), wanted, "Linked");
        dialog.input(&DOWN, &listed);
        let mut wanted = vec![(Color::Reset, reversed)];
        wanted.extend([red; 9]);
        wanted.push((Color::Reset, reversed));
        assert_eq!(state(&dialog, "yak", "Link lost"), wanted);
    }

    #[test]
    fn dlg_01_the_highlighted_relay_is_disconnected_or_reconnected_at_once() {
        let mut dialog = opened();
        let listed = relays();
        let key_of = |index: usize| listed[index].relay;
        assert_eq!(
            inputs(&mut dialog, &[key(b"r"), key(b"d")], &listed),
            [Linking::Relay(key_of(0), Change::Disconnect)]
        );
        let asked = inputs(&mut dialog, &[DOWN, key(b"d"), key(b"r")], &listed);
        assert_eq!(
            asked,
            [
                Linking::Relay(key_of(1), Change::Disconnect),
                Linking::Relay(key_of(1), Change::Reconnect)
            ]
        );
        let asked = inputs(&mut dialog, &[DOWN, DOWN, key(b"d"), key(b"r")], &listed);
        assert!(asked.is_empty(), "pair again offers neither");
        let asked = inputs(&mut dialog, &[UP, UP, UP, key(b"d")], &listed);
        assert_eq!(asked, [Linking::Relay(key_of(0), Change::Disconnect)]);
        dialog.input(&DOWN, &listed);
        let reordered = [listed[2].clone(), listed[1].clone()];
        assert_eq!(
            inputs(&mut dialog, &[key(b"d")], &reordered),
            [Linking::Relay(key_of(1), Change::Disconnect)],
            "the highlight follows its relay"
        );
        let gone = [listed[2].clone()];
        assert!(inputs(&mut dialog, &[key(b"d")], &gone).is_empty());
        assert!(inputs(&mut dialog, &[key(b"d"), key(b"e"), key(b"\x1b[3~")], &[]).is_empty());
        assert_eq!(dialog.form, None, "nothing to edit or forget");
    }

    /// PAIR-01, PAIR-04 and PAIR-09 for the dialog (#474, items 6, 7 and
    /// 10): `p` asks for an address and a PIN, typed, pasted or edited with
    /// Backspace; a PIN that is not 8 digits or a missing address is refused
    /// before anything is asked for. While it pairs, keys wait. A failure
    /// says why and the form stays to try again.
    #[test]
    fn pair_04_the_pair_form_refuses_bad_input_and_says_why_a_pairing_failed() {
        let mut dialog = opened();
        let listed = relays();
        dialog.input(&key(b"p"), &listed);
        assert!(inputs(&mut dialog, &[enter()], &listed).is_empty());
        let Some(Form::Pair(pairing)) = &dialog.form else {
            panic!("{:?}", dialog.form);
        };
        assert_eq!(pairing.error.as_deref(), Some(forms::NO_ADDRESS));
        let pasted = Routed::Paste(Pasted {
            begin: Begin::Started,
            bytes: b"relay.example:72222".to_vec(),
            ends: true,
        });
        let mut keys = vec![pasted, key(b"\x7f"), key(b"\t")];
        keys.extend(typed("1234 567"));
        keys.push(enter());
        assert!(inputs(&mut dialog, &keys, &listed).is_empty());
        let Some(Form::Pair(pairing)) = &dialog.form else {
            panic!();
        };
        assert_eq!(pairing.error.as_deref(), Some(forms::NOT_A_PIN));
        let mut keys = typed("8");
        keys.push(enter());
        let asked = inputs(&mut dialog, &keys, &listed);
        let pin = Pin::parse("12345678").unwrap();
        let pair = Linking::Pair {
            address: "relay.example:7222".to_owned(),
            pin,
        };
        assert_eq!(asked, [pair]);
        assert!(inputs(&mut dialog, &[enter(), ESCAPE, key(b"9")], &listed).is_empty());
        assert!(matches!(&dialog.form, Some(Form::Pair(pairing)) if pairing.pairing));

        dialog.heard(&LinkNews::Unpaired(
            "the relay at relay.example:7222 has no link invitation open".to_owned(),
        ));
        let Some(Form::Pair(pairing)) = &dialog.form else {
            panic!();
        };
        assert!(!pairing.pairing);
        assert_eq!(pairing.pin.text(), "1234 5678", "the form stays filled");
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, " Pair with a relay ");
        assert!(
            form.contains(
                &"the relay at relay.example:7222 has no link invitation open".to_owned()
            ),
            "{form:?}"
        );
        assert!(form.contains(&"PIN      •••••••••".to_owned()), "{form:?}");
        assert!(!lines.concat().contains("1234"), "the PIN is never drawn");
        dialog.input(&ESCAPE, &listed);
        assert_eq!(dialog.form, None);
        assert!(dialog.is_open(), "Escape leaves the form, not the dialog");
    }

    fn paired(known: bool) -> Paired {
        let relay = PublicKey::from_bytes([4; 32]);
        Paired {
            name: "buildbox-2".to_owned(),
            fingerprint: relay.fingerprint(),
            relay,
            suggested: "buildbox".to_owned(),
            known,
        }
    }

    /// PAIR-01 and PAIR-09 for the dialog (#474, items 8 and 9): a new relay
    /// is named next, its suggested name filled in beside its fingerprint.
    /// Enter keeps the name typed; a taken name is refused and asked for
    /// again; the name it is remembered by closes the form with nothing asked.
    #[test]
    fn pair_09_a_new_relay_is_named_and_a_taken_name_is_asked_for_again() {
        let mut dialog = opened();
        let listed = relays();
        dialog.input(&key(b"p"), &listed);
        dialog.heard(&LinkNews::Paired(paired(false)));
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, " Name the relay ");
        let print = paired(false).fingerprint;
        for line in [
            "Paired. The relay suggests the name buildbox.".to_owned(),
            format!("Its key fingerprint is {print}:"),
            "Name  buildbox".to_owned(),
            "Enter Keep this name  Esc Keep buildbox-2".to_owned(),
        ] {
            assert!(form.contains(&line), "{line:?} in {form:?}");
        }
        assert!(
            cursor_after(&dialog, &listed, "Name  buildbox"),
            "the name has the focus"
        );
        let rename = |name: &str| {
            Linking::Relay(
                paired(false).relay,
                Change::Edit {
                    name: Some(name.to_owned()),
                    address: None,
                },
            )
        };
        assert_eq!(
            inputs(&mut dialog, &[enter()], &listed),
            [rename("buildbox")]
        );
        dialog.heard(&LinkNews::Refused(
            "another relay is already named buildbox".to_owned(),
        ));
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let named = in_form(&lines, " Name the relay ");
        assert!(named.contains(&"another relay is already named buildbox".to_owned()));
        let mut keys = vec![key(b"\x7f"); 8];
        keys.extend(typed("buildbox-2"));
        keys.push(enter());
        assert!(inputs(&mut dialog, &keys, &listed).is_empty());
        assert_eq!(dialog.form, None);
        assert_eq!(dialog.highlighted, Some(paired(false).relay));

        dialog.input(&key(b"p"), &listed);
        dialog.heard(&LinkNews::Paired(paired(false)));
        let mut keys = vec![key(b"\x7f")];
        keys.extend(typed("t"));
        keys.push(enter());
        assert_eq!(inputs(&mut dialog, &keys, &listed), [rename("buildbot")]);
        dialog.heard(&LinkNews::Changed);
        assert_eq!(dialog.form, None);
        dialog.input(&key(b"p"), &listed);
        dialog.heard(&LinkNews::Paired(paired(false)));
        dialog.input(&ESCAPE, &listed);
        assert_eq!(
            dialog.form, None,
            "Escape keeps the name it is remembered by"
        );
    }

    /// PAIR-09 for the dialog (#474, item 10): pairing again with a relay
    /// that forgot this hub monitor asks only for the PIN, at its remembered
    /// address, and says once it has paired.
    #[test]
    fn pair_09_pair_again_asks_only_for_the_pin() {
        let mut dialog = opened();
        let listed = relays();
        let mut keys = vec![DOWN, DOWN, key(b"p"), key(b"\t")];
        keys.extend(typed("8765-4321"));
        keys.push(enter());
        let asked = inputs(&mut dialog, &keys, &listed);
        let again = Linking::Pair {
            address: "10.0.0.3:7222".to_owned(),
            pin: Pin::parse("87654321").unwrap(),
        };
        assert_eq!(asked, [again]);
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, " Pair again ");
        assert!(
            form.contains(&"Pair again with pi at 10.0.0.3:7222".to_owned()),
            "{form:?}"
        );
        assert!(form.contains(&"Pairing with the relay at 10.0.0.3:7222...".to_owned()));
        assert!(
            form.contains(&"Enter Pair  Esc Cancel".to_owned()),
            "{form:?}"
        );
        dialog.heard(&LinkNews::Paired(paired(true)));
        assert_eq!(dialog.form, None);
        assert_eq!(dialog.said, Some(paired(true).to_string()));
    }

    /// DLG-02 (#474, items 9 and 11): `e` edits the name and the address in
    /// one form, Tab moving between them; a refusal stays with why, and a
    /// change closes it.
    #[test]
    fn dlg_02_one_form_edits_the_name_and_the_address() {
        let mut dialog = opened();
        let listed = relays();
        let mut keys = vec![DOWN, key(b"e"), key(b"\x7f")];
        keys.extend(typed("k2"));
        keys.extend([key(b"\t"), key(b"\x7f")]);
        keys.extend(typed("3"));
        keys.extend([UP]);
        keys.extend(typed("!"));
        keys.push(enter());
        let asked = inputs(&mut dialog, &keys, &listed);
        let edit = Linking::Relay(
            listed[1].relay,
            Change::Edit {
                name: Some("yak2!".to_owned()),
                address: Some("10.0.0.2:7223".to_owned()),
            },
        );
        assert_eq!(asked, [edit]);
        dialog.heard(&LinkNews::Refused(
            "another relay is already named yak2!".to_owned(),
        ));
        let (lines, _) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, " Edit the relay ");
        for line in [
            "Name     yak2!",
            "Address  10.0.0.2:7223",
            "another relay is already named yak2!",
            "Enter Save  Tab Next field  Esc Cancel",
        ] {
            assert!(form.contains(&line.to_owned()), "{line:?} in {form:?}");
        }
        dialog.heard(&LinkNews::Changed);
        assert_eq!(dialog.form, None);
        dialog.input(&key(b"e"), &listed);
        dialog.input(&ESCAPE, &listed);
        assert_eq!(dialog.form, None);
    }

    /// STO-05 (spec #705, M1): the edit form asks only for the fields its
    /// user changed, so one left open does not undo a rename another
    /// monitor of the home made meanwhile; with nothing changed, or a
    /// change typed back, it closes and asks for nothing.
    #[test]
    fn sto_05_the_edit_form_asks_only_for_the_fields_its_user_changed() {
        let listed = relays();
        let edit = |keys: &[Routed]| {
            let mut dialog = opened();
            let mut all = vec![DOWN, key(b"e")];
            all.extend_from_slice(keys);
            all.push(enter());
            let asked = inputs(&mut dialog, &all, &listed);
            (asked, dialog.form.is_some())
        };
        let change = |name: Option<&str>, address: Option<&str>| {
            let (name, address) = (name.map(str::to_owned), address.map(str::to_owned));
            vec![Linking::Relay(
                listed[1].relay,
                Change::Edit { name, address },
            )]
        };
        let (name, address) = (listed[1].name.clone(), listed[1].address.clone());
        let (named, moved) = (format!("{name}2"), format!("{address}3"));

        let only_address = [key(b"	"), key(b"3")];
        assert_eq!(edit(&only_address), (change(None, Some(&moved)), true));
        let only_name = [key(b"2")];
        assert_eq!(edit(&only_name), (change(Some(&named), None), true));
        let each = [key(b"2"), key(b"	"), key(b"3")];
        assert_eq!(edit(&each), (change(Some(&named), Some(&moved)), true));
        assert_eq!(edit(&[]), (Vec::new(), false));
        let typed_back = [key(b"2"), key(b""), key(b"	"), key(b"3"), key(b"")];
        assert_eq!(edit(&typed_back), (Vec::new(), false));
    }

    /// DLG-02 (#474, item 13): Del asks to forget the highlighted relay,
    /// Cancel focused, saying what forgetting does; Tab, Left and Right move
    /// the focus, Enter acts on it and Escape cancels.
    #[test]
    fn dlg_02_forget_asks_first_with_cancel_focused() {
        let mut dialog = opened();
        let listed = relays();
        let del = key(b"\x1b[3~");
        assert!(inputs(&mut dialog, &[del.clone(), enter()], &listed).is_empty());
        assert_eq!(dialog.form, None, "Enter on Cancel");
        dialog.input(&del, &listed);
        let (lines, reversed) = rendered(&dialog, &listed, 100, 30);
        let form = in_form(&lines, " Forget the relay ");
        for line in [
            "Forget buildbox?",
            "Its link closes now if one is up, its sessions leave the list,",
            "and linking with it again needs a new PIN.",
            "[ Cancel ]  [ Forget ]",
        ] {
            assert!(form.contains(&line.to_owned()), "{line:?} in {form:?}");
        }
        assert!(reversed.ends_with("[ Cancel ]"), "{reversed}");
        for focused in ["[ Forget ]", "[ Cancel ]"] {
            assert!(inputs(&mut dialog, &[key(b"\t")], &listed).is_empty());
            let (_, reversed) = rendered(&dialog, &listed, 100, 30);
            assert!(reversed.ends_with(focused), "Tab to {focused}: {reversed}");
        }
        let moves = [RIGHT, LEFT, RIGHT, RIGHT, key(b"z")];
        assert!(inputs(&mut dialog, &moves, &listed).is_empty());
        let (_, reversed) = rendered(&dialog, &listed, 100, 30);
        assert!(reversed.ends_with("[ Forget ]"), "{reversed}");
        let asked = inputs(&mut dialog, &[enter()], &listed);
        assert_eq!(asked, [Linking::Relay(listed[0].relay, Change::Forget)]);
        assert_eq!(dialog.form, None);
        dialog.input(&del, &listed);
        dialog.input(&ESCAPE, &listed);
        assert_eq!(dialog.form, None);
        dialog.input(&del, &listed);
        dialog.heard(&LinkNews::Refused("no".to_owned()));
        assert!(
            matches!(dialog.form, Some(Form::Forget(_))),
            "nothing to say"
        );
    }

    /// What the table says of a change asked for with no form open: why it
    /// was refused, or nothing once one is made.
    #[test]
    fn the_table_says_why_a_change_was_refused() {
        let mut dialog = opened();
        dialog.heard(&LinkNews::Refused(
            "this relay is no longer remembered".to_owned(),
        ));
        assert_eq!(
            dialog.said.as_deref(),
            Some("this relay is no longer remembered")
        );
        dialog.heard(&LinkNews::Changed);
        assert_eq!(dialog.said, None);
        dialog.heard(&LinkNews::Unpaired("late".to_owned()));
        assert_eq!(dialog.said.as_deref(), Some("late"));
        dialog.heard(&LinkNews::Paired(paired(false)));
        assert_eq!(dialog.said, Some(paired(false).to_string()));
        assert_eq!(dialog.form, None);
    }

    /// DLG-01 (#474, items 2 to 5): the table's headings and rows, the
    /// highlighted one reversed; the detail strip with the fingerprint, the
    /// pairing date and, while its link is down, why and what happens next;
    /// the key bar with the actions that apply; and with no relays, how to
    /// get a PIN.
    #[test]
    fn dlg_01_the_table_the_detail_strip_and_the_key_bar() {
        let mut dialog = opened();
        let mut listed = relays();
        listed[2].release = None;
        let (lines, reversed) = rendered(&dialog, &listed, 110, 20);
        let shown = inside(&lines);
        let print = listed[0].fingerprint.clone();
        assert_eq!(
            shown,
            [
                "NAME                  STATE         VERSION           ADDRESS                       LAST LINKED",
                "buildbox              Linked        0.4.2             10.0.0.1:7222                 2026-11-28",
                "yak                   Link lost     0.4.2             10.0.0.2:7222                 2026-11-28",
                "pi                    Pair again    -                 10.0.0.3:7222                 2026-11-28",
                "",
                &format!("Key fingerprint {print}  Paired 2026-11-27"),
                "",
                &format!(
                    "p Pair  d Disconnect  e Edit  {} Forget  Esc Close",
                    crate::selector::DELETE_KEY
                ),
            ]
        );
        assert!(reversed.starts_with("buildbox"), "{reversed}");
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.contains("┌ Links ─"))
                .count(),
            1
        );
        dialog.input(&DOWN, &listed);
        let (lines, _) = rendered(&dialog, &listed, 110, 20);
        let shown = inside(&lines);
        assert!(shown.contains(&"link lost; redialling, next attempt in 3s".to_owned()));
        assert!(shown.contains(&format!(
            "p Pair  d Disconnect  r Reconnect  e Edit  {} Forget  Esc Close",
            crate::selector::DELETE_KEY
        )));
        dialog.input(&DOWN, &listed);
        let (lines, _) = rendered(&dialog, &listed, 110, 20);
        assert!(
            inside(&lines)
                .iter()
                .any(|line| line.starts_with("p Pair again  e Edit"))
        );

        let (lines, _) = rendered(&opened(), &[], 110, 20);
        assert_eq!(
            inside(&lines),
            [
                "No relays are remembered.",
                "A relay serves another machine's sessions to this monitor.",
                "To pair with one, run c2 relay on that machine and press p there",
                "for a PIN, then press p here and type the relay's address and PIN.",
                "",
                "",
                "p Pair  Esc Close",
            ]
        );
        let (lines, _) = rendered(&LinksDialog::new(prefix()), &listed, 110, 20);
        assert!(
            lines.iter().all(String::is_empty),
            "a closed dialog draws nothing"
        );
    }

    /// #789 (#778, item 6): while the monitor cannot read its pairing
    /// store, the dialog says so under its table, with or without relays,
    /// and says nothing of it once the store reads again.
    #[test]
    fn the_dialog_says_why_its_store_cannot_be_read() {
        let mut dialog = opened();
        let notice = "relay changes not followed: damaged pairing file relays.json: malformed";
        dialog.notice(Some(notice.to_owned()));
        for listed in [relays(), Vec::new()] {
            let (lines, _) = rendered(&dialog, &listed, 110, 20);
            let shown = inside(&lines);
            let at = shown.iter().position(|line| line == notice);
            let blank = at.map(|at| shown[at - 1].as_str());
            assert_eq!(blank, Some(""), "under the table: {shown:#?}");
        }
        dialog.notice(None);
        let (lines, _) = rendered(&dialog, &relays(), 110, 20);
        assert!(
            !inside(&lines)
                .iter()
                .any(|line| line.contains("not followed"))
        );
    }

    /// With Escape as the prefix, the prefix twice cancels, and the key bar
    /// and the forms say so; with Enter as the prefix, the forms name it
    /// twice to submit. A narrow host clips every line.
    #[test]
    fn the_keys_named_follow_the_prefix_and_lines_are_clipped() {
        let escape = ControlKey::from_byte(0x1b).unwrap();
        let mut dialog = LinksDialog::new(escape);
        dialog.open();
        let (lines, _) = rendered(&dialog, &[], 110, 20);
        assert!(inside(&lines).contains(&"p Pair  Ctrl+[ then Ctrl+[ Close".to_owned()));
        let enter_prefix = ControlKey::from_byte(b'\r').unwrap();
        let mut dialog = LinksDialog::new(enter_prefix);
        dialog.open();
        dialog.input(&key(b"p"), &[]);
        let (lines, _) = rendered(&dialog, &[], 110, 20);
        let form = in_form(&lines, " Pair with a relay ");
        assert!(
            form.contains(&"Ctrl+M then Ctrl+M Pair  Tab Next field  Esc Cancel".to_owned()),
            "{form:?}"
        );
        let mut dialog = opened();
        let listed = relays();
        let (lines, _) = rendered(&dialog, &listed, 30, 20);
        assert!(lines.iter().all(|line| line.width() <= 30));
        assert!(inside(&lines).iter().any(|line| line.ends_with('…')));
        dialog.input(&key(b"\x1b[3~"), &listed);
        let (lines, _) = rendered(&dialog, &listed, 30, 20);
        assert!(lines.iter().all(|line| line.width() <= 30));
        assert!(in_form(&lines, " Forget the relay ").contains(&"Forget buildbox?".to_owned()));
    }

    /// Focus reports, unknown prefix keys and keypad keys do nothing in the
    /// dialog.
    #[test]
    fn the_dialog_takes_only_keys_and_pastes() {
        let mut dialog = opened();
        let listed = relays();
        for input in [
            Routed::Focus(true),
            Routed::Unknown(0x1d, Key::Bytes(b"q".to_vec())),
            Routed::Key(Key::Keypad(b'p')),
        ] {
            assert_eq!(dialog.input(&input, &listed), None);
        }
        assert!(dialog.is_open());
        assert_eq!(dialog.form, None, "a keypad key is not a letter");
    }
}
