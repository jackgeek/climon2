//! The links dialog (#512; the links dialog resolution of #474; redesigned
//! by #863, links-dialog.md): "Monitor links" opens it as a modal full
//! panel. A table lists every remembered relay, with a detail strip for the
//! highlighted one and a key bar naming the relay commands that apply
//! (pair, disconnect, reconnect, edit and forget), whose keys act here
//! without the prefix; Escape closes. Pairing asks for the address
//! and the PIN, or only the PIN for a relay that forgot this hub monitor,
//! then lets the user name a new relay. Editing changes the name and the
//! address in one form. Forgetting asks first, Cancel focused. The monitor
//! library makes each change and says what it came to; a form it refused
//! stays open with why, to try again. Nothing it receives reaches a
//! session.
mod draw;
mod field;
mod forms;
mod toasts;

use crate::delete::DELETE_KEY;
pub(crate) use draw::Look;
pub(crate) use toasts::Watch;

use crate::mouse::{Gesture, Mouse};
use crate::router::{Key, Routed};
use climon2_core::keys::ControlKey;
use climon2_monitor::command::{Command, ConsumerCommand, HighlightedRelay, KeyMode, Keymap};
use climon2_monitor::{LinkNews, Linking, RelayView};
use field::Field;
use forms::{Editing, Forgetting, Form, Naming, Pairing};
use ratatui::layout::{Position, Rect};
use std::cell::Cell;

/// The relay commands, in the key bar's order (links-dialog.md, "The
/// look").
pub(crate) const RELAY_COMMANDS: [ConsumerCommand; 5] = [
    ConsumerCommand::Pair,
    ConsumerCommand::Disconnect,
    ConsumerCommand::Reconnect,
    ConsumerCommand::Edit,
    ConsumerCommand::Forget,
];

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
    /// Each relay command's first key, as the key bar names it.
    keys: Vec<(ConsumerCommand, String)>,
    /// Whether key hints are on: the key bar is one.
    hints: bool,
    /// Where the last frame drew the table's rows, and the index of the
    /// first relay it showed, for clicks and paging.
    table: Cell<Option<(Rect, usize)>>,
}

/// How far each key on the table moves the highlight: by rows and by
/// pages of the rows shown, Home and End as far as the table goes.
const MOVES: [(Press<'static>, isize, isize); 6] = [
    (Press::Up, -1, 0),
    (Press::Down, 1, 0),
    (Press::PageUp, 0, -1),
    (Press::PageDown, 0, 1),
    (Press::Home, isize::MIN, 0),
    (Press::End, isize::MAX, 0),
];

/// What a key means in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press<'a> {
    Cancel,
    Enter,
    Tab,
    BackTab,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Back,
    /// Typed or pasted text.
    Text(&'a [u8]),
}

/// The keys with a meaning of their own, as the host sends them: a bare
/// Escape, or with Escape as the prefix the prefix twice, cancels.
const KEYS: [(&[u8], Press<'static>); 8] = [
    (b"\x1b", Press::Cancel),
    (b"\r", Press::Enter),
    (b"\t", Press::Tab),
    (b"\x1b[Z", Press::BackTab),
    (b"\x7f", Press::Back),
    (b"\x08", Press::Back),
    (b"\x1b[5~", Press::PageUp),
    (b"\x1b[6~", Press::PageDown),
];

/// The cursor keys, by their final byte.
const CURSOR_KEYS: [(u8, Press<'static>); 6] = [
    (b'A', Press::Up),
    (b'B', Press::Down),
    (b'C', Press::Right),
    (b'D', Press::Left),
    (b'H', Press::Home),
    (b'F', Press::End),
];

/// What `input` means in the dialog: keys and pasted text, nothing else.
fn press(input: &Routed) -> Option<Press<'_>> {
    match input {
        Routed::Key(key) => pressed(key),
        Routed::Paste(pasted) => Some(Press::Text(&pasted.bytes)),
        _ => None,
    }
}

/// What `key` means in the dialog: any other key is text, but a keypad
/// key or an escape sequence.
fn pressed(key: &Key) -> Option<Press<'_>> {
    match key {
        Key::Escape => Some(Press::Cancel),
        Key::Cursor(last) => found(&CURSOR_KEYS, last),
        Key::Bytes(bytes) => found(&KEYS, &bytes.as_slice()).or_else(|| text(bytes)),
        Key::Keypad(_) => None,
    }
}

/// Typed text: anything but an escape sequence.
fn text(bytes: &[u8]) -> Option<Press<'_>> {
    (bytes.first() != Some(&0x1b)).then_some(Press::Text(bytes))
}

fn found<T: PartialEq>(keys: &[(T, Press<'static>)], key: &T) -> Option<Press<'static>> {
    keys.iter()
        .find(|(each, _)| each == key)
        .map(|(_, press)| *press)
}

impl LinksDialog {
    /// A closed dialog, under the configured `prefix`, its key bar naming
    /// `keymap`'s keys while key `hints` are on.
    pub(crate) fn new(prefix: ControlKey, keymap: &Keymap, hints: bool) -> Self {
        let mut dialog = Self {
            prefix,
            open: false,
            highlighted: None,
            form: None,
            said: None,
            notice: None,
            keys: Vec::new(),
            hints,
            table: Cell::new(None),
        };
        dialog.rehint(keymap);
        dialog
    }

    /// The key bar names the keys `keymap` gives the relay commands, from
    /// now on (#853): Delete as the Delete confirmation names it, `Del`,
    /// and on macOS with the key most keyboards send it with (#117).
    pub(crate) fn rehint(&mut self, keymap: &Keymap) {
        let first = |command| {
            let spelled = keymap.spelled(Command::Consumer(command), KeyMode::Direct);
            let key = spelled.into_iter().next()?;
            let key = if key == "Delete" {
                DELETE_KEY.to_owned()
            } else {
                key
            };
            Some((command, key))
        };
        self.keys = RELAY_COMMANDS.into_iter().filter_map(first).collect();
    }

    /// The monitor says `notice` of its pairing store while it cannot read
    /// it, or nothing (#789).
    pub(crate) fn notice(&mut self, notice: Option<String>) {
        self.notice = notice;
    }

    /// "Monitor links" opens it on its table; while it is open it changes
    /// nothing.
    pub(crate) fn open(&mut self) {
        if !self.open {
            self.open = true;
            self.said = None;
        }
    }

    /// A selection closes it, as it closes every modal element.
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

    /// Whether it shows its table, where the relay commands' keys act.
    pub(crate) fn on_table(&self) -> bool {
        self.open && self.form.is_none()
    }

    /// The relay it highlights among `relays` while it is open and no
    /// pairing runs, which a relay command acts on.
    pub(crate) fn relay(&self, relays: &[RelayView]) -> Option<HighlightedRelay> {
        let open = self.open && !self.pairing();
        let relay = self.highlighted(relays).filter(|_| open)?;
        Some(HighlightedRelay {
            relay: relay.relay,
            offers: relay.offers,
        })
    }

    /// Input while the dialog is open, with `relays` listed: the open
    /// form takes it, or the table. Returns what to ask the monitor for.
    pub(crate) fn input(&mut self, input: &Routed, relays: &[RelayView]) -> Option<Linking> {
        if let Routed::Mouse(mouse) = input {
            self.click(*mouse, relays);
            return None;
        }
        let press = press(input)?;
        let Some(form) = self.form.take() else {
            self.table_key(press, relays);
            return None;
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

    /// A key on the table: the highlight moves, and Escape closes.
    fn table_key(&mut self, press: Press<'_>, relays: &[RelayView]) {
        if press == Press::Cancel {
            self.open = false;
            return;
        }
        let Some(&(_, rows, pages)) = MOVES.iter().find(|(each, ..)| *each == press) else {
            return;
        };
        let page = self.table.get().map_or(1, |(rows, _)| rows.height.max(1));
        let by = rows.saturating_add(
            pages.saturating_mul(isize::from(i16::try_from(page).unwrap_or(i16::MAX))),
        );
        let to = self.index(relays).saturating_add_signed(by);
        self.highlight(relays, to.min(relays.len().saturating_sub(1)));
    }

    /// A click on a relay's row highlights it; any other report does
    /// nothing.
    fn click(&mut self, mouse: Mouse, relays: &[RelayView]) {
        let Some((rows, first)) = self.table.get().filter(|_| self.form.is_none()) else {
            return;
        };
        let (column, row) = mouse.host_cell();
        let on_row = rows.contains(Position::new(column, row));
        if mouse.gesture() == Gesture::Click && on_row {
            self.highlight(relays, first + usize::from(row - rows.y));
        }
    }

    fn highlight(&mut self, relays: &[RelayView], index: usize) {
        if let Some(relay) = relays.get(index) {
            self.highlighted = Some(relay.relay);
        }
    }

    /// Pair relay: pairs again with `relay` when it forgot this home,
    /// asking only for the PIN, or else with a new relay.
    /// The relay command `command` run on `relay`, the highlighted one if
    /// any (LNK-03): Pair relay opens its form whether or not there is
    /// one; Edit and Forget open theirs, and Disconnect and Reconnect are
    /// what to ask the monitor for, on a relay alone.
    pub(crate) fn run(
        &mut self,
        command: ConsumerCommand,
        relay: Option<&RelayView>,
    ) -> Option<Linking> {
        if command == ConsumerCommand::Pair {
            self.pair(relay);
            return None;
        }
        self.on_relay(command, relay?)
    }

    /// A relay command but Pair relay run on `relay`.
    fn on_relay(&mut self, command: ConsumerCommand, relay: &RelayView) -> Option<Linking> {
        let change = match command {
            ConsumerCommand::Edit => return self.edit(relay),
            ConsumerCommand::Forget => return self.forget(relay),
            ConsumerCommand::Disconnect => climon2_monitor::Change::Disconnect,
            _ => climon2_monitor::Change::Reconnect,
        };
        Some(Linking::Relay(relay.relay, change))
    }

    /// Pair relay: pairs again with `relay` if it asks for that, otherwise
    /// with a relay at an address typed.
    pub(crate) fn pair(&mut self, relay: Option<&RelayView>) {
        let again = relay.filter(|relay| relay.offers.pair_again);
        self.form = Some(Form::Pair(again.map_or_else(Pairing::new, Pairing::again)));
    }

    /// Edit relay: edits `relay`'s name and address.
    pub(crate) fn edit(&mut self, relay: &RelayView) -> Option<Linking> {
        self.form = Some(Form::Edit(Editing::new(relay)));
        None
    }

    /// Forget relay: asks first.
    pub(crate) fn forget(&mut self, relay: &RelayView) -> Option<Linking> {
        self.form = Some(Form::Forget(Forgetting::new(relay)));
        None
    }

    /// The highlighted relay among `relays`: the first while none is, or
    /// once it has gone.
    fn highlighted<'a>(&self, relays: &'a [RelayView]) -> Option<&'a RelayView> {
        relays.get(self.index(relays))
    }

    /// The highlighted relay's index among `relays`: 0 while none is, or
    /// once it has gone.
    fn index(&self, relays: &[RelayView]) -> usize {
        let at = relays
            .iter()
            .position(|relay| Some(relay.relay) == self.highlighted);
        at.unwrap_or_default()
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

/// The links dialog's keys, forms and drawing (#512; #474; #863), as its
/// user meets them: what each key asks the monitor for, what each answer
/// does to the form, and what the dialog shows.
#[cfg(test)]
mod tests {
    pub(super) use super::draw::Drawn;
    use super::*;
    use crate::theme::Theme;
    use climon2_core::keys::TakeControlKey;
    pub(super) use climon2_monitor::Change;
    use climon2_monitor::{Offers, Paired, PublicKey, SessionState};
    use ratatui::{buffer::Buffer, style::Color, style::Modifier};
    use unicode_width::UnicodeWidthStr;

    pub(super) fn prefix() -> ControlKey {
        ControlKey::from_byte(0x1d).unwrap()
    }

    /// The default keys, with `saved` the saved keys of the commands it
    /// names.
    pub(super) fn keymap_with(saved: &[(&str, &[&str])]) -> Keymap {
        let entry = |(id, keys): &(&str, &[&str])| {
            let keys = keys
                .iter()
                .map(|key| climon2_core::keys::Key::parse(key).unwrap());
            (Command::by_id(id).unwrap(), keys.collect())
        };
        let saved: Vec<_> = saved.iter().map(entry).collect();
        Keymap::with_saved(prefix(), TakeControlKey::from_name("t").unwrap(), &saved)
    }

    pub(super) fn keymap() -> Keymap {
        keymap_with(&[])
    }

    pub(super) fn key(bytes: &[u8]) -> Routed {
        Routed::Key(Key::Bytes(bytes.to_vec()))
    }

    pub(super) fn typed(text: &str) -> Vec<Routed> {
        text.bytes().map(|byte| key(&[byte])).collect()
    }

    pub(super) const UP: Routed = Routed::Key(Key::Cursor(b'A'));
    pub(super) const DOWN: Routed = Routed::Key(Key::Cursor(b'B'));
    pub(super) const RIGHT: Routed = Routed::Key(Key::Cursor(b'C'));
    pub(super) const LEFT: Routed = Routed::Key(Key::Cursor(b'D'));
    pub(super) const HOME: Routed = Routed::Key(Key::Cursor(b'H'));
    pub(super) const END: Routed = Routed::Key(Key::Cursor(b'F'));
    pub(super) const ESCAPE: Routed = Routed::Key(Key::Escape);

    pub(super) fn enter() -> Routed {
        key(b"\r")
    }

    pub(super) fn relay(byte: u8, name: &str, offers: Offers) -> RelayView {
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

    pub(super) const DIALLED: Offers = Offers {
        disconnect: true,
        reconnect: false,
        pair_again: false,
    };

    pub(super) fn relays() -> Vec<RelayView> {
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

    pub(super) fn opened() -> LinksDialog {
        let mut dialog = LinksDialog::new(prefix(), &keymap(), true);
        dialog.open();
        dialog
    }

    /// Each input in turn, and what each asked for.
    pub(super) fn inputs(
        dialog: &mut LinksDialog,
        input: &[Routed],
        relays: &[RelayView],
    ) -> Vec<Linking> {
        input
            .iter()
            .filter_map(|input| dialog.input(input, relays))
            .collect()
    }

    /// Each row of `buffer`, wide characters once, and the text of its
    /// reversed cells.
    pub(super) fn drawn(buffer: &Buffer) -> (Vec<String>, String) {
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

    /// The dialog drawn over a host `cols` by `rows` with chrome on, as a
    /// buffer, and what it told the frame.
    pub(super) fn painted(
        dialog: &LinksDialog,
        relays: &[RelayView],
        cols: u16,
        rows: u16,
    ) -> (Buffer, Drawn) {
        let area = Rect::new(0, 0, cols, rows);
        let mut buffer = Buffer::empty(area);
        let look = Look {
            relays,
            theme: Theme::new(None),
            chrome: true,
            tint: None,
            border: None,
        };
        let drawn = dialog.render(look, area, &mut buffer);
        (buffer, drawn)
    }

    pub(super) fn rendered(
        dialog: &LinksDialog,
        relays: &[RelayView],
        cols: u16,
        rows: u16,
    ) -> (Vec<String>, String) {
        drawn(&painted(dialog, relays, cols, rows).0)
    }

    /// The lines inside the box whose top border starts `top` and ends at
    /// `corner`, up to the line starting `bottom`, without its borders or
    /// the spaces that pad them.
    fn framed(lines: &[String], (top, corner, bottom): (&str, char, char)) -> Vec<String> {
        let cells: Vec<Vec<char>> = lines.iter().map(|line| line.chars().collect()).collect();
        let (row, left) = lines
            .iter()
            .enumerate()
            .find_map(|(row, line)| {
                let at = line.find(top)?;
                Some((row, line[..at].chars().count()))
            })
            .unwrap_or_else(|| panic!("no box {top:?} in {lines:#?}"));
        let right = (left + 1..cells[row].len())
            .find(|column| cells[row][*column] == corner)
            .unwrap();
        cells[row + 1..]
            .iter()
            .take_while(|line| line.get(left) != Some(&bottom))
            .map(|line| {
                let inner: String = line[left + 1..right.min(line.len())].iter().collect();
                inner.trim().to_owned()
            })
            .collect()
    }

    /// The lines inside the square box titled `title`.
    pub(super) fn boxed(lines: &[String], title: &str) -> Vec<String> {
        framed(lines, (&format!("┌{title}"), '┐', '└'))
    }

    /// The lines inside the links dialog.
    pub(super) fn inside(lines: &[String]) -> Vec<String> {
        framed(lines, ("╭─ links ─", '╮', '╰'))
    }

    /// The lines of the open form headed `heading`, after it.
    pub(super) fn in_form(lines: &[String], heading: &str) -> Vec<String> {
        let inside = inside(lines);
        assert_eq!(
            inside.first().map(String::as_str),
            Some(heading),
            "{inside:#?}"
        );
        inside[1..].to_vec()
    }

    /// The key bar, the last line of the table.
    fn key_bar(dialog: &LinksDialog, relays: &[RelayView]) -> String {
        let (lines, _) = rendered(dialog, relays, 120, 30);
        inside(&lines).last().cloned().unwrap_or_default()
    }

    fn separator(width: usize) -> String {
        "─".repeat(width)
    }

    /// LNK-01 (pure supplement): Escape closes the dialog, and only it, or
    /// with Escape as the prefix the prefix twice; opening it again changes
    /// nothing. A selection closes it and its form.
    #[test]
    fn lnk_01_escape_closes_the_dialog_and_opening_it_again_changes_nothing() {
        let mut dialog = LinksDialog::new(prefix(), &keymap(), true);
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
        dialog.pair(None);
        assert!(!dialog.on_table());
        dialog.close();
        assert!(!dialog.is_open());
        assert_eq!(dialog.form, None, "a selection closes the form too");
    }

    /// LNK-02 (pure supplement): below the top, centred, 80% of the host's
    /// width; a rounded bright black border with ` links ` set into it;
    /// bold headings; the rows; the detail strip after a separator; the key
    /// bar after another, naming each relay command that applies with its
    /// key; the highlighted row reversed across the box. With no relays,
    /// how to get a PIN; closed, nothing.
    #[test]
    fn lnk_02_the_table_the_detail_strip_and_the_key_bar() {
        let mut dialog = opened();
        let mut listed = relays();
        listed[2].release = None;
        let (buffer, drawn) = painted(&dialog, &listed, 100, 20);
        assert_eq!(drawn, Drawn::default());
        let (lines, reversed) = super::tests::drawn(&buffer);
        let print = listed[0].fingerprint.clone();
        let bar = format!("P Pair  D Disconnect  E Edit  {DELETE_KEY} Forget  Esc Close");
        assert_eq!(
            inside(&lines),
            [
                "NAME             STATE         VERSION         ADDRESS           LAST LINKED",
                "buildbox         Linked        0.4.2           10.0.0.1:7222     2026-11-28",
                "yak              Link lost     0.4.2           10.0.0.2:7222     2026-11-28",
                "pi               Pair again    -               10.0.0.3:7222     2026-11-28",
                &separator(76),
                &format!("Fingerprint {print} · paired 2026-11-27"),
                &separator(76),
                &bar,
            ]
        );
        assert!(
            lines[0].starts_with("          ╭─ links ─"),
            "{:?}",
            lines[0]
        );
        assert!(lines[0].ends_with('╮') && lines[0].chars().count() == 90);
        assert_eq!(
            lines.len()
                - lines
                    .iter()
                    .rev()
                    .take_while(|line| line.is_empty())
                    .count(),
            10
        );
        assert_eq!(reversed.chars().count(), 78, "across the box: {reversed:?}");
        assert!(reversed.starts_with(" buildbox"), "{reversed}");
        let style = |x, y| (buffer[(x, y)].fg, buffer[(x, y)].modifier);
        assert_eq!(style(10, 0), (Color::DarkGray, Modifier::empty()), "border");
        assert_eq!(style(12, 1), (Color::Reset, Modifier::BOLD), "heading");
        assert_eq!(style(12, 5).0, Color::DarkGray, "separator");
        dialog.input(&DOWN, &listed);
        let shown = inside(&rendered(&dialog, &listed, 100, 20).0);
        assert!(shown.contains(&"link lost; redialling, next attempt in 3s".to_owned()));
        let bar =
            format!("P Pair  D Disconnect  R Reconnect  E Edit  {DELETE_KEY} Forget  Esc Close");
        assert_eq!(shown.last(), Some(&bar));
        dialog.input(&DOWN, &listed);
        let bar = format!("P Pair again  E Edit  {DELETE_KEY} Forget  Esc Close");
        assert_eq!(key_bar(&dialog, &listed), bar);

        let (lines, _) = rendered(&opened(), &[], 100, 20);
        assert_eq!(
            inside(&lines),
            [
                "No relays are remembered.",
                "A relay serves another machine's sessions to this monitor.",
                "To pair with one, run c2 relay on that machine and press p there",
                "for a PIN, then press P here and type the relay's address and PIN.",
                &separator(76),
                "P Pair  Esc Close",
            ]
        );
        let closed = LinksDialog::new(prefix(), &keymap(), true);
        let (lines, _) = rendered(&closed, &listed, 100, 20);
        assert!(
            lines.iter().all(String::is_empty),
            "a closed dialog draws nothing"
        );
    }

    /// LNK-02 and LNK-03 (pure supplement): the key bar names the relay
    /// commands' keys as bound, and goes with key hints off; with chrome
    /// off the dialog has no frame and sits on the drawer tint.
    #[test]
    fn lnk_02_key_hints_and_chrome_change_the_frame_and_the_key_bar() {
        let rebound = keymap_with(&[("links.disconnect", &["X"]), ("links.edit", &[])]);
        let mut dialog = LinksDialog::new(prefix(), &keymap(), true);
        dialog.rehint(&rebound);
        dialog.open();
        let bar = format!("P Pair  X Disconnect  {DELETE_KEY} Forget  Esc Close");
        assert_eq!(key_bar(&dialog, &relays()), bar);
        let mut quiet = LinksDialog::new(prefix(), &keymap(), false);
        quiet.open();
        let shown = inside(&rendered(&quiet, &relays(), 100, 20).0);
        assert_eq!(shown.len(), 6, "no key bar: {shown:#?}");
        assert!(shown.last().unwrap().starts_with("Fingerprint "));

        let area = Rect::new(0, 3, 100, 17);
        let mut buffer = Buffer::empty(Rect::new(0, 0, 100, 20));
        let tint = Color::Rgb(20, 20, 20);
        let look = Look {
            relays: &relays(),
            theme: Theme::new(None),
            chrome: false,
            tint: Some(tint),
            border: None,
        };
        dialog.render(look, area, &mut buffer);
        let (lines, _) = drawn(&buffer);
        assert!(!lines.concat().contains('╭'), "no frame");
        assert!(lines[3].starts_with("           NAME "), "{:?}", lines[3]);
        assert_eq!(buffer[(10, 3)].bg, tint);
        assert_eq!(buffer[(89, 10)].bg, tint, "its last line");
        assert_eq!(buffer[(9, 3)].bg, Color::Reset);
        assert_eq!(buffer[(10, 11)].bg, Color::Reset, "as tall as its content");
    }

    /// LNK-02 (pure supplement): more relays than fit scroll, the box no
    /// taller than the host less 4; Up, Down, PageUp, PageDown, Home and
    /// End move the highlight without wrapping, kept in view; names are
    /// cut with `…`.
    #[test]
    fn lnk_02_the_table_scrolls_to_keep_the_highlight_in_view() {
        let mut dialog = opened();
        let listed: Vec<_> = (1..=20)
            .map(|byte| relay(byte, &format!("relay-{byte:02}-with-a-long-name"), DIALLED))
            .collect();
        let highlighted = |dialog: &LinksDialog| {
            let (lines, reversed) = rendered(dialog, &listed, 100, 20);
            let rows = inside(&lines)
                .iter()
                .filter(|line| line.starts_with("relay-"))
                .count();
            assert_eq!(lines.iter().filter(|line| !line.is_empty()).count(), 16);
            assert_eq!(rows, 9, "the rows that fit");
            reversed.trim().split(' ').next().unwrap().to_owned()
        };
        assert_eq!(highlighted(&dialog), "relay-01-with-…");
        let moves = [
            (vec![UP], "relay-01"),
            (vec![DOWN, DOWN], "relay-03"),
            (vec![key(b"\x1b[6~")], "relay-12"),
            (vec![END, DOWN], "relay-20"),
            (vec![key(b"\x1b[5~")], "relay-11"),
            (vec![HOME], "relay-01"),
        ];
        for (keys, wanted) in moves {
            inputs(&mut dialog, &keys, &listed);
            assert!(highlighted(&dialog).starts_with(wanted), "{wanted}");
        }
    }

    /// LNK-02 (pure supplement): PageDown moves the highlight by one relay
    /// when no row of the table shows: before it is first drawn, and on a
    /// host too short for a row.
    #[test]
    fn lnk_02_page_down_moves_by_one_relay_when_no_row_shows() {
        let listed = relays();
        let mut dialog = opened();
        let mut next = |wanted: usize, why: &str| {
            inputs(&mut dialog, &[key(b"\x1b[6~")], &listed);
            let relay = dialog.relay(&listed).unwrap().relay;
            assert_eq!(relay, listed[wanted].relay, "{why}");
            rendered(&dialog, &listed, 100, 6);
        };
        next(1, "not drawn yet");
        next(2, "too short for a row");
    }

    /// STA-09 and LNK-02 (pure supplement, #848): the STATE column draws
    /// each state but `Linked` in its state's colour and style, and only
    /// its own cells, on the highlighted row too.
    #[test]
    fn sta_09_the_state_column_takes_each_states_style() {
        let mut dialog = opened();
        let listed = relays();
        let state = |dialog: &LinksDialog, name: &str, label: &str| {
            let (buffer, _) = painted(dialog, &listed, 100, 20);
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
        assert_eq!(state(&dialog, "pi ", "Pair again"), wanted);
        let wanted = vec![(Color::Reset, reversed); 8];
        assert_eq!(state(&dialog, "buildbox", "Linked"), wanted, "Linked");
        dialog.input(&DOWN, &listed);
        let mut wanted = vec![(Color::Reset, reversed)];
        wanted.extend([red; 9]);
        wanted.push((Color::Reset, reversed));
        assert_eq!(state(&dialog, "yak", "Link lost"), wanted);
    }

    /// LNK-03 (pure supplement): the relay a relay command acts on is the
    /// highlighted one, with what applies to it, while the dialog is open
    /// and no pairing runs; it follows its relay however the rows change.
    #[test]
    fn lnk_03_relay_commands_act_on_the_highlighted_relay() {
        let mut dialog = LinksDialog::new(prefix(), &keymap(), true);
        let listed = relays();
        assert_eq!(dialog.relay(&listed), None, "closed");
        dialog.open();
        let at = |index: usize| {
            Some(HighlightedRelay {
                relay: listed[index].relay,
                offers: listed[index].offers,
            })
        };
        assert_eq!(dialog.relay(&listed), at(0));
        assert_eq!(dialog.relay(&[]), None);
        dialog.input(&DOWN, &listed);
        assert_eq!(dialog.relay(&listed), at(1));
        let reordered = [listed[2].clone(), listed[1].clone()];
        assert_eq!(
            dialog.relay(&reordered).map(|relay| relay.relay),
            Some(listed[1].relay)
        );
        let gone = [listed[2].clone()];
        assert_eq!(
            dialog.relay(&gone).map(|relay| relay.relay),
            Some(listed[2].relay)
        );
        assert!(dialog.on_table());
        dialog.pair(None);
        assert!(!dialog.on_table());
        let mut keys = vec![key(b"\t")];
        keys.extend(typed("12345678"));
        keys.push(enter());
        let mut address = typed("box:7222");
        address.extend(keys);
        assert_eq!(inputs(&mut dialog, &address, &listed).len(), 1);
        assert!(dialog.pairing());
        assert_eq!(dialog.relay(&listed), None, "while a pairing runs");

        let mut dialog = opened();
        let yak = Some(&listed[1]);
        let on = |change| Some(Linking::Relay(listed[1].relay, change));
        assert_eq!(
            dialog.run(ConsumerCommand::Disconnect, yak),
            on(Change::Disconnect)
        );
        assert_eq!(
            dialog.run(ConsumerCommand::Reconnect, yak),
            on(Change::Reconnect)
        );
        assert!(dialog.on_table(), "they change nothing in the dialog");
        for command in [ConsumerCommand::Edit, ConsumerCommand::Forget] {
            assert_eq!(dialog.run(command, None), None);
            assert!(dialog.on_table(), "{command:?} without a relay");
            assert_eq!(dialog.run(command, yak), None);
            assert!(!dialog.on_table(), "{command:?} opens its form");
            dialog.input(&ESCAPE, &listed);
        }
        assert_eq!(dialog.run(ConsumerCommand::Pair, None), None);
        assert!(matches!(&dialog.form, Some(Form::Pair(_))));
    }

    /// LNK-06 (pure supplement): a click on a relay's row highlights it;
    /// a click elsewhere, a release, the wheel, or a click with a form
    /// open does nothing.
    #[test]
    fn lnk_06_a_click_on_a_row_highlights_it() {
        let mut dialog = opened();
        let listed = relays();
        let click = |code: u8, column: u16, row: u16, released: bool| {
            Routed::Mouse(Mouse {
                code: code.into(),
                column: column + 1,
                row: row + 1,
                released,
            })
        };
        let relay = |dialog: &LinksDialog| dialog.relay(&listed).unwrap().relay;
        rendered(&dialog, &listed, 100, 20);
        for nothing in [
            click(0, 50, 1, false),
            click(0, 50, 5, false),
            click(0, 5, 3, false),
            click(64, 50, 3, false),
            click(0, 50, 3, true),
        ] {
            assert_eq!(dialog.input(&nothing, &listed), None);
            assert_eq!(relay(&dialog), listed[0].relay);
        }
        dialog.input(&click(0, 88, 3, false), &listed);
        assert_eq!(relay(&dialog), listed[1].relay);
        dialog.input(&click(0, 11, 4, false), &listed);
        assert_eq!(relay(&dialog), listed[2].relay);
        dialog.edit(&listed[2]);
        rendered(&dialog, &listed, 100, 20);
        dialog.input(&click(0, 50, 2, false), &listed);
        assert_eq!(relay(&dialog), listed[2].relay, "a form is open");
    }

    pub(super) fn paired(known: bool) -> Paired {
        let relay = PublicKey::from_bytes([4; 32]);
        Paired {
            name: "buildbox-2".to_owned(),
            fingerprint: relay.fingerprint(),
            relay,
            suggested: "buildbox".to_owned(),
            known,
        }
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
        let shown = inside(&rendered(&dialog, &relays(), 100, 20).0);
        assert_eq!(shown[6], "this relay is no longer remembered", "{shown:#?}");
        dialog.heard(&LinkNews::Changed);
        assert_eq!(dialog.said, None);
        dialog.heard(&LinkNews::Unpaired("late".to_owned()));
        assert_eq!(dialog.said.as_deref(), Some("late"));
        dialog.heard(&LinkNews::Paired(paired(false)));
        assert_eq!(dialog.said, Some(paired(false).to_string()));
        assert_eq!(dialog.form, None);
    }

    /// #789 (#778, item 6): while the monitor cannot read its pairing
    /// store, the dialog's message line says so, with or without relays,
    /// and says nothing of it once the store reads again.
    #[test]
    fn the_dialog_says_why_its_store_cannot_be_read() {
        let mut dialog = opened();
        let notice = "relay changes not followed: damaged pairing file relays.json: malformed";
        dialog.notice(Some(notice.to_owned()));
        for listed in [relays(), Vec::new()] {
            let shown = inside(&rendered(&dialog, &listed, 110, 20).0);
            let at = shown.iter().position(|line| line == notice);
            let before = at.map(|at| shown[at - 1].as_str());
            assert!(
                before.is_some_and(|line| line.starts_with("Fingerprint") || line.starts_with('─')),
                "{shown:#?}"
            );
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
    /// twice to submit. A narrow host cuts every line.
    #[test]
    fn the_keys_named_follow_the_prefix_and_lines_are_clipped() {
        let escape = ControlKey::from_byte(0x1b).unwrap();
        let mut dialog = LinksDialog::new(escape, &keymap(), true);
        dialog.open();
        let (lines, _) = rendered(&dialog, &[], 110, 20);
        assert!(inside(&lines).contains(&"P Pair  Ctrl+[ then Ctrl+[ Close".to_owned()));
        let enter_prefix = ControlKey::from_byte(b'\r').unwrap();
        let mut dialog = LinksDialog::new(enter_prefix, &keymap(), true);
        dialog.open();
        dialog.pair(None);
        let (lines, _) = rendered(&dialog, &[], 110, 20);
        let form = in_form(&lines, "Pair with a relay");
        assert!(
            form.contains(&"Ctrl+M then Ctrl+M Pair  Tab Next field  Esc Cancel".to_owned()),
            "{form:?}"
        );
        let mut dialog = opened();
        let listed = relays();
        let (lines, _) = rendered(&dialog, &listed, 30, 20);
        assert!(lines.iter().all(|line| line.width() <= 30));
        assert!(inside(&lines).iter().any(|line| line.ends_with('…')));
        dialog.forget(&listed[0]);
        let (lines, _) = rendered(&dialog, &listed, 30, 20);
        assert!(lines.iter().all(|line| line.width() <= 30));
        assert!(boxed(&lines, " Forget the relay ").contains(&"Forget buildbox?".to_owned()));
    }

    /// Focus reports, unknown prefix keys, keypad keys and escape
    /// sequences do nothing in the dialog.
    #[test]
    fn the_dialog_takes_only_keys_pastes_and_clicks() {
        let mut dialog = opened();
        let listed = relays();
        for input in [
            Routed::Focus(true),
            Routed::Unknown(0x1d, Key::Bytes(b"q".to_vec())),
            Routed::Key(Key::Keypad(b'p')),
            key(b"\x1b[3~"),
        ] {
            assert_eq!(dialog.input(&input, &listed), None);
        }
        assert!(dialog.is_open());
        assert_eq!(dialog.form, None);
    }
}
